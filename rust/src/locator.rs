//! Temporary block feedback for a source click. Store source coordinates so a
//! deferred diagram replacing its placeholder can change all preview offsets.
use super::*;

#[derive(Clone, Copy)]
pub struct Hint {
    pub source: i32,
    pub since: Instant,
}

impl Tab {
    pub fn locate_preview(&mut self, source: i32) {
        self.hint = Some(Hint {
            source,
            since: Instant::now(),
        });
        self.center_hint();
        unsafe {
            InvalidateRect(self.view, null(), 0);
        }
    }
    pub fn center_hint(&self) {
        let Some(hint) = self.hint else {
            return;
        };
        let cp = self.page.partner(hint.source, false);
        select(self.view, cp, cp);
        center(self.view, cp);
        let Some((a, b)) = self.locator_range() else {
            return;
        };
        if self
            .page
            .figures
            .iter()
            .any(|(pos, _, kind)| *pos == cp && kind != "inline")
        {
            // Center the image itself, not its top edge. Tall images start at
            // the first visible scan line so the title remains easy to find.
            if let (Some(top), Some(bottom)) = (char_y(self.view, a), char_y(self.view, b)) {
                let mut r = RECT::default();
                unsafe {
                    GetClientRect(self.view, &mut r);
                }
                let gap = (r.bottom - (bottom - top)).max(0);
                place_at_y(self.view, a, gap / 2);
            }
        }
    }
    pub fn clear_locator(&mut self) {
        if self.hint.take().is_some() {
            unsafe {
                InvalidateRect(self.view, null(), 0);
            }
        }
    }
    pub fn locator_range(&self) -> Option<(i32, i32)> {
        let source = self.hint?.source;
        if self.mode != Mode::Split {
            return None;
        }
        // The last entry is a sentinel at EOF. Several nested blocks can
        // start together (list items, quotes), so skip empty rendered spans.
        let (end, blocks) = self.page.blocks.split_last()?;
        let i = blocks
            .partition_point(|&(s, _)| s <= source)
            .saturating_sub(1);
        let start = blocks.get(i)?.1;
        let stop = blocks[i + 1..]
            .iter()
            .find(|&&(_, v)| v > start)
            .unwrap_or(end)
            .1;
        (stop > start).then_some((start, stop))
    }
    pub fn locator_bounds(&self) -> Option<RECT> {
        let (start, stop) = self.locator_range()?;
        let mut bounds = RECT::default();
        unsafe {
            GetClientRect(self.view, &mut bounds);
        }
        let y = |cp: i32| char_y(self.view, cp);
        let mut a = y(start)?;
        let mut b = y(stop).unwrap_or(a);
        let line = |cp: i32| {
            let index = send(self.view, WM_USER + 54, 0, cp as isize);
            let first = send(self.view, EM_LINEINDEX, index as usize, 0) as i32;
            let next = send(self.view, EM_LINEINDEX, (index + 1) as usize, 0) as i32;
            let top = y(first.max(0))?;
            let height = send(self.view, EM_GETLINECOUNT, 0, 0);
            let fallback = if height > 1 && index > 0 {
                let previous = send(self.view, EM_LINEINDEX, (index - 1) as usize, 0) as i32;
                (top - y(previous).unwrap_or(top)).clamp(18, 64)
            } else {
                self.prefs.font_size * 2
            };
            Some((
                top,
                if next > first {
                    y(next).unwrap_or(top + fallback)
                } else {
                    top + fallback
                },
            ))
        };
        // For a long paragraph or a large source listing, show the actual
        // clicked line. A diagram occupies one line regardless of its height.
        if b <= a
            || b - a > bounds.bottom * 2 / 3
            || self
                .page
                .code_blocks
                .get(self.page.code_blocks.partition_point(|b| b.0 < start))
                .is_some_and(|b| b.0 < stop)
        {
            let at = self
                .page
                .partner(self.hint?.source, false)
                .clamp(start, stop - 1);
            (a, b) = line(at)?;
        }
        bounds.top = a.max(0);
        bounds.bottom = b.min(bounds.bottom);
        (bounds.bottom > bounds.top && bounds.right > 0).then_some(bounds)
    }
}

impl App {
    pub fn paint_locator(&self, h: HWND, dc: HDC) -> bool {
        let Some(t) = self.active().filter(|t| t.view == h) else {
            return false;
        };
        let Some(r) = t.locator_bounds() else {
            return false;
        };
        let accent = ui::accent(self.prefs.theme);
        let inset = self.s(5);
        let height = r.bottom - r.top;
        unsafe {
            let brush = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, 1, 1);
            if !brush.is_null() && !bitmap.is_null() {
                let old = SelectObject(brush, bitmap);
                SetPixelV(brush, 0, 0, rgb(accent));
                let blend = BLENDFUNCTION {
                    BlendOp: 0,
                    BlendFlags: 0,
                    SourceConstantAlpha: if self.dark { 43 } else { 30 },
                    AlphaFormat: 0,
                };
                GdiAlphaBlend(
                    dc,
                    inset,
                    r.top,
                    (r.right - 2 * inset).max(1),
                    height,
                    brush,
                    0,
                    0,
                    1,
                    1,
                    blend,
                );
                SelectObject(brush, old);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !brush.is_null() {
                DeleteDC(brush);
            }
            let bar = CreateSolidBrush(rgb(accent));
            FillRect(
                dc,
                &RECT {
                    left: inset,
                    right: inset + self.s(3),
                    ..r
                },
                bar,
            );
            DeleteObject(bar);
        }
        true
    }
}
