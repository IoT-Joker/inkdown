//! The source RichEdit remains the single undo buffer. Only exact spans of
//! visible text can write through to Markdown. Synthetic text (bullets,
//! generated table separators, objects...) is never serialized as Markdown.
use super::*;
use editing::{Change, bytes, units};
use markdown::Page;

#[derive(Clone, Copy, Debug, Default)]
pub struct Run {
    pub view: i32,
    pub source: i32,
    pub len: i32,
    pub cell: bool,
}
#[derive(Default)]
pub struct Live {
    pub baseline: String,
    pub warning: bool,
    pub rejected: Option<String>,
    pub changed: bool,
    pub pending: Option<(i32, i32)>,
}
impl Page {
    pub fn precise(&self, cp: i32, from_view: bool) -> i32 {
        let dir = |r: &Run| {
            if from_view {
                (r.view, r.source)
            } else {
                (r.source, r.view)
            }
        };
        let i = self.runs.partition_point(|r| dir(r).0 + r.len < cp);
        if let Some(run) = self.runs.get(i) {
            let (a, b) = dir(run);
            if cp >= a {
                return b + cp - a;
            }
            if !from_view
                && a - cp <= 5
                && self
                    .blocks
                    .iter()
                    .rev()
                    .find(|(s, _)| *s <= a)
                    .is_none_or(|(s, _)| *s <= cp)
            {
                return b;
            }
        }
        self.map(cp, from_view)
    }
    pub fn partner(&self, cp: i32, from_view: bool) -> i32 {
        // A diagram has many source lines and just one object character.
        // Keep the entire fence mapped to that same object on the other side.
        if from_view {
            if let Some(&(_, source, _)) = self.figures.iter().find(|(view, _, _)| *view == cp) {
                return source;
            }
        } else {
            let i = self.blocks.partition_point(|&(s, _)| s <= cp);
            if let Some(&(start, _)) = i.checked_sub(1).and_then(|idx| self.blocks.get(idx))
                && let Some(&(view, _, _)) = self
                    .figures
                    .iter()
                    .find(|(_, s, k)| *s == start && k != "inline")
            {
                return view;
            }
        }
        self.precise(cp, from_view)
    }
    pub fn source_range(&self, sel: (i32, i32)) -> (i32, i32) {
        let mut a = self.precise(sel.0, true);
        if sel.0 < sel.1 {
            let i = self.runs.partition_point(|r| r.view < sel.0);
            if let Some(run) = self.runs.get(i)
                && run.view == sel.0
            {
                a = run.source;
            }
        }
        (a, self.precise(sel.1, true).max(a))
    }
    pub fn view_range(&self, sel: (i32, i32)) -> (i32, i32) {
        let a = self.precise(sel.0, false);
        (a, self.precise(sel.1, false).max(a))
    }
}
fn delta<'a>(before: &str, after: &'a str, caret: i32) -> (i32, i32, &'a str) {
    let mut a = before
        .as_bytes()
        .iter()
        .zip(after.as_bytes())
        .take_while(|(l, r)| l == r)
        .count();
    while !before.is_char_boundary(a) {
        a -= 1;
    }
    let caret = editing::byte_index(after, caret);
    if caret < a && before[caret..].ends_with(&after[caret..]) {
        a = caret;
    }
    let mut b = before.as_bytes()[a..]
        .iter()
        .rev()
        .zip(after.as_bytes()[a..].iter().rev())
        .take_while(|(l, r)| l == r)
        .count();
    while !before.is_char_boundary(before.len() - b) {
        b -= 1;
    }
    let from = units(&before[..a]);
    (
        from,
        from + units(&before[a..before.len() - b]),
        &after[a..after.len() - b],
    )
}
fn projected(page: &Page, source: &str, before: &str, after: &str, caret: i32) -> Option<Change> {
    let (a, b, added) = delta(before, after, caret);
    if added
        .chars()
        .any(|c| matches!(c, '\0' | '\u{7}' | '\u{fffc}'))
    {
        return None;
    }
    if a == 0 && b == units(before) && (source.is_empty() || source == before) {
        return Some(Change::insert(source, 0..source.len(), added.into()));
    }
    if a == b
        && a >= units(before)
        && !before.is_empty()
        && page.runs.last().is_none_or(|r| r.view + r.len < a)
    {
        let prefix = if source.is_empty() || source.ends_with("\n\n") {
            ""
        } else if source.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        return Some(Change::insert(
            source,
            source.len()..source.len(),
            format!("{prefix}{added}"),
        ));
    }
    let mut start = page.runs.partition_point(|r| r.view + r.len < a);
    if a < b && page.runs.get(start).is_some_and(|r| r.view + r.len == a) {
        start += 1;
    }
    let first = page.runs.get(start)?;
    if first.view > a || first.view + first.len < a {
        return None;
    }
    let last = page.runs[start..]
        .iter()
        .find(|r| r.view + r.len >= b && r.view <= b)?;
    if (first.cell || last.cell) && first.view != last.view {
        return None;
    }
    let view = bytes(before, (a, b));
    let from = first.source + (a - first.view);
    let to = last.source + (b - last.view);
    let r = bytes(source, (from, to));
    let original = &source[r.clone()];
    let visible = &before[view];
    if units(original) != to - from {
        return None;
    }
    if original != visible {
        // A rendered paragraph separator occupies one CP. Only collapse a
        // double LF when all remaining characters match, without structure.
        if first.cell || !original.contains("\n\n") || original.replace("\n\n", "\n") != visible {
            return None;
        }
        return Some(Change::insert(source, r, added.replace('\n', "\n\n")));
    }
    let value = if first.cell {
        added.replace('|', "\\|").replace('\n', "<br>")
    } else {
        added.into()
    };
    Some(Change::insert(source, r, value))
}
pub enum Projection {
    Rebuild,
    Patched,
    Rejected,
}
impl Tab {
    pub fn edit_pending(&self) -> bool {
        self.mode == Mode::Live && (self.live.changed || send(self.view, EM_GETMODIFY, 0, 0) != 0)
    }
    pub fn project_view(&mut self) -> Projection {
        if !self.edit_pending() {
            return Projection::Rebuild;
        }
        self.live.changed = false;
        send(self.view, EM_SETMODIFY, 0, 0);
        let after = raw_text(self.view);
        if after == self.live.baseline {
            return Projection::Rebuild;
        }
        let (_, b) = selection(self.view);
        if let Some(c) = projected(&self.page, &self.doc.text, &self.live.baseline, &after, b) {
            c.apply(self.edit);
            if self.page.patch_text(&self.doc.text, &c) {
                self.live.baseline = after;
                self.live.pending = None;
                return Projection::Patched;
            }
            self.live.pending = Some(c.after);
        } else {
            self.live.warning = true;
            let (start, _, added) = delta(&self.live.baseline, &after, b);
            if !added.is_empty() {
                let held = self.live.rejected.get_or_insert_with(String::new);
                if !held.is_empty() {
                    held.push('\n');
                }
                held.push_str(added);
            }
            let pos = self.page.precise(start, true);
            self.live.pending = Some((pos, pos));
            return Projection::Rejected;
        }
        self.invalidate();
        Projection::Rebuild
    }
    pub fn map_live_selection(&mut self) {
        if self.mode != Mode::Live {
            return;
        }
        self.flush();
        if self.live.pending.is_some() {
            self.render();
        }
        let (a, b) = self.page.source_range(selection(self.view));
        select(self.edit, a, b);
    }
    pub fn apply_source_change(&mut self, change: &Change) {
        change.apply(self.edit);
        if self.mode == Mode::Live {
            self.show_source_change();
        } else {
            focus(self.edit);
            self.tick();
        }
    }
    pub fn show_source_change(&mut self) {
        self.flush();
        let sel = selection(self.edit);
        self.live.pending = Some(sel);
        self.render();
        focus(self.view);
        send(self.view, EM_SCROLLCARET, 0, 0);
        self.track();
    }
    pub fn changed_view(&mut self) {
        let live = self.mode == Mode::Live;
        send(self.view, EM_SETREADONLY, usize::from(!live), 0);
        send(self.view, EM_SETMODIFY, 0, 0);
        send(self.view, EM_EMPTYUNDOBUFFER, 0, 0);
        if live {
            self.live.baseline = raw_text(self.view);
            if let Some(pos) = self.live.pending.take() {
                let (a, b) = self.page.view_range(pos);
                select(self.view, a, b);
            }
        } else {
            self.live.baseline.clear();
            self.live.pending = None;
        }
    }
    pub fn check_task(&mut self, cp: i32) -> bool {
        if self.mode == Mode::Read {
            return false;
        }
        let Some(&(_, source, done)) = self
            .page
            .tasks
            .iter()
            .find(|(v, _, _)| cp >= *v && cp < *v + 2)
        else {
            return false;
        };
        self.flush();
        let r = bytes(&self.doc.text, (source, source + 3));
        if !matches!(&self.doc.text[r.clone()], "[x]" | "[X]" | "[ ]") {
            return false;
        }
        let mut change = Change::insert(&self.doc.text, r, if done { "[ ]" } else { "[x]" }.into());
        change.after = (source + 3, source + 3);
        self.apply_source_change(&change);
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_spans_never_save_markup_as_text() {
        let source = "# 标题\n\n**粗体🙂** 和 [网站](https://example.org)";
        let page = markdown::render(source, None, false, 6000);
        let before = "标题\n粗体🙂 和 网站\n";
        let c = projected(&page, source, before, "标题\n新字🙂 和 网站\n", 5).unwrap();
        let mut after = source.to_owned();
        after.replace_range(bytes(source, (c.from, c.to)), &c.value);
        assert_eq!(after, "# 标题\n\n**新字🙂** 和 [网站](https://example.org)");
        assert!(projected(&page, source, before, "标题\n粗体链接\n", 7).is_none());
        assert_eq!(delta("🙂a", "🙃a", 2), (0, 2, "🙃"));
    }
}

#[cfg(test)]
mod native_tests {
    use super::*;
    #[test]
    fn live_text_undo_table_and_lock() {
        with_hidden_parent(|parent| {
            let mut doc = document::Doc::untitled(false);
            doc.text="# 测试标题\n\n**加粗🙂** 还有 [网站](https://example.org)\n\n| 左 | 右 |\n| --- | --- |\n| 甲 | 乙 |\n\n- [ ] 任务\n".into();
            let mut t = Tab::create(parent, doc, Mode::Live);
            let rect = RECT {
                left: 0,
                top: 0,
                right: 1130,
                bottom: 680,
            };
            t.layout(rect, 96, 100, false);
            let raw = raw_text(t.view);
            for r in &t.page.runs {
                let plain = &raw[bytes(&raw, (r.view, r.view + r.len))];
                let md = &t.doc.text[bytes(&t.doc.text, (r.source, r.source + r.len))];
                assert_eq!(plain, md, "{r:?} {raw:?}");
            }
            let cp = units(&raw[..raw.find("加粗").unwrap()]);
            select(t.view, cp, cp + 2);
            send(t.view, EM_REPLACESEL, 1, wide("修改").as_ptr() as isize);
            t.flush();
            t.render();
            assert!(t.doc.text.contains("**修改🙂**"));
            send(t.edit, WM_UNDO, 0, 0);
            t.show_source_change();
            assert!(t.doc.text.contains("**加粗🙂**"));
            let cp = units(&raw[..raw.find('乙').unwrap()]);
            select(t.view, cp, cp + 1);
            send(t.view, EM_REPLACESEL, 1, wide("新的内容").as_ptr() as isize);
            t.flush();
            t.render();
            assert!(t.doc.text.contains("| 甲 | 新的内容 |"), "{}", t.doc.text);
            let task = t.page.tasks[0].0;
            assert!(t.check_task(task));
            assert!(t.doc.text.contains("[x] 任务"));
            t.change_mode(Mode::Read);
            t.layout(rect, 96, 100, false);
            let snapshot = raw_text(t.view);
            send(t.view, WM_CHAR, 65, 0);
            assert_eq!(raw_text(t.view), snapshot);
            assert!(!t.check_task(task));
        });
    }
}

// RichEdit has already painted ordinary typing. For a change confined to a
// plain paragraph we can move the offsets instead of re-streaming the entire
// document (including images) into the very same control.
impl Page {
    fn patch_text(&mut self, source: &str, c: &Change) -> bool {
        if !self.toggles.is_empty() || self.runs.is_empty() {
            return false;
        }
        let index = self.runs.partition_point(|r| r.source + r.len < c.from);
        let Some(&run) = self.runs.get(index) else {
            return false;
        };
        if run.cell || run.source > c.from || run.source + run.len < c.to || run.len == 0 {
            return false;
        }
        let edit = bytes(source, (c.from, c.to));
        let range = bytes(source, (run.source, run.source + run.len));
        if edit.start < range.start || edit.end > range.end {
            return false;
        }
        let text = &source[range.clone()];
        // Skip formatting boundaries, headings, list markers, code and links.
        if !source[..range.start].ends_with('\n') && range.start != 0
            || range.end != source.len() && !source[range.end..].starts_with('\n')
            || self
                .code_blocks
                .iter()
                .any(|(a, b, _)| *a <= run.view && run.view <= *b)
            || self.outline.iter().any(|h| h.view == run.view)
            || c.value.is_empty() && edit == range
        {
            return false;
        }
        let safe = |s: &str| {
            !s.chars()
                .any(|v| v.is_control() || v.is_ascii_punctuation())
        };
        if !safe(text)
            || !safe(&c.value)
            || text.starts_with(' ')
            || text.ends_with(' ')
            || c.from == run.source && (c.value.starts_with(' ') || c.value.is_empty())
            || c.to == run.source + run.len && (c.value.ends_with(' ') || c.value.is_empty())
        {
            return false;
        }
        let d = units(&c.value) - (c.to - c.from);
        let byte_delta = c.value.len() as isize - edit.len() as isize;
        for element in &mut self.elements {
            if element.source.start > range.start {
                element.source.start = element.source.start.saturating_add_signed(byte_delta);
                element.source.end = element.source.end.saturating_add_signed(byte_delta);
                element.view.start += d;
                element.view.end += d;
            }
        }
        if d == 0 {
            return true;
        }
        self.runs[index].len += d;
        for r in &mut self.runs[index + 1..] {
            r.view += d;
            r.source += d;
        }
        for h in &mut self.outline {
            if h.source > run.source {
                h.view += d;
                h.source += d;
            }
        }
        for (s, v) in &mut self.blocks {
            if *s > run.source {
                *v += d;
                *s += d;
            }
        }
        for (a, b, _) in self.links.iter_mut().chain(self.code_blocks.iter_mut()) {
            if *a > run.view {
                *a += d;
                *b += d;
            }
        }
        for (v, s, _) in &mut self.figures {
            if *s > run.source {
                *v += d;
                *s += d;
            }
        }
        for (a, b, s) in &mut self.cells {
            if *s > run.source {
                *a += d;
                *b += d;
                *s += d;
            }
        }
        for (v, s, _) in &mut self.tasks {
            if *s > run.source {
                *v += d;
                *s += d;
            }
        }
        for (_, s) in &mut self.destinations {
            if *s > run.source {
                *s += d;
            }
        }
        true
    }
}

#[cfg(test)]
mod incremental_tests {
    use super::*;
    #[test]
    fn patch_matches_fresh_page_and_undo() {
        with_hidden_parent(|parent| {
            let mut doc = document::Doc::untitled(false);
            doc.text="# 章一\n\n普通段落🙂\n\n# 章二\n\n- [ ] 内容\n\n[示例](#章一)\n\n~~~rust\nfn main(){}\n~~~".into();
            let original = doc.text.clone();
            let mut t = Tab::create(parent, doc, Mode::Live);
            t.layout(
                RECT {
                    left: 0,
                    top: 0,
                    right: 1024,
                    bottom: 710,
                },
                96,
                100,
                false,
            );
            let rev = t.render_revision;
            for word in ["追加", "🙂", "中文"] {
                let cursor = t.page.runs[1].view + t.page.runs[1].len;
                select(t.view, cursor, cursor);
                send(t.view, EM_REPLACESEL, 1, wide(word).as_ptr() as isize);
                t.tick();
                t.flush();
                t.tick();
                assert_eq!(t.render_revision, rev);
                assert_eq!(t.live.baseline, raw_text(t.view));
                assert!(t.doc.text.contains(word));
                let fresh = markdown::render_tab(&t, 6000);
                assert_eq!(t.page.blocks, fresh.blocks);
                assert_eq!(t.page.links, fresh.links);
                assert_eq!(t.page.tasks, fresh.tasks);
                assert_eq!(t.page.code_blocks, fresh.code_blocks);
                assert_eq!(t.page.outline[1].source, fresh.outline[1].source);
                assert_eq!(t.page.outline[1].view, fresh.outline[1].view);
            }
            for _ in 0..3 {
                send(t.edit, WM_UNDO, 0, 0);
            }
            t.show_source_change();
            assert_eq!(original, t.doc.text);
        });
    }
    #[test]
    fn heading_replacement_keeps_markup() {
        let text = "# 短标题";
        let page = markdown::render(text, None, false, 6000);
        let c = projected(&page, text, "短标题", "新", 1).unwrap();
        assert_eq!(c.from, 2);
        assert_eq!(c.to, 5);
    }
}
