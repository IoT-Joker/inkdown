use super::*;
mod header;
mod icons;
mod sidebar;
mod start;
mod status;
pub mod theme;
use icons::Glyph as I;

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Browse(workspace::Task),
    Compare,
    CopyRejected,
    New,
    Open,
    Save,
    SaveAs,
    Tab(usize),
    Switcher,
    Restore,
    Close(usize),
    Side,
    Settings,
    RevealChapter,
    FocusField(HWND),
    Dual,
    Theme,
    Switch(Mode),
    Zoom(i32),
    Goto(usize),
    Back,
    Forward,
    Search,
    Lookup(usize),
    Next(bool),
    Done,
    Recent(usize),
    Forget(usize),
    RecentList,
}
use Action::*;
use gestures::DropSite;

struct Colors {
    bg: u32,
    bar: u32,
    line: u32,
    ink: u32,
    sub: u32,
    accent: u32,
    active: u32,
    hot: u32,
}
fn colors(theme: usize) -> Colors {
    match theme {
        2 => {
            return Colors {
                bg: 0xffffff,
                bar: 0xf6f8fa,
                line: 0xd0d7de,
                ink: 0x1f2328,
                sub: 0x59636e,
                accent: 0x0969da,
                active: 0xddf0ff,
                hot: 0xeaeef2,
            };
        }
        3 => {
            return Colors {
                bg: 0xfaf6ed,
                bar: 0xf1ebdf,
                line: 0xded5c4,
                ink: 0x382f27,
                sub: 0x6a6053,
                accent: 0x905020,
                active: 0xf4dfc5,
                hot: 0xece2d0,
            };
        }
        4 => {
            return Colors {
                bg: 0x12191e,
                bar: 0x0d1318,
                line: 0x283642,
                ink: 0xd7e5ed,
                sub: 0x99abb8,
                accent: 0x7bdbcf,
                active: 0x183d3d,
                hot: 0x22333c,
            };
        }
        _ => (),
    }
    if theme == 1 {
        Colors {
            bg: 0x202430,
            bar: 0x191d27,
            line: 0x353c4c,
            ink: 0xe8eaf3,
            sub: 0xabb2c7,
            accent: 0xafc4ff,
            active: 0x303f63,
            hot: 0x323747,
        }
    } else {
        Colors {
            bg: 0xffffff,
            bar: 0xf3f5f9,
            line: 0xdce1ea,
            ink: 0x1c2436,
            sub: 0x56637a,
            accent: 0x354ec4,
            active: 0xe2e9ff,
            hot: 0xe5e9f1,
        }
    }
}
pub fn background(theme: usize) -> u32 {
    colors(theme).bg
}
pub fn accent(theme: usize) -> u32 {
    colors(theme).accent
}
pub fn foreground(theme: usize) -> u32 {
    colors(theme).ink
}

unsafe extern "system" fn edit_colors(
    h: HWND,
    m: u32,
    w: usize,
    l: isize,
    id: usize,
    theme: usize,
) -> isize {
    unsafe {
        if m == WM_CTLCOLOREDIT {
            let c = colors(theme);
            let bg = c.bg;
            let dc = w as HDC;
            SetTextColor(dc, rgb(c.ink));
            SetBkColor(dc, rgb(bg));
            SetDCBrushColor(dc, rgb(bg));
            return GetStockObject(DC_BRUSH) as isize;
        }
        if m == WM_NCDESTROY {
            RemoveWindowSubclass(h, Some(edit_colors), id);
        }
        DefSubclassProc(h, m, w, l)
    }
}
// Windows draws cue text using a fixed low-contrast gray, including
// on dark edit backgrounds. Redraw only the empty, unfocused client.
unsafe extern "system" fn field_proc(
    h: HWND,
    m: u32,
    w: usize,
    l: isize,
    id: usize,
    theme: usize,
) -> isize {
    unsafe {
        if m == WM_NCDESTROY {
            RemoveWindowSubclass(h, Some(field_proc), id);
        }
        let result = DefSubclassProc(h, m, w, l);
        if matches!(m, WM_KILLFOCUS | WM_SETFOCUS) {
            let parent = GetParent(h);
            if !parent.is_null() {
                let mut r = RECT::default();
                GetWindowRect(h, &mut r);
                MapWindowPoints(null_mut(), parent, (&mut r as *mut RECT).cast(), 2);
                let pad = GetDpiForWindow(h).max(96) as i32 * 26 / 96;
                InvalidateRect(parent, &inset(r, -pad), 0);
            }
        }
        if !matches!(m, WM_PAINT | WM_PRINTCLIENT)
            || h == GetFocus()
            || GetWindowTextLengthW(h) != 0
        {
            return result;
        }
        let mut cue = [0u16; 128];
        if send(
            h,
            EM_GETCUEBANNER,
            cue.as_mut_ptr() as usize,
            cue.len() as isize,
        ) == 0
        {
            return result;
        }
        let dc = if m == WM_PAINT { GetDC(h) } else { w as HDC };
        if dc.is_null() {
            return result;
        }
        let state = SaveDC(dc);
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        let c = colors(theme);
        let bg = c.bg;
        SetDCBrushColor(dc, rgb(bg));
        FillRect(dc, &r, GetStockObject(DC_BRUSH));
        SelectObject(dc, send(h, WM_GETFONT, 0, 0) as HGDIOBJ);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, rgb(c.sub));
        r.left += GetDpiForWindow(h).max(96) as i32 * 7 / 96;
        r.right -= 4;
        DrawTextW(
            dc,
            cue.as_ptr(),
            -1,
            &mut r,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        RestoreDC(dc, state);
        if m == WM_PAINT {
            ReleaseDC(h, dc);
        }
        result
    }
}
pub fn setup_fields(parent: HWND, theme: usize, fields: [HWND; 3]) {
    unsafe {
        SetWindowSubclass(parent, Some(edit_colors), 2, theme);
        for h in fields {
            if !h.is_null() {
                SetWindowSubclass(h, Some(field_proc), 4, theme);
            }
        }
    }
}
pub fn font(size: i32, weight: i32, name: &str) -> HFONT {
    unsafe {
        CreateFontW(
            -size,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide(name).as_ptr(),
        )
    }
}
fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
#[derive(Default)]
pub struct Backing {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    size: (i32, i32, i32),
    fonts: Vec<HFONT>,
}
impl Drop for Backing {
    fn drop(&mut self) {
        unsafe {
            for f in self.fonts.drain(..) {
                DeleteObject(f);
            }
            if !self.dc.is_null() {
                SelectObject(self.dc, self.old);
                DeleteObject(self.bitmap);
                DeleteDC(self.dc);
            }
        }
    }
}
impl Backing {
    fn prepare(&mut self, w: i32, h: i32, dpi: i32) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        if self.size == (w, h, dpi) && !self.dc.is_null() {
            return true;
        }
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return false;
            }
            let mut pixels = null_mut();
            let bitmap = CreateDIBSection(
                null_mut(),
                &print::info(w as u32, h as u32),
                DIB_RGB_COLORS,
                &mut pixels,
                null_mut(),
                0,
            );
            if bitmap.is_null() {
                DeleteDC(dc);
                return false;
            }
            let old = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT as i32);
            let s = |n| n * dpi / 96;
            let fonts = vec![
                font(s(12), 400, "Microsoft YaHei UI"),
                font(s(14), 400, "Microsoft YaHei UI"),
                font(s(14), 600, "Microsoft YaHei UI"),
                font(s(13), 600, "Microsoft YaHei UI"),
                font(s(18), 600, "Segoe UI"),
                font(s(32), 700, "Segoe UI"),
                font(s(13), 400, "Microsoft YaHei UI"),
            ];
            *self = Self {
                dc,
                old,
                bitmap,
                fonts,
                size: (w, h, dpi),
            };
            true
        }
    }
}
struct Canvas {
    dc: HDC,
    fonts: Vec<HFONT>,
    c: Colors,
    dpi: i32,
    hits: Vec<(RECT, Action)>,
    hover: Option<Action>,
    pressed: Option<Action>,
}
impl Canvas {
    fn s(&self, n: i32) -> i32 {
        n * self.dpi / 96
    }
    fn fill(&self, r: RECT, color: u32) {
        unsafe {
            let b = CreateSolidBrush(rgb(color));
            FillRect(self.dc, &r, b);
            DeleteObject(b);
        }
    }
    fn round(&self, r: RECT, color: u32, radius: i32) {
        unsafe {
            let brush = CreateSolidBrush(rgb(color));
            let old = SelectObject(self.dc, brush);
            let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
            let d = self.s(radius * 2);
            RoundRect(self.dc, r.left, r.top, r.right + 1, r.bottom + 1, d, d);
            SelectObject(self.dc, old);
            SelectObject(self.dc, pen);
            DeleteObject(brush);
        }
    }
    fn measure(&self, s: &str, f: usize) -> i32 {
        let mut size = SIZE::default();
        let text = wide(s);
        unsafe {
            let old = SelectObject(self.dc, self.fonts[f]);
            GetTextExtentPoint32W(self.dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
            SelectObject(self.dc, old);
        }
        size.cx
    }
    fn label(&self, mut r: RECT, t: &str, f: usize, c: u32, align: u32) {
        if r.right <= r.left || r.bottom <= r.top || unsafe { RectVisible(self.dc, &r) } == 0 {
            return;
        }
        unsafe {
            let old = SelectObject(self.dc, self.fonts[f]);
            SetTextColor(self.dc, rgb(c));
            DrawTextW(
                self.dc,
                wide(t).as_ptr(),
                -1,
                &mut r,
                DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX | align,
            );
            SelectObject(self.dc, old);
        }
    }
    fn field(&mut self, r: RECT, field: HWND, symbol: I) {
        let a = FocusField(field);
        self.hits.push((r, a));
        let focused = unsafe { GetFocus() } == field;
        let edge = if focused {
            self.c.accent
        } else if self.hover == Some(a) {
            self.c.sub
        } else {
            self.c.line
        };
        self.round(r, edge, 6);
        let pad = if focused { self.s(2) } else { 1 };
        self.round(inset(r, pad), self.c.bg, 5);
        self.icon(
            rect(r.left + self.s(5), r.top, self.s(23), r.bottom - r.top),
            symbol,
            15,
            if focused { edge } else { self.c.sub },
        );
    }
    fn feedback(&mut self, r: RECT, a: Action, active: bool) -> u32 {
        self.hits.push((r, a));
        let hot = self.hover == Some(a);
        if hot && self.pressed == Some(a) {
            self.round(r, mix(self.c.active, self.c.accent, 22), 6);
        } else if hot || active {
            let color = match (hot, active) {
                (true, true) => mix(self.c.active, self.c.accent, 10),
                (_, true) => self.c.active,
                _ => self.c.hot,
            };
            self.round(r, color, 6);
        }
        if active {
            self.c.accent
        } else if hot {
            self.c.ink
        } else {
            self.c.sub
        }
    }
    fn tool(&mut self, r: RECT, a: Action, icon: I, active: bool) {
        let color = self.feedback(r, a, active);
        self.icon(
            r,
            icon,
            if matches!(a, Close(_) | Forget(_) | Done | Zoom(_)) {
                14
            } else {
                17
            },
            color,
        );
    }
    fn control(&mut self, r: RECT, a: Action, icon: Option<I>, label: &str, active: bool) {
        let color = self.feedback(r, a, active);
        self.caption(r, icon, label, active, color);
    }
    fn caption(&self, r: RECT, icon: Option<I>, label: &str, bold: bool, color: u32) {
        let f = if bold { 3 } else { 6 };
        if let Some(glyph) = icon {
            let width = self.measure(label, f) + self.s(23);
            let x = ((r.left + r.right - width) / 2).max(r.left + self.s(4));
            self.icon(
                RECT {
                    left: x,
                    right: x + self.s(17),
                    ..r
                },
                glyph,
                16,
                color,
            );
            self.label(
                RECT {
                    left: x + self.s(23),
                    right: r.right - self.s(3),
                    ..r
                },
                label,
                f,
                color,
                DT_LEFT,
            );
        } else {
            self.label(r, label, f, color, DT_CENTER);
        }
    }
}

fn inset(r: RECT, px: i32) -> RECT {
    RECT {
        left: r.left + px,
        top: r.top + px,
        right: r.right - px,
        bottom: r.bottom - px,
    }
}
fn mix(a: u32, b: u32, percent: u32) -> u32 {
    let channel = |shift: u32| {
        ((((a >> shift) & 255) * (100 - percent) + ((b >> shift) & 255) * percent) / 100) << shift
    };
    channel(16) | channel(8) | channel(0)
}
pub const TAB_HEIGHT: i32 = 46;
pub const HEADER: i32 = 92;
pub const FOOTER: i32 = 31;
pub const TREE_TOOLS: i32 = 144;
pub const TREE_TOP: i32 = 180;
pub const FILTER_TOP: i32 = 102;
pub const FIELD_HEIGHT: i32 = 32;
pub const FIND_TOP: i32 = 98;

impl App {
    pub fn s(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }
    fn bounds(&self) -> RECT {
        let mut r = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut r);
        }
        r
    }
    pub fn area(&self) -> RECT {
        let r = self.bounds();
        let side = if (!self.tabs.is_empty() || self.browser.pane != workspace::Pane::Outline)
            && self.sidebar
            && !self.focus_mode
        {
            (r.right / 5 + self.s(18)).clamp(self.s(226), self.s(310))
        } else {
            0
        };
        RECT {
            left: side,
            top: self.s(HEADER
                + 20
                + if self.finding {
                    44 + if self.lookup.replacing { 36 } else { 0 }
                } else {
                    0
                }),
            right: r.right,
            bottom: r.bottom - self.s(FOOTER + 12),
        }
    }
    fn row_height(&self) -> i32 {
        if self.browser.pane != workspace::Pane::Files && !self.browser.query().trim().is_empty() {
            48
        } else {
            32
        }
    }
    pub fn rows(&self) -> usize {
        let r = self.area();
        ((r.bottom - self.s(TREE_TOP - 8)) / self.s(self.row_height())).max(1) as usize
    }
    fn fill_frame(&mut self, w: i32, h: i32) -> bool {
        if self.sidebar
            && self.browser.pane == workspace::Pane::Outline
            && self
                .active()
                .is_some_and(|t| !t.outline.current(t.render_revision, self.browser.query()))
        {
            self.reveal();
        }
        if !self.buffer.prepare(w, h, self.dpi) {
            return false;
        }
        let mut canvas = Canvas {
            dc: self.buffer.dc,
            c: colors(self.prefs.theme),
            dpi: self.dpi,
            hover: self.hover,
            pressed: self.pressed,
            hits: std::mem::take(&mut self.hits),
            fonts: std::mem::take(&mut self.buffer.fonts),
        };
        canvas.hits.clear();
        self.draw(&mut canvas, w, h);
        self.hits = canvas.hits;
        self.buffer.fonts = canvas.fonts;
        true
    }
    pub fn paint(&mut self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            // Preserve disjoint invalidations (button and status hint). The
            // bounding box alone frequently spans the whole reading surface.
            let region = CreateRectRgn(0, 0, 0, 0);
            let clip = !region.is_null() && GetUpdateRgn(self.hwnd, region, 0) > NULLREGION;
            let dst = BeginPaint(self.hwnd, &mut ps);
            let r = self.bounds();
            let ready = self.buffer.prepare(r.right, r.bottom, self.dpi);
            if ready && clip {
                SelectClipRgn(self.buffer.dc, region);
            }
            if ready && self.fill_frame(r.right, r.bottom) {
                let dirty = ps.rcPaint;
                BitBlt(
                    dst,
                    dirty.left,
                    dirty.top,
                    dirty.right - dirty.left,
                    dirty.bottom - dirty.top,
                    self.buffer.dc,
                    dirty.left,
                    dirty.top,
                    SRCCOPY,
                );
            }
            if ready && clip {
                SelectClipRgn(self.buffer.dc, null_mut());
            }
            if !region.is_null() {
                DeleteObject(region);
            }
            EndPaint(self.hwnd, &ps);
        }
    }
    pub fn draw_hover(&mut self, hit: Option<Action>) {
        self.hover_picker(hit);
        let last = self.hover;
        if last == hit {
            return;
        }
        self.hover = hit;
        self.invalidate_control(last);
        self.invalidate_control(hit);
        if !self.tabs.is_empty() {
            let r = self.bounds();
            unsafe {
                InvalidateRect(
                    self.hwnd,
                    &rect(0, r.bottom - self.s(FOOTER), r.right, self.s(FOOTER)),
                    0,
                );
            }
        }
    }
    fn invalidate_control(&self, hit: Option<Action>) {
        let Some(a) = hit else {
            return;
        };
        let group = |a| match a {
            Close(i) => Tab(i),
            Forget(i) => Recent(i),
            Browse(workspace::Task::Fold(i)) => Goto(i),
            _ => a,
        };
        for (bounds, target) in &self.hits {
            if group(*target) == group(a) {
                unsafe {
                    InvalidateRect(self.hwnd, &inset(*bounds, -1), 0);
                }
            }
        }
    }
    pub fn press_feedback(&mut self, hit: Option<Action>) {
        let old = std::mem::replace(&mut self.pressed, hit);
        if old != hit {
            self.invalidate_control(old);
            self.invalidate_control(hit);
        }
    }
    fn draw(&mut self, b: &mut Canvas, w: i32, h: i32) {
        let dpi = self.dpi;
        let s = |n: i32| n * dpi / 96;
        let (bg, bar, sub, line) = (b.c.bg, b.c.bar, b.c.sub, b.c.line);
        let area = self.area();
        b.fill(rect(0, 0, w, h), bg);
        self.draw_browser(b, area.left, h);
        self.draw_header(b, area.left, w);
        if self.tabs.is_empty() {
            self.draw_start(b, area.left, w, h);
            return;
        }
        let t = &self.tabs[self.current];
        if self.finding {
            let y = s(FIND_TOP);
            let bottom =
                s(FIND_TOP + FIELD_HEIGHT + 6 + if self.lookup.replacing { 36 } else { 0 });
            b.fill(
                rect(area.left, s(HEADER), w - area.left, bottom - s(HEADER)),
                bar,
            );
            b.fill(rect(area.left, bottom - 1, w - area.left, 1), line);
            b.field(self.find_box(area, false), self.search, I::Search);
            if self.lookup.replacing {
                b.field(self.find_box(area, true), self.lookup.replace, I::Replace);
            }
            let x = w - s(400);
            for (i, pos, len, label, on) in [
                (0, 0, 38, "Aa", self.lookup.opts.case_sensitive),
                (
                    1,
                    41,
                    50,
                    self.prefs.tr("全词", "Word"),
                    self.lookup.opts.whole,
                ),
                (2, 94, 32, ".*", self.lookup.opts.regexp),
                (
                    3,
                    129,
                    if t.mode == Mode::Read { 154 } else { 67 },
                    &self.lookup.summary[..],
                    false,
                ),
            ] {
                b.control(
                    rect(x + s(pos), y, s(len), s(32)),
                    Lookup(i),
                    None,
                    label,
                    on,
                );
            }
            if t.mode != Mode::Read {
                let open = self.lookup.replacing;
                b.control(
                    rect(x + s(198), y, s(86), s(32)),
                    Lookup(6),
                    Some(if open { I::Up } else { I::Down }),
                    self.prefs.tr("替换", "Replace"),
                    open,
                );
            }
            for (i, a, icon) in [
                (0, Next(true), I::Up),
                (1, Next(false), I::Down),
                (2, Done, I::Close),
            ] {
                b.tool(rect(x + s(288 + 36 * i), y, s(31), s(32)), a, icon, false);
            }
            if self.lookup.replacing {
                b.control(
                    rect(x, y + s(36), s(87), s(29)),
                    Lookup(4),
                    None,
                    self.prefs.tr("替换", "Replace"),
                    true,
                );
                b.control(
                    rect(x + s(98), y + s(36), s(112), s(29)),
                    Lookup(5),
                    None,
                    self.prefs.tr("全部替换", "Replace all"),
                    false,
                );
                b.label(
                    rect(x + s(218), y + s(36), s(173), s(29)),
                    "Enter  /  Ctrl+Enter",
                    0,
                    sub,
                    DT_CENTER,
                );
            }
        }
        if t.spread.is_some() {
            let mid = (area.left + w) / 2;
            b.fill(
                rect(
                    mid - s(7),
                    area.top - s(18),
                    s(14),
                    h - s(FOOTER) - area.top + s(18),
                ),
                bar,
            );
            for x in [mid - s(7), mid + s(7) - 1] {
                b.fill(
                    rect(x, area.top - s(18), 1, h - s(FOOTER) - area.top + s(18)),
                    line,
                );
            }
        }
        if t.mode == Mode::Split {
            b.fill(
                rect(
                    (area.left + w) / 2,
                    area.top - s(18),
                    1,
                    h - s(FOOTER) - area.top + s(18),
                ),
                line,
            );
        }

        self.draw_status(b, w, h);
    }

    pub fn find_box(&self, area: RECT, replace: bool) -> RECT {
        let x = (area.right - self.s(780)).max(area.left + self.s(12));
        rect(
            x,
            self.s(FIND_TOP + if replace { 36 } else { 0 }),
            (area.right - x - self.s(408)).max(self.s(60)),
            self.s(FIELD_HEIGHT),
        )
    }
    pub fn filter_box(&self, side: i32) -> RECT {
        rect(
            self.s(12),
            self.s(FILTER_TOP),
            side - self.s(24),
            self.s(FIELD_HEIGHT),
        )
    }
    pub fn place_field(&self, field: HWND, frame: RECT) {
        let pad = self.s(6);
        let start = frame.left + self.s(24);
        position(
            field,
            start,
            frame.top + pad,
            frame.right - start - pad,
            frame.bottom - frame.top - 2 * pad,
        );
    }
}

pub unsafe extern "system" fn copy_proc(
    h: HWND,
    m: u32,
    w: usize,
    l: isize,
    id: usize,
    theme: usize,
) -> isize {
    unsafe {
        if m == WM_ERASEBKGND {
            return 1;
        }
        if matches!(m, WM_PAINT | WM_PRINT | WM_PRINTCLIENT) {
            let mut ps = PAINTSTRUCT::default();
            let dc = if m == WM_PAINT {
                BeginPaint(h, &mut ps)
            } else {
                w as HDC
            };
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            let palette = colors(theme);
            let old = SaveDC(dc);
            let bg = CreateSolidBrush(rgb(palette.bg));
            FillRect(dc, &r, bg);
            DeleteObject(bg);
            let active = GetFocus() == h;
            let face = CreateSolidBrush(rgb(if active { palette.active } else { palette.bar }));
            let pen = CreatePen(
                PS_SOLID,
                1,
                rgb(if active { palette.accent } else { palette.line }),
            );
            SelectObject(dc, face);
            SelectObject(dc, pen);
            RoundRect(dc, 0, 0, r.right, r.bottom, 10, 10);
            SelectObject(dc, send(h, WM_GETFONT, 0, 0) as HGDIOBJ);
            SetTextColor(dc, rgb(palette.accent));
            SetBkMode(dc, TRANSPARENT as i32);
            DrawTextW(
                dc,
                wide(&text(h)).as_ptr(),
                -1,
                &mut r,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            RestoreDC(dc, old);
            DeleteObject(pen);
            DeleteObject(face);
            if m == WM_PAINT {
                EndPaint(h, &ps);
            }
            return 0;
        }
        if matches!(m, WM_SETFOCUS | WM_KILLFOCUS) {
            InvalidateRect(h, null(), 0);
        }
        if m == WM_NCDESTROY {
            RemoveWindowSubclass(h, Some(copy_proc), id);
        }
        DefSubclassProc(h, m, w, l)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod previews {
    use super::*;
    fn snapshot(app: &mut App, dir: &Path, name: &str) {
        let r = app.bounds();
        let (w, h) = (r.right, r.bottom);
        assert!(app.fill_frame(w, h));
        let dc = app.buffer.dc;
        unsafe {
            let mut ctl = GetWindow(app.hwnd, GW_CHILD);
            if !ctl.is_null() {
                ctl = GetWindow(ctl, GW_HWNDLAST);
            }
            while !ctl.is_null() {
                if GetWindowLongW(ctl, GWL_STYLE) as u32 & WS_VISIBLE != 0 {
                    let mut rect = RECT::default();
                    GetWindowRect(ctl, &mut rect);
                    let mut origin = POINT {
                        x: rect.left,
                        y: rect.top,
                    };
                    ScreenToClient(app.hwnd, &mut origin);
                    let state = SaveDC(dc);
                    // Printing a STATIC with PRF_CHILDREN sends the child a
                    // fresh DC with no parent clip. Mirror the real viewport.
                    if app
                        .active()
                        .and_then(|t| t.spread.as_ref())
                        .is_some_and(|s| s.panes.contains(&ctl))
                    {
                        IntersectClipRect(
                            dc,
                            origin.x,
                            origin.y,
                            origin.x + rect.right - rect.left,
                            origin.y + rect.bottom - rect.top,
                        );
                        let inner = GetWindow(ctl, GW_CHILD);
                        let mut offset = POINT::default();
                        ClientToScreen(inner, &mut offset);
                        ScreenToClient(app.hwnd, &mut offset);
                        SetViewportOrgEx(dc, offset.x, offset.y, null_mut());
                        send(
                            inner,
                            WM_PRINT,
                            dc as usize,
                            (PRF_CLIENT | PRF_ERASEBKGND) as isize,
                        );
                        app.paint_matches(inner, dc);
                        RestoreDC(dc, state);
                        ctl = GetWindow(ctl, GW_HWNDPREV);
                        continue;
                    }
                    SetViewportOrgEx(dc, origin.x, origin.y, null_mut());
                    let mut region = RECT::default();
                    if GetWindowRgnBox(ctl, &mut region) > 0 {
                        IntersectClipRect(dc, region.left, region.top, region.right, region.bottom);
                    } else {
                        IntersectClipRect(dc, 0, 0, rect.right - rect.left, rect.bottom - rect.top);
                    }
                    send(
                        ctl,
                        WM_PRINT,
                        dc as usize,
                        (PRF_CLIENT
                            | if app
                                .active()
                                .is_some_and(|t| t.spread.is_some() && t.is_view(ctl))
                            {
                                0
                            } else {
                                PRF_NONCLIENT
                            }
                            | PRF_ERASEBKGND
                            | PRF_CHILDREN) as isize,
                    );
                    app.paint_locator(ctl, dc);
                    app.paint_matches(ctl, dc);
                    RestoreDC(dc, state);
                }
                ctl = GetWindow(ctl, GW_HWNDPREV);
            }
            GdiFlush();
            let mut bitmap = BITMAP::default();
            assert_ne!(
                GetObjectW(
                    app.buffer.bitmap,
                    size_of::<BITMAP>() as i32,
                    (&mut bitmap as *mut BITMAP).cast()
                ),
                0
            );
            let pixels = std::slice::from_raw_parts(bitmap.bmBits.cast::<u32>(), (w * h) as usize);
            let img = image::RgbImage::from_fn(w as u32, h as u32, |x, y| {
                let c = pixels[(y * w as u32 + x) as usize];
                image::Rgb([(c >> 16) as u8, (c >> 8) as u8, c as u8])
            });
            img.save(dir.join(format!("{name}.png"))).unwrap();
        }
    }
    #[test]
    fn inspect_native_ui() {
        let Some(dir) = std::env::var_os("INKDOWN_QA_UI") else {
            return;
        };
        assert!(std::env::var_os("INKDOWN_RUST_HOME").is_some());
        let dir = Path::new(&dir);
        with_hidden_parent(|parent| {
            let mut app = App::new(parent);
            app.settings = None;
            app.prefs = preferences::Prefs::default();
            app.dark = false;
            app.sidebar = true;
            app.dual = false;
            let sample = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../examples/comprehensive-test.md")
                .canonicalize()
                .unwrap();
            let demo = sample.with_file_name("demo.md");
            app.recent = vec![sample.clone(), demo.clone()];
            app.browser.pane = workspace::Pane::Outline;
            app.layout();
            app.draw_hover(Some(Recent(0)));
            snapshot(&mut app, dir, "welcome");
            app.draw_hover(None);
            for p in [demo, sample] {
                let doc = document::Doc::open(&p).unwrap();
                app.add(doc, Mode::Read);
            }
            snapshot(&mut app, dir, "read");
            app.draw_hover(Some(Switch(Mode::Live)));
            snapshot(&mut app, dir, "hover");
            app.press_feedback(Some(Switch(Mode::Live)));
            snapshot(&mut app, dir, "press");
            app.press_feedback(None);
            app.draw_hover(None);
            app.action(Action::Side);
            snapshot(&mut app, dir, "narrow-sidebar");
            app.action(Action::Side);
            app.begin_find(false);
            set_text(app.search, "图表");
            app.search_at(0);
            snapshot(&mut app, dir, "find");
            app.action(Action::Done);
            select(app.active().unwrap().view, 0, 0);
            set_text(app.browser.input, "图表 Mermaid");
            app.side_changed();
            assert_eq!(app.active().unwrap().outline.rows.len(), 3);
            snapshot(&mut app, dir, "outline");
            set_text(app.browser.input, "");
            app.side_changed();
            let base = app.active().unwrap().doc.path.clone().unwrap();
            app.set_folder(base.parent().unwrap());
            app.show_pane(workspace::Pane::Search);
            set_text(app.browser.input, "Mermaid");
            app.side_changed();
            app.browser.refresh(false);
            let until = Instant::now() + std::time::Duration::from_secs(5);
            while !app.browser.poll() && Instant::now() < until {
                std::thread::yield_now();
            }
            assert!(!app.browser.entries.is_empty());
            snapshot(&mut app, dir, "grep");
            app.show_pane(workspace::Pane::Outline);
            app.action(Action::Dual);
            snapshot(&mut app, dir, "two");
            app.choose_theme(4);
            snapshot(&mut app, dir, "two-night");
            app.open_picker(false);
            snapshot(&mut app, dir, "two-picker");
            app.choose_theme(0);
            app.action(Action::Dual);
            for (chapter, name) in [
                ("引用与提示块", "alerts"),
                ("表格", "table"),
                ("数学公式", "math"),
                ("图表", "graphs"),
                ("HTML 与折叠内容", "html"),
            ] {
                let idx = app
                    .active()
                    .unwrap()
                    .page
                    .outline
                    .iter()
                    .position(|h| h.title == chapter)
                    .unwrap();
                app.action(Action::Goto(idx));
                snapshot(&mut app, dir, name);
            }
            if let Some(i) = app
                .active()
                .unwrap()
                .page
                .outline
                .iter()
                .position(|h| h.title == "代码块")
            {
                app.action(Action::Goto(i));
            }
            assert!(app.visible_code(false));
            snapshot(&mut app, dir, "copy-code");
            app.hide_copy();
            app.change(Mode::Split);
            if let Some(i) = app
                .active()
                .unwrap()
                .page
                .outline
                .iter()
                .position(|h| h.title == "代码块")
            {
                app.action(Action::Goto(i));
            }
            snapshot(&mut app, dir, "split");
            let t = app.tab().unwrap();
            let cp = editing::units(&t.doc.text[..t.doc.text.find("target_rpm").unwrap()]);
            t.point_partner(cp, false);
            let mut pt = POINT::default();
            let v = t.page.partner(cp, false);
            send(
                t.view,
                WM_USER + 38,
                (&mut pt as *mut POINT) as usize,
                v as isize,
            );
            let hint = t.locator_bounds().unwrap();
            assert!((hint.top..hint.bottom).contains(&pt.y));
            snapshot(&mut app, dir, "locator");
            app.open_picker(true);
            snapshot(&mut app, dir, "picker");
            app.choose_theme(1);
            for (token, name) in [
                ("actor User", "locator-plantuml"),
                ("24.00", "locator-table"),
                ("普通提示", "locator-note"),
            ] {
                let t = app.tab().unwrap();
                let cp = editing::units(&t.doc.text[..t.doc.text.find(token).unwrap()]);
                select(t.edit, cp, cp);
                center(t.edit, cp);
                t.point_partner(cp, false);
                snapshot(&mut app, dir, name);
            }
            let id = app
                .active()
                .unwrap()
                .page
                .outline
                .iter()
                .position(|h| h.title == "代码块")
                .unwrap();
            app.action(Action::Goto(id));
            app.change(Mode::Live);
            snapshot(&mut app, dir, "dark");
            app.prefs.english = true;
            app.change(Mode::Source);
            app.begin_find(true);
            unsafe {
                SetWindowPos(
                    parent,
                    null_mut(),
                    0,
                    0,
                    820,
                    590,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            app.layout();
            snapshot(&mut app, dir, "compact-en");
            set_text(app.search, "float");
            app.search_at(0);
            snapshot(&mut app, dir, "find-dark");
            app.action(Action::Done);
            app.prefs.english = false;
            unsafe {
                SetWindowPos(
                    parent,
                    null_mut(),
                    0,
                    0,
                    2560,
                    1376,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            app.open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../README.md"));
            app.action(Action::Dual);
            let idx = app
                .active()
                .unwrap()
                .page
                .outline
                .iter()
                .position(|h| h.title == "体积优化")
                .unwrap_or(5);
            app.action(Action::Goto(idx));
            app.choose_theme(4);
            snapshot(&mut app, dir, "readme-night");
            unsafe {
                DeleteObject(app.search_font);
            }
        });
    }
}
