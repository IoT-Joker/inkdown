//! The picker is a non-activating child of the editor, so moving across it
//! never changes RichEdit focus, starts IME composition or blocks the pump.
use super::*;

const ROW: i32 = 38;
const HEADER: i32 = 36;
const WIDTH: i32 = 202;
const HEIGHT: i32 = HEADER + ROW * 5 + 7;

#[derive(Default)]
pub struct Picker {
    pub panel: HWND,
    pub open: bool,
    pinned: bool,
    entered: Option<Instant>,
    left: Option<Instant>,
    hot: Option<usize>,
    surface: Backing,
}

unsafe extern "system" fn panel_proc(
    h: HWND,
    m: u32,
    w: usize,
    l: isize,
    id: usize,
    data: usize,
) -> isize {
    unsafe {
        match m {
            WM_ERASEBKGND => return 1,
            WM_PAINT | WM_PRINTCLIENT | WM_PRINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = if m == WM_PAINT {
                    BeginPaint(h, &mut ps)
                } else {
                    w as HDC
                };
                let mut r = RECT::default();
                GetClientRect(h, &mut r);
                BitBlt(dc, 0, 0, r.right, r.bottom, data as HDC, 0, 0, SRCCOPY);
                if m == WM_PAINT {
                    EndPaint(h, &ps);
                }
                return 0;
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(h, Some(panel_proc), id);
            }
            _ => (),
        }
        DefSubclassProc(h, m, w, l)
    }
}

impl App {
    fn theme_row(&self, x: i32, y: i32) -> Option<usize> {
        if x < self.s(6) || x >= self.s(WIDTH - 6) {
            return None;
        }
        (0..5)
            .find(|i| (self.s(HEADER + *i * ROW)..self.s(HEADER + (*i + 1) * ROW)).contains(&y))
            .map(|i| i as usize)
    }
    fn draw_picker(&mut self) {
        let dpi = self.dpi;
        let s = |x: i32| x * dpi / 96;
        let w = s(WIDTH);
        let h = s(HEIGHT);
        let picker = &mut self.picker;
        if !picker.surface.prepare(w, h, dpi) {
            return;
        }
        let canvas = Canvas {
            dc: picker.surface.dc,
            dpi,
            c: colors(self.prefs.theme),
            fonts: std::mem::take(&mut picker.surface.fonts),
            hits: Vec::new(),
            hover: None,
            pressed: None,
        };
        let c = &canvas.c;
        canvas.fill(rect(0, 0, w, h), c.line);
        canvas.fill(rect(1, 1, w - 2, h - 2), c.bg);
        canvas.label(
            rect(s(16), 0, s(126), s(HEADER)),
            self.prefs.tr("外观主题", "Theme"),
            2,
            c.ink,
            DT_LEFT,
        );
        canvas.label(
            rect(w - s(54), 0, s(37), s(HEADER)),
            "Esc",
            0,
            c.sub,
            DT_RIGHT,
        );
        for (i, name) in self.prefs.themes().into_iter().enumerate() {
            let top = s(HEADER + i as i32 * ROW);
            let rh = s(ROW);
            let selected = i == self.prefs.theme;
            let hot = Some(i) == picker.hot;
            if selected || hot {
                canvas.round(
                    rect(s(7), top, w - s(14), rh - s(2)),
                    if hot { c.hot } else { c.active },
                    6,
                );
            }
            let preview = colors(i);
            let x = s(16);
            let y = top + s(6);
            canvas.round(rect(x, y, s(34), s(24)), c.line, 5);
            canvas.round(rect(x + 1, y + 1, s(34) - 2, s(24) - 2), preview.bg, 4);
            canvas.round(rect(x + s(6), y + s(6), s(12), s(3)), preview.accent, 1);
            canvas.round(rect(x + s(6), y + s(13), s(22), s(2)), preview.sub, 1);
            let ink = if selected || hot { c.accent } else { c.ink };
            canvas.label(
                rect(s(62), top, w - s(105), rh - s(2)),
                name,
                if selected { 2 } else { 1 },
                ink,
                DT_LEFT,
            );
            if selected {
                canvas.icon(
                    rect(w - s(44), top, s(28), rh - s(2)),
                    I::Check,
                    16,
                    c.accent,
                );
            }
        }
        picker.surface.fonts = canvas.fonts;
        unsafe {
            SetWindowSubclass(picker.panel, Some(panel_proc), 7, canvas.dc as usize);
            InvalidateRect(picker.panel, null(), 0);
        }
    }
    pub fn open_picker(&mut self, pinned: bool) {
        self.picker.entered = None;
        self.picker.left = None;
        self.picker.pinned = pinned;
        self.picker.hot = pinned.then_some(self.prefs.theme);
        self.picker.open = true;
        self.hide_copy();
        if self.picker.panel.is_null() {
            self.picker.panel = control(self.hwnd, "STATIC", WS_CLIPSIBLINGS | 0x100); // SS_NOTIFY
        }
        self.draw_picker();
        let x = self.bounds().right - self.s(WIDTH + 10);
        unsafe {
            SetWindowPos(
                self.picker.panel,
                HWND_TOP,
                x,
                self.s(TAB_HEIGHT - 4),
                self.s(WIDTH),
                self.s(HEIGHT),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.redraw();
    }
    pub fn close_picker(&mut self) {
        self.picker.entered = None;
        if self.picker.open {
            self.picker.open = false;
            hide(self.picker.panel);
            self.redraw();
        }
    }
    pub fn choose_theme(&mut self, index: usize) {
        self.close_picker();
        if index >= self.prefs.themes().len() || index == self.prefs.theme {
            return;
        }
        self.prefs.theme = index;
        self.dark = self.prefs.dark();
        self.caption();
        self.layout();
        self.persist();
    }
    pub fn toggle_picker(&mut self) {
        if self.picker.open && self.picker.pinned {
            self.close_picker();
        } else {
            self.open_picker(true);
        }
    }
    pub fn hover_picker(&mut self, hit: Option<Action>) {
        if hit == Some(Action::Theme) && !self.picker.open && self.drag.is_none() {
            self.picker.entered.get_or_insert_with(Instant::now);
        } else {
            self.picker.entered = None;
        }
    }
    pub fn picker_tick(&mut self) {
        if self.picker.entered.is_none() && (!self.picker.open || self.picker.pinned) {
            return;
        }
        let mut p = POINT::default();
        let window = unsafe {
            if GetCursorPos(&mut p) == 0 {
                return;
            }
            let window = WindowFromPoint(p);
            ScreenToClient(self.hwnd, &mut p);
            window
        };
        let button = window == self.hwnd && self.hit_action(p.x, p.y) == Some(Action::Theme);
        let can_open = unsafe { GetForegroundWindow() } == self.hwnd && !down(VK_LBUTTON);
        self.picker_pointer(button, window == self.picker.panel, can_open);
    }
    fn picker_pointer(&mut self, button: bool, on_list: bool, can_open: bool) {
        if !self.picker.open {
            if !button || !can_open {
                self.picker.entered = None;
            } else if self
                .picker
                .entered
                .is_some_and(|t| t.elapsed().as_millis() >= 145)
            {
                self.open_picker(false);
            }
        } else if button || on_list || self.picker.pinned {
            self.picker.left = None;
        } else if self
            .picker
            .left
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_millis()
            >= 190
        {
            self.close_picker();
        }
    }
    pub fn picker_message(&mut self, msg: &MSG) -> bool {
        if !self.picker.open {
            return false;
        }
        if msg.hwnd == self.picker.panel {
            let x = msg.lParam as i16 as i32;
            let y = (msg.lParam >> 16) as i16 as i32;
            let row = self.theme_row(x, y);
            match msg.message {
                WM_MOUSEMOVE => {
                    self.picker.left = None;
                    if self.picker.hot != row {
                        self.picker.hot = row;
                        self.draw_picker();
                    }
                    unsafe {
                        SetCursor(LoadCursorW(
                            null_mut(),
                            if row.is_some() { IDC_HAND } else { IDC_ARROW },
                        ));
                    }
                }
                WM_LBUTTONUP => {
                    if let Some(i) = row {
                        self.choose_theme(i);
                    }
                }
                WM_LBUTTONDOWN | WM_MOUSEWHEEL | WM_RBUTTONDOWN => (),
                _ => return false,
            }
            return true;
        }
        match msg.message {
            WM_KEYDOWN => {
                let i = self.picker.hot.unwrap_or(self.prefs.theme);
                match msg.wParam as u16 {
                    VK_ESCAPE => self.close_picker(),
                    VK_UP | VK_DOWN => {
                        self.picker.pinned = true;
                        self.picker.hot =
                            Some((i + if msg.wParam as u16 == VK_UP { 4 } else { 1 }) % 5);
                        self.draw_picker();
                    }
                    VK_RETURN if self.picker.pinned => self.choose_theme(i),
                    _ => {
                        self.close_picker();
                        return false;
                    }
                }
                return true;
            }
            WM_LBUTTONDOWN
                if msg.hwnd == self.hwnd
                    && self
                        .hit_action(msg.lParam as i16 as i32, (msg.lParam >> 16) as i16 as i32)
                        == Some(Action::Theme) => {}
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN | WM_MOUSEWHEEL | WM_SYSKEYDOWN => {
                self.close_picker()
            }
            _ => (),
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_hover_click_and_keyboard() {
        with_hidden_parent(|h| unsafe {
            let mut app = App::from_settings(h, None);
            app.layout();
            let bounds = app.bounds();
            assert!(app.fill_frame(bounds.right, bounds.bottom));
            let hit = app.hit_action(bounds.right - app.s(29), app.s(25));
            assert!(hit == Some(Action::Theme));
            app.draw_hover(hit);
            app.picker_pointer(true, false, true);
            assert!(!app.picker.open);
            app.picker.entered = Some(Instant::now() - std::time::Duration::from_millis(200));
            app.picker_pointer(true, false, true);
            assert!(app.picker.open);
            app.picker_pointer(false, true, true);
            assert!(app.picker.open);
            let panel = app.picker.panel;
            let row = app.s(HEADER + 4 * ROW + 12);
            let click = MSG {
                hwnd: panel,
                message: WM_LBUTTONUP,
                lParam: ((row << 16) + app.s(11)) as isize,
                ..Default::default()
            };
            assert!(app.intercept(&click));
            assert!(app.dark && app.prefs.theme == 4 && !app.picker.open);
            app.command("view:toggleTheme");
            let key = |k: u16| MSG {
                hwnd: h,
                message: WM_KEYDOWN,
                wParam: k as usize,
                ..Default::default()
            };
            assert!(app.intercept(&key(VK_DOWN)));
            assert!(app.intercept(&key(VK_RETURN)));
            assert!(app.prefs.theme == 0 && !app.dark && !app.picker.open);
            app.action(Action::Theme);
            assert!(app.intercept(&key(VK_ESCAPE)));
            assert!(!app.picker.open);
            app.open_picker(false);
            app.picker.left = Some(Instant::now() - std::time::Duration::from_millis(240));
            app.picker_pointer(false, false, true);
            assert!(!app.picker.open);
            assert_eq!(panel, app.picker.panel);
            DeleteObject(app.search_font);
        });
    }

    #[test]
    fn wheel_over_percentage_zooms_without_ctrl() {
        with_hidden_parent(|h| unsafe {
            let mut app = App::from_settings(h, None);
            app.open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/demo.md"));
            let bounds = app.bounds();
            assert!(app.fill_frame(bounds.right, bounds.bottom));
            let mut p = POINT {
                x: bounds.right - app.s(67),
                y: bounds.bottom - app.s(16),
            };
            assert!(matches!(app.hit_action(p.x, p.y), Some(Action::Zoom(0))));
            ClientToScreen(h, &mut p);
            let msg = MSG {
                hwnd: app.active().unwrap().view,
                message: WM_MOUSEWHEEL,
                wParam: 120 << 16,
                pt: p,
                ..Default::default()
            };
            assert!(app.intercept(&msg));
            assert_eq!(app.zoom, 110);
            app.action(Action::Zoom(0));
            assert_eq!(app.zoom, 100);
            DeleteObject(app.search_font);
        });
    }
}
