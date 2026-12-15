use super::*;
use crate::editing::{Change, units};
use regex::{Regex, RegexBuilder};
use std::ops::Range;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub case_sensitive: bool,
    pub whole: bool,
    pub regexp: bool,
}
impl Options {
    pub fn regex(self, needle: &str) -> Result<Regex, regex::Error> {
        let mut expr = if self.regexp {
            needle.to_string()
        } else {
            regex::escape(needle)
        };
        if self.whole {
            expr = format!(r"\b(?:{expr})\b");
        }
        RegexBuilder::new(&expr)
            .case_insensitive(!self.case_sensitive)
            .multi_line(true)
            .size_limit(2 << 20)
            .dfa_size_limit(2 << 20)
            .build()
    }
}

#[derive(Clone, Debug)]
struct Found {
    bytes: Range<usize>,
    cp: (i32, i32),
}
fn matches<'a>(text: &'a str, rx: &'a Regex) -> impl Iterator<Item = Found> + 'a {
    let mut start = 0;
    let mut cp = 0;
    rx.find_iter(text)
        .filter(|m| !m.is_empty())
        .take(100001)
        .map(move |m| {
            cp += units(&text[start..m.start()]);
            let a = cp;
            cp += units(m.as_str());
            start = m.end();
            Found {
                bytes: m.range(),
                cp: (a, cp),
            }
        })
}

// Only the first RESULT_LIMIT matches are listed. Map their source positions
// in one forward pass, without an entry for every newline in the document.
// Rendered matches can project onto repeated or out-of-order source positions.
const RESULT_LIMIT: usize = 1500;

fn line_columns(source: &str, positions: impl Iterator<Item = i32>) -> Vec<(usize, i32)> {
    let mut requests: Vec<_> = positions.take(RESULT_LIMIT).enumerate().collect();
    requests.sort_unstable_by_key(|&(_, cp)| cp);
    let mut result = vec![(0, 0); requests.len()];
    let (mut line, mut start, mut offset) = (1, 0, 0);
    let mut chars = source.chars();
    for (i, cp) in requests {
        while offset < cp {
            let Some(c) = chars.next() else { break };
            offset += c.len_utf16() as i32;
            if c == '\n' {
                line += 1;
                start = offset;
            }
        }
        result[i] = (line, cp - start + 1);
    }
    result
}

pub struct Record {
    query: String,
    replace: String,
    replacing: bool,
    opts: Options,
    summary: String,
}
#[derive(Default)]
pub struct Search {
    pub opts: Options,
    pub replace: HWND,
    pub replacing: bool,
    pub summary: String,
    pub stale: Option<Instant>,
    source: HWND,
    snapshot: String,
    query: String,
    matches: Vec<Found>,
    current: Option<usize>,
    previous: Options,
    version: (u64, u64),
    pub resuming: bool,
}
impl Search {
    pub fn new(replace: HWND) -> Self {
        Self {
            replace,
            ..Self::default()
        }
    }
    pub fn invalidate(&mut self) {
        self.resuming = false;
        self.stale = Some(Instant::now());
    }
    pub fn document_changed(&mut self) {
        // Editing a match must never let a delayed scan move the caret
        // while the next input (especially an IME composition) is underway.
        self.stale = None;
        self.resuming = false;
        self.source = null_mut();
        self.snapshot = String::new();
        self.matches = Vec::new();
        self.summary.clear();
        self.current = None;
    }
    pub fn ready(&self) -> bool {
        self.stale.is_some_and(|t| t.elapsed().as_millis() >= 120)
    }
    fn show(&mut self, i: usize) {
        let Some(m) = self.matches.get(i) else {
            return;
        };
        self.current = Some(i);
        self.summary = if self.matches.len() > 100000 {
            format!("{} / 100k+", i + 1)
        } else {
            format!("{} / {}", i + 1, self.matches.len())
        };
        select(self.source, m.cp.0, m.cp.1);
        send(self.source, EM_SCROLLCARET, 0, 0);
    }
    fn scan(&mut self, h: HWND, q: String, direction: i32, en: bool) {
        let restore = std::mem::take(&mut self.resuming);
        let sel = selection(h);
        let mut start = sel.0;
        let reload = self.source != h;
        let refresh =
            self.stale.take().is_some() || reload || self.query != q || self.opts != self.previous;
        if refresh {
            self.source = h;
            self.current = None;
            self.query = q;
            self.previous = self.opts;
            self.matches.clear();
            if reload || self.query.is_empty() {
                self.snapshot = String::new();
            }
            if self.query.is_empty() {
                self.summary.clear();
                return;
            }
            let Ok(regex) = self.opts.regex(&self.query) else {
                self.summary = if en {
                    "Invalid regex"
                } else {
                    "表达式无效"
                }
                .into();
                return;
            };
            // Editing the query or toggling options invalidates only matches.
            // The caller invalidates the source on pending edits and revisions.
            if self.snapshot.is_empty() {
                self.snapshot = raw_text(h);
            }
            self.matches.extend(matches(&self.snapshot, &regex));
            if self.matches.is_empty() {
                self.summary = if en { "No matches" } else { "无结果" }.into();
                return;
            }
        }
        let n = self.matches.len();
        if n == 0 {
            return;
        }
        if restore || refresh && direction != 0 {
            let i = self.matches.partition_point(|m| m.cp.0 < sel.0);
            if self.matches.get(i).is_some_and(|m| m.cp == sel) {
                self.current = Some(i);
            }
            if restore && direction == 0 {
                self.summary = format!("{} / {n}", self.current.map_or(0, |m| m + 1));
                return;
            }
        }
        let i = if let Some(i) = self.current.filter(|i| self.matches[*i].cp == sel) {
            (i as i32 + direction).rem_euclid(n as i32) as usize
        } else if direction < 0 {
            (self.matches.partition_point(|m| m.cp.0 < start) + n - 1) % n
        } else {
            if !refresh && direction > 0 {
                start = sel.1;
            }
            self.matches.partition_point(|m| m.cp.0 < start) % n
        };
        self.show(i);
    }

    fn replacement(&self, all: bool, value: &str) -> Option<(Change, usize)> {
        let rx = self.opts.regex(&self.query).ok()?;
        let editable = if all {
            0..self.snapshot.len()
        } else {
            let cur = self.matches.get(self.current?)?;
            if cur.cp != selection(self.source) {
                return None;
            }
            cur.bytes.clone()
        };
        let mut output = String::new();
        let mut next = editable.start;
        let mut n = 0;
        for caps in rx.captures_iter(&self.snapshot) {
            let m = caps.get(0)?;
            if m.is_empty() || m.start() < editable.start {
                continue;
            }
            if m.end() > editable.end {
                break;
            }
            output.push_str(&self.snapshot[next..m.start()]);
            if self.opts.regexp {
                caps.expand(value, &mut output);
            } else {
                output.push_str(value);
            }
            n += 1;
            next = m.end();
            if output.len() > document::MAX_FILE_BYTES {
                return None;
            }
        }
        if n == 0 {
            return None;
        }
        output.push_str(&self.snapshot[next..editable.end]);
        if self.snapshot.len() - editable.len() + output.len() > document::MAX_FILE_BYTES {
            return None;
        }
        let mut change = Change::insert(&self.snapshot, editable, output);
        if all {
            change.after = (0, 0);
        }
        Some((change, n))
    }

    fn results(&mut self, owner: HWND, en: bool, view: Option<&Tab>) {
        if self.matches.is_empty() {
            return;
        }
        let f = form::Form::new(owner, if en { "Matches" } else { "查找结果" }, 620, 422);
        f.list(10, [15, 15, 590, 336]);
        let source = view.map_or(self.snapshot.as_str(), |t| t.doc.text.as_str());
        let locations = line_columns(
            source,
            self.matches
                .iter()
                .map(|m| view.map_or(m.cp.0, |t| t.page.precise(m.cp.0, true))),
        );
        f.populate(
            10,
            self.matches
                .iter()
                .zip(locations)
                .map(|(m, (line, column))| {
                    let last = m.bytes.start;
                    let start = self.snapshot[..last]
                        .char_indices()
                        .rev()
                        .take(32)
                        .take_while(|(_, c)| *c != '\n')
                        .last()
                        .map(|(i, _)| i)
                        .unwrap_or(last);
                    let part = self.snapshot[start..]
                        .chars()
                        .take_while(|c| *c != '\n')
                        .take(100)
                        .collect::<String>();
                    format!("  {line}:{column}    {part}")
                }),
            self.current.unwrap_or(0).min(RESULT_LIMIT - 1),
        );
        f.button(
            IDCANCEL,
            if en { "Cancel" } else { "取消" },
            [383, 370, 103, 34],
        );
        f.button(IDOK, if en { "Go to" } else { "跳转" }, [503, 370, 103, 34]);
        f.run(10, |e| {
            if matches!(
                e,
                form::Event::Command(IDOK, _) | form::Event::Command(10, LBN_DBLCLK)
            ) && let Some(i) = f.selected(10)
            {
                self.show(i);
                return true;
            }
            false
        });
    }
}
impl App {
    pub fn repaint_matches(&self) {
        if let Some(t) = self.active() {
            unsafe {
                InvalidateRect(t.active(), null(), 0);
                if let Some(s) = &t.spread {
                    InvalidateRect(s.right, null(), 0);
                }
            }
        }
    }
    fn has_matches(&self, h: HWND) -> bool {
        self.finding
            && self.lookup.stale.is_none()
            && !self.lookup.matches.is_empty()
            && self.active().is_some_and(|t| {
                self.lookup.source == t.active()
                    && (t.active() == h || t.spread.as_ref().is_some_and(|s| s.right == h))
            })
    }
    /// Paint only the visible part of matches. No character formatting changes:
    /// search must not touch undo, IME, source text or the clipboard.
    pub fn paint_matches(&self, h: HWND, dc: HDC) -> usize {
        if !self.has_matches(h) {
            return 0;
        }
        let mut area = RECT::default();
        unsafe {
            GetClientRect(h, &mut area);
        }
        let start = top(h);
        let matches = &self.lookup.matches;
        let first = matches.partition_point(|m| m.cp.1 <= start);
        if first == matches.len() {
            return 0;
        }
        let selected = selection(h);
        let source = self.active().is_some_and(|t| t.edit == h);
        let size = if source {
            self.prefs.code_size
        } else {
            self.prefs.font_size
        };
        let height = (self.s(size * 13 / 10) * self.zoom / 100).max(2);
        let locate = |cp: i32| {
            let mut p = POINT::default();
            let ok = send(
                h,
                WM_USER + 38,
                (&mut p as *mut POINT) as usize,
                cp as isize,
            );
            (ok != -1).then_some(p)
        };
        let mut boxes = Vec::new();
        'outer: for m in matches.iter().skip(first).take(1800) {
            if selected == m.cp {
                continue;
            }
            let mut cp = m.cp.0.max(start);
            while cp < m.cp.1 {
                let Some(a) = locate(cp) else {
                    break;
                };
                if a.y >= area.bottom || boxes.len() >= 1800 {
                    break 'outer;
                }
                let line = send(h, WM_USER + 54, 0, cp as isize);
                let next = send(h, EM_LINEINDEX, (line + 1) as usize, 0) as i32;
                let end = if next > cp { next.min(m.cp.1) } else { m.cp.1 };
                let Some(b) = locate(end) else {
                    break;
                };
                let right = if b.y > a.y + height / 2 || b.x <= a.x {
                    locate(end - 1).map_or(a.x, |last| last.x) + height / 2
                } else {
                    b.x
                };
                let left = a.x.max(0);
                let right = right.min(area.right);
                if right > left && a.y + height > 0 {
                    let pad = if source {
                        0
                    } else {
                        let spacing = if next > cp {
                            locate(next).map_or(height, |p| p.y - a.y)
                        } else {
                            height
                        };
                        ((spacing - height) / 2).clamp(0, height / 4)
                    };
                    boxes.push((left, a.y + pad, right - left, height));
                }
                cp = end;
            }
        }
        if boxes.is_empty() {
            return 0;
        }
        unsafe {
            let pixel = CreateCompatibleBitmap(dc, 1, 1);
            let brush = CreateCompatibleDC(dc);
            if !pixel.is_null() && !brush.is_null() {
                let old = SelectObject(brush, pixel);
                SetPixelV(
                    brush,
                    0,
                    0,
                    rgb(if self.dark { 0xffbf41 } else { 0xffc31d }),
                );
                let blend = BLENDFUNCTION {
                    BlendOp: 0,
                    BlendFlags: 0,
                    SourceConstantAlpha: if self.dark { 76 } else { 99 },
                    AlphaFormat: 0,
                };
                for &(x, y, w, hgt) in &boxes {
                    GdiAlphaBlend(dc, x, y, w, hgt, brush, 0, 0, 1, 1, blend);
                }
                SelectObject(brush, old);
            }
            if !brush.is_null() {
                DeleteDC(brush);
            }
            if !pixel.is_null() {
                DeleteObject(pixel);
            }
        }
        boxes.len()
    }
    pub fn stash_find(&mut self) {
        if !self.finding {
            return;
        }
        if let Some(t) = self.tabs.get_mut(self.current) {
            t.find = Some(Record {
                query: text(self.search),
                replace: text(self.lookup.replace),
                opts: self.lookup.opts,
                replacing: self.lookup.replacing,
                summary: std::mem::take(&mut self.lookup.summary),
            });
        }
        self.finding = false;
        self.repaint_matches();
        self.lookup.document_changed();
    }
    pub fn restore_find(&mut self) {
        if let Some(t) = self.tabs.get_mut(self.current)
            && let Some(r) = t.find.take()
        {
            set_text(self.search, &r.query);
            set_text(self.lookup.replace, &r.replace);
            self.lookup.opts = r.opts;
            self.lookup.replacing = r.replacing && !t.mode.rendered();
            self.lookup.summary = r.summary;
            self.finding = true;
            // Re-index only after a short pause, keeping the active selection.
            self.lookup.invalidate();
            self.lookup.resuming = true;
        }
    }
    pub fn begin_find(&mut self, replace: bool) {
        if self.active().is_none() {
            return;
        }
        if replace && self.active().is_some_and(|t| t.mode == Mode::Read) {
            return;
        }
        if replace && self.active().is_some_and(|t| t.mode == Mode::Live) {
            self.change(Mode::Split);
        }
        let t = self.active().unwrap();
        let source = t.active();
        let (a, b) = selection(source);
        if b > a && b - a <= 512 {
            let val = selection_text(source, b - a);
            if !val.contains(['\n', '\r']) {
                set_text(self.search, &val);
            }
        }
        self.finding = true;
        self.lookup.replacing = replace;
        self.lookup.invalidate();
        self.layout();
        focus(self.search);
        send(self.search, EM_SETSEL, 0, -1);
    }
    pub fn search_at(&mut self, direction: i32) {
        let Some(t) = self.active() else {
            return;
        };
        let h = t.active();
        let version = (
            t.safety.revision,
            if t.is_view(h) { t.render_revision } else { 0 },
        );
        if self.lookup.resuming || t.pending_input() || self.lookup.version != version {
            self.lookup.source = null_mut();
            self.lookup.version = version;
            if !self.lookup.resuming {
                self.lookup.invalidate();
            }
        }
        self.lookup
            .scan(h, text(self.search), direction, self.prefs.english);
        if let Some(t) = self.tab() {
            t.sync_pages(false);
        }
        self.repaint_matches();
        self.redraw();
    }
    pub fn replace_match(&mut self, all: bool) {
        let Some(t) = self.active() else {
            return;
        };
        if t.mode == Mode::Read || !self.lookup.replacing {
            return;
        }
        let h = t.edit;
        if self.lookup.source != h
            || self.lookup.query != text(self.search)
            || self.lookup.previous != self.lookup.opts
            || self.lookup.snapshot != raw_text(h)
        {
            // A mismatch must bypass even a same-version cached snapshot.
            self.lookup.source = null_mut();
            self.lookup.invalidate();
            self.search_at(0);
        }
        if self.lookup.matches.is_empty() {
            return;
        }
        let Some((change, n)) = self.lookup.replacement(all, &text(self.lookup.replace)) else {
            self.lookup.summary = self.prefs.tr("超出范围", "Too large").into();
            self.redraw();
            return;
        };
        change.apply(h);
        self.lookup.source = null_mut();
        self.lookup.invalidate();
        self.search_at(0);
        if all {
            self.lookup.summary = if self.prefs.english {
                format!("{n} replaced")
            } else {
                format!("已替换 {n} 处")
            };
        }
        self.redraw();
    }
    pub fn find_action(&mut self, i: usize) {
        match i {
            0 => self.lookup.opts.case_sensitive = !self.lookup.opts.case_sensitive,
            1 => self.lookup.opts.whole = !self.lookup.opts.whole,
            2 => self.lookup.opts.regexp = !self.lookup.opts.regexp,
            3 => {
                if self.lookup.source.is_null() || self.lookup.stale.is_some() {
                    self.search_at(0);
                }
                let view = self.tabs.get(self.current).filter(|t| t.mode.rendered());
                self.lookup.results(self.hwnd, self.prefs.english, view);
                if let Some(t) = self.tab() {
                    t.sync_pages(false);
                }
                self.repaint_matches();
                self.redraw();
                return;
            }
            4 | 5 => {
                self.replace_match(i == 5);
                return;
            }
            6 => {
                self.begin_find(!self.lookup.replacing);
                return;
            }
            _ => return,
        }
        self.search_at(0);
    }
}
pub fn should_paint(h: HWND) -> bool {
    APP.try_with(|cell| {
        cell.try_borrow().is_ok_and(|guard| {
            guard.as_ref().is_some_and(|app| {
                app.has_matches(h)
                    || app
                        .active()
                        .is_some_and(|t| t.view == h && t.hint.is_some())
            })
        })
    })
    .unwrap_or(false)
}
pub fn paint(h: HWND, dc: HDC) {
    let _ = APP.try_with(|cell| {
        if let Ok(guard) = cell.try_borrow()
            && let Some(app) = guard.as_ref()
        {
            app.paint_locator(h, dc);
            app.paint_matches(h, dc);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn result_locations_follow_utf16_and_original_order() {
        let source = "a🙂\n\n中\n";
        let positions = [7, 3, 0, 4, 6, 5, 3, 8];
        assert_eq!(
            line_columns(source, positions.into_iter()),
            [
                (4, 1),
                (1, 4),
                (1, 1),
                (2, 1),
                (3, 2),
                (3, 1),
                (1, 4),
                (4, 2)
            ]
        );
        assert_eq!(line_columns("", [0].into_iter()), [(1, 1)]);
        let positions = (0..).map(|i| {
            assert!(i < RESULT_LIMIT);
            0
        });
        assert_eq!(line_columns(source, positions).len(), RESULT_LIMIT);
    }

    #[test]
    fn query_only_refresh_reuses_snapshot_and_edits_invalidate_it() {
        with_hidden_parent(|parent| {
            let mut app = App {
                hwnd: parent,
                search: control(parent, "EDIT", ES_AUTOHSCROLL as u32),
                ..Default::default()
            };
            let mut doc = document::Doc::untitled(false);
            doc.text = "甲🙂\n乙乙".repeat(2000);
            app.tabs.push(Tab::create(parent, doc, Mode::Source));
            let h = app.tabs[0].edit;
            set_text(app.search, "甲");
            app.search_at(0);
            assert_eq!(app.lookup.matches.len(), 2000);
            let snapshot = app.lookup.snapshot.as_ptr();
            set_text(app.search, "乙");
            app.lookup.invalidate();
            app.search_at(0);
            assert_eq!(app.lookup.matches.len(), 4000);
            assert_eq!(app.lookup.snapshot.as_ptr(), snapshot);

            select(h, 0, 1);
            send(h, WM_CHAR, '乙' as usize, 0);
            assert!(app.tabs[0].pending_input());
            app.search_at(0);
            assert_eq!(app.lookup.matches.len(), 4001);
            app.tabs[0].flush();
            let old = app.lookup.version;
            select(h, 0, 1);
            send(h, WM_CHAR, '甲' as usize, 0);
            app.tabs[0].flush();
            assert!(!app.tabs[0].pending_input());
            app.search_at(0);
            assert_ne!(app.lookup.version, old);
            assert_eq!(app.lookup.matches.len(), 4000);
            assert_eq!(app.lookup.snapshot, app.tabs[0].doc.text);
            app.lookup.document_changed();
            assert_eq!(app.lookup.snapshot.capacity(), 0);
            assert_eq!(app.lookup.matches.capacity(), 0);
        });
    }

    #[test]
    fn replacement_rechecks_same_length_native_text_even_without_revision_change() {
        with_hidden_parent(|parent| {
            let mut app = App {
                hwnd: parent,
                search: control(parent, "EDIT", ES_AUTOHSCROLL as u32),
                lookup: Search::new(control(parent, "EDIT", ES_AUTOHSCROLL as u32)),
                ..Default::default()
            };
            let mut doc = document::Doc::untitled(false);
            doc.text = "甲乙".into();
            app.tabs.push(Tab::create(parent, doc, Mode::Source));
            let h = app.tabs[0].edit;
            app.lookup.replacing = true;
            set_text(app.search, "甲");
            set_text(app.lookup.replace, "丙");
            app.search_at(0);
            assert_eq!(app.lookup.snapshot, "甲乙");
            set_text(h, "乙甲");
            send(h, EM_SETMODIFY, 0, 0);
            assert!(!app.tabs[0].pending_input());
            app.replace_match(true);
            assert_eq!(raw_text(h), "乙丙");
            assert_eq!(app.lookup.snapshot, "乙丙");
            assert!(app.lookup.matches.is_empty());
        });
    }

    #[test]
    #[ignore = "opt-in long document search benchmark"]
    fn long_document_results_benchmark() {
        let source = "🙂中\n".repeat(1_000_000);
        for stride in [4, 2600] {
            let positions: Vec<_> = (0..RESULT_LIMIT as i32).map(|i| i * stride + 2).collect();
            let start = Instant::now();
            let mut lines = vec![0i32];
            let mut cp = 0;
            for s in source.split_inclusive('\n') {
                cp += units(s);
                if s.ends_with('\n') {
                    lines.push(cp);
                }
            }
            let reference: Vec<_> = positions
                .iter()
                .map(|&pos| {
                    let line = lines.partition_point(|&v| v <= pos);
                    (line, pos - lines[line - 1] + 1)
                })
                .collect();
            let old = start.elapsed();
            let start = Instant::now();
            let result = line_columns(&source, positions.iter().copied());
            let new = start.elapsed();
            assert_eq!(result, reference);
            eprintln!(
                "PERF lines={} stride={stride} result_positions_old={old:?} new={new:?}",
                lines.len()
            );
        }
    }

    #[test]
    fn search_offsets_and_replacement() {
        let s = "👩电机\nM1 m2\nm21 $";
        let opts = Options {
            regexp: true,
            whole: true,
            case_sensitive: false,
        };
        let query = "m(\\d)";
        let m: Vec<_> = matches(s, &opts.regex(query).unwrap()).collect();
        assert_eq!(m.len(), 2);
        assert_eq!(m[0].cp, (5, 7));
        let state = Search {
            opts,
            query: query.into(),
            snapshot: s.into(),
            matches: m,
            ..Default::default()
        };
        let (c, n) = state.replacement(true, "motor-$1").unwrap();
        assert_eq!(n, 2);
        assert_eq!(c.value, "👩电机\nmotor-1 motor-2\nm21 $");
        assert!(opts.regex("[").is_err());
    }
}
