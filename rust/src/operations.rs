use super::*;
use crate::form::{Event, Form};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};

pub fn copy_text(owner: HWND, s: &str) -> bool {
    let buf = wide(&s.replace("\r\n", "\n").replace('\n', "\r\n"));
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        let mem = GlobalAlloc(GMEM_MOVEABLE, buf.len() * 2);
        let mut ok = false;
        if !mem.is_null() {
            let ptr = GlobalLock(mem);
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(buf.as_ptr(), ptr.cast(), buf.len());
                GlobalUnlock(mem);
                ok = EmptyClipboard() != 0 && !SetClipboardData(13, mem).is_null();
            }
            if !ok {
                GlobalFree(mem);
            }
        }
        CloseClipboard();
        ok
    }
}
pub fn clipboard(owner: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(owner) == 0 {
            return None;
        }
        let mem = GetClipboardData(13);
        let mut result = None;
        if !mem.is_null() {
            let len = GlobalSize(mem) / 2;
            let ptr = GlobalLock(mem);
            if !ptr.is_null() {
                let buf = std::slice::from_raw_parts(ptr.cast::<u16>(), len.min(16 * 1024 * 1024));
                if let Some(n) = buf.iter().position(|c| *c == 0) {
                    result = Some(document::lf(&String::from_utf16_lossy(&buf[..n])));
                }
                GlobalUnlock(mem);
            }
        }
        CloseClipboard();
        result
    }
}

pub fn folder(owner: HWND, title: &str) -> Option<PathBuf> {
    unsafe {
        let title = wide(title);
        let mut buf = [0u16; 32768];
        let mut display = [0u16; 260];
        let browse = BROWSEINFOW {
            hwndOwner: owner,
            pszDisplayName: display.as_mut_ptr(),
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX,
            ..Default::default()
        };
        let id = SHBrowseForFolderW(&browse);
        if id.is_null() {
            return None;
        }
        let ok = SHGetPathFromIDListW(id, buf.as_mut_ptr());
        CoTaskMemFree(id.cast());
        if ok == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..buf.iter().position(|&v| v == 0)?]).into())
    }
}
fn choose_table(owner: HWND, en: bool) -> Option<String> {
    let f = Form::new(owner, if en { "Table" } else { "插入表格" }, 330, 158);
    f.label(3, if en { "Rows" } else { "数据行数" }, [20, 19, 116, 25]);
    f.field(4, "3", [158, 15, 148, 27]);
    f.label(5, if en { "Columns" } else { "列数" }, [20, 58, 116, 25]);
    f.field(6, "3", [158, 54, 148, 27]);
    f.button(
        IDCANCEL,
        if en { "Cancel" } else { "取消" },
        [111, 106, 91, 33],
    );
    f.button(IDOK, if en { "Insert" } else { "插入" }, [215, 106, 91, 33]);
    let mut result = None;
    f.run(4, |e| {
        if matches!(e, Event::Command(IDOK, _)) {
            let rows = f.text(4).trim().parse::<usize>().unwrap_or(0);
            let cols = f.text(6).trim().parse::<usize>().unwrap_or(0);
            if !(1..=100).contains(&rows) || !(1..=30).contains(&cols) {
                alert(
                    f.hwnd,
                    if en {
                        "Choose 1–100 rows and 1–30 columns."
                    } else {
                        "请输入 1 到 100 行、1 到 30 列。"
                    },
                    MB_ICONINFORMATION,
                );
            } else {
                result = Some(format!("table-{rows}x{cols}"));
                return true;
            }
        }
        false
    });
    result
}

impl App {
    pub fn available(&self, id: &str) -> bool {
        let active = self.active();
        if id.starts_with("paragraph:")
            || id.starts_with("format:")
            || matches!(
                id,
                "edit:insertTime"
                    | "edit:duplicate"
                    | "edit:insertParagraph"
                    | "edit:deleteParagraph"
                    | "edit:lineLF"
                    | "edit:lineCRLF"
            )
        {
            return active.is_some_and(|t| t.mode != Mode::Read);
        }
        match id {
            "edit:replace" => active.is_some_and(|t| t.mode != Mode::Read),
            "file:reopenClosed" => !self.closed.is_empty(),
            "file:newWindow" => active.is_some(),
            "help:update" => !self.updates.checking(),
            "file:nextTab" | "file:previousTab" => self.tabs.len() > 1,
            "view:back" => self.back_enabled(),
            "view:forward" => self.forward_enabled(),
            "edit:cut" | "edit:paste" | "edit:pastePlain" | "edit:undo" | "edit:redo" => {
                active.is_some_and(|t| t.mode != Mode::Read) || self.in_field()
            }
            "file:new" | "file:open" | "file:openFolder" | "file:quit" | "file:switcher"
            | "edit:findInFolder" | "view:toggleTheme" | "view:fullscreen" | "view:orb"
            | "view:toggleSidebar" | "view:files" => true,
            _ => id.starts_with("help:") || id.starts_with("app:") || active.is_some(),
        }
    }
    pub fn checked(&self, id: &str) -> bool {
        match id {
            "view:toggleSidebar" => self.sidebar,
            "view:live" => self.active().is_some_and(|t| t.mode == Mode::Live),
            "view:toggleReading" => self.active().is_some_and(|t| t.mode == Mode::Read),
            "view:toggleSplit" => self.active().is_some_and(|t| t.mode == Mode::Split),
            "view:dual" => self.dual && self.active().is_some_and(|t| t.mode == Mode::Read),
            "view:toggleFocus" => self.focus_mode,
            "view:toggleTypewriter" => self.typewriter,
            "view:fullscreen" => self.fullscreen.is_some(),
            "view:orb" => self.prefs.orb,
            "edit:lineLF" => self.active().is_some_and(|t| !t.doc.crlf),
            "edit:lineCRLF" => self.active().is_some_and(|t| t.doc.crlf),
            _ => false,
        }
    }
    pub fn in_field(&self) -> bool {
        let h = unsafe { GetFocus() };
        !h.is_null() && (h == self.search || h == self.lookup.replace || h == self.browser.input)
    }
    fn current_control(&self) -> Option<HWND> {
        let h = unsafe { GetFocus() };
        if self.in_field() {
            return Some(h);
        }
        let t = self.active()?;
        Some(if t.is_view(h) || h == t.edit {
            h
        } else {
            t.active()
        })
    }
    // RichEdit accepts programmatic replacements even on a read-only control.
    // Only redirect exact preview selections to their matching Markdown spans.
    pub fn preview_edit_target(&mut self, h: HWND) -> Option<HWND> {
        let Some(t) = self.tab() else {
            return Some(h);
        };
        if t.mode != Mode::Split || h != t.view {
            return Some(h);
        }
        if t.pending_input() || t.stale_preview() {
            t.flush();
            t.render();
            t.scroll_acknowledge();
            self.notify(self.prefs.tr(
                "预览已刷新，请重新选择要编辑的内容",
                "Preview refreshed. Select the text to edit again.",
            ));
            return None;
        }
        let (a, b) = selection(h);
        let (start, end) = t.page.source_range((a, b));
        let exact = if a == b {
            t.page
                .runs
                .iter()
                .any(|r| r.view <= a && a <= r.view + r.len)
                || t.doc.text.is_empty()
        } else {
            let r = editing::bytes(&t.doc.text, (start, end));
            t.doc.text[r] == document::lf(&selection_text(h, b - a))
        };
        if !exact {
            center(t.edit, start);
            t.scroll_acknowledge();
            self.notify(self.prefs.tr(
                "选区包含格式或图表，请在左侧源码中编辑",
                "This selection contains formatting or an object. Edit it in Source.",
            ));
            return None;
        }
        select(t.edit, start, end);
        focus(t.edit);
        send(t.edit, EM_SCROLLCARET, 0, 0);
        Some(t.edit)
    }
    pub fn command(&mut self, id: &str) {
        if !self.available(id) {
            return;
        }
        let mut ctl = self.current_control().unwrap_or(null_mut());
        if matches!(id, "edit:cut" | "edit:paste" | "edit:pastePlain") {
            let Some(target) = self.preview_edit_target(ctl) else {
                return;
            };
            ctl = target;
        }
        match id {
            "file:new" => self.action(Action::New),
            "file:open" => self.action(Action::Open),
            "file:openFolder" => self.side_task(workspace::Task::Folder),
            "view:files" => self.show_pane(workspace::Pane::Files),
            "edit:findInFolder" => self.side_task(workspace::Task::Pane(workspace::Pane::Search)),
            "file:save" => self.action(Action::Save),
            "file:saveAll" => self.save_all(),
            "file:print" => self.export(publish::Target::Printer),
            "file:exportHtml" => self.export(publish::Target::Html),
            "file:exportPdf" => self.export(publish::Target::Pdf),
            "file:exportDocx" => self.export(publish::Target::Word),
            "file:saveAs" => self.action(Action::SaveAs),
            "file:closeTab" => self.close(self.current),
            "file:quit" => unsafe {
                PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
            },
            "file:reopenClosed" => self.reopen_closed(),
            "file:switcher" => commands::switcher(self),
            "file:nextTab" | "file:previousTab" => {
                let n = self.tabs.len();
                self.activate((self.current + if id == "file:nextTab" { 1 } else { n - 1 }) % n);
            }
            "file:newWindow" => self.detach(self.current),
            "app:importLegacy" => upgrade::import_settings(self),
            "app:preferences" => {
                if let Some(p) = self.prefs.show(self.hwnd) {
                    self.apply_prefs(p);
                }
            }
            "app:commandPalette" => commands::palette(self, false),
            "help:shortcuts" => commands::palette(self, true),
            "edit:undo" | "edit:redo" => {
                let msg = if id == "edit:undo" {
                    WM_UNDO
                } else {
                    WM_USER + 84
                };
                if let Some(t) = self.tab()
                    && t.mode == Mode::Live
                    && ctl == t.view
                {
                    t.flush();
                    send(t.edit, msg, 0, 0);
                    t.show_source_change();
                } else if let Some(t) = self.active()
                    && t.mode == Mode::Split
                    && ctl == t.view
                {
                    focus(t.edit);
                    send(t.edit, msg, 0, 0);
                } else {
                    send(ctl, msg, 0, 0);
                }
            }
            "edit:copy" => {
                send(ctl, WM_COPY, 0, 0);
            }
            "edit:cut" => {
                send(ctl, WM_CUT, 0, 0);
            }
            "edit:paste" | "edit:pastePlain" => {
                if self.in_field() {
                    send(ctl, WM_PASTE, 0, 0);
                } else if (id != "edit:paste" || !self.paste_images())
                    && let Some(s) = clipboard(self.hwnd)
                    && let Some(t) = self.tab()
                {
                    if id == "edit:paste"
                        && s.contains('\t')
                        && let Some(table) = table::from_tsv(&s)
                    {
                        t.map_live_selection();
                        t.flush();
                        let r = editing::bytes(&t.doc.text, selection(t.edit));
                        let change = editing::block(&t.doc.text, r, &table, "");
                        t.apply_source_change(&change);
                    } else {
                        send(
                            ctl,
                            EM_REPLACESEL,
                            1,
                            wide(&s.replace('\n', "\r")).as_ptr() as isize,
                        );
                    }
                }
            }
            "edit:selectAll" => {
                send(ctl, EM_SETSEL, 0, -1);
            }
            "edit:copyMarkdown" | "edit:copyHtml" => {
                let hwnd = self.hwnd;
                if let Some(t) = self.tab() {
                    let mut s = t.selected_markdown(ctl);
                    if id == "edit:copyHtml" {
                        let mut html = String::new();
                        pulldown_cmark::html::push_html(
                            &mut html,
                            pulldown_cmark::Parser::new_ext(
                                &s,
                                pulldown_cmark::Options::ENABLE_TABLES
                                    | pulldown_cmark::Options::ENABLE_TASKLISTS
                                    | pulldown_cmark::Options::ENABLE_STRIKETHROUGH,
                            ),
                        );
                        s = html;
                    }
                    copy_text(hwnd, &s);
                }
            }
            "edit:lineLF" | "edit:lineCRLF" => {
                if let Some(t) = self.tab() {
                    t.doc.crlf = id == "edit:lineCRLF";
                    t.refresh_dirty();
                    self.title();
                    self.redraw();
                }
            }
            "edit:find" => self.action(Action::Search),
            "edit:replace" => self.begin_find(true),
            "edit:insertTime" => self.insert("datetime"),
            "edit:duplicate" | "edit:insertParagraph" | "edit:deleteParagraph" => {
                self.insert(&id[5..])
            }
            "view:back" => self.action(Action::Back),
            "view:forward" => self.action(Action::Forward),
            "view:toggleSidebar" => self.action(Action::Side),
            "view:toggleOutline" => self.show_pane(
                if self.sidebar && self.browser.pane == workspace::Pane::Outline {
                    workspace::Pane::Files
                } else {
                    workspace::Pane::Outline
                },
            ),
            "view:toggleSource" => self.change(match self.active().map(|t| t.mode) {
                Some(Mode::Split) => Mode::Source,
                Some(Mode::Source) => Mode::Read,
                _ => Mode::Split,
            }),
            "view:toggleSplit" => {
                self.change(if self.active().is_some_and(|t| t.mode == Mode::Split) {
                    Mode::Read
                } else {
                    Mode::Split
                })
            }
            "view:live" => self.change(Mode::Live),
            "view:toggleReading" => {
                self.change(if self.active().is_some_and(|t| t.mode == Mode::Read) {
                    Mode::Live
                } else {
                    Mode::Read
                })
            }
            "view:dual" => self.action(Action::Dual),
            "view:zoomIn" => self.action(Action::Zoom(10)),
            "view:zoomOut" => self.action(Action::Zoom(-10)),
            "view:zoomReset" => self.action(Action::Zoom(0)),
            "view:toggleTheme" => self.action(Action::Theme),
            "view:toggleFocus" => {
                self.focus_mode = !self.focus_mode;
                self.layout();
            }
            "view:toggleTypewriter" => {
                self.typewriter = !self.typewriter;
                self.layout();
            }
            "view:orb" => {
                self.prefs.orb = !self.prefs.orb;
                self.persist();
                self.layout();
            }
            "view:fullscreen" => self.toggle_fullscreen(),
            "help:update" => self.check_release(),
            "help:repo" => self.follow("https://github.com/IoT-Joker/inkdown"),
            "help:feedback" => self.follow("https://github.com/IoT-Joker/inkdown/issues"),
            "help:about" => self.about(),
            _ if id.starts_with("paragraph:") || id.starts_with("format:") => {
                self.insert(id.split_once(':').unwrap().1)
            }
            _ => (),
        }
    }
    pub fn insert(&mut self, kind: &str) {
        if !self.active().is_some_and(|t| t.mode != Mode::Read) {
            return;
        }
        if self.preview_edit_target(unsafe { GetFocus() }).is_none() {
            return;
        }
        if kind == "link" {
            self.edit_element(None);
            return;
        }
        if kind == "image" {
            self.pick_image();
            return;
        }
        let custom;
        let id = if kind == "table" {
            let Some(dimensions) = choose_table(self.hwnd, self.prefs.english) else {
                return;
            };
            custom = dimensions;
            custom.as_str()
        } else {
            kind
        };
        let bullet = self.prefs.bullet_mark();
        if let Some(t) = self.tab() {
            t.map_live_selection();
            t.flush();
            if let Some(change) = editing::markup(&t.doc.text, selection(t.edit), id, bullet) {
                t.apply_source_change(&change);
                self.title();
                self.redraw();
            }
        }
    }
    fn about(&self) {
        let tr = |a, b| self.prefs.tr(a, b);
        let f = Form::new(
            self.hwnd,
            tr("关于 Inkdown Rust", "About Inkdown Rust"),
            466,
            215,
        );
        let icon = f.child(10, "STATIC", "", 3 | 0x200, [20, 18, 50, 50]);
        unsafe {
            send(
                icon,
                STM_SETICON,
                LoadIconW(GetModuleHandleW(null()), 1 as _) as usize,
                0,
            );
        }
        let name = format!("Inkdown Rust    {}", env!("CARGO_PKG_VERSION"));
        let profile = if cfg!(debug_assertions) {
            "Debug"
        } else {
            "Release"
        };
        let platform = format!(
            "Windows {}   ·   {profile}   ·   Win32 / RichEdit",
            std::env::consts::ARCH
        );
        f.label(11, &name, [84, 19, 360, 25]);
        f.label(
            12,
            tr(
                "Windows 原生 Markdown 阅读与编辑工具",
                "Native Markdown reader and editor",
            ),
            [84, 47, 360, 24],
        );
        f.label(13, &platform, [22, 89, 425, 23]);
        let detail = format!(
            "{} DPI   ·   {}%   ·   {}",
            self.dpi,
            self.zoom,
            if self.prefs.english {
                "English"
            } else {
                "简体中文"
            }
        );
        f.label(14, &detail, [22, 114, 425, 23]);
        f.button(
            15,
            tr("复制版本信息", "Copy version info"),
            [20, 161, 166, 34],
        );
        f.button(IDOK, tr("确定", "OK"), [340, 161, 106, 34]);
        f.run(IDOK, |event| match event {
            Event::Command(15, _) => {
                let copied = copy_text(f.hwnd, &format!("{name}\n{platform}\n{detail}"));
                f.set(
                    15,
                    if copied {
                        tr("已复制", "Copied")
                    } else {
                        tr("复制失败，重试", "Retry copy")
                    },
                );
                false
            }
            Event::Command(IDOK, _) => true,
            _ => false,
        });
    }
    pub fn apply_prefs(&mut self, p: preferences::Prefs) {
        self.dark = p.dark();
        if !p.session {
            self.history.restore.clear();
        }
        self.prefs = p;
        for t in &mut self.tabs {
            t.invalidate();
        }
        self.caption();
        commands::rebuild(self);
        self.layout();
        self.persist();
    }
    fn toggle_fullscreen(&mut self) {
        unsafe {
            let h = self.hwnd;
            if let Some((style, placement)) = self.fullscreen.take() {
                SetWindowLongW(h, GWL_STYLE, style);
                SetWindowPlacement(h, &placement);
                SetWindowPos(
                    h,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            } else {
                let mut placement = WINDOWPLACEMENT {
                    length: size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let style = GetWindowLongW(h, GWL_STYLE);
                GetWindowPlacement(h, &mut placement);
                let mut mi = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
                    self.fullscreen = Some((style, placement));
                    let r = mi.rcMonitor;
                    SetWindowLongW(h, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW as i32));
                    SetWindowPos(
                        h,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_FRAMECHANGED,
                    );
                }
            }
            self.layout();
        }
    }
}
