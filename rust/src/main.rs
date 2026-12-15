#![windows_subsystem = "windows"]

mod art;
mod assets;
mod book;
mod code_copy;
mod commands;
mod dib;
mod document;
mod editing;
mod elements;
mod form;
mod gestures;
mod input;
mod instance;
mod legacy_diagrams;
mod live;
mod locator;
mod markdown;
mod native;
mod navigation;
mod network;
mod operations;
mod orb;
mod paper;
mod pdf;
mod pictures;
mod preferences;
mod print;
mod publish;
mod raster;
#[cfg(test)]
mod regression;
mod search;
mod session;
mod settings;
mod shell;
mod spread;
mod syntax;
mod tab;
mod table;
mod transfer;
mod ui;
mod updates;
mod upgrade;
mod wheel;
mod word;
mod workspace;

use native::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::Instant;
use tab::{Mode, Tab};
use ui::Action;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::*, Ole::*},
    UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}

#[derive(Default)]
struct App {
    hwnd: HWND,
    tabs: Vec<Tab>,
    current: usize,
    tab_start: usize,
    dpi: i32,
    dark: bool,
    zoom: i32,
    sidebar: bool,
    search: HWND,
    search_font: HFONT,
    finding: bool,
    lookup: search::Search,
    hover: Option<Action>,
    pressed: Option<Action>,
    picker: ui::theme::Picker,
    drag: Option<gestures::Drag>,
    hits: Vec<(RECT, Action)>,
    buffer: ui::Backing,
    recent: Vec<PathBuf>,
    closed: Vec<session::ClosedTab>,
    history: session::History,
    windows: Option<std::sync::mpsc::Sender<()>>,
    moving: Option<transfer::Pending>,
    updates: updates::Updates,
    browser: workspace::Browser,
    prefs: preferences::Prefs,
    orb: orb::Orb,
    code: code_copy::CodeButton,
    paper: book::Paper,
    focus_mode: bool,
    typewriter: bool,
    fullscreen: Option<(i32, WINDOWPLACEMENT)>,
    settings: Option<PathBuf>,
    changes: settings::Changes,
    link_hint: Option<String>,
    pending_link: Option<(i32, POINT)>,
    resized: Option<Instant>,
    wheels: i32,
    document_scroll: wheel::Wheel,
    dual: bool,
}

impl App {
    fn new(hwnd: HWND) -> Self {
        let settings = std::env::var_os("INKDOWN_RUST_HOME")
            .or_else(|| std::env::var_os("LOCALAPPDATA"))
            .map(|p| {
                PathBuf::from(p)
                    .join("InkdownRust")
                    .join("preferences.json")
            });
        Self::from_settings(hwnd, settings)
    }
    fn from_settings(hwnd: HWND, settings: Option<PathBuf>) -> Self {
        let prefs: serde_json::Value = settings
            .as_deref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let recent = settings::recent_list(&prefs);
        let search = control(hwnd, "EDIT", ES_AUTOHSCROLL as u32);
        send(search, EM_SETLIMITTEXT, 1024, 0);
        let replacement = control(hwnd, "EDIT", ES_AUTOHSCROLL as u32);
        send(replacement, EM_SETLIMITTEXT, 4096, 0);
        let mut options: preferences::Prefs =
            serde_json::from_value(prefs["options"].clone()).unwrap_or_default();
        if prefs["options"].is_null() && prefs["dark"].as_bool() == Some(true) {
            options.theme = 1;
        }
        options.validate();
        let mut app = Self {
            hwnd,
            settings,
            recent,
            search,
            lookup: search::Search::new(replacement),
            zoom: prefs["zoom"].as_i64().unwrap_or(100).clamp(60, 220) as i32,
            dual: prefs["dual"].as_bool().unwrap_or(false),
            dark: options.dark(),
            browser: workspace::Browser {
                input: control(hwnd, "EDIT", ES_AUTOHSCROLL as u32),
                pane: serde_json::from_value(prefs["pane"].clone()).unwrap_or_default(),
                order: serde_json::from_value(prefs["fileOrder"].clone()).unwrap_or_default(),
                root: serde_json::from_value::<PathBuf>(prefs["workspace"].clone())
                    .ok()
                    .filter(|p| p.is_dir()),
                ..Default::default()
            },
            history: session::History {
                marks: serde_json::from_value(prefs["marks"].clone()).unwrap_or_default(),
                files: serde_json::from_value(prefs["session"].clone()).unwrap_or_default(),
                selected: serde_json::from_value(prefs["selected"].clone()).unwrap_or_default(),
                secondary: std::env::args_os().any(|s| s == "--new-window"),
                ..Default::default()
            },
            paper: serde_json::from_value(prefs["paper"].clone()).unwrap_or_default(),
            prefs: options,
            sidebar: prefs["sidebar"].as_bool().unwrap_or(true),
            ..Self::default()
        };
        app.orb.saved = serde_json::from_value(prefs["orbPosition"].clone()).unwrap_or_default();
        app.paper.validate();
        app.changes.baseline = app.snapshot();
        app.update_dpi();
        app.browser.refresh(false);
        app
    }
    fn update_dpi(&mut self) {
        self.dpi = unsafe { GetDpiForWindow(self.hwnd) } as i32;
        self.dpi = self.dpi.max(96);
        let font = ui::font(self.s(14), 400, "Microsoft YaHei UI");
        send(self.browser.input, WM_SETFONT, font as usize, 1);
        send(self.search, WM_SETFONT, font as usize, 1);
        send(self.lookup.replace, WM_SETFONT, font as usize, 1);
        if !self.search_font.is_null() {
            unsafe {
                DeleteObject(self.search_font);
            }
        }
        self.search_font = font;
        for input in [self.search, self.browser.input, self.lookup.replace] {
            let m = self.s(6);
            send(input, EM_SETMARGINS, 3, (m | (m << 16)) as isize);
        }
    }
    fn active(&self) -> Option<&Tab> {
        self.tabs.get(self.current)
    }
    fn tab(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.current)
    }
    fn redraw(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }
    fn title(&self) {
        let title = self
            .active()
            .map(|t| {
                format!(
                    "{}{}    —    ",
                    if t.dirty() { "●  " } else { "" },
                    t.doc.display_name(self.prefs.english)
                )
            })
            .unwrap_or_default();
        let title = format!("{title}Inkdown");
        if text(self.hwnd) != title {
            set_text(self.hwnd, &title);
        }
    }
    fn layout(&mut self) {
        self.close_picker();
        self.document_scroll = wheel::Wheel::default();
        self.hide_copy();
        ui::setup_fields(
            self.hwnd,
            self.prefs.theme,
            [self.browser.input, self.search, self.lookup.replace],
        );
        self.link_hint = None;
        self.side_layout();
        let r = self.area();
        if self.finding && self.active().is_some() {
            send(
                self.search,
                EM_SETCUEBANNER,
                0,
                wide(self.prefs.tr("查找文档内容", "Find in document")).as_ptr() as isize,
            );
            send(
                self.lookup.replace,
                EM_SETCUEBANNER,
                0,
                wide(self.prefs.tr("替换为", "Replace with")).as_ptr() as isize,
            );
            self.place_field(self.search, self.find_box(r, false));
            if self.lookup.replacing {
                self.place_field(self.lookup.replace, self.find_box(r, true));
            } else {
                hide(self.lookup.replace);
            }
        } else {
            hide(self.search);
            hide(self.lookup.replace);
        }
        let (dpi, pct, dark) = (self.dpi, self.zoom, self.dark);
        let dual = self.dual;
        if let Some(t) = self.tabs.get_mut(self.current) {
            t.typewriter = self.typewriter;
            if self.prefs != t.prefs {
                t.prefs.clone_from(&self.prefs);
                t.invalidate();
            }
            t.dual = dual;
            t.layout(r, dpi, pct, dark);
        }
        self.layout_orb();
        self.reveal();
        self.redraw();
    }
    fn add(&mut self, doc: document::Doc, mode: Mode) {
        let tab = Tab::create(self.hwnd, doc, mode);
        self.tabs.push(tab);
        self.activate(self.tabs.len() - 1);
    }
    fn activate(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.stash_find();
        if let Some(t) = self.tab() {
            if t.pending_input() {
                t.flush();
            }
            t.clear_locator();
            t.hide();
        }
        if self.current != i && self.active().is_some_and(Tab::dirty) {
            self.checkpoint(self.current);
        }
        self.current = i;
        if self.prefs.session && !self.history.secondary {
            self.queue_preferences();
        }
        self.restore_find();
        self.hover = None;
        self.title();
        self.layout();
        let t = &mut self.tabs[i];
        if !t.restored {
            t.restored = true;
            if self.prefs.resume
                && let Some(mark) = t.doc.path.as_ref().and_then(|p| self.history.marks.get(p))
            {
                mark.apply(t);
            }
        }
        t.restore_focus();
        self.reveal();
    }
    fn read_document(&self, path: &Path) -> std::io::Result<Option<document::Doc>> {
        document::Doc::open_checked(path, |bytes| {
            let size = bytes as f64 / 1_048_576.;
            let name = workspace::name(path);
            let question = if self.prefs.english {
                format!(
                    "{name} ({size:.1} MiB) exceeds 20 MiB.\nOpening it may take a while and use substantial memory. Continue?"
                )
            } else {
                format!(
                    "《{name}》大小为 {size:.1} MiB，超过 20 MiB。\n打开时可能占用较多内存，排版也会花些时间。继续打开吗？"
                )
            };
            alert(
                self.hwnd,
                &question,
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) == IDYES
        })
    }
    fn open(&mut self, p: &Path) {
        if p.is_dir() {
            self.set_folder(p);
            return;
        }
        if let Ok(p) = p.canonicalize()
            && let Some(i) = self
                .tabs
                .iter()
                .position(|t| t.doc.path.as_ref() == Some(&p))
        {
            self.recent(p);
            self.activate(i);
            return;
        }
        match self.read_document(p) {
            Ok(None) => (),
            Ok(Some(doc)) => {
                if let Some(path) = doc.path.clone() {
                    self.recent(path);
                }
                self.add(
                    doc,
                    if self.prefs.read {
                        Mode::Read
                    } else {
                        Mode::Live
                    },
                );
            }
            Err(e) => {
                alert(
                    self.hwnd,
                    &format!(
                        "{} {}\n\n{e}",
                        self.prefs.tr("无法打开", "Unable to open"),
                        workspace::display(p)
                    ),
                    MB_ICONERROR,
                );
            }
        }
    }
    fn save(&mut self, ask: bool) -> bool {
        let hwnd = self.hwnd;
        let Some(t) = self.tab() else {
            return false;
        };
        t.flush();
        let dest = if ask || t.doc.path.is_none() {
            dialog(
                hwnd,
                true,
                &t.doc.display_name(t.prefs.english),
                t.prefs.english,
            )
        } else {
            t.doc.path.clone()
        };
        let Some(path) = dest else {
            return false;
        };
        if let Ok(real) = path.canonicalize()
            && self
                .tabs
                .iter()
                .enumerate()
                .any(|(i, t)| i != self.current && t.doc.path.as_ref() == Some(&real))
        {
            alert(
                hwnd,
                self.prefs.tr(
                    "这个文件已经在另一个标签页打开，请换一个文件名。",
                    "This file is already open in another tab. Choose another name.",
                ),
                MB_ICONWARNING,
            );
            return false;
        }
        let t = &mut self.tabs[self.current];
        let relocated = ask || t.doc.path.is_none();
        if let Err(e) = t.doc.save(&path) {
            alert(
                hwnd,
                &format!(
                    "{} {}\n\n{e}\n\n{}",
                    self.prefs.tr("未能保存", "Could not save"),
                    workspace::display(&path),
                    self.prefs.tr(
                        "原文件未被覆盖。请使用「另存为」选择其他位置。",
                        "The original file is unchanged. Use Save As to choose another location."
                    )
                ),
                MB_ICONERROR,
            );
            return false;
        }
        t.saved(relocated);
        if let Some(p) = t.doc.path.clone() {
            self.recent(p);
        }
        self.title();
        self.layout();
        true
    }
    fn save_all(&mut self) {
        let active = self.current;
        let mut count = 0;
        let mut first_issue = None;
        let mut detail = None;
        for i in 0..self.tabs.len() {
            let t = &mut self.tabs[i];
            if composing(t.active()) {
                first_issue.get_or_insert(i);
                continue;
            }
            t.flush();
            if t.live.rejected.is_some() {
                first_issue.get_or_insert(i);
                continue;
            }
            if !t.doc.dirty() {
                continue;
            }
            let Some(path) = t.doc.path.clone() else {
                // Show Save As only for a changed, untitled document.
                if self.current != i {
                    self.activate(i);
                }
                if !self.save(true) {
                    first_issue.get_or_insert(i);
                    break;
                }
                count += 1;
                continue;
            };
            // Named tabs do not need to be reactivated or re-rendered to save.
            match t.doc.save(&path) {
                Ok(()) => {
                    t.saved(false);
                    count += 1;
                }
                Err(e) => {
                    if first_issue.is_none() {
                        detail = Some(e.to_string());
                    }
                    t.safety.external = !t.doc.verify_disk();
                    t.safety.saving_paused = true;
                    first_issue.get_or_insert(i);
                    self.checkpoint(i);
                }
            }
        }
        let next = first_issue.unwrap_or(active);
        if next != self.current {
            self.activate(next);
        }
        self.title();
        let en = self.prefs.english;
        let message = match (first_issue, count) {
            (Some(_), _) if en => format!("{count} saved. Check this tab before saving."),
            (Some(_), _) => format!("已保存 {count} 份，当前标签尚需处理"),
            (None, 0) => self
                .prefs
                .tr("没有需要保存的更改", "No unsaved changes")
                .to_owned(),
            _ if en => format!("{count} documents saved"),
            _ => format!("已保存 {count} 份文档"),
        };
        self.notify(if let Some(reason) = detail {
            format!("{message} · {reason}")
        } else {
            message
        });
    }
    fn confirm(&mut self, i: usize) -> bool {
        self.tabs[i].flush();
        if self.tabs[i].live.rejected.is_some() {
            self.activate(i);
            if alert(self.hwnd,self.prefs.tr("有一段跨结构输入未能写入文档。仍要关闭并丢弃这段文字吗？选择“否”可先从状态栏复制。","There is an unapplied edit. Close and discard this text? Choose No to copy it from the status bar."),MB_YESNO|MB_ICONWARNING|MB_DEFBUTTON2)!=IDYES{return false;}
        }
        if !self.tabs[i].dirty() {
            return true;
        }
        self.activate(i);
        match alert(
            self.hwnd,
            &if self.prefs.english {
                format!(
                    "Save changes to “{}”?\n\nChoosing No discards unsaved changes.",
                    self.tabs[i].doc.display_name(true)
                )
            } else {
                format!(
                    "要保存对「{}」的修改吗？\n\n选择“否”将丢弃尚未保存的更改。",
                    self.tabs[i].doc.name()
                )
            },
            MB_YESNOCANCEL | MB_ICONQUESTION,
        ) {
            IDYES => self.save(false),
            IDNO => true,
            _ => false,
        }
    }
    fn close(&mut self, i: usize) {
        if i >= self.tabs.len() || !self.confirm(i) {
            return;
        }
        self.remove_tab(i, true);
    }
    fn remove_tab(&mut self, i: usize, remember_closed: bool) {
        self.stash_find();
        if let Some(p) = self.tabs[i].doc.path.clone() {
            if self.prefs.resume && self.tabs[i].restored {
                self.history
                    .marks
                    .insert(p.clone(), session::Mark::of(&self.tabs[i]));
            }
            self.closed.retain(|v| v.path != p);
            if remember_closed {
                self.closed.push(session::ClosedTab::capture(
                    &mut self.tabs[i],
                    p,
                    i,
                    self.dual,
                ));
            }
            if self.closed.len() > 32 {
                self.closed.remove(0);
            }
        }
        let closed = self.tabs[i].edit;
        self.prune_places(closed);
        self.tabs[i].safety.remove_draft();
        self.tabs.remove(i);
        self.queue_preferences();
        if self.tabs.is_empty() {
            // Stop loading in the background. Unopened tabs are still available
            // via Restore, including those deferred by an explicit file launch.
            self.history.allowance = 0;
            self.current = 0;
            self.tab_start = 0;
            self.finding = false;
            self.hover = None;
            self.title();
            self.layout();
            focus(self.hwnd);
        } else {
            let idx = if i < self.current {
                self.current - 1
            } else {
                self.current.min(self.tabs.len() - 1)
            };
            self.activate(idx);
        }
    }
    fn change(&mut self, mode: Mode) {
        if let Some(t) = self.tab() {
            if t.mode == mode {
                return;
            }
            t.change_mode(mode);
            if t.mode != mode {
                self.notify(self.prefs.tr(
                    "源码未完整加载，已保留只读视图",
                    "Source could not be loaded in full. Kept read-only.",
                ));
                return;
            }
            let caret = selection(t.edit);
            let src = t.source_pos();
            self.finding = false;
            self.lookup.document_changed();
            self.layout();
            let t = &mut self.tabs[self.current];
            focus(t.active());
            if mode.rendered() {
                let (a, b) = t.page.view_range(caret);
                select(t.view, a, b);
            } else {
                select(t.edit, caret.0, caret.1);
            }
            t.align(src);
            self.reveal();
        }
    }
    fn action(&mut self, a: Action) {
        match a {
            Action::Browse(t) => self.side_task(t),
            Action::Compare => self.compare_external(),
            Action::CopyRejected => {
                if let Some(value) = self.active().and_then(|t| t.live.rejected.as_deref())
                    && operations::copy_text(self.hwnd, value)
                {
                    self.tabs[self.current].live.rejected = None;
                    self.notify(self.prefs.tr(
                        "已复制这次输入，可在源码中粘贴。",
                        "Copied. Paste this edit into Source.",
                    ));
                }
            }
            Action::New => {
                let doc = document::Doc::untitled(self.prefs.crlf);
                self.add(doc, Mode::Live);
            }
            Action::Open => {
                if let Some(p) = dialog(self.hwnd, false, "", self.prefs.english) {
                    self.open(&p);
                }
            }
            Action::RecentList => commands::show_recent(self),
            Action::Forget(i) => self.forget_recent(i),
            Action::Recent(i) => {
                if let Some(p) = self.recent.get(i).cloned() {
                    if matches!(std::fs::metadata(&p),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
                    {
                        let prompt = self.prefs.tr(
                            "找不到此文件，是否从最近打开中移除？",
                            "File not found. Remove from recent files?",
                        );
                        if alert(
                            self.hwnd,
                            &format!("{prompt}\n\n{}", p.display()),
                            MB_YESNO | MB_ICONQUESTION,
                        ) == IDYES
                        {
                            self.forget_recent(i);
                        }
                    } else {
                        self.open(&p);
                    }
                }
            }
            Action::Save => {
                self.save(false);
            }
            Action::SaveAs => {
                self.save(true);
            }
            Action::Switch(m) => self.change(m),
            Action::Dual => {
                self.queue_preferences();
                if self.active().is_some_and(|t| t.mode == Mode::Read) {
                    self.dual = !self.dual;
                    self.layout();
                    if let Some(t) = self.active() {
                        t.restore_focus();
                    }
                } else if self.active().is_some() {
                    self.dual = true;
                    self.change(Mode::Read);
                }
            }
            Action::Tab(i) => self.activate(i),
            Action::Switcher => commands::switcher(self),
            Action::Restore => self.restore_more(),
            Action::Close(i) => self.close(i),
            Action::FocusField(field) => focus(field),
            Action::Settings => self.command("app:preferences"),
            Action::RevealChapter => self.reveal_chapter(),
            Action::Side => {
                self.sidebar = self.focus_mode || !self.sidebar;
                self.focus_mode = false;
                self.queue_preferences();
                self.layout();
            }
            Action::Theme => self.toggle_picker(),
            Action::Zoom(by) => self.change_zoom(by, None),
            Action::Goto(i) => {
                if let Some(t) = self.tab() {
                    t.goto(i);
                    self.reveal();
                    self.redraw();
                }
            }
            Action::Back => self.navigate(false),
            Action::Forward => self.navigate(true),
            Action::Search => self.begin_find(false),
            Action::Lookup(n) => self.find_action(n),
            Action::Done => {
                self.finding = false;
                self.lookup.document_changed();
                self.repaint_matches();
                self.layout();
                if let Some(t) = self.active() {
                    t.restore_focus();
                }
            }
            Action::Next(back) => self.search_at(if back { -1 } else { 1 }),
        }
    }
    fn caption(&self) {
        let dark = i32::from(self.dark);
        unsafe {
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&dark as *const i32).cast(),
                4,
            );
        }
    }
    fn key(&mut self, k: u16) -> bool {
        if self.drag.is_some() {
            if k == VK_ESCAPE {
                self.drag = None;
                unsafe {
                    ReleaseCapture();
                }
                self.redraw();
            }
            return true;
        }
        if self.side_key(k) {
            return true;
        }
        let ctrl = down(VK_CONTROL);
        let shift = down(VK_SHIFT);
        if !ctrl
            && !down(VK_MENU)
            && let Some(t) = self.tab()
            && t.is_view(unsafe { GetFocus() })
            && let Some(s) = &mut t.spread
        {
            match k {
                VK_NEXT | VK_PRIOR | VK_SPACE => {
                    s.turn(t.view, k == VK_NEXT || (k == VK_SPACE && !shift))
                }
                VK_UP | VK_DOWN if !shift => s.scroll(t.view, if k == VK_UP { -32 } else { 32 }),
                _ => return false,
            }
            return true;
        }
        let a = match k {
            VK_ESCAPE if self.finding => Action::Done,
            VK_TAB if self.finding && self.in_field() && self.lookup.replacing && !ctrl => {
                focus(if unsafe { GetFocus() } == self.search {
                    self.lookup.replace
                } else {
                    self.search
                });
                return true;
            }
            VK_RETURN if self.finding && unsafe { GetFocus() } == self.lookup.replace => {
                Action::Lookup(if ctrl { 5 } else { 4 })
            }
            VK_RETURN if self.finding && unsafe { GetFocus() } == self.search => {
                Action::Next(shift)
            }
            VK_F3 if self.finding => Action::Next(shift),
            VK_ESCAPE if self.fullscreen.is_some() => {
                self.command("view:fullscreen");
                return true;
            }
            VK_ESCAPE if self.focus_mode => {
                self.focus_mode = false;
                self.layout();
                return true;
            }
            _ => {
                if let Some(id) = commands::by_key(&self.prefs, k) {
                    if id == "file:quit" && down(VK_MENU) && k == VK_F4 {
                        return false;
                    }
                    if self.in_field()
                        && (id.starts_with("paragraph:") || id.starts_with("format:"))
                    {
                        return false;
                    }
                    self.command(id);
                    return true;
                }
                return false;
            }
        };
        self.action(a);
        true
    }
    // The wheel is sent to the focused control. Use the actual pointer
    // position to anchor the correct column, even when focus is elsewhere.
    fn change_zoom(&mut self, by: i32, point: Option<POINT>) {
        let next = if by == 0 {
            100
        } else {
            (self.zoom + by).clamp(60, 220)
        };
        if next == self.zoom {
            return;
        }
        let area = self.area();
        let anchor = self.active().and_then(|t| {
            let mid = (area.left + area.right) / 2;
            let p = point
                .filter(|p| {
                    p.x >= area.left && p.x < area.right && p.y >= area.top && p.y < area.bottom
                })
                .unwrap_or(POINT {
                    x: area.left + self.s(40),
                    y: (area.top + area.bottom) / 2,
                });
            let right = p.x >= mid;
            let target = match t.mode {
                Mode::Split if right => t.view,
                Mode::Read if right && t.spread.is_some() => t.spread.as_ref()?.right,
                _ => t.active(),
            };
            let mut screen = p;
            unsafe {
                ClientToScreen(self.hwnd, &mut screen);
            }
            let cp = hit(target, screen);
            if cp < 0 {
                return None;
            }
            let y = char_y(target, cp)?;
            let dest = if t.is_view(target) { t.view } else { t.edit };
            Some((dest, cp, y))
        });
        self.zoom = next;
        self.queue_preferences();
        self.layout();
        if let Some((h, cp, y)) = anchor
            && let Some(t) = self.tab()
        {
            place_at_y(h, cp, y);
            t.sync_pages(true);
            t.scroll_acknowledge();
            self.reveal();
        }
    }
    fn intercept(&mut self, msg: &MSG) -> bool {
        if self.picker_message(msg) {
            return true;
        }
        if matches!(msg.message, WM_MOUSEWHEEL | WM_LBUTTONDOWN | WM_KEYDOWN)
            && let Some(t) = self.tab()
            && (msg.hwnd == t.view || msg.hwnd == t.edit)
        {
            t.clear_locator();
        }
        if matches!(
            msg.message,
            WM_MOUSEMOVE | WM_MOUSEWHEEL | WM_NCMOUSEMOVE | WM_KEYDOWN
        ) {
            let mut hovered = None;
            if msg.message == WM_MOUSEMOVE
                && let Some(t) = self.active()
                && t.is_view(msg.hwnd)
                && !t.page.links.is_empty()
            {
                let cp = hit(msg.hwnd, msg.pt);
                if let Some((_, _, url)) = t.page.link_at(cp) {
                    unsafe {
                        SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                    }
                    if self.prefs.link_hint {
                        let prefix = if t.mode == Mode::Live {
                            self.prefs.tr("Ctrl + 单击打开", "Ctrl + click to open")
                        } else {
                            self.prefs.tr("点击打开", "Click to open")
                        };
                        hovered = Some(format!("{prefix}   ·   {url}"));
                    }
                }
            }
            if hovered != self.link_hint {
                self.link_hint = hovered;
                self.redraw();
            }
        }
        if self.orb_message(msg) || self.code_message(msg) || self.assist(msg) {
            return true;
        }
        if msg.message == WM_LBUTTONDBLCLK
            && let Some(t) = self.active()
            && t.mode == Mode::Live
            && msg.hwnd == t.view
            && !t.pending_input()
            && let Some(span) = t.page.object(hit(msg.hwnd, msg.pt))
            && (span.kind != elements::Element::Code
                || t.page.figures.iter().any(|(v, _, _)| span.view.contains(v)))
        {
            self.pending_link = None;
            self.edit_element(Some(span));
            return true;
        }
        if msg.message == WM_RBUTTONUP && self.text_context(msg.hwnd, msg.pt) {
            return true;
        }
        if (msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN)
            && self.key(msg.wParam as u16)
        {
            return true;
        }
        if msg.message == WM_MOUSEWHEEL {
            let delta = (msg.wParam >> 16) as i16 as i32;
            let mut p = msg.pt;
            unsafe {
                ScreenToClient(self.hwnd, &mut p);
            }
            let zoom_control = matches!(self.hit_action(p.x, p.y), Some(Action::Zoom(_)));
            if msg.wParam & wheel::CTRL != 0 || zoom_control {
                self.zoom_wheel(delta, msg.pt);
                return true;
            }
            self.wheels = 0;
            let area = self.area();
            if p.y >= 0
                && p.y < self.s(ui::TAB_HEIGHT)
                && p.x >= area.left.max(self.s(98))
                && p.x < area.right - self.s(177)
                && self.tabs.len() > 1
            {
                self.command(if delta < 0 {
                    "file:nextTab"
                } else {
                    "file:previousTab"
                });
                return true;
            }
            if p.x < area.left && p.y >= self.s(ui::TAB_HEIGHT) {
                self.scroll_side(delta);
                return true;
            }
            if self.over_document(p, area) {
                self.document_wheel(p, area, delta, wheel::system_lines());
                return true;
            }
            // A focused RichEdit can receive wheel messages while the pointer
            // is on window chrome. Don't let it start a native scroll timer.
            return self
                .active()
                .is_some_and(|t| t.is_view(msg.hwnd) || t.edit == msg.hwnd);
        }
        if msg.message == WM_LBUTTONUP
            && let Some(t) = self.tab()
            && t.mode == Mode::Split
            && msg.hwnd == t.edit
        {
            let (a, b) = selection(t.edit);
            if a == b {
                t.point_partner(a, false);
                self.reveal();
                self.redraw();
            }
        }
        if let Some(t) = self.active()
            && t.is_view(msg.hwnd)
        {
            if msg.message == WM_LBUTTONDOWN {
                self.pending_link = Some((hit(msg.hwnd, msg.pt), msg.pt));
            } else if msg.message == WM_LBUTTONUP
                && let Some((cp, p)) = self.pending_link.take()
                && (p.x - msg.pt.x).abs() <= 3
                && (p.y - msg.pt.y).abs() <= 3
            {
                let t = &self.tabs[self.current];
                let (a, b) = selection(msg.hwnd);
                if a == b {
                    if let Some(&(_, _, id)) =
                        t.page.toggles.iter().find(|(a, b, _)| cp >= *a && cp < *b)
                    {
                        self.tabs[self.current].toggle_details(id);
                        self.reveal();
                        self.redraw();
                    } else if (t.mode != Mode::Live || down(VK_CONTROL))
                        && let Some((_, _, url)) = t.page.link_at(cp)
                    {
                        self.follow(&url.clone());
                    } else if t.mode != Mode::Read {
                        let t = &mut self.tabs[self.current];
                        if !t.check_task(cp) && t.mode == Mode::Split {
                            t.point_partner(cp, true);
                            self.reveal();
                            self.redraw();
                        }
                    }
                }
            }
        }
        false
    }
    fn tick(&mut self) {
        self.picker_tick();
        self.flush_preferences();
        self.poll_move();
        self.take_open_request();
        self.upkeep();
        self.poll_release();
        if self.browser.poll() {
            self.reveal();
            self.redraw();
        }
        if self.resized.is_some_and(|t| t.elapsed().as_millis() > 95) {
            self.resized = None;
            self.layout();
        }
        if self.finding && self.lookup.ready() {
            if self.in_field()
                || self.lookup.resuming && self.active().is_some_and(|t| !t.pending_input())
            {
                self.search_at(0);
            } else {
                self.lookup.document_changed();
            }
        }
        let changed = self.tab().is_some_and(Tab::tick);
        if self
            .tab()
            .is_some_and(|t| std::mem::take(&mut t.live.warning))
        {
            self.notify(self.prefs.tr(
                "跨结构修改已撤回。请使用源码预览编辑表格或图片。",
                "Protected structure. Use Source Preview to edit across blocks.",
            ));
        }
        if changed {
            if self.finding && self.active().is_some_and(Tab::pending_input) {
                self.lookup.document_changed();
                self.repaint_matches();
            }
            self.reveal();
            self.title();
            self.redraw();
        }
    }
}

fn down(key: u16) -> bool {
    unsafe { GetKeyState(key as i32) < 0 }
}

unsafe extern "system" fn window_proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    unsafe {
        if m == WM_MOUSEWHEEL && wheel::sent_zoom(h, w, l) {
            return 0;
        }
        if m == WM_COPYDATA {
            return instance::receive(h, l);
        }
        if m == WM_DESTROY {
            PostQuitMessage(0);
            return 0;
        }
        if m == WM_ERASEBKGND {
            return 1;
        }
        if m == WM_GETMINMAXINFO {
            let dpi = GetDpiForWindow(h).max(96) as i32;
            (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: 790 * dpi / 96,
                y: 490 * dpi / 96,
            };
            return 0;
        }
        let result = APP.with(|cell| {
            let Ok(mut borrow) = cell.try_borrow_mut() else {
                return if m == WM_CLOSE { Some(0) } else { None };
            };
            let app = borrow.as_mut()?;
            match m {
                WM_PAINT => app.paint(),
                WM_ACTIVATE => {
                    if w & 0xffff == WA_INACTIVE as usize {
                        app.close_picker();
                    } else {
                        app.changes.refresh = true;
                    }
                    return None;
                }
                WM_ENTERMENULOOP | WM_CANCELMODE => {
                    app.press_feedback(None);
                    app.draw_hover(None);
                    app.close_picker();
                    return None;
                }
                WM_INITMENUPOPUP => {
                    commands::update(app);
                    return None;
                }
                WM_COMMAND if l as HWND == app.browser.input && (w >> 16) as u32 == EN_CHANGE => {
                    app.side_changed()
                }
                WM_COMMAND if l as HWND == app.search && (w >> 16) as u32 == EN_CHANGE => {
                    app.lookup.invalidate()
                }
                WM_COMMAND if l != 0 && l as HWND == app.code.hwnd && w >> 16 == 0 => {
                    app.copy_code()
                }
                WM_COMMAND if l == 0 => commands::route(app, w & 0xffff),
                WM_SIZE if w != SIZE_MINIMIZED as usize => {
                    app.close_picker();
                    app.resized = Some(Instant::now());
                    app.redraw();
                }
                WM_DPICHANGED => {
                    let r = *(l as *const RECT);
                    SetWindowPos(
                        h,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                    app.update_dpi();
                    app.layout();
                }
                instance::REQUEST => app.take_open_request(),
                WM_TIMER if w == 42 => app.orb_timer(),
                WM_TIMER => app.tick(),
                WM_DROPFILES => {
                    app.handle_drop(dropped(w as HDROP));
                }
                WM_LBUTTONDOWN => {
                    let x = l as i16 as i32;
                    let y = (l >> 16) as i16 as i32;
                    let hit = app.hit_action(x, y);
                    app.draw_hover(hit);
                    app.press_feedback(hit);
                    app.press(x, y);
                }
                WM_RBUTTONUP => app.context_action(l as i16 as i32, (l >> 16) as i16 as i32),
                WM_CAPTURECHANGED => {
                    app.press_feedback(None);
                    if app.drag.take().is_some() {
                        app.redraw();
                    }
                }
                WM_MOUSEMOVE | WM_LBUTTONUP | WM_MBUTTONUP => {
                    let x = l as i16 as i32;
                    let y = (l >> 16) as i16 as i32;
                    if m == WM_LBUTTONUP {
                        let pressed = app.pressed;
                        app.press_feedback(None);
                        if app.end_drag(x, y) || pressed != app.hit_action(x, y) {
                            return Some(0);
                        }
                    }
                    if m == WM_MOUSEMOVE && app.move_drag(x, y) {
                        return Some(0);
                    }
                    let hit = app.hit_action(x, y);
                    if m == WM_MOUSEMOVE {
                        app.draw_hover(hit);
                        let mut track = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: h,
                            dwHoverTime: 0,
                        };
                        TrackMouseEvent(&mut track);
                        let cursor = match hit {
                            Some(Action::FocusField(_)) => IDC_IBEAM,
                            Some(_) => IDC_HAND,
                            None => IDC_ARROW,
                        };
                        SetCursor(LoadCursorW(null_mut(), cursor));
                    } else if let Some(a) = hit {
                        if m == WM_LBUTTONUP {
                            app.action(a);
                        } else if let Action::Tab(i) = a {
                            app.close(i);
                        }
                    }
                }
                WM_MOUSELEAVE => {
                    if app.drag.is_none() {
                        app.press_feedback(None);
                    }
                    app.draw_hover(None);
                }
                WM_CLOSE => {
                    let updating = std::mem::take(&mut app.updates.install_on_close);
                    for i in 0..app.tabs.len() {
                        if !app.confirm(i) {
                            return Some(0);
                        }
                    }
                    if updating && !app.launch_update() {
                        return Some(0);
                    }
                    app.persist();
                    for t in &mut app.tabs {
                        t.safety.remove_draft();
                    }
                    app.tabs.clear();
                    DestroyWindow(h);
                    DeleteObject(app.search_font);
                }
                _ => return None,
            }
            Some(0)
        });
        result.unwrap_or_else(|| DefWindowProcW(h, m, w, l))
    }
}

fn main() {
    let mut args = std::env::args_os().skip(1).collect::<Vec<_>>();
    let secondary = args.iter().any(|s| s == "--new-window");
    args.retain(|s| s != "--new-window" && s != "--updated" && s != "--force-run");
    let files: Vec<_> = args.into_iter().map(PathBuf::from).collect();
    let Some(instance) = instance::Instance::acquire(&files, secondary) else {
        return;
    };
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(wide("com.iotjoker.inkdown").as_ptr());
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // A detached window owns an independent UI thread. Closing the primary
    // releases the routing mutex, but not the remaining windows.
    let (lifetime, closed) = std::sync::mpsc::channel();
    run_window(files, Some(instance), None, lifetime);
    let _ = closed.recv();
}

fn run_window(
    files: Vec<PathBuf>,
    instance: Option<instance::Instance>,
    incoming: Option<transfer::Incoming>,
    lifetime: std::sync::mpsc::Sender<()>,
) {
    unsafe {
        OleInitialize(null());
        if LoadLibraryW(wide("Msftedit.dll").as_ptr()).is_null() {
            alert(
                null_mut(),
                "Windows 缺少 RichEdit 组件 Msftedit.dll。",
                MB_ICONERROR,
            );
            return;
        }
        let module = GetModuleHandleW(null());
        let name = wide("InkdownRustWindow");
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: module,
            hIcon: LoadIconW(module, 1 as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        if incoming.is_none() && RegisterClassW(&class) == 0 {
            return;
        }
        let width = (GetSystemMetrics(SM_CXSCREEN) - 80).min(1280 * GetDpiForSystem() as i32 / 96);
        let height = (GetSystemMetrics(SM_CYSCREEN) - 85).min(860 * GetDpiForSystem() as i32 / 96);
        let h = CreateWindowExW(
            0,
            name.as_ptr(),
            wide("Inkdown").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            width,
            height,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if h.is_null() {
            return;
        }
        if let Some(main) = &instance {
            main.register(h);
        }
        let mut app = App::new(h);
        app.windows = Some(lifetime);
        let visible = incoming.as_ref().is_none_or(|m| m.visible);
        if let Some(snapshot) = incoming
            && !app.accept_move(snapshot)
        {
            for t in &mut app.tabs {
                t.safety.remove_draft();
            }
            app.tabs.clear();
            DeleteObject(app.search_font);
            DestroyWindow(h);
            drop(app);
            OleUninitialize();
            return;
        }
        upgrade::first_run(&mut app);
        // Command line paths use the same file checks as the native open dialog.
        app.caption();
        commands::rebuild(&app);
        for p in files {
            app.open(&p);
        }
        app.recover_session();
        app.restore_drafts();
        app.layout();
        APP.with(|a| *a.borrow_mut() = Some(app));
        DragAcceptFiles(h, 1);
        SetTimer(h, 1, 55, None);
        ShowWindow(h, if visible { SW_SHOW } else { SW_HIDE });
        UpdateWindow(h);
        let mut pending = None;
        while let Some(msg) = wheel::next_message(&mut pending) {
            if APP.with(|a| {
                a.borrow_mut()
                    .as_mut()
                    .is_some_and(|app| app.intercept(&msg))
            }) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        APP.with(|app| app.borrow_mut().take());
        OleUninitialize();
    }
}
