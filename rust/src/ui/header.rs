use super::*;

impl App {
    pub(super) fn draw_header(&mut self, b: &mut Canvas, side: i32, w: i32) {
        let dpi = self.dpi;
        let s = |v| v * dpi / 96;
        let (line, ink, sub) = (b.c.line, b.c.ink, b.c.sub);
        let has_doc = !self.tabs.is_empty();
        let span = if !has_doc && side == 0 {
            0
        } else if side > 0 {
            side
        } else {
            s(98)
        };
        let top = s(TAB_HEIGHT);
        b.fill(rect(0, 0, w, top), b.c.bar);
        b.fill(rect(0, top - 1, w, 1), line);
        if span > 0 {
            if side > 0 {
                b.icon(rect(s(12), 0, s(29), top), I::Logo, 28, 0);
                b.label(
                    rect(s(47), 0, side - s(131), top),
                    "Inkdown",
                    4,
                    ink,
                    DT_LEFT,
                );
            }
            b.tool(rect(span - s(80), s(7), s(34), s(32)), Open, I::Open, false);
            b.tool(
                rect(span - s(43), s(7), s(34), s(32)),
                Side,
                I::Panel,
                false,
            );
            b.fill(rect(span - 1, 0, 1, top), line);
        }
        b.tool(
            rect(w - s(90), s(7), s(32), s(32)),
            Settings,
            I::Settings,
            false,
        );
        let theme = rect(w - s(54), s(7), s(46), s(32));
        let tint = b.feedback(theme, Theme, self.picker.open);
        b.icon(
            RECT {
                right: theme.right - s(14),
                ..theme
            },
            if self.dark { I::Sun } else { I::Moon },
            17,
            tint,
        );
        b.icon(
            RECT {
                left: theme.left + s(27),
                right: theme.right - s(4),
                ..theme
            },
            I::Down,
            12,
            tint,
        );
        if !has_doc {
            if !self.history.restore.is_empty() {
                b.control(
                    rect(w - s(238), s(7), s(140), s(32)),
                    Restore,
                    None,
                    self.prefs.tr("恢复其余标签页", "Restore tabs"),
                    true,
                );
            } else if span == 0 {
                b.label(
                    rect(s(22), 0, w - s(128), top),
                    self.prefs.tr("开始", "Start"),
                    3,
                    ink,
                    DT_LEFT,
                );
            }
            return;
        }

        let start = span + s(7);
        let end = w - s(177);
        self.draw_tabs(b, start, end);
        b.fill(rect(end, s(14), 1, s(18)), line);
        let t = &self.tabs[self.current];
        b.tool(
            rect(w - s(164), s(7), s(32), s(32)),
            Save,
            I::Save,
            t.dirty(),
        );
        b.tool(
            rect(w - s(127), s(7), s(32), s(32)),
            Search,
            I::Search,
            self.finding,
        );
        b.fill(rect(side, s(HEADER) - 1, w - side, 1), line);

        let tr = |cn, en| self.prefs.tr(cn, en);
        let width = w - side;
        let english = self.prefs.english;
        let use_icons = width >= s(if english { 680 } else { 618 });
        let mode = |cn, en| if english { en } else { cn };
        let data = [
            (Mode::Read, I::Book, tr("阅读", "Read"), mode(58, 61)),
            (Mode::Live, I::Pen, tr("编辑", "Edit"), mode(58, 55)),
            (
                Mode::Split,
                I::Split,
                tr("源码预览", "Source Preview"),
                mode(84, 124),
            ),
            (Mode::Source, I::Source, tr("源码", "Source"), mode(58, 73)),
        ];
        let y = s(TAB_HEIGHT + 7);
        let height = s(32);
        let mut right = w - s(14);
        // The mode targets stay fixed when switching between reading and editing.
        {
            let bw = s(if use_icons {
                mode(78, 101)
            } else {
                mode(56, 81)
            });
            b.control(
                rect(right - bw, y, bw, height),
                Dual,
                use_icons.then_some(I::Spread),
                tr("双页", "Two pages"),
                t.mode == Mode::Read && self.dual,
            );
            right -= bw + s(10);
            b.fill(rect(right, y + s(7), 1, s(18)), line);
            right -= s(10);
        }
        for (m, icon, label, n) in data.into_iter().rev() {
            let bw = s(n + if use_icons {
                20
            } else if english && width < s(590) {
                -4
            } else {
                0
            });
            right -= bw;
            b.control(
                rect(right, y, bw, height),
                Switch(m),
                use_icons.then_some(icon),
                label,
                t.mode == m,
            );
            right -= s(3);
        }
        let mut x = side + s(12);
        for (action, glyph, enabled) in [
            (Back, I::Left, self.back_enabled()),
            (Forward, I::Right, self.forward_enabled()),
        ] {
            let area = rect(x, y, s(30), height);
            if enabled {
                b.tool(area, action, glyph, false);
            } else {
                b.icon(area, glyph, 17, mix(sub, b.c.bg, 58));
            }
            x += s(31);
        }
        // Follow RichEdit's actual section, including repeated heading names.
        let available = right - x - s(25);
        if let Some(hd) = t.chapter.and_then(|i| t.page.outline.get(i)) {
            if available < s(76) {
                if right - x >= s(31) {
                    b.tool(rect(x, y, s(30), height), RevealChapter, I::Outline, false);
                }
                return;
            }
            b.fill(rect(x + s(6), y + s(8), 1, s(16)), line);
            x += s(14);
            let width = (b.measure(&hd.title, 6) + s(36)).min(available);
            let r = rect(x, y, width, height);
            let tint = b.feedback(r, RevealChapter, false);
            b.icon(
                RECT {
                    right: r.left + s(26),
                    ..r
                },
                I::Outline,
                14,
                tint,
            );
            b.label(
                RECT {
                    left: r.left + s(28),
                    right: r.right - s(6),
                    ..r
                },
                &hd.title,
                6,
                tint,
                DT_LEFT,
            );
        }
    }

    fn draw_tabs(&mut self, b: &mut Canvas, start: i32, end: i32) {
        let dpi = self.dpi;
        let s = |v| v * dpi / 96;
        let pending = self.history.restore.len();
        let more = pending > 0 && self.history.allowance == 0;
        let mut right = end - s(8);
        if self.tabs.len() > 1 {
            right -= s(34);
            b.tool(rect(right, s(7), s(32), s(32)), Switcher, I::Down, false);
        }
        if more {
            let wide = right - start > s(515);
            let title = if wide {
                if self.prefs.english {
                    format!("Restore {pending} tabs")
                } else {
                    format!("继续恢复 {pending} 项")
                }
            } else {
                format!("+{pending}")
            };
            right -= s(if wide { 134 } else { 63 });
            b.control(
                rect(
                    right,
                    s(7),
                    b.measure(&title, 6).min(s(if wide { 108 } else { 39 })) + s(18),
                    s(32),
                ),
                Restore,
                None,
                &title,
                true,
            );
        }
        let room = (right - start - s(44)).max(s(80));
        let capacity = (room / s(144)).max(1) as usize;
        self.tab_start = self
            .tab_start
            .min(self.tabs.len().saturating_sub(capacity))
            .min(self.current);
        if self.current >= self.tab_start + capacity {
            self.tab_start = self.current + 1 - capacity;
        }
        let tw = (room / self.tabs.len().min(capacity) as i32).min(s(244));
        let mut x = start;
        for (i, t) in self
            .tabs
            .iter()
            .enumerate()
            .skip(self.tab_start)
            .take(capacity)
        {
            let name = t.doc.display_name(self.prefs.english);
            let width = (b.measure(&name, 6) + s(72)).max(s(142)).min(tw);
            let active = i == self.current;
            let hot = matches!(self.hover,Some(Tab(k)|Close(k)) if k==i);
            let r = rect(x, s(6), width, s(TAB_HEIGHT) - s(6));
            b.hits.push((r, Tab(i)));
            if active {
                b.round(r, b.c.line, 8);
                b.round(inset(r, 1), b.c.bg, 7);
                b.fill(rect(x + 1, r.bottom - s(10), width - 2, s(10)), b.c.bg);
            } else if hot {
                b.round(inset(r, s(3)), b.c.hot, 6);
            }
            let symbol = rect(x + s(7), r.top, s(24), r.bottom - r.top);
            let color = if active { b.c.accent } else { b.c.sub };
            if t.dirty() {
                b.round(rect(x + s(15), r.top + s(16), s(8), s(8)), b.c.accent, 4);
            } else {
                b.icon(symbol, I::Document, 16, color);
            }
            let close = rect(r.right - s(29), r.top + s(8), s(24), s(24));
            b.label(
                RECT {
                    left: x + s(35),
                    right: close.left - s(2),
                    ..r
                },
                &name,
                6,
                if active || hot { b.c.ink } else { b.c.sub },
                DT_LEFT,
            );
            if active || hot {
                b.tool(close, Close(i), I::Close, false);
            } else {
                b.hits.push((close, Close(i)));
                b.icon(close, I::Close, 13, mix(b.c.sub, b.c.bar, 25));
            }
            if let Some(DropSite::Tab(j, after)) = self.drag.as_ref().and_then(|d| d.mark)
                && i == j
            {
                b.fill(
                    rect(if after { r.right - s(3) } else { x }, s(9), s(3), s(33)),
                    b.c.accent,
                );
            }
            x += width;
        }
        b.tool(rect(x + s(5), s(8), s(32), s(32)), New, I::Add, false);
    }
}
