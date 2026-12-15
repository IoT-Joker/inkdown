//! The two RichEdits lay out the same continuous sheet, two viewports tall.
//! We expose disjoint halves with clipped child windows. No repeated tail at EOF,
//! padding characters in the clipboard, or per-wheel Markdown rendering.
use super::*;

pub struct Spread {
    pub right: HWND,
    pub panes: [HWND; 2],
    parent: HWND,
    left: HWND,
    pane_width: i32,
    area: RECT,
    width: i32,
    seam: i32,
    previous: (i32, i32),
}

fn scroll_pos(h: HWND) -> i32 {
    scroll_position(h).y
}

fn set_scroll(h: HWND, y: i32) {
    let p = POINT { x: 0, y: y.max(0) };
    send(h, WM_USER + 222, 0, (&p as *const POINT) as isize);
}

impl Spread {
    pub fn new(left: HWND) -> Self {
        let parent = unsafe { GetParent(left) };
        // Keep the physical child bounds inside the document. A native
        // RichEdit may redraw, scroll or discard a window region on re-theme.
        let viewport = || control(parent, "STATIC", WS_CLIPCHILDREN | WS_CLIPSIBLINGS);
        let panes = [viewport(), viewport()];
        hide(left);
        unsafe {
            SetParent(left, panes[0]);
        }
        Self {
            right: rich(panes[1], false),
            parent,
            left,
            panes,
            pane_width: 0,
            area: RECT::default(),
            width: 0,
            seam: 0,
            previous: (-1, -1),
        }
    }
    pub fn hide(&self) {
        for pane in self.panes {
            hide(pane);
        }
    }
    pub fn reveal(&self) {
        for pane in self.panes {
            unsafe {
                ShowWindow(pane, SW_SHOWNOACTIVATE);
            }
        }
    }
    pub fn layout(&mut self, left: HWND, area: RECT, width: i32, margin: i32, pct: i32, bg: u32) {
        self.area = area;
        self.width = width;
        self.seam = 0;
        let height = self.height();
        for (hwnd, y) in [(left, 0), (self.right, -height)] {
            send(hwnd, WM_USER + 67, 0, rgb(bg) as isize);
            position(hwnd, 0, y, width, 2 * height);
            send(hwnd, EM_SETMARGINS, 3, (margin | (margin << 16)) as isize);
            zoom(hwnd, pct);
        }
        self.cut(left, height);
    }
    fn height(&self) -> i32 {
        (self.area.bottom - self.area.top).max(1)
    }

    fn cut(&mut self, left: HWND, seam: i32) {
        let height = self.height();
        let mut client = RECT::default();
        unsafe {
            GetClientRect(left, &mut client);
        }
        // Exclude the two native scrollbars and split only on complete lines.
        let w = client.right.min(self.width);
        if self.seam != seam || self.pane_width != w {
            position(self.panes[0], self.area.left, self.area.top, w, seam);
            position(
                self.panes[1],
                self.area.right - self.width,
                self.area.top,
                w,
                height,
            );
            position(self.right, 0, -seam, self.width, 2 * height);
            self.seam = seam;
            self.pane_width = w;
        }
    }
    pub fn sync(&mut self, left: HWND, force: bool) {
        let left_top = top(left);
        let y = scroll_pos(left);
        if !force && (left_top, y) == self.previous && y == scroll_pos(self.right) {
            return;
        }
        self.previous = (left_top, y);
        let height = self.height();
        let mut info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_ALL,
            ..Default::default()
        };
        unsafe {
            GetScrollInfo(left, SB_VERT, &mut info);
        }
        let bottom = (info.nMax - info.nPage as i32 + 1 - info.nPos).max(0);
        let mut seam = height;
        if bottom > 0 {
            let p = POINT {
                x: self.width / 2,
                y: height - 1,
            };
            let cp = send(left, WM_USER + 39, 0, (&p as *const POINT) as isize);
            let mut start = POINT::default();
            if cp >= 0 && send(left, WM_USER + 38, (&mut start as *mut POINT) as usize, cp) >= 0 {
                let offset = height - start.y;
                if (1..=height / 10).contains(&offset) && bottom > offset {
                    seam = start.y;
                }
            }
        }
        if force || self.seam != seam {
            self.cut(left, seam);
        }
        // Resizing the panes may finish laying out a previously invisible
        // paragraph. Synchronize *after* that layout and verify the pixel offset.
        if (scroll_pos(self.right) - y).abs() > self.height() * 2 {
            jump(self.right, left_top);
        }
        for _ in 0..2 {
            if y == scroll_pos(self.right) && top(self.right) == left_top {
                break;
            }
            set_scroll(self.right, y);
        }
    }

    pub fn scroll(&mut self, left: HWND, delta: i32) {
        scroll_by_pixels(left, delta);
        self.sync(left, true);
    }
    pub fn turn(&mut self, left: HWND, forward: bool) {
        self.scroll(left, if forward { self.seam } else { -self.height() });
    }
}
impl Drop for Spread {
    fn drop(&mut self) {
        unsafe {
            hide(self.left);
            SetParent(self.left, self.parent);
            for pane in self.panes {
                DestroyWindow(pane);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn consecutive_pages_and_large_document() {
        let _guard = rich_edit_test_guard();
        unsafe {
            OleInitialize(null());
            assert!(!LoadLibraryW(wide("Msftedit.dll").as_ptr()).is_null());
            let parent = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                1360,
                750,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            let mut doc = document::Doc::default();
            doc.text = (0..240)
                .map(|i| {
                    format!(
                        "## 第 {i} 节\n\n{}\n",
                        "第一个测试段落。ABC 123 文字。\n\n".repeat(12)
                    )
                })
                .collect();
            let mut t = Tab::create(parent, doc, Mode::Read);
            t.dual = true;
            let size = RECT {
                left: 220,
                top: 90,
                right: 1340,
                bottom: 704,
            };
            let started = Instant::now();
            t.layout(size, 96, 100, false);
            let elapsed = started.elapsed();
            assert_eq!(t.page.outline.len(), 240);
            let right = t.spread.as_ref().unwrap().right;
            assert_eq!(text(t.view), text(right));
            send(right, WM_CHAR, 65, 0);
            assert_eq!(text(t.view), text(right));
            let started = Instant::now();
            for i in [0, 10, 120, 200, 239, 17] {
                t.goto(i);
                let s = t.spread.as_mut().unwrap();
                let y = scroll_pos(t.view);
                eprintln!(
                    "section {i} y={y} right={} top={} right top={} cut={}",
                    scroll_pos(right),
                    top(t.view),
                    top(right),
                    s.seam
                );
                assert_eq!(top(t.view), top(right));
                assert_eq!(scroll_pos(t.view), scroll_pos(right));
                s.turn(t.view, true);
                if i != 239 {
                    assert!(scroll_pos(t.view) > y, "section {i} did not move");
                }
                assert_eq!(top(t.view), top(right));
                assert_eq!(scroll_pos(t.view), scroll_pos(right));
            }
            for i in 0..60 {
                let s = t.spread.as_mut().unwrap();
                s.scroll(t.view, if i % 4 == 1 { -70 } else { 130 });
                assert_eq!(top(t.view), top(right));
                assert_eq!(scroll_pos(t.view), scroll_pos(right));
            }
            eprintln!("layout {elapsed:?} navigation {:?}", started.elapsed());
            t.dual = false;
            t.layout(size, 96, 100, false);
            assert!(t.spread.is_none());
            assert_eq!(IsWindow(right), 0);
            drop(t);
            DestroyWindow(parent);
            OleUninitialize();
        }
    }
}
