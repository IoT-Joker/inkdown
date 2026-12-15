//! RichEdit animates WM_MOUSEWHEEL using private timers. Under a burst those
//! timers keep moving the page for seconds. Apply the pixel delta in the same
//! dispatch instead. Only a fractional pixel can carry over to the next input.
use super::*;

pub const CTRL: usize = 8; // MK_CONTROL in WM_MOUSEWHEEL

// A driver or a native control may deliver a wheel message synchronously,
// bypassing GetMessageW. Keep the modifier and screen position from that
// event. RichEdit's private zoom would otherwise diverge from the status bar.
pub fn sent_zoom(hwnd: HWND, w: usize, l: isize) -> bool {
    if w & CTRL == 0 && !down(VK_CONTROL) {
        return false;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root.is_null() || unsafe { IsWindowEnabled(root) } == 0 {
        return false;
    }
    APP.with(|slot| {
        let Ok(mut guard) = slot.try_borrow_mut() else {
            // A synchronous event during layout cannot re-enter App.
            return unsafe { PostMessageW(root, WM_MOUSEWHEEL, w | CTRL, l) != 0 };
        };
        let Some(app) = guard.as_mut().filter(|app| app.hwnd == root) else {
            return false;
        };
        app.zoom_wheel((w >> 16) as i16 as i32, screen_point(l));
        true
    })
}

fn screen_point(l: isize) -> POINT {
    POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    }
}

#[derive(Default)]
pub struct Wheel {
    pane: HWND,
    remainder: i32,
}

pub fn system_lines() -> u32 {
    let mut lines = 3u32;
    unsafe {
        SystemParametersInfoW(
            SPI_GETWHEELSCROLLLINES,
            0,
            (&mut lines as *mut u32).cast(),
            0,
        );
    }
    lines
}

impl Wheel {
    fn pixels(&mut self, pane: HWND, delta: i32, lines: u32, line: i32, height: i32) -> i32 {
        if self.pane != pane || self.remainder.signum() != delta.signum() {
            self.remainder = 0;
            self.pane = pane;
        }
        // WHEEL_PAGESCROLL (UINT_MAX) or more lines than fit in the window.
        let step = lines.saturating_mul(line as u32).min(height.max(1) as u32);
        let scaled = i64::from(delta) * i64::from(step) + i64::from(self.remainder);
        self.remainder = (scaled % i64::from(WHEEL_DELTA)) as i32;
        (-scaled / i64::from(WHEEL_DELTA)) as i32
    }
}

// Read only events already waiting. Keep the first different event for the
// next dispatch. Never combine distinct panes, modifiers, or directions.
pub fn collect(first: &mut MSG, mut poll: impl FnMut() -> Option<MSG>) -> Option<MSG> {
    let mut delta = (first.wParam >> 16) as i16;
    for _ in 1..96 {
        let next = poll()?;
        let d = (next.wParam >> 16) as i16;
        if next.message != WM_MOUSEWHEEL
            || next.hwnd != first.hwnd
            || next.pt.x != first.pt.x
            || next.pt.y != first.pt.y
            || next.wParam as u16 != first.wParam as u16
            || d.signum() != delta.signum()
        {
            return Some(next);
        }
        let Some(total) = delta.checked_add(d) else {
            return Some(next);
        };
        delta = total;
        first.wParam = ((delta as u16 as usize) << 16) | (first.wParam & 0xffff);
        first.time = next.time;
    }
    None
}

pub fn next_message(pending: &mut Option<MSG>) -> Option<MSG> {
    let mut msg = if let Some(m) = pending.take() {
        m
    } else {
        let mut m = MSG::default();
        if unsafe { GetMessageW(&mut m, null_mut(), 0, 0) } <= 0 {
            return None;
        }
        m
    };
    if msg.message == WM_QUIT {
        return None;
    }
    if msg.message != WM_MOUSEWHEEL {
        return Some(msg);
    }
    // GetKeyState follows the queue. Snapshot it before peeking so a Ctrl
    // press after a burst can't retroactively turn scrolling into zoom.
    if down(VK_CONTROL) {
        msg.wParam |= CTRL;
    }
    // Several Ctrl+wheel notches in one burst need only one document reflow.
    if msg.wParam & CTRL != 0
        || APP.with_borrow(|slot| {
            slot.as_ref().is_some_and(|app| {
                let mut p = msg.pt;
                unsafe {
                    ScreenToClient(app.hwnd, &mut p);
                }
                app.over_document(p, app.area())
            })
        })
    {
        // PeekMessage can dispatch synchronous window messages, so hold no
        // borrow of APP while polling.
        *pending = collect(&mut msg, || {
            let mut next = MSG::default();
            (unsafe { PeekMessageW(&mut next, null_mut(), 0, 0, PM_REMOVE | PM_NOYIELD) } != 0)
                .then_some(next)
        });
    }
    Some(msg)
}

impl App {
    pub fn zoom_wheel(&mut self, delta: i32, mut screen: POINT) {
        if delta == 0 {
            return;
        }
        if self.wheels.signum() != delta.signum() {
            self.wheels = 0;
        }
        self.wheels += delta;
        let steps = self.wheels / WHEEL_DELTA as i32;
        self.wheels %= WHEEL_DELTA as i32;
        if steps != 0 {
            unsafe {
                ScreenToClient(self.hwnd, &mut screen);
            }
            self.change_zoom(10 * steps, Some(screen));
        }
    }
    pub fn over_document(&self, p: POINT, area: RECT) -> bool {
        !self.tabs.is_empty()
            && p.x >= area.left
            && p.x < area.right
            && p.y >= area.top - self.s(18)
            && p.y < area.bottom + self.s(12)
    }
    pub fn document_wheel(&mut self, p: POINT, area: RECT, delta: i32, lines: u32) {
        let Some(t) = self.tabs.get_mut(self.current) else {
            return;
        };
        let preview =
            t.mode.rendered() || (t.mode == Mode::Split && p.x >= (area.left + area.right) / 2);
        // Both reading pages are viewports of one continuous sheet. Even
        // when the pointer is on the right, scroll the left document first.
        let pane = if preview { t.view } else { t.edit };
        let line = if preview {
            self.prefs.font_size * self.prefs.line_height
        } else {
            self.prefs.code_size * 130
        };
        // Font metrics and zoom are percentages, logical pixels use 96 DPI.
        const SCALE: i64 = 100 * 100 * 96;
        let line =
            (i64::from(line) * i64::from(self.dpi) * i64::from(self.zoom) + SCALE / 2) / SCALE;
        let pixels = self.document_scroll.pixels(
            pane,
            delta,
            lines,
            line.max(1) as i32,
            area.bottom - area.top,
        );
        if pixels != 0 {
            scroll_by_pixels(pane, pixels);
            t.sync_pages(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn high_resolution_wheel_keeps_fractions_without_inertia() {
        let mut wheel = Wheel::default();
        let pane = null_mut();
        let mut step = |d| wheel.pixels(pane, d, 3, 25, 600);
        assert_eq!((0..120).map(|_| step(-1)).sum::<i32>(), 75);
        assert_eq!(step(240), -150);
        assert_eq!(step(-60), 37);
        assert_eq!(step(60), -37);
        assert_eq!(step(60), -38);
        assert_eq!(wheel.pixels(pane, -120, u32::MAX, 25, 600), 600);
        assert_eq!(wheel.pixels(pane, -120, 0, 25, 600), 0);
    }
}
