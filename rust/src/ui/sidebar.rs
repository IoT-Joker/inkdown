use super::*;
impl App {
    pub(super) fn draw_browser(&self, b: &mut Canvas, w: i32, h: i32) {
        use workspace::{Pane, Task};
        if w <= 0 {
            return;
        }
        let s = |v| self.s(v);
        let tr = |a, c| self.prefs.tr(a, c);
        let (ink, sub, line, accent) = (b.c.ink, b.c.sub, b.c.line, b.c.accent);
        let pane = self.browser.pane;
        let q = self.browser.query().trim();
        let filter = unsafe { GetFocus() } == self.browser.input;
        let top = s(TAB_HEIGHT);
        let height = h - top - s(if self.tabs.is_empty() { 0 } else { FOOTER });
        b.fill(rect(0, top, w, height), b.c.bar);
        b.fill(rect(w - 1, top, 1, height), line);
        let bw = (w - s(20)) / 3;
        for (i, kind, glyph, label) in [
            (0, Pane::Files, I::Folder, tr("文件", "Files")),
            (1, Pane::Outline, I::Outline, tr("大纲", "Outline")),
            (2, Pane::Search, I::Search, tr("搜索", "Find")),
        ] {
            let r = rect(s(10) + bw * i, s(TAB_HEIGHT + 7), bw - s(1), s(32));
            let a = Browse(Task::Pane(kind));
            let active = pane == kind;
            let color = b.feedback(r, a, false);
            let icon = if w >= s(if self.prefs.english { 251 } else { 224 }) {
                Some(glyph)
            } else {
                None
            };
            b.caption(r, icon, label, active, if active { accent } else { color });
            if active {
                b.round(
                    rect(r.left + s(8), s(HEADER) - s(3), bw - s(17), s(2)),
                    accent,
                    1,
                );
            }
        }
        if pane == Pane::Outline || self.browser.root.is_some() {
            b.field(self.filter_box(w), self.browser.input, I::Search);
        }
        let count;
        let first;
        let rows = self.rows();
        let draw_row = |b: &mut Canvas, row: usize, a: Action, active: bool, candidate: bool| {
            let y = s(TREE_TOP + row as i32 * self.row_height());
            let r = rect(s(9), y, w - s(18), s(self.row_height() - 2));
            b.feedback(r, a, active);
            if filter && candidate {
                b.round(r, accent, 6);
                b.round(inset(r, 1), if active { b.c.active } else { b.c.bg }, 5);
            }
            y
        };
        if pane == Pane::Outline {
            let Some(t) = self.active() else {
                return;
            };
            count = t.outline.rows.len();
            first = t.outline.first;
            let caption = if q.is_empty() {
                let n = t.page.outline.len();
                let name = tr("标题", "Headings");
                if let Some(idx) = t.chapter.filter(|i| *i < n) {
                    format!("{name}   {} / {n}", idx + 1)
                } else {
                    format!("{name}   {n}")
                }
            } else if self.prefs.english {
                format!("{count} results")
            } else {
                format!("{count} 项结果")
            };
            b.label(
                rect(s(17), s(TREE_TOOLS), w - s(93), s(28)),
                &caption,
                0,
                sub,
                DT_LEFT,
            );
            if q.is_empty() {
                for (offset, expand, glyph) in [(73, false, I::Collapse), (41, true, I::Expand)] {
                    let r = rect(w - s(offset), s(TREE_TOOLS), s(30), s(28));
                    if t.page.outline.is_empty() {
                        b.icon(r, glyph, 17, line);
                    } else {
                        b.tool(r, Browse(Task::Expand(expand)), glyph, false);
                    }
                }
            } else {
                b.icon(rect(w - s(91), s(TREE_TOOLS), s(17), s(28)), I::Up, 13, sub);
                b.icon(
                    rect(w - s(76), s(TREE_TOOLS), s(17), s(28)),
                    I::Down,
                    13,
                    sub,
                );
                b.label(
                    rect(w - s(56), s(TREE_TOOLS), s(40), s(28)),
                    "Enter",
                    0,
                    sub,
                    DT_CENTER,
                );
            }
            for (row, &idx) in t.outline.rows.iter().skip(first).take(rows).enumerate() {
                let Some(hd) = t.page.outline.get(idx) else {
                    continue;
                };
                let folded = t.outline.folded.contains(&hd.anchor);
                let active = t.chapter == Some(idx)
                    || (folded
                        && q.is_empty()
                        && t.chapter.is_some_and(|c| {
                            c > idx && t.outline.rows.get(first + row + 1).is_none_or(|n| c < *n)
                        }));
                let y = draw_row(
                    b,
                    row,
                    Goto(idx),
                    active,
                    first + row == t.outline.candidate,
                );
                if !q.is_empty() {
                    b.label(
                        rect(s(18), y + s(2), w - s(32), s(23)),
                        &hd.title,
                        2,
                        if active { accent } else { ink },
                        DT_LEFT,
                    );
                    let context = t
                        .outline
                        .contexts
                        .get(row + first)
                        .map(String::as_str)
                        .unwrap_or_default();
                    b.label(
                        rect(s(18), y + s(24), w - s(32), s(19)),
                        if context.is_empty() {
                            tr("顶层章节", "Top level")
                        } else {
                            context
                        },
                        0,
                        sub,
                        DT_LEFT | DT_PATH_ELLIPSIS,
                    );
                    continue;
                }
                let x = s(14 + 14 * (hd.level as i32 - 1));
                if !active && self.hover != Some(Goto(idx)) {
                    for depth in 1..hd.level {
                        let x = s(23 + 14 * (depth as i32 - 1));
                        b.fill(rect(x, y, 1, s(self.row_height())), line);
                    }
                }
                if t.outline.expanded[idx] {
                    let r = rect(x, y, s(20), s(30));
                    let fold = Browse(Task::Fold(idx));
                    b.hits.push((r, fold));
                    let hot = self.hover == Some(fold);
                    if hot {
                        b.round(rect(x, y + s(5), s(20), s(20)), b.c.bg, 4);
                    }
                    b.icon(
                        r,
                        if folded { I::Right } else { I::Down },
                        13,
                        if active || hot { accent } else { sub },
                    );
                }
                let x = x + s(23);
                b.label(
                    rect(x, y, w - x - s(16), s(30)),
                    &hd.title,
                    if hd.level == 1 {
                        2
                    } else if active {
                        3
                    } else {
                        6
                    },
                    if active {
                        accent
                    } else if hd.level > 2 {
                        sub
                    } else {
                        ink
                    },
                    DT_LEFT,
                );
            }
        } else {
            let Some(root) = &self.browser.root else {
                b.control(
                    rect(s(14), s(128), w - s(28), s(38)),
                    Browse(Task::Folder),
                    Some(I::Folder),
                    tr("打开文件夹", "Open folder"),
                    true,
                );
                b.control(
                    rect(s(14), s(172), w - s(28), s(38)),
                    Open,
                    Some(I::Open),
                    tr("打开文件", "Open file"),
                    false,
                );
                return;
            };
            b.tool(
                rect(s(8), s(TREE_TOOLS), s(29), s(29)),
                Browse(Task::Folder),
                I::Folder,
                false,
            );
            b.tool(
                rect(w - s(72), s(TREE_TOOLS), s(29), s(29)),
                Browse(Task::Add),
                I::Add,
                false,
            );
            b.tool(
                rect(w - s(40), s(TREE_TOOLS), s(29), s(29)),
                Browse(Task::Refresh),
                I::Refresh,
                false,
            );
            let hint = self.drag.as_ref().and_then(|d| d.mark);
            let root_region = rect(s(39), s(TREE_TOOLS), w - s(112), s(29));
            if hint == Some(DropSite::Root) {
                b.round(root_region, b.c.active, 5);
                b.label(
                    root_region,
                    tr("移入根目录", "Move to root"),
                    2,
                    accent,
                    DT_CENTER,
                );
            } else {
                b.label(
                    rect(s(40), s(TREE_TOOLS), w - s(116), s(29)),
                    &format!("{}   {}", workspace::name(root), self.browser.status),
                    0,
                    sub,
                    DT_LEFT,
                );
            }
            count = self.browser.entries.len();
            first = self.browser.first;
            for (row, (i, entry)) in self
                .browser
                .entries
                .iter()
                .enumerate()
                .skip(first)
                .take(rows)
                .enumerate()
            {
                let active = (pane != Pane::Search || self.browser.selected == Some(i))
                    && self.active().and_then(|t| t.doc.path.as_ref()) == Some(&entry.path);
                let y = draw_row(
                    b,
                    row,
                    Browse(Task::Entry(i)),
                    active,
                    i == self.browser.candidate,
                );
                if let Some(hit) = &entry.target {
                    let number = format!("L{}", hit.line + 1);
                    b.label(
                        rect(s(16), y + s(1), w - s(84), s(21)),
                        &entry.label,
                        0,
                        sub,
                        DT_LEFT,
                    );
                    b.label(
                        rect(w - s(66), y + s(1), s(48), s(21)),
                        &number,
                        0,
                        sub,
                        DT_RIGHT,
                    );
                    let mut left = s(16);
                    for (word, style, color) in [
                        (&hit.before, 6, ink),
                        (&hit.matched, 2, accent),
                        (&hit.after, 6, ink),
                    ] {
                        if word.is_empty() {
                            continue;
                        }
                        let natural = b.measure(word, style) + s(1);
                        let width = (w - left - s(17)).min(natural);
                        if width <= 0 {
                            break;
                        }
                        b.label(
                            rect(left, y + s(20), width, s(24)),
                            word,
                            style,
                            color,
                            DT_LEFT,
                        );
                        if width < natural {
                            break;
                        }
                        left += width;
                    }
                    continue;
                }
                let x = s(15 + entry.depth.min(7) * 12);
                if hint == Some(DropSite::Inside(i)) {
                    b.round(rect(s(7), y, w - s(14), s(29)), b.c.active, 6);
                    b.fill(rect(s(7), y + s(4), s(3), s(21)), accent);
                }
                if let Some(DropSite::Sibling(j, after)) = hint
                    && i == j
                {
                    let top = if after { y + s(27) } else { y };
                    b.fill(rect(x, top, w - x - s(12), s(2)), accent);
                    b.round(rect(x - s(2), top - s(2), s(6), s(6)), accent, 3);
                }
                let icon = if !entry.folder {
                    I::Document
                } else if self.browser.opened.contains(&entry.path) {
                    I::Open
                } else {
                    I::Folder
                };
                b.icon(
                    rect(x, y, s(24), s(30)),
                    icon,
                    16,
                    if entry.folder || active { accent } else { sub },
                );
                b.label(
                    rect(x + s(27), y, w - x - s(39), s(29)),
                    &entry.label,
                    6,
                    if active { accent } else { ink },
                    DT_LEFT,
                );
            }
        }
        if count == 0 {
            let label = if pane != Pane::Outline && self.browser.status == "…" {
                tr("正在读取…", "Loading…")
            } else if pane == Pane::Search && q.is_empty() {
                tr("输入关键字搜索文档内容", "Search file contents")
            } else if !q.is_empty() {
                tr("没有匹配项", "No matches")
            } else if pane == Pane::Outline {
                tr("暂无章节标题", "No headings")
            } else {
                tr("没有 Markdown 文档", "No Markdown files")
            };
            b.label(
                rect(s(15), s(TREE_TOP + 7), w - s(30), s(29)),
                label,
                6,
                sub,
                DT_LEFT,
            );
        }
        if count > rows {
            let height = (height + top - s(TREE_TOP + 8)).max(s(16));
            let part = (height * rows as i32 / count as i32).max(s(16));
            b.round(
                rect(
                    w - s(5),
                    s(TREE_TOP) + (height - part) * first as i32 / (count - rows) as i32,
                    s(3),
                    part,
                ),
                line,
                2,
            );
        }
    }
}
