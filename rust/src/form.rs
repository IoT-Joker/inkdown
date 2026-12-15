//! Native modal windows, with a nested message loop so text entry, IME,
//! tab order, Enter/Esc and system shortcuts work while the owner is disabled.
use super::*;
use std::sync::Once;
const SS_NOPREFIX: u32 = 0x80;
const ACTION: u32 = WM_APP + 100;
const FORM_CLOSE: u32 = WM_APP + 101;
const CLASS: &str = "InkdownRustForm";
static REGISTER: Once = Once::new();
pub struct Form {
    pub hwnd: HWND,
    parent: HWND,
    font: HFONT,
    dpi: i32,
}
#[derive(Clone, Copy, Debug)]
pub enum Event {
    Command(i32, u32),
    Key(u16, i32),
    Wheel(i32),
    Tick,
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    unsafe {
        match m {
            WM_CLOSE => {
                PostMessageW(h, FORM_CLOSE, 0, 0);
                0
            }
            WM_COMMAND => {
                PostMessageW(h, ACTION, w, l);
                0
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}
/// Limit the content scale on a short monitor. Window borders keep the
/// native monitor DPI, so the title and bottom action row remain reachable.
fn fitted_dpi(native: i32, width: i32, height: i32, available: (i32, i32)) -> i32 {
    if available.0 <= 0 || available.1 <= 0 {
        return native;
    }
    native
        .min(available.0 * 96 / width.max(1))
        .min(available.1 * 96 / height.max(1))
        .max(1)
}
impl Form {
    pub fn new(parent: HWND, title: &str, width: i32, height: i32) -> Self {
        unsafe {
            let module = GetModuleHandleW(null());
            REGISTER.call_once(|| {
                let class = wide(CLASS);
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(proc),
                    hInstance: module,
                    hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                    hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                    lpszClassName: class.as_ptr(),
                    ..Default::default()
                };
                RegisterClassW(&wc);
            });
            let native = GetDpiForWindow(parent).max(96) as i32;
            let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
            let ex = WS_EX_CONTROLPARENT | WS_EX_DLGMODALFRAME;
            let mut chrome = RECT::default();
            AdjustWindowRectExForDpi(&mut chrome, style, 0, ex, native as u32);
            let frame = (chrome.right - chrome.left, chrome.bottom - chrome.top);
            let mut owner = RECT::default();
            GetWindowRect(parent, &mut owner);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(
                MonitorFromWindow(parent, MONITOR_DEFAULTTONEAREST),
                &mut info,
            );
            let work = info.rcWork;
            let available = (
                work.right - work.left - frame.0 - 16,
                work.bottom - work.top - frame.1 - 16,
            );
            let dpi = fitted_dpi(native, width, height, available);
            let w = width * dpi / 96 + frame.0;
            let h = height * dpi / 96 + frame.1;
            let x = ((owner.left + owner.right - w) / 2)
                .min(work.right - w)
                .max(work.left);
            let y = ((owner.top + owner.bottom - h) / 2)
                .min(work.bottom - h)
                .max(work.top);
            let hwnd = CreateWindowExW(
                ex,
                wide(CLASS).as_ptr(),
                wide(title).as_ptr(),
                style,
                x,
                y,
                w,
                h,
                parent,
                null_mut(),
                module,
                null(),
            );
            assert!(!hwnd.is_null(), "创建对话框失败");
            let font = ui::font(14 * dpi / 96, 400, "Microsoft YaHei UI");
            Self {
                hwnd,
                parent,
                dpi,
                font,
            }
        }
    }
    pub fn get(&self, id: i32) -> HWND {
        unsafe { GetDlgItem(self.hwnd, id) }
    }
    pub fn set(&self, id: i32, s: &str) {
        set_text(self.get(id), s);
    }
    pub fn text(&self, id: i32) -> String {
        text(self.get(id))
    }
    pub fn enable(&self, id: i32, on: bool) {
        unsafe {
            EnableWindow(self.get(id), i32::from(on));
        }
    }
    pub fn child(&self, id: i32, class: &str, t: &str, style: u32, [x, y, w, h]: [i32; 4]) -> HWND {
        let s = |n: i32| n * self.dpi / 96;
        unsafe {
            let ctl = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(t).as_ptr(),
                WS_VISIBLE | WS_CHILD | style,
                s(x),
                s(y),
                s(w),
                s(h),
                self.hwnd,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            send(ctl, WM_SETFONT, self.font as usize, 1);
            ctl
        }
    }
    pub fn label(&self, id: i32, t: &str, r: [i32; 4]) {
        self.child(id, "STATIC", t, SS_NOPREFIX, r);
    }
    pub fn field(&self, id: i32, t: &str, r: [i32; 4]) {
        let h = self.child(
            id,
            "EDIT",
            t,
            WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
            r,
        );
        send(h, EM_SETMARGINS, EC_LEFTMARGIN as usize, 5);
        send(h, EM_SETLIMITTEXT, 4096, 0);
    }
    pub fn button(&self, id: i32, t: &str, r: [i32; 4]) {
        self.child(
            id,
            "BUTTON",
            t,
            WS_TABSTOP
                | if id == IDOK {
                    BS_DEFPUSHBUTTON as u32
                } else {
                    BS_PUSHBUTTON as u32
                },
            r,
        );
    }
    pub fn check(&self, id: i32, t: &str, checked: bool, r: [i32; 4]) {
        self.child(id, "BUTTON", t, WS_TABSTOP | BS_AUTOCHECKBOX as u32, r);
        send(self.get(id), BM_SETCHECK, checked as usize, 0);
    }
    pub fn checked(&self, id: i32) -> bool {
        send(self.get(id), BM_GETCHECK, 0, 0) == 1
    }
    pub fn combo(&self, id: i32, items: &[&str], idx: usize, r: [i32; 4]) {
        let h = self.child(
            id,
            "COMBOBOX",
            "",
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            r,
        );
        for t in items {
            send(h, CB_ADDSTRING, 0, wide(t).as_ptr() as isize);
        }
        send(h, CB_SETCURSEL, idx, 0);
    }
    pub fn choice(&self, id: i32) -> usize {
        send(self.get(id), CB_GETCURSEL, 0, 0).max(0) as usize
    }
    pub fn list(&self, id: i32, r: [i32; 4]) {
        self.child(
            id,
            "LISTBOX",
            "",
            WS_TABSTOP
                | WS_VSCROLL
                | WS_BORDER
                | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_USETABSTOPS) as u32,
            r,
        );
    }
    pub fn populate(&self, id: i32, items: impl IntoIterator<Item = String>, idx: usize) {
        let h = self.get(id);
        send(h, WM_SETREDRAW, 0, 0);
        send(h, LB_RESETCONTENT, 0, 0);
        for s in items {
            send(h, LB_ADDSTRING, 0, wide(&s).as_ptr() as isize);
        }
        send(h, LB_SETCURSEL, idx, 0);
        send(h, WM_SETREDRAW, 1, 0);
        unsafe {
            InvalidateRect(h, null(), 1);
        }
    }
    pub fn selected(&self, id: i32) -> Option<usize> {
        usize::try_from(send(self.get(id), LB_GETCURSEL, 0, 0)).ok()
    }
    pub fn step(&self, id: i32, by: i32) {
        let h = self.get(id);
        let len = send(h, LB_GETCOUNT, 0, 0);
        if len > 0 {
            let n = (self.selected(id).unwrap_or(0) as i32 + by).rem_euclid(len as i32);
            send(h, LB_SETCURSEL, n as usize, 0);
        }
    }
    pub fn run(&self, initial: i32, mut handler: impl FnMut(Event) -> bool) {
        unsafe {
            EnableWindow(self.parent, 0);
            ShowWindow(self.hwnd, SW_SHOW);
            focus(self.get(initial));
            SetTimer(self.hwnd, 1, 100, None);
            let mut msg = MSG::default();
            loop {
                let result = GetMessageW(&mut msg, null_mut(), 0, 0);
                if result <= 0 {
                    if result == 0 {
                        PostQuitMessage(msg.wParam as i32);
                    }
                    break;
                }
                if msg.hwnd == self.hwnd {
                    match msg.message {
                        FORM_CLOSE => break,
                        ACTION => {
                            let id = (msg.wParam & 0xffff) as i32;
                            if id == IDCANCEL
                                || handler(Event::Command(id, (msg.wParam >> 16) as u32))
                            {
                                break;
                            }
                            continue;
                        }
                        WM_TIMER => {
                            if handler(Event::Tick) {
                                break;
                            }
                            continue;
                        }
                        _ => (),
                    }
                }
                if msg.message == WM_MOUSEWHEEL
                    && handler(Event::Wheel((msg.wParam >> 16) as i16 as i32))
                {
                    continue;
                }
                if msg.message == WM_KEYDOWN {
                    let k = msg.wParam as u16;
                    let id = GetDlgCtrlID(GetFocus());
                    if handler(Event::Key(k, id)) {
                        continue;
                    }
                    if k == VK_ESCAPE {
                        break;
                    }
                    if k == VK_RETURN && !down(VK_CONTROL) {
                        let mut class = [0u16; 32];
                        let n = GetClassNameW(GetFocus(), class.as_mut_ptr(), 32);
                        let name = String::from_utf16_lossy(&class[..n as usize]);
                        if name.eq_ignore_ascii_case("button") {
                            send(GetFocus(), BM_CLICK, 0, 0);
                        } else if handler(Event::Command(IDOK, 0)) {
                            break;
                        }
                        continue;
                    }
                }
                if IsDialogMessageW(self.hwnd, &msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            KillTimer(self.hwnd, 1);
            EnableWindow(self.parent, 1);
            ShowWindow(self.hwnd, SW_HIDE);
            SetActiveWindow(self.parent);
        }
    }
}
impl Drop for Form {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            DeleteObject(self.font);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_dialog_buttons_fit_the_monitor() {
        for (w, h) in [(810, 608), (672, 510), (760, 475), (602, 410)] {
            for (screen_x, screen_y, dpi) in [
                (1280, 720, 144),
                (1366, 768, 120),
                (1920, 1080, 192),
                (3840, 2160, 144),
                (1024, 600, 96),
            ] {
                let available = (screen_x - 48, screen_y - 130);
                let scale = fitted_dpi(dpi, w, h, available);
                assert!(w * scale / 96 <= available.0 && h * scale / 96 <= available.1);
                assert!(scale <= dpi);
                if w * dpi / 96 <= available.0 && h * dpi / 96 <= available.1 {
                    assert_eq!(scale, dpi);
                }
            }
        }
    }
}
