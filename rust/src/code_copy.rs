//! A single reusable native button follows a visible fenced code block.
//! Its payload is the unformatted source, never the optional line-number text.
use super::*;

#[derive(Default)]
pub struct CodeButton {
    pub hwnd: HWND,
    target: Option<(HWND, u64, usize, i32)>,
}
impl App {
    pub fn hide_copy(&mut self) {
        if let Some((h, ..)) = self.code.target.take() {
            if unsafe { GetFocus() } == self.code.hwnd && unsafe { IsWindow(h) } != 0 {
                focus(h);
            }
            hide(self.code.hwnd);
        }
    }
    fn button_position(&self, h: HWND, index: usize) -> Option<(i32, i32)> {
        let tab = self.active()?;
        let &(a, b, _) = tab.page.code_blocks.get(index)?;
        let area = self.area();
        let mut rect = RECT::default();
        unsafe {
            GetClientRect(h, &mut rect);
        }
        let position = |cp: i32| {
            let mut p = POINT::default();
            if send(
                h,
                WM_USER + 38,
                (&mut p as *mut POINT) as usize,
                cp as isize,
            ) < 0
            {
                return None;
            }
            p.x = rect.right;
            unsafe {
                ClientToScreen(h, &mut p);
                ScreenToClient(self.hwnd, &mut p);
            }
            Some(p)
        };
        let first = position(a)?;
        let last = position(b)?;
        if first.y > area.bottom - self.s(30) || last.y + self.s(16) < area.top {
            return None;
        }
        Some((first.x - self.s(99), first.y.max(area.top + self.s(2))))
    }
    fn show_copy(&mut self, h: HWND, index: usize, keyboard: bool) -> bool {
        let Some(t) = self.active() else {
            return false;
        };
        if !t.is_view(h) || t.pending_input() || t.stale_preview() {
            return false;
        }
        let target = (h, t.render_revision, index, top(h));
        if self.code.target != Some(target) {
            let Some((x, y)) = self.button_position(h, index) else {
                return false;
            };
            if self.code.hwnd.is_null() {
                self.code.hwnd = control(self.hwnd, "BUTTON", WS_TABSTOP);
            }
            let ctl = self.code.hwnd;
            unsafe {
                SetWindowSubclass(ctl, Some(ui::copy_proc), 3, self.prefs.theme);
            }
            send(ctl, WM_SETFONT, self.search_font as usize, 0);
            set_text(ctl, self.prefs.tr("复制代码", "Copy code"));
            self.code.target = Some(target);
            unsafe {
                SetWindowPos(
                    ctl,
                    HWND_TOP,
                    x,
                    y,
                    self.s(87),
                    self.s(26),
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
        }
        if keyboard {
            focus(self.code.hwnd);
        }
        true
    }
    pub fn visible_code(&mut self, back: bool) -> bool {
        let Some(t) = self.active() else {
            return false;
        };
        if t.mode != Mode::Read {
            return false;
        }
        let mut indices = Vec::new();
        for h in std::iter::once(t.view).chain(t.spread.iter().map(|s| s.right)) {
            let start = top(h);
            let blocks = &t.page.code_blocks;
            let first = blocks.partition_point(|(_, end, _)| *end < start);
            let mut rect = RECT::default();
            unsafe {
                GetClientRect(h, &mut rect);
            }
            for (i, (at, _, _)) in blocks.iter().enumerate().skip(first) {
                let mut p = POINT::default();
                if send(
                    h,
                    WM_USER + 38,
                    (&mut p as *mut POINT) as usize,
                    *at as isize,
                ) >= 0
                    && p.y > rect.bottom
                {
                    break;
                }
                if self.button_position(h, i).is_some() {
                    indices.push((h, i));
                }
            }
        }
        if back {
            indices.reverse();
        }
        let next = if unsafe { GetFocus() } == self.code.hwnd
            && let Some((h, _, i, _)) = self.code.target
        {
            indices
                .iter()
                .position(|v| *v == (h, i))
                .map_or(0, |n| n + 1)
        } else {
            0
        };
        if let Some(&(h, i)) = indices.get(next) {
            self.show_copy(h, i, true)
        } else if self.code.target.is_some() {
            self.hide_copy();
            true
        } else {
            false
        }
    }
    pub fn copy_hover(&mut self, m: &MSG) {
        if m.hwnd == self.code.hwnd
            || self.code.target.is_some() && unsafe { GetFocus() } == self.code.hwnd
        {
            return;
        }
        if let Some(t) = self.active()
            && t.is_view(m.hwnd)
            && !t.page.code_blocks.is_empty()
            && m.wParam & 1 == 0
        {
            let cp = hit(m.hwnd, m.pt);
            let blocks = &t.page.code_blocks;
            let index = blocks.partition_point(|(_, end, _)| *end < cp);
            if blocks.get(index).is_some_and(|(a, _, _)| *a <= cp)
                && self.show_copy(m.hwnd, index, false)
            {
                return;
            }
        }
        self.hide_copy();
    }
    pub fn copy_code(&mut self) {
        let Some((h, rev, i, _)) = self.code.target else {
            return;
        };
        let ok = self
            .active()
            .filter(|t| t.is_view(h) && t.render_revision == rev && !t.pending_input())
            .and_then(|t| t.page.code_blocks.get(i))
            .is_some_and(|(_, _, code)| {
                operations::copy_text(self.hwnd, code.strip_suffix('\n').unwrap_or(code))
            });
        self.hide_copy();
        self.notify(if ok {
            self.prefs.tr("已复制代码", "Code copied")
        } else {
            self.prefs
                .tr("未能复制代码，请重试", "Could not copy code. Try again.")
        });
    }
    pub fn code_message(&mut self, m: &MSG) -> bool {
        if m.message == WM_MOUSEMOVE {
            self.copy_hover(m);
        }
        if m.message == WM_KEYDOWN && !down(VK_CONTROL) && !down(VK_MENU) {
            let key = m.wParam as u16;
            if key == VK_TAB
                && (self.active().is_some_and(|t| t.is_view(m.hwnd)) || m.hwnd == self.code.hwnd)
            {
                return self.visible_code(down(VK_SHIFT));
            }
            if m.hwnd == self.code.hwnd && self.code.target.is_some() {
                if key == VK_ESCAPE {
                    self.hide_copy();
                    return true;
                }
                if key == VK_RETURN || key == VK_SPACE {
                    self.copy_code();
                    return true;
                }
            }
        }
        if m.hwnd != self.code.hwnd
            && matches!(
                m.message,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCMOUSEMOVE | WM_KEYDOWN | WM_MOUSEWHEEL
            )
        {
            self.hide_copy();
        }
        false
    }
}
