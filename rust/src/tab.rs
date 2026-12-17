use super::*;
use crate::document::{Doc, words};
use crate::markdown::Page;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Read,
    Live,
    Split,
    Source,
}

impl Mode {
    pub fn rendered(self) -> bool {
        matches!(self, Self::Read | Self::Live)
    }
}
pub struct Place {
    pub owner: HWND,
    mode: Mode,
    source_top: i32,
    chapter: Option<usize>,
    editor_top: i32,
    reader_top: i32,
    editor_selection: (i32, i32),
    reader_selection: (i32, i32),
}

pub struct Tab {
    pub doc: Doc,
    pub prefs: preferences::Prefs,
    pub details: std::collections::BTreeSet<usize>,
    pub defer_art: bool,
    pub live: live::Live,
    pub find: Option<search::Record>,
    pub safety: session::Safety,
    pub restored: bool,
    pub edit: HWND,
    source_ready: bool,
    pub view: HWND,
    pub mode: Mode,
    pub dual: bool,
    pub hint: Option<locator::Hint>,
    pub typewriter: bool,
    style: Option<(String, i32, usize, bool)>,
    pub spread: Option<spread::Spread>,
    preview_stale: bool,
    dirty: bool,
    pub page: Page,
    pub words: usize,
    pub chapter: Option<usize>,
    pub outline: workspace::Outline,
    pub render_revision: u64,
    pub history: Vec<Place>,
    pub future: Vec<Place>,
    pub selected: Option<usize>,
    last_selection: (HWND, i32, i32),
    last_top: (i32, i32),
    wrapped: Option<bool>,
    frame: Option<([i32; 5], Mode, bool)>,
    dpi: i32,
    zoom: i32,
    view_margin: i32,
    width: i32,
    dark: bool,
    needs_render: bool,
    notify_changed: bool,
    changed: Option<Instant>,
}

impl Tab {
    pub fn create(parent: HWND, doc: Doc, mode: Mode) -> Self {
        let edit = rich(parent, true);
        let view = rich(parent, false);
        let mut tab = Self {
            mode,
            source_ready: false,
            details: Default::default(),
            prefs: preferences::Prefs::default(),
            defer_art: !cfg!(test),
            live: live::Live::default(),
            find: None,
            dual: false,
            hint: None,
            typewriter: false,
            style: None,
            spread: None,
            preview_stale: true,
            dirty: doc.dirty(),
            safety: session::Safety::default(),
            restored: false,
            words: words(&doc.text),
            doc,
            edit,
            view,
            page: Page::default(),
            chapter: None,
            outline: workspace::Outline::default(),
            render_revision: 0,
            history: vec![],
            future: vec![],
            selected: None,
            last_selection: (null_mut(), 0, 0),
            last_top: (0, 0),
            width: 0,
            wrapped: None,
            frame: None,
            dpi: 96,
            zoom: 100,
            view_margin: 0,
            dark: false,
            needs_render: true,
            notify_changed: false,
            changed: None,
        };
        if mode != Mode::Read && !tab.ensure_source() {
            tab.mode = Mode::Read;
        }
        tab
    }

    // Preserve a stable HWND for navigation and window moves, but do not make
    // RichEdit format a second copy of a document the user is only reading.
    pub fn ensure_source(&mut self) -> bool {
        if self.source_ready {
            return true;
        }
        let loaded = stream_source(self.edit, &self.doc.text);
        send(self.edit, EM_EMPTYUNDOBUFFER, 0, 0);
        send(self.edit, EM_SETMODIFY, 0, 0);
        self.source_ready = loaded;
        self.source_ready
    }

    pub fn active(&self) -> HWND {
        if self.mode.rendered() {
            self.view
        } else {
            self.edit
        }
    }
    pub fn hide(&self) {
        hide(self.edit);
        hide(self.view);
        if let Some(s) = &self.spread {
            s.hide();
        }
    }
    pub fn flush(&mut self) {
        if !self.source_ready {
            return;
        }
        let patched = match self.project_view() {
            live::Projection::Rejected => {
                self.changed = None;
                self.render();
                return;
            }
            live::Projection::Patched => true,
            live::Projection::Rebuild => false,
        };
        if send(self.edit, EM_GETMODIFY, 0, 0) != 0 {
            self.changed = Some(Instant::now());
            send(self.edit, EM_SETMODIFY, 0, 0);
        }
        if self.changed.take().is_some() {
            read_source(self.edit, &mut self.doc.text);
            self.words = words(&self.doc.text);
            self.refresh_dirty();
            if !patched {
                self.preview_stale = true;
                self.needs_render = true;
            }
        }
    }

    pub fn refresh_dirty(&mut self) {
        self.dirty = self.doc.dirty();
        self.safety.modified();
        self.notify_changed = true;
    }
    pub fn pending_input(&self) -> bool {
        self.source_ready
            && (self.changed.is_some()
                || self.edit_pending()
                || send(self.edit, EM_GETMODIFY, 0, 0) != 0)
    }
    pub fn stale_preview(&self) -> bool {
        self.preview_stale || self.needs_render
    }
    pub fn invalidate(&mut self) {
        self.preview_stale = true;
        self.frame = None;
    }
    pub fn saved(&mut self, relocated: bool) {
        self.dirty = false;
        self.safety.remove_draft();
        self.safety.external = false;
        self.safety.saving_paused = false;
        self.preview_stale |= relocated;
    }

    pub fn dirty(&self) -> bool {
        self.dirty || self.pending_input()
    }

    pub fn layout(&mut self, area: RECT, dpi: i32, pct: i32, dark: bool) {
        if self.edit_pending() {
            self.flush();
        }
        if dark != self.prefs.dark() {
            self.prefs.theme = usize::from(dark);
        }
        let frame = (
            [
                area.left,
                area.top,
                area.right,
                area.bottom,
                self.prefs.theme as i32,
            ],
            self.mode,
            self.dual,
        );
        let scale_changed = (self.dpi, self.zoom) != (dpi, pct);
        if !scale_changed
            && self.frame == Some(frame)
            && !self.needs_render
            && (self.mode == Mode::Source || !self.preview_stale)
        {
            // Preserve the existing RichEdit layout, selection, zoom and regions.
            // Reapplying EM_SETZOOM/EM_SETMARGINS reflows even an unchanged file.
            let reveal = |h: HWND| unsafe {
                if GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
                    ShowWindow(h, SW_SHOWNOACTIVATE);
                }
            };
            if !self.mode.rendered() {
                reveal(self.edit);
            }
            if self.mode != Mode::Source {
                reveal(self.view);
            }
            if let Some(s) = &self.spread {
                s.reveal();
            }
            return;
        }
        self.frame = Some(frame);
        self.dpi = dpi;
        self.zoom = pct;
        let saved = (top(self.edit), top(self.view));
        let s = |v: i32| v * dpi / 96;
        let w = area.right - area.left;
        let h = area.bottom - area.top;
        let edit_w = if self.mode == Mode::Split { w / 2 } else { w };
        let dual = self.mode == Mode::Read && self.dual;
        if dual && self.spread.is_none() {
            self.spread = Some(spread::Spread::new(self.view));
            self.preview_stale = true;
        } else if !dual {
            self.spread.take();
        }
        let view_w = if dual {
            (w - s(14)) / 2
        } else if self.mode == Mode::Split {
            w - edit_w - 1
        } else {
            w
        };
        let space = s(if dual || self.mode == Mode::Split {
            20
        } else {
            42
        })
        .max((view_w - s(self.prefs.column)) / 2);
        let width = ((view_w - 2 * space - s(22)) * 15 * 96 / dpi * 100 / pct).max(1200);
        let bg = ui::background(self.prefs.theme);
        if self
            .style
            .as_ref()
            .is_none_or(|(font, size, theme, spell)| {
                *font != self.prefs.code_face
                    || *size != self.prefs.code_size
                    || *theme != self.prefs.theme
                    || *spell != self.prefs.spelling
            })
        {
            self.style = Some((
                self.prefs.code_face.clone(),
                self.prefs.code_size,
                self.prefs.theme,
                self.prefs.spelling,
            ));
            for h in [self.edit, self.view] {
                unsafe {
                    SetWindowTheme(
                        h,
                        wide(if dark {
                            "DarkMode_Explorer"
                        } else {
                            "Explorer"
                        })
                        .as_ptr(),
                        null(),
                    );
                }
                send(h, WM_USER + 67, 0, rgb(bg) as isize);
                let flags = send(h, WM_USER + 121, 0, 0);
                send(
                    h,
                    WM_USER + 120,
                    0,
                    (flags & !0x800) | if self.prefs.spelling { 0x800 } else { 0 },
                );
            }
            source_style(self.edit, &self.prefs);
        }
        if self.wrapped != Some(self.prefs.wrap_source) {
            self.wrapped = Some(self.prefs.wrap_source);
            send(
                self.edit,
                WM_USER + 72,
                0,
                isize::from(!self.prefs.wrap_source),
            );
            unsafe {
                ShowScrollBar(self.edit, SB_HORZ, i32::from(!self.prefs.wrap_source));
            }
        }
        if !self.mode.rendered() {
            position(self.edit, area.left, area.top, edit_w, h);
            zoom(self.edit, pct, s(21));
        } else {
            hide(self.edit);
        }
        if let Some(spread) = &mut self.spread {
            spread.layout(self.view, area, view_w, bg);
        } else if self.mode != Mode::Source {
            position(self.view, area.right - view_w, area.top, view_w, h);
        } else {
            hide(self.view);
        }
        self.preview_stale |=
            (self.page.sized && (self.width != width || scale_changed)) || self.dark != dark;
        self.width = width;
        self.view_margin = space;
        self.dark = dark;
        if self.needs_render || (self.mode != Mode::Source && self.preview_stale) {
            self.render();
        } else if self.mode != Mode::Source {
            // A cached preview may have been hidden during source-only zoom.
            zoom(self.view, pct, space);
            if let Some(spread) = &self.spread {
                zoom(spread.right, pct, space);
            }
        }
        if !self.mode.rendered() {
            jump(self.edit, saved.0);
        }
        if self.mode != Mode::Source {
            jump(self.view, saved.1);
        }
        self.last_top = (top(self.edit), top(self.view));
        self.track();
        self.sync_pages(true);
    }

    pub fn toggle_details(&mut self, id: usize) {
        self.flush();
        if !self.details.remove(&id) {
            self.details.insert(id);
        }
        self.render();
        self.scroll_acknowledge();
        self.sync_pages(true);
    }
    pub fn point_partner(&mut self, cp: i32, from_view: bool) {
        if self.mode != Mode::Split {
            return;
        }
        if self.stale_preview() || self.pending_input() {
            self.flush();
            self.render();
            if from_view {
                self.scroll_acknowledge();
                return;
            }
        }
        self.clear_locator();
        if from_view {
            let at = self.page.partner(cp, true);
            select(self.edit, at, at);
            center(self.edit, at);
        } else {
            self.locate_preview(cp);
        }
        self.scroll_acknowledge();
    }
    pub fn scroll_acknowledge(&mut self) {
        self.last_top = (top(self.edit), top(self.view));
        self.track();
    }
    pub fn sync_pages(&mut self, force: bool) {
        if let Some(s) = &mut self.spread {
            s.sync(self.view, force);
        }
    }

    pub fn is_view(&self, h: HWND) -> bool {
        self.view == h || self.spread.as_ref().is_some_and(|s| s.right == h)
    }

    pub fn pixels_per_twip(&self) -> f64 {
        self.dpi as f64 * self.zoom as f64 / 144000.
    }
    pub fn render(&mut self) {
        self.needs_render = false;
        self.render_revision = self.render_revision.wrapping_add(1);
        if self.mode == Mode::Source {
            self.page = markdown::index(&self.doc.text);
            self.preview_stale = true;
            return;
        }
        self.page = markdown::render_tab(self, self.width);
        for view in std::iter::once(self.view).chain(self.spread.iter().map(|s| s.right)) {
            let cp = top(view);
            let (a, b) = selection(view);
            send(view, WM_SETREDRAW, 0, 0);
            if !stream(view, &self.page.rtf) {
                set_text(view, &self.doc.text);
            }
            // Streaming RTF resets the native zoom, including on deferred renders.
            zoom(view, self.zoom, self.view_margin);
            select(view, a, b);
            jump(view, cp);
            send(view, WM_SETREDRAW, 1, 0);
            unsafe {
                InvalidateRect(view, null(), 1);
            }
        }
        self.changed_view();
        self.last_selection.0 = null_mut();
        self.preview_stale = false;
        self.page.rtf = String::new();
        self.last_top = (top(self.edit), top(self.view));
    }
    pub fn restore_focus(&self) {
        let h = self.active();
        let pos = top(h);
        focus(h);
        if top(h) != pos {
            jump(h, pos);
        }
    }
    pub fn place(&self) -> Place {
        Place {
            owner: self.edit,
            mode: self.mode,
            chapter: self.chapter,
            source_top: if self.mode.rendered() {
                self.page.map(top(self.view), true)
            } else {
                top(self.edit)
            },
            editor_top: top(self.edit),
            reader_top: top(self.view),
            editor_selection: selection(self.edit),
            reader_selection: selection(self.view),
        }
    }
    pub fn push_place(&mut self, place: Place, forward: bool) {
        let stack = if forward {
            &mut self.future
        } else {
            &mut self.history
        };
        if stack.len() >= 64 {
            stack.remove(0);
        }
        stack.push(place);
    }
    pub fn remember(&mut self) {
        self.future.clear();
        self.push_place(self.place(), false);
    }
    pub fn goto(&mut self, mut i: usize) {
        self.clear_locator();
        let Some(clicked) = self.page.outline.get(i) else {
            return;
        };
        // Settle deferred edits before navigating. Otherwise the next edit
        // timer can re-render and scroll back to the previous caret.
        if self.pending_input() || self.needs_render {
            let (anchor, source) = (clicked.anchor.clone(), clicked.source);
            self.flush();
            if self.needs_render || (self.mode != Mode::Source && self.preview_stale) {
                self.render();
            }
            // A pending source edit can insert a heading before the clicked
            // row. A renamed heading can still be at the same source offset.
            let outline = &self.page.outline;
            if let Some(index) = outline.iter().position(|h| h.anchor == anchor) {
                i = index;
            } else if outline.get(i).is_none_or(|h| h.source != source) {
                self.scroll_acknowledge();
                return;
            }
        }
        self.remember();
        let hd = &self.page.outline[i];
        focus(self.active());
        if self.mode == Mode::Live {
            select(self.view, hd.view, hd.view);
        } else if !self.mode.rendered() {
            select(self.edit, hd.source, hd.source);
        }
        if self.source_ready {
            jump(self.edit, hd.source);
        }
        if self.mode != Mode::Source {
            jump(self.view, hd.view);
            // A wheel scroll can leave a partial line at the top. RichEdit's
            // relative line scroll alone may then skip over the heading.
            place_at_y(self.view, hd.view, 0);
        }
        self.last_top = (top(self.edit), top(self.view));
        self.chapter = Some(i);
        self.sync_pages(true);
        self.update_selection(false);
    }
    pub fn visit(&mut self, place: Place) {
        if self.mode != place.mode {
            self.align(place.source_top);
        } else {
            let (a, b) = place.editor_selection;
            select(self.edit, a, b);
            let (a, b) = place.reader_selection;
            select(self.view, a, b);
            jump(self.edit, place.editor_top);
            jump(self.view, place.reader_top);
            self.scroll_acknowledge();
            self.sync_pages(true);
        }
        if let Some(i) = place.chapter.filter(|i| *i < self.page.outline.len()) {
            self.chapter = Some(i);
        }
        self.restore_focus();
        self.update_selection(false);
    }
    pub fn track(&mut self) {
        let read = self.mode.rendered();
        let pos = if read { top(self.view) } else { top(self.edit) };
        self.chapter = self
            .page
            .outline
            .partition_point(|hd| (if read { hd.view } else { hd.source }) <= pos + 1)
            .checked_sub(1);
    }
    pub fn change_mode(&mut self, mode: Mode) {
        self.clear_locator();
        if mode != Mode::Read && !self.ensure_source() {
            return;
        }
        self.map_live_selection();
        self.flush();
        let src = if self.mode.rendered() {
            self.page.map(top(self.view), true)
        } else {
            top(self.edit)
        };
        let focused = unsafe { GetFocus() };
        let on_view = self.mode == Mode::Read || self.mode == Mode::Split && self.is_view(focused);
        if on_view {
            let h = if self.is_view(focused) {
                focused
            } else {
                self.view
            };
            let (a, b) = selection(h);
            let (from, to) = if a == b && (a < top(h) || a == 0) {
                (src, src)
            } else {
                self.page.source_range((a, b))
            };
            select(self.edit, from, to);
        }
        let old = self.mode;
        self.mode = mode;
        if old.rendered() && mode.rendered() && !self.dual && !self.stale_preview() {
            // The two single-column modes share the very same RTF. Change
            // protection in place, without reparsing or reflowing the document.
            self.changed_view();
            if let Some((_, frame_mode, _)) = &mut self.frame {
                *frame_mode = mode;
            }
        } else if old == Mode::Live || mode == Mode::Live {
            self.invalidate();
        }
        if !mode.rendered() {
            jump(self.edit, src);
        }
        self.last_top.0 = src;
    }
    pub fn align(&mut self, src: i32) {
        if !self.mode.rendered() {
            jump(self.edit, src);
        }
        if self.mode != Mode::Source {
            jump(self.view, self.page.map(src, false));
        }
        self.last_top = (top(self.edit), top(self.view));
        self.track();
        self.sync_pages(true);
    }
    pub fn source_pos(&self) -> i32 {
        self.last_top.0
    }
    pub fn tick(&mut self) -> bool {
        if self
            .hint
            .is_some_and(|h| h.since.elapsed().as_millis() >= 1600 || self.pending_input())
        {
            self.clear_locator();
        }
        if composing(self.active()) {
            return false;
        }
        let mut repaint = std::mem::take(&mut self.notify_changed);
        if self.mode == Mode::Live && send(self.view, EM_GETMODIFY, 0, 0) != 0 {
            send(self.view, EM_SETMODIFY, 0, 0);
            self.live.changed = true;
            repaint |= self.changed.is_none();
            self.changed = Some(Instant::now());
        }
        if self.source_ready && send(self.edit, EM_GETMODIFY, 0, 0) != 0 {
            send(self.edit, EM_SETMODIFY, 0, 0);
            repaint |= self.changed.is_none();
            self.changed = Some(Instant::now());
        }
        if (self.changed.is_some_and(|t| {
            t.elapsed().as_millis() >= if self.mode == Mode::Live { 290 } else { 155 }
        })) || self.needs_render && self.changed.is_none()
        {
            self.flush();
            if self.needs_render || self.preview_stale {
                if self.mode == Mode::Live && self.live.pending.is_none() {
                    self.live.pending = Some(selection(self.edit));
                }
                self.render();
                if self.mode == Mode::Live {
                    send(self.view, EM_SCROLLCARET, 0, 0);
                }
            }
            if self.mode == Mode::Split {
                self.align(top(self.edit));
            }
            self.track();
            repaint = true;
        }
        if self.mode != Mode::Source && !self.pending_input() && art::ready(&self.page.waiting) {
            let anchor = self.page.map(top(self.view), true);
            let (a, b) = self.page.source_range(selection(self.view));
            self.defer_art = false;
            self.render();
            self.defer_art = !cfg!(test);
            let (x, y) = self.page.view_range((a, b));
            select(self.view, x, y);
            jump(self.view, self.page.map(anchor, false));
            self.center_hint();
            self.scroll_acknowledge();
            self.sync_pages(true);
            repaint = true;
        }
        let pos = (top(self.edit), top(self.view));
        if pos != self.last_top {
            let old = self.chapter;
            if self.prefs.sync && self.mode == Mode::Split {
                if pos.0 != self.last_top.0 {
                    jump(self.view, self.page.map(pos.0, false));
                } else {
                    jump(self.edit, self.page.map(pos.1, true));
                }
            }
            self.last_top = (top(self.edit), top(self.view));
            self.track();
            repaint |= old != self.chapter;
        }
        self.sync_pages(false);
        repaint |= self.update_selection(true);
        repaint | std::mem::take(&mut self.notify_changed)
    }

    // Explicit navigation owns the viewport. Record its selection now so
    // typewriter mode only follows the next user-driven caret change.
    fn update_selection(&mut self, follow_caret: bool) -> bool {
        let mut active = unsafe { GetFocus() };
        if !self.is_view(active) && active != self.edit {
            active = self.active();
        }
        let (a, b) = selection(active);
        if self.last_selection == (active, a, b) {
            return false;
        }
        if follow_caret
            && self.typewriter
            && self.mode != Mode::Read
            && a == b
            && active == self.active()
            && unsafe { GetFocus() } == active
        {
            center(active, a);
        }
        self.last_selection = (active, a, b);
        let selected = (b > a).then(|| selected_words(active, b - a));
        let changed = self.selected != selected;
        self.selected = selected;
        changed
    }
}
impl Drop for Tab {
    fn drop(&mut self) {
        self.spread.take();
        unsafe {
            DestroyWindow(self.edit);
            DestroyWindow(self.view);
        }
    }
}
