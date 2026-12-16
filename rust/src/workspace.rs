//! Sidebar model. Keep disk I/O and recursive file searches off the UI thread.
//! The drawing code only visits rows that fit in the current window.
use super::*;
use form::{Event, Form};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    os::windows::fs::MetadataExt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
};

#[derive(Clone, Copy, Default, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    Files,
    #[default]
    Outline,
    Search,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Task {
    Pane(Pane),
    Folder,
    Refresh,
    Add,
    Expand(bool),
    Fold(usize),
    Entry(usize),
}
#[derive(Default)]
pub struct Outline {
    pub folded: BTreeSet<String>,
    pub rows: Vec<usize>,
    pub expanded: Vec<bool>,
    pub contexts: Vec<String>,
    pub first: usize,
    pub candidate: usize,
    cached: Option<(u64, String)>,
}
impl Outline {
    pub fn invalidate(&mut self) {
        self.cached = None;
    }
    pub fn current(&self, rev: u64, query: &str) -> bool {
        self.cached
            .as_ref()
            .is_some_and(|(v, q)| *v == rev && q == query)
    }
    fn rebuild(&mut self, page: &markdown::Page, rev: u64, query: &str) {
        if self.current(rev, query) {
            return;
        }
        let q = query.trim().to_lowercase();
        let mut collapsed = None;
        self.rows.clear();
        self.expanded.clear();
        self.contexts.clear();
        let tokens = q.split_whitespace().collect::<Vec<_>>();
        let mut chain: Vec<&markdown::Heading> = vec![];
        for (i, h) in page.outline.iter().enumerate() {
            let branch = page.outline.get(i + 1).is_some_and(|c| c.level > h.level);
            self.expanded.push(branch);
            if q.is_empty() {
                if collapsed.is_some_and(|level| level < h.level) {
                    continue;
                }
                collapsed = (branch && self.folded.contains(&h.anchor)).then_some(h.level);
            } else {
                chain.retain(|p| p.level < h.level);
                let title = h.title.to_lowercase();
                let parent = chain
                    .iter()
                    .map(|p| p.title.as_str())
                    .collect::<Vec<_>>()
                    .join(" › ");
                chain.push(h);
                let path = parent.to_lowercase();
                if !tokens.iter().any(|token| title.contains(token))
                    || !tokens
                        .iter()
                        .all(|token| title.contains(token) || path.contains(token))
                {
                    continue;
                }
                self.contexts.push(parent);
            }
            self.rows.push(i);
        }
        self.cached = Some((rev, query.to_owned()));
        self.candidate = 0;
    }
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub depth: i32,
    pub label: String,
    pub folder: bool,
    pub target: Option<Hit>,
}
#[derive(Debug, Clone)]
pub struct Hit {
    pub line: usize,
    pub before: String,
    pub matched: String,
    pub after: String,
}
pub fn document_path(p: &Path) -> bool {
    p.extension().is_some_and(|e| {
        matches!(
            e.to_string_lossy().to_ascii_lowercase().as_str(),
            "md" | "markdown" | "txt" | "mdown" | "mkd" | "mkdn" | "mdx"
        )
    })
}
pub fn display(p: &Path) -> String {
    p.to_string_lossy().trim_start_matches(r"\\?\").to_owned()
}
pub fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn ignored(p: &Path) -> bool {
    p.file_name().and_then(|e| e.to_str()).is_some_and(|name| {
        name.starts_with('.')
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "node_modules" | "target" | "dist" | "win-unpacked"
            )
    })
}
#[derive(Default)]
struct Scan {
    root: PathBuf,
    query: String,
    contents: bool,
    opened: BTreeSet<PathBuf>,
    order: BTreeMap<PathBuf, Vec<String>>,
    cancel: Arc<AtomicBool>,
    found: Vec<Entry>,
    limit: bool,
    omitted: bool,
    pattern: Option<regex::Regex>,
    skipped: usize,
    visited: usize,
}
impl Scan {
    fn finished(&mut self) -> bool {
        self.limit |=
            self.found.len() >= if self.contents { 500 } else { 20000 } || self.visited >= 75000;
        self.limit || self.cancel.load(Ordering::Relaxed)
    }
    fn walk(&mut self, path: &Path, depth: i32) {
        if depth > 48 || self.finished() {
            return;
        }
        let Ok(dir) = fs::read_dir(path) else {
            self.skipped += 1;
            return;
        };
        let mut items = vec![];
        for file in dir.flatten() {
            self.visited += 1;
            if self.finished() {
                return;
            }
            let Ok(meta) = file.metadata() else {
                continue;
            };
            if meta.file_attributes() & 0x400 != 0
                || self.contents && meta.file_attributes() & 0x2 != 0
            {
                continue;
            }
            if self.contents
                && meta.is_file()
                && meta.len() > 2 * 1024 * 1024
                && document_path(&file.path())
            {
                self.skipped += 1;
                continue;
            }
            let p = file.path();
            if meta.is_dir() && !ignored(&p) || meta.is_file() && document_path(&p) {
                items.push((!meta.is_dir(), name(&p).to_lowercase(), p));
            }
        }
        items.sort_unstable();
        if self.query.is_empty()
            && !self.contents
            && let Some(order) = self.order.get(path)
        {
            let rank = order
                .iter()
                .enumerate()
                .map(|(i, n)| (n.as_str(), i))
                .collect::<std::collections::HashMap<_, _>>();
            // Stable sort keeps newly discovered names in their normal order.
            items.sort_by_cached_key(|(_, _, p)| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| rank.get(n))
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        for (file, low, p) in items {
            if self.finished() {
                return;
            }
            if self.contents && file {
                self.grep(&p);
            } else if !self.contents && low.contains(&self.query) {
                let label = if self.query.is_empty() {
                    name(&p)
                } else {
                    display(p.strip_prefix(&self.root).unwrap_or(&p))
                };
                self.found.push(Entry {
                    label,
                    path: p.clone(),
                    depth: if self.query.is_empty() { depth } else { 0 },
                    folder: !file,
                    target: None,
                });
            }
            if !file && (self.opened.contains(&p) || !self.query.is_empty()) {
                self.walk(&p, depth + 1);
            }
        }
    }
    fn grep(&mut self, p: &Path) {
        let Ok(doc) = document::Doc::open(p) else {
            self.skipped += 1;
            return;
        };
        if self.pattern.is_none() {
            self.pattern = regex::RegexBuilder::new(&regex::escape(&self.query))
                .case_insensitive(true)
                .build()
                .ok();
        }
        let Some(pattern) = self.pattern.clone() else {
            return;
        };
        let mut n = 0;
        for (i, line) in doc.text.lines().enumerate() {
            if self.finished() {
                break;
            }
            if let Some(m) = pattern.find(line) {
                if n == 20 {
                    self.omitted = true;
                    break;
                }
                n += 1;
                let left = line[..m.start()].trim_start();
                let first = left.char_indices().rev().nth(7).map_or(0, |(k, _)| k);
                let before = format!("{}{}", if first > 0 { "…" } else { "" }, &left[first..])
                    .replace('\t', " ");
                let after = line[m.end()..]
                    .chars()
                    .take(55)
                    .collect::<String>()
                    .replace('\t', " ");
                let hit = Hit {
                    line: i,
                    before,
                    matched: m.as_str().to_owned(),
                    after,
                };
                self.found.push(Entry {
                    label: name(p),
                    path: p.to_owned(),
                    depth: 0,
                    folder: false,
                    target: Some(hit),
                });
            }
        }
    }
}
#[derive(Default)]
pub struct Job {
    cancel: Arc<AtomicBool>,
    rx: Option<Receiver<Scan>>,
    scheduled: Option<Instant>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
#[derive(Default)]
pub struct Browser {
    pub pane: Pane,
    pub root: Option<PathBuf>,
    pub opened: BTreeSet<PathBuf>,
    pub order: BTreeMap<PathBuf, Vec<String>>,
    pub input: HWND,
    pub filter: [String; 3],
    pub entries: Vec<Entry>,
    pub selected: Option<usize>,
    pub first: usize,
    pub candidate: usize,
    pub status: String,
    pub job: Job,
}
impl Browser {
    /// Reorder only the visible sibling list, carrying expanded descendants
    /// with their parent. No file is renamed or moved by a sort operation.
    pub fn reorder(&mut self, i: usize, j: usize, after: bool) -> bool {
        if self.pane != Pane::Files || !self.query().trim().is_empty() || i == j {
            return false;
        }
        let Some(a) = self.entries.get(i) else {
            return false;
        };
        let Some(b) = self.entries.get(j) else {
            return false;
        };
        let Some(dir) = a.path.parent().map(Path::to_owned) else {
            return false;
        };
        if b.path.parent() != Some(&dir) || a.depth != b.depth {
            return false;
        }
        let end = |n: usize| {
            self.entries[n + 1..]
                .iter()
                .position(|entry| entry.depth <= self.entries[n].depth)
                .map_or(self.entries.len(), |count| n + 1 + count)
        };
        let start = i;
        let stop = end(i);
        let to = if after { end(j) } else { j };
        if (start..=stop).contains(&to) {
            return false;
        }
        let len = stop - start;
        if to < start {
            self.entries[to..stop].rotate_right(len);
            self.candidate = to;
        } else {
            self.entries[start..to].rotate_left(len);
            self.candidate = to - len;
        }
        self.selected = Some(self.candidate);
        let siblings = self
            .entries
            .iter()
            .filter(|entry| entry.path.parent() == Some(&dir))
            .map(|entry| name(&entry.path))
            .collect();
        self.order.insert(dir, siblings);
        true
    }
    fn relocate_order(&mut self, path: &Path, dest: &Path) {
        if let Some(parent) = path.parent()
            && let Some(siblings) = self.order.get_mut(parent)
        {
            let old = name(path);
            if dest.parent() == Some(parent) {
                if let Some(value) = siblings.iter_mut().find(|s| **s == old) {
                    *value = name(dest);
                }
            } else {
                siblings.retain(|s| *s != old);
            }
        }
        self.order = std::mem::take(&mut self.order)
            .into_iter()
            .map(|(mut dir, names)| {
                if let Ok(relative) = dir.strip_prefix(path) {
                    dir = dest.join(relative);
                }
                (dir, names)
            })
            .collect();
    }
    pub fn query(&self) -> &str {
        &self.filter[self.pane as usize]
    }
    pub fn refresh(&mut self, debounce: bool) {
        self.job = Job::default();
        self.entries.clear();
        self.selected = None;
        self.first = 0;
        self.candidate = 0;
        self.status.clear();
        if self.pane == Pane::Outline || self.root.is_none() {
            return;
        }
        if self.pane == Pane::Search && self.query().trim().is_empty() {
            return;
        }
        if debounce {
            self.job.scheduled = Some(Instant::now());
            return;
        }
        let Some(root) = self.root.clone() else {
            return;
        };
        let mut scan = Scan {
            root: root.clone(),
            query: self.query().trim().to_lowercase(),
            contents: self.pane == Pane::Search,
            opened: self.opened.clone(),
            cancel: self.job.cancel.clone(),
            ..Default::default()
        };
        if !scan.contents && scan.query.is_empty() {
            scan.order = self.order.clone();
        }
        let (tx, rx) = mpsc::channel();
        self.job.rx = Some(rx);
        self.status = "…".to_owned();
        std::thread::spawn(move || {
            scan.walk(&root, 0);
            if !scan.cancel.load(Ordering::Relaxed) {
                let _ = tx.send(scan);
            }
        });
    }
    pub fn poll(&mut self) -> bool {
        if self
            .job
            .scheduled
            .is_some_and(|t| t.elapsed().as_millis() >= 180)
        {
            self.refresh(false);
            return true;
        }
        let Some(rx) = &self.job.rx else {
            return false;
        };
        match rx.try_recv() {
            Ok(scan) => {
                self.status = format!(
                    "{}{}{}",
                    scan.found.len(),
                    if scan.limit || scan.omitted { "+" } else { "" },
                    if scan.skipped > 0 {
                        format!(" · {} !", scan.skipped)
                    } else {
                        String::new()
                    }
                );
                self.entries = scan.found;
            }
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => self.status = "!".to_owned(),
        }
        self.job.rx = None;
        true
    }
}
impl App {
    pub fn side_layout(&mut self) {
        let r = self.area();
        let h = self.browser.input;
        let visible =
            r.left > 0 && (self.browser.pane == Pane::Outline || self.browser.root.is_some());
        if visible {
            let label = match self.browser.pane {
                Pane::Files => self.prefs.tr("筛选文件名", "Filter files"),
                Pane::Outline => self.prefs.tr("搜索章节标题", "Filter headings"),
                Pane::Search => self.prefs.tr("在文件夹中查找", "Search inside files"),
            };
            send(h, EM_SETCUEBANNER, 0, wide(label).as_ptr() as isize);
            self.place_field(h, self.filter_box(r.left));
        } else {
            hide(h);
        }
    }
    pub fn side_changed(&mut self) {
        let q = text(self.browser.input);
        if q == self.browser.query() {
            return;
        }
        self.browser.filter[self.browser.pane as usize] = q;
        if self.browser.pane == Pane::Outline {
            if let Some(t) = self.tab() {
                t.outline.first = 0;
            }
            self.reveal();
        } else {
            self.browser.refresh(true);
        }
        self.redraw();
    }
    pub fn side_key(&mut self, k: u16) -> bool {
        if unsafe { GetFocus() } != self.browser.input {
            return false;
        }
        if k == VK_ESCAPE {
            if self.browser.query().is_empty() {
                if let Some(t) = self.active() {
                    t.restore_focus();
                }
            } else {
                set_text(self.browser.input, "");
                self.side_changed();
            }
            return true;
        }
        if !matches!(k, VK_UP | VK_DOWN | VK_RETURN) {
            return false;
        }
        let lines = self.rows();
        let (n, candidate, first) = if self.browser.pane == Pane::Outline {
            let Some(t) = self.tabs.get_mut(self.current) else {
                return true;
            };
            (
                t.outline.rows.len(),
                &mut t.outline.candidate,
                &mut t.outline.first,
            )
        } else {
            (
                self.browser.entries.len(),
                &mut self.browser.candidate,
                &mut self.browser.first,
            )
        };
        if n == 0 {
            return true;
        }
        if k == VK_RETURN {
            let i = *candidate;
            if self.browser.pane == Pane::Outline {
                let idx = self.tabs[self.current].outline.rows[i];
                self.action(Action::Goto(idx));
            } else {
                self.side_task(Task::Entry(i));
            }
        } else {
            *candidate = if k == VK_DOWN {
                (*candidate + 1) % n
            } else {
                (*candidate + n - 1) % n
            };
            *first = (*first)
                .min(*candidate)
                .max((*candidate + 1).saturating_sub(lines));
            self.redraw();
        }
        true
    }
    pub fn reveal_chapter(&mut self) {
        let Some(t) = self.tab() else {
            return;
        };
        let Some(i) = t.chapter.filter(|i| *i < t.page.outline.len()) else {
            return;
        };
        // Reopen only ancestors. Keep other branches folded and the document
        // scroll position unchanged, even when heading text is duplicated.
        let mut level = t.page.outline[i].level;
        for parent in t.page.outline[..i].iter().rev() {
            if level <= 1 {
                break;
            }
            if parent.level < level {
                level = parent.level;
                t.outline.folded.remove(&parent.anchor);
            }
        }
        t.outline.invalidate();
        self.browser.filter[Pane::Outline as usize].clear();
        self.show_pane(Pane::Outline);
    }
    pub fn show_pane(&mut self, pane: Pane) {
        self.focus_mode = false;
        self.sidebar = true;
        self.browser.pane = pane;
        self.queue_preferences();
        set_text(self.browser.input, self.browser.query());
        self.browser.refresh(false);
        self.layout();
        if pane == Pane::Search {
            focus(self.browser.input);
            send(self.browser.input, EM_SETSEL, 0, -1);
        }
    }
    pub fn set_folder(&mut self, p: &Path) {
        if let Ok(p) = p.canonicalize()
            && p.is_dir()
        {
            if self.browser.root.as_ref() != Some(&p) {
                self.browser.order.clear();
            }
            self.browser.root = Some(p);
            self.browser.opened.clear();
            self.browser.filter[Pane::Files as usize].clear();
            self.show_pane(Pane::Files);
        }
    }
    pub fn side_task(&mut self, task: Task) {
        match task {
            Task::Pane(pane) => {
                if pane == Pane::Search && self.browser.root.is_none() {
                    if let Some(p) = self
                        .active()
                        .and_then(|t| t.doc.path.as_ref()?.parent())
                        .map(Path::to_owned)
                    {
                        self.set_folder(&p);
                    } else {
                        self.side_task(Task::Folder);
                    }
                    if self.browser.root.is_none() {
                        return;
                    }
                }
                self.show_pane(pane);
            }
            Task::Folder => {
                if let Some(p) =
                    operations::folder(self.hwnd, self.prefs.tr("打开文件夹", "Open folder"))
                {
                    self.set_folder(&p);
                }
            }
            Task::Refresh => self.browser.refresh(false),
            Task::Add => {
                if let Some(root) = self.browser.root.clone() {
                    self.tree_op(1, &root);
                }
            }
            Task::Expand(all) => {
                if let Some(t) = self.tab() {
                    t.outline.folded.clear();
                    if !all {
                        for (i, h) in t.page.outline.iter().enumerate() {
                            if t.outline.expanded.get(i) == Some(&true) {
                                t.outline.folded.insert(h.anchor.clone());
                            }
                        }
                    }
                    t.outline.invalidate();
                    self.reveal();
                }
            }
            Task::Fold(i) => {
                if let Some(t) = self.tab()
                    && let Some(h) = t.page.outline.get(i)
                {
                    if !t.outline.folded.remove(&h.anchor) {
                        t.outline.folded.insert(h.anchor.clone());
                    }
                    t.outline.invalidate();
                    self.reveal();
                }
            }
            Task::Entry(i) => {
                if let Some(e) = self.browser.entries.get(i).cloned() {
                    self.browser.selected = Some(i);
                    self.browser.candidate = i;
                    if e.folder {
                        if !self.browser.query().trim().is_empty() {
                            set_text(self.browser.input, "");
                            self.side_changed();
                            for a in e
                                .path
                                .ancestors()
                                .take_while(|a| Some(*a) != self.browser.root.as_deref())
                            {
                                self.browser.opened.insert(a.to_owned());
                            }
                        } else if !self.browser.opened.remove(&e.path) {
                            self.browser.opened.insert(e.path);
                        }
                        let old = self.browser.first;
                        self.browser.refresh(false);
                        self.browser.first = old;
                    } else {
                        let place = e
                            .target
                            .as_ref()
                            .and_then(|_| self.active().map(Tab::place));
                        self.open(&e.path);
                        if self.active().and_then(|t| t.doc.path.as_deref()) == Some(&e.path)
                            && let Some(hit) = e.target
                        {
                            self.goto_line(hit.line, &hit.matched);
                            if let Some(t) = self.tab()
                                && let Some(place) = place
                                && place.owner != t.edit
                            {
                                t.history.pop();
                                t.push_place(place, false);
                            }
                        }
                    }
                }
            }
        }
        self.redraw();
    }
    pub fn goto_line(&mut self, index: usize, needle: &str) {
        let Some(t) = self.tab() else {
            return;
        };
        t.flush();
        let start = if index == 0 {
            0
        } else {
            t.doc
                .text
                .match_indices('\n')
                .nth(index - 1)
                .map_or(t.doc.text.len(), |(i, _)| i + 1)
        };
        let line = t.doc.text[start..].lines().next().unwrap_or_default();
        let found = (!needle.is_empty())
            .then(|| {
                regex::RegexBuilder::new(&regex::escape(needle))
                    .case_insensitive(true)
                    .build()
                    .ok()?
                    .find(line)
            })
            .flatten();
        let base = editing::units(&t.doc.text[..start]);
        let (a, b) = found.map_or((base, base), |m| {
            (
                base + editing::units(&line[..m.start()]),
                base + editing::units(&line[..m.end()]),
            )
        });
        t.remember();
        t.align(a);
        if t.mode.rendered() {
            let (cp, end) = t.page.view_range((a, b));
            select(t.view, cp, end.max(cp));
        } else {
            select(t.edit, a, b);
        }
        t.restore_focus();
        self.reveal();
        self.redraw();
    }
    pub fn reveal(&mut self) {
        let rows = self.rows();
        if self.browser.pane != Pane::Outline {
            self.browser.first = self
                .browser
                .first
                .min(self.browser.entries.len().saturating_sub(rows));
            return;
        }
        let q = self.browser.query();
        if let Some(t) = self.tabs.get_mut(self.current) {
            t.outline.rebuild(&t.page, t.render_revision, q);
            let visible = &t.outline.rows;
            let first = &mut t.outline.first;
            if let Some(i) = t.chapter
                && q.is_empty()
            {
                let current = visible.partition_point(|p| *p <= i).saturating_sub(1);
                // Leave visible rows still under the pointer. Large jumps
                // expose nearby sections as well as the destination.
                if current < *first || current >= *first + rows {
                    *first = current.saturating_sub(rows / 3);
                } else if !matches!(
                    self.hover,
                    Some(Action::Goto(_) | Action::Browse(Task::Fold(_)))
                ) {
                    let below = 3.min(rows / 4);
                    *first = (*first).max((current + 1 + below).saturating_sub(rows));
                }
            }
            *first = (*first).min(visible.len().saturating_sub(rows));
        }
    }
    pub fn scroll_side(&mut self, delta: i32) {
        let rows = self.rows();
        let (first, len) = if self.browser.pane == Pane::Outline {
            let Some(t) = self.tab() else {
                return;
            };
            (&mut t.outline.first, t.outline.rows.len())
        } else {
            (&mut self.browser.first, self.browser.entries.len())
        };
        *first =
            (*first as i32 - 3 * delta.signum()).clamp(0, len.saturating_sub(rows) as i32) as usize;
        self.redraw();
    }
}

pub fn context(owner: HWND, at: POINT, items: &[(usize, &str, bool)]) -> usize {
    context_with_submenu(owner, at, items, &[])
}
pub fn context_with_submenu(
    owner: HWND,
    at: POINT,
    items: &[(usize, &str, bool)],
    submenu: &[(usize, &str, bool)],
) -> usize {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return 0;
        }
        for &(id, title, allowed) in items {
            if id == 0 {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            } else if id == usize::MAX && !submenu.is_empty() {
                let sub = CreatePopupMenu();
                if sub.is_null() {
                    continue;
                }
                for &(command, label, enabled) in submenu {
                    if command == 0 {
                        AppendMenuW(sub, MF_SEPARATOR, 0, null());
                    } else {
                        AppendMenuW(
                            sub,
                            MF_STRING | if enabled { MF_ENABLED } else { MF_GRAYED },
                            command,
                            wide(label).as_ptr(),
                        );
                    }
                }
                if AppendMenuW(
                    menu,
                    MF_POPUP | if allowed { MF_ENABLED } else { MF_GRAYED },
                    sub as usize,
                    wide(title).as_ptr(),
                ) == 0
                {
                    DestroyMenu(sub);
                }
            } else {
                AppendMenuW(
                    menu,
                    MF_STRING | if allowed { MF_ENABLED } else { MF_GRAYED },
                    id,
                    wide(title).as_ptr(),
                );
            }
        }
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            0,
            owner,
            null(),
        );
        DestroyMenu(menu);
        id as usize
    }
}
pub fn safe_name(s: &str) -> bool {
    if s.is_empty()
        || s.ends_with([' ', '.'])
        || s.chars()
            .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
    {
        return false;
    }
    let base = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    !matches!(
        &base[..],
        "CON" | "AUX" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].iter().any(|p| {
        base.strip_prefix(p)
            .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
    })
}
fn ask_name(owner: HWND, title: &str, initial: &str, en: bool) -> Option<String> {
    let f = Form::new(owner, title, 419, 135);
    f.field(22, initial, [16, 18, 386, 30]);
    f.button(IDOK, if en { "OK" } else { "确定" }, [195, 76, 96, 32]);
    f.button(
        IDCANCEL,
        if en { "Cancel" } else { "取消" },
        [305, 76, 96, 32],
    );
    send(
        f.get(22),
        EM_SETSEL,
        0,
        editing::units(initial.trim_end_matches(".md")) as isize,
    );
    let mut result = None;
    f.run(22, |e| {
        if let Event::Command(IDOK, _) = e {
            let n = f.text(22);
            if safe_name(&n) {
                result = Some(n);
                true
            } else {
                alert(
                    f.hwnd,
                    if en {
                        "Invalid name."
                    } else {
                        "名称无效，不能包含路径、保留名或非法字符。"
                    },
                    MB_ICONWARNING,
                );
                false
            }
        } else {
            false
        }
    });
    result
}
pub fn show_in_folder(path: &Path) -> bool {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    unsafe {
        let id = ILCreateFromPathW(wide(&display(path)).as_ptr());
        if id.is_null() {
            return false;
        }
        let result = SHOpenFolderAndSelectItems(id, 0, null(), 0);
        CoTaskMemFree(id.cast());
        result >= 0
    }
}
impl App {
    pub fn tree_menu(&mut self, i: usize, p: POINT) {
        let Some(e) = self.browser.entries.get(i).cloned() else {
            return;
        };
        let tr = |cn, en| self.prefs.tr(cn, en);
        let sorted = e
            .path
            .parent()
            .is_some_and(|dir| self.browser.order.contains_key(dir));
        let id = context(
            self.hwnd,
            p,
            &[
                (1, tr("新建 Markdown 文档", "New Markdown file"), true),
                (2, tr("新建文件夹", "New folder"), true),
                (0, "", false),
                (3, tr("重命名", "Rename"), true),
                (4, tr("在资源管理器中显示", "Show in Explorer"), true),
                (5, tr("复制路径", "Copy path"), true),
                (7, tr("恢复同级默认排序", "Reset sibling order"), sorted),
                (0, "", false),
                (6, tr("删除…", "Delete…"), true),
            ],
        );
        if id == 7 {
            if let Some(dir) = e.path.parent() {
                self.browser.order.remove(dir);
            }
            let old = self.browser.first;
            self.browser.refresh(false);
            self.browser.first = old;
            self.redraw();
        } else if id != 0 {
            self.tree_op(id, &e.path);
        }
    }
    pub fn tree_op(&mut self, id: usize, path: &Path) {
        if let Err(err) = self.try_tree_op(id, path) {
            alert(self.hwnd, &err.to_string(), MB_ICONERROR);
        }
        self.browser.refresh(false);
    }
    fn try_tree_op(&mut self, id: usize, path: &Path) -> io::Result<()> {
        let path = path.canonicalize()?;
        if !self
            .browser
            .root
            .as_ref()
            .is_some_and(|r| path.starts_with(r))
        {
            return Err(io::Error::other("路径已超出工作区。"));
        }
        if id == 4 {
            show_in_folder(&path);
            return Ok(());
        }
        if id == 5 {
            operations::copy_text(self.hwnd, &display(&path));
            return Ok(());
        }
        if id == 6 {
            if self.browser.root.as_ref() == Some(&path)
                || self
                    .tabs
                    .iter()
                    .any(|t| t.doc.path.as_ref().is_some_and(|p| p.starts_with(&path)))
            {
                return Err(io::Error::other("请先关闭相关文档。"));
            }
            if alert(
                self.hwnd,
                &format!(
                    "确定要删除「{}」吗？\n系统将在可用时使用回收站。",
                    display(&path)
                ),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) != IDYES
            {
                return Ok(());
            }
            let mut buf = wide(&display(&path));
            buf.push(0);
            let mut op = SHFILEOPSTRUCTW {
                hwnd: self.hwnd,
                wFunc: FO_DELETE,
                pFrom: buf.as_ptr(),
                fFlags: FOF_ALLOWUNDO as u16,
                ..Default::default()
            };
            let res = unsafe { SHFileOperationW(&mut op) };
            if res != 0 && op.fAnyOperationsAborted == 0 {
                return Err(io::Error::other(format!("系统无法删除文件 ({res})")));
            }
            if res == 0 && op.fAnyOperationsAborted == 0 && !path.exists() {
                self.browser.order.retain(|dir, _| !dir.starts_with(&path));
                if let Some(dir) = path.parent()
                    && let Some(siblings) = self.browser.order.get_mut(dir)
                {
                    let old = name(&path);
                    siblings.retain(|s| *s != old);
                }
                self.browser.opened.retain(|dir| !dir.starts_with(&path));
            }
            return Ok(());
        }
        let tr = |cn, en| self.prefs.tr(cn, en);
        let (title, initial) = match id {
            1 => (
                tr("新建 Markdown 文档", "New Markdown file"),
                tr("未命名.md", "Untitled.md").to_owned(),
            ),
            2 => (
                tr("新建文件夹", "New folder"),
                tr("文件夹", "Folder").to_owned(),
            ),
            3 => (tr("重命名", "Rename"), name(&path)),
            _ => return Ok(()),
        };
        let Some(mut n) = ask_name(self.hwnd, title, &initial, self.prefs.english) else {
            return Ok(());
        };
        if id == 1 && !document_path(Path::new(&n)) {
            n.push_str(".md");
        }
        let parent = if id != 3 && path.is_dir() {
            &path
        } else {
            path.parent().ok_or_else(|| io::Error::other("目录无效"))?
        };
        let dest = parent.join(n);
        match id {
            1 => {
                fs::File::create_new(&dest)?;
                self.open(&dest);
                self.change(Mode::Source);
            }
            2 => {
                fs::create_dir(&dest)?;
            }
            _ => {
                self.move_entry(&path, &dest)?;
            }
        }
        self.browser.opened.insert(parent.to_owned());
        Ok(())
    }
    pub fn move_entry(&mut self, path: &Path, dest: &Path) -> io::Result<()> {
        use windows_sys::Win32::Storage::FileSystem::MoveFileW;
        if path == dest {
            return Ok(());
        }
        if dest.starts_with(path)
            || self
                .browser
                .root
                .as_ref()
                .is_none_or(|r| path == r || !path.starts_with(r) || !dest.starts_with(r))
        {
            return Err(io::Error::other("移动目标无效。"));
        }
        if path.is_file() && !document_path(dest) {
            return Err(io::Error::other("请保留 Markdown 或文本文件扩展名。"));
        }
        let dest_dir = dest.parent().ok_or_else(|| io::Error::other("目录无效"))?;
        if path.canonicalize()? != path
            || dest_dir.canonicalize()? != dest_dir
            || fs::symlink_metadata(path)?.file_attributes() & 0x400 != 0
        {
            return Err(io::Error::other("文件夹位置已改变，请刷新后重试。"));
        }
        // MoveFileW does not replace an existing destination.
        if unsafe {
            MoveFileW(
                wide(&path.to_string_lossy()).as_ptr(),
                wide(&dest.to_string_lossy()).as_ptr(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let relocate = |p: &mut PathBuf| {
            if let Ok(tail) = p.strip_prefix(path) {
                *p = if tail.as_os_str().is_empty() {
                    dest.to_owned()
                } else {
                    dest.join(tail)
                };
            }
        };
        for t in &mut self.tabs {
            if let Some(p) = &mut t.doc.path
                && p.starts_with(path)
            {
                relocate(p);
                t.invalidate();
            }
        }
        self.changes.moved.push((path.to_owned(), dest.to_owned()));
        for p in &mut self.changes.opened {
            relocate(p);
        }
        self.queue_preferences();
        for p in self
            .recent
            .iter_mut()
            .chain(self.closed.iter_mut().map(|entry| &mut entry.path))
            .chain(self.history.restore.iter_mut().map(|(_, p)| p))
        {
            relocate(p);
        }
        self.history.marks = std::mem::take(&mut self.history.marks)
            .into_iter()
            .map(|(mut p, m)| {
                relocate(&mut p);
                (p, m)
            })
            .collect();
        self.browser.relocate_order(path, dest);
        self.browser.opened = std::mem::take(&mut self.browser.opened)
            .into_iter()
            .map(|mut p| {
                relocate(&mut p);
                p
            })
            .collect();
        commands::rebuild(self);
        self.layout();
        self.title();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn outline_filter_keeps_collapse_state() {
        let page = markdown::index("# 标题\n## 子项\n### 电机\n## 子项\n# 说明");
        let mut tree = Outline::default();
        tree.folded.insert(page.outline[0].anchor.clone());
        tree.rebuild(&page, 1, "");
        assert_eq!(tree.rows, [0, 4]);
        tree.rebuild(&page, 1, "电机");
        assert_eq!(tree.rows, [2]);
        tree.rebuild(&page, 1, "标题 电机");
        assert_eq!(tree.rows, [2]);
        assert_eq!(tree.contexts, ["标题 › 子项"]);
        tree.rebuild(&page, 1, "说明 电机");
        assert!(tree.rows.is_empty());
        tree.rebuild(&page, 1, "");
        assert_eq!(tree.rows, [0, 4]);
        tree.rebuild(&markdown::Page::default(), 2, "");
        assert!(tree.rows.is_empty());
    }
    #[test]
    fn file_order_persists_without_touching_the_folder() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples")
            .canonicalize()
            .unwrap();
        let mut scan = Scan {
            root: root.clone(),
            ..Default::default()
        };
        scan.walk(&root, 0);
        let mut browser = Browser {
            pane: Pane::Files,
            entries: scan.found,
            ..Default::default()
        };
        let last = browser.entries.len() - 1;
        assert_ne!(last, 0);
        let old = browser.entries[0].path.clone();
        assert!(browser.reorder(0, last, true));
        assert_eq!(browser.entries[last].path, old);
        let saved = serde_json::to_string(&browser.order).unwrap();
        let mut again = Scan {
            root: root.clone(),
            order: serde_json::from_str(&saved).unwrap(),
            ..Default::default()
        };
        again.walk(&root, 0);
        assert_eq!(again.found[last].path, old);
        assert!(browser.reorder(last, 0, false));
        assert_eq!(browser.entries[0].path, old);
        browser.filter[0] = "abc".into();
        assert!(!browser.reorder(last, 0, false));
    }
    #[test]
    fn drag_edges_reorder_and_folder_centers_move() {
        use gestures::DropSite::*;
        let root = PathBuf::from(r"E:\示例");
        let mut app = App {
            dpi: 96,
            ..Default::default()
        };
        app.browser.root = Some(root.clone());
        app.browser.pane = Pane::Files;
        for (i, (rel, depth, folder)) in [
            ("A", 0, true),
            ("A/C", 1, true),
            ("A/C/文档.md", 2, false),
            ("B", 0, true),
            ("B/测试.md", 1, false),
            ("D.md", 0, false),
        ]
        .into_iter()
        .enumerate()
        {
            let path = root.join(rel);
            app.browser.entries.push(Entry {
                label: name(&path),
                path,
                depth,
                folder,
                target: None,
            });
            let top = 207 + i as i32 * 30;
            app.hits.push((
                RECT {
                    left: 7,
                    right: 207,
                    top,
                    bottom: top + 29,
                },
                Action::Browse(Task::Entry(i)),
            ));
        }
        let entry = |i| Action::Browse(Task::Entry(i));
        assert_eq!(app.drop_site(entry(0), 55, 250), None);
        assert_eq!(app.drop_site(entry(0), 55, 298), Some(Sibling(3, false)));
        assert_eq!(app.drop_site(entry(0), 55, 309), Some(Inside(3)));
        assert_eq!(app.drop_site(entry(0), 55, 324), Some(Sibling(3, true)));
        assert_eq!(app.drop_site(entry(3), 55, 224), Some(Inside(0)));
        assert!(!app.browser.reorder(0, 1, true));
        assert!(app.browser.reorder(0, 3, true));
        assert_eq!(
            app.browser
                .entries
                .iter()
                .map(|e| &e.label)
                .collect::<Vec<_>>(),
            ["B", "测试.md", "A", "C", "文档.md", "D.md"]
        );
        assert_eq!(app.browser.order[&root], ["B", "A", "D.md"]);
        app.browser.order.insert(root.join("A"), vec!["C".into()]);
        app.browser.relocate_order(&root.join("A"), &root.join("E"));
        assert_eq!(app.browser.order[&root], ["B", "E", "D.md"]);
        assert_eq!(app.browser.order[&root.join("E")], ["C"]);
        app.browser
            .relocate_order(&root.join("E"), &root.join("B/E"));
        assert_eq!(app.browser.order[&root], ["B", "D.md"]);
        assert_eq!(app.browser.order[&root.join("B/E")], ["C"]);
    }
    #[test]
    fn filter_and_search_documents() {
        for bad in [
            "a/1",
            "..",
            "test:stream",
            "a.",
            "LPT1.txt",
            "nul.md",
            "COM¹",
            "hello|world",
        ] {
            assert!(!safe_name(bad));
        }
        assert!(safe_name("调试清单 1.2.md"));
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples")
            .canonicalize()
            .unwrap();
        let mut scan = Scan {
            root: root.clone(),
            query: "mermaid".into(),
            contents: true,
            ..Default::default()
        };
        scan.walk(&root, 0);
        assert!(
            scan.found
                .iter()
                .any(|hit| hit.path.ends_with("comprehensive-test.md") && hit.target.is_some())
        );
        assert!(scan.found.iter().all(|e| {
            e.target
                .as_ref()
                .unwrap()
                .matched
                .eq_ignore_ascii_case("mermaid")
        }));
        assert!(
            ignored(Path::new(".cache"))
                && ignored(Path::new("node_modules"))
                && ignored(Path::new("dist"))
        );
        scan.found.clear();
        scan.cancel.store(true, Ordering::Relaxed);
        scan.walk(&root, 0);
        assert!(scan.found.is_empty());
    }
}
