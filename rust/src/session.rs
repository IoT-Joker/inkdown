//! Store view positions independently from the documents. A crash copy is
//! never written back to the user's file without an explicit Save As.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    sync::atomic::{AtomicU64, Ordering},
};
static SERIAL: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Mark {
    source: i32,
    anchor: String,
    offset: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    relative: Option<Relative>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Relative {
    heading: Option<String>,
    fraction: f64,
    progress: f64,
}

impl Relative {
    pub fn into_mark(self) -> Option<Mark> {
        ((0.0..=1.0).contains(&self.progress)
            && (0.0..=1.0).contains(&self.fraction)
            && self.heading.as_ref().is_none_or(|s| s.len() <= 2048))
        .then_some(Mark {
            relative: Some(self),
            ..Mark::default()
        })
    }

    fn position(&self, t: &Tab) -> i32 {
        let end = editing::units(&t.doc.text);
        let outline = &t.page.outline;
        if let Some(id) = &self.heading
            && let Some(i) = outline.iter().position(|h| &h.anchor == id)
        {
            let start = outline[i].source;
            let next = outline.get(i + 1).map_or(end, |h| h.source);
            start + ((next - start) as f64 * self.fraction).round() as i32
        } else {
            (end as f64 * self.progress).round() as i32
        }
    }
}

impl Mark {
    pub fn of(t: &Tab) -> Self {
        let source = if t.mode.rendered() {
            t.page.map(top(t.view), true)
        } else {
            top(t.edit)
        };
        let heading = t.page.outline.iter().rev().find(|h| h.source <= source);
        let (anchor, offset) = heading.map_or((String::new(), 0), |h| {
            (h.anchor.clone(), source - h.source)
        });
        Self {
            source,
            anchor,
            offset,
            relative: None,
        }
    }
    pub fn apply(&self, t: &mut Tab) {
        // Electron stored fractions of laid out text. Convert lazily when
        // the document is first rendered, then save a native source mark.
        if let Some(mark) = &self.relative {
            t.align(mark.position(t));
            return;
        }
        let pos = t
            .page
            .outline
            .iter()
            .find(|h| !self.anchor.is_empty() && h.anchor == self.anchor)
            .map_or(self.source, |h| h.source.saturating_add(self.offset))
            .max(0);
        if pos > 0 {
            t.align(pos);
        }
    }
}
/// In-memory navigation only. No document text or undo buffer survives a close.
pub struct ClosedTab {
    pub path: PathBuf,
    index: usize,
    mode: Mode,
    dual: bool,
    stamp: Option<document::Stamp>,
    place: Option<tab::Place>,
    details: std::collections::BTreeSet<usize>,
    folded: std::collections::BTreeSet<String>,
}
impl ClosedTab {
    pub fn capture(t: &mut Tab, path: PathBuf, index: usize, dual: bool) -> Self {
        let place = (t.restored && !t.dirty()).then(|| {
            let mut place = t.place();
            place.owner = null_mut();
            place
        });
        Self {
            path,
            index,
            mode: t.mode,
            dual,
            stamp: t.doc.disk_stamp(),
            place,
            details: std::mem::take(&mut t.details),
            folded: std::mem::take(&mut t.outline.folded),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Draft {
    title: String,
    source: Option<PathBuf>,
    text: String,
    crlf: bool,
}
#[derive(Default)]
pub struct History {
    pub marks: BTreeMap<PathBuf, Mark>,
    pub files: Vec<PathBuf>,
    pub selected: Option<PathBuf>,
    pub last_poll: Option<Instant>,
    pub restore: Vec<(usize, PathBuf)>,
    pub allowance: usize,
    pub last_restore: Option<Instant>,
    pub secondary: bool,
    pub notice: Option<(String, Instant)>,
}
#[derive(Default)]
pub struct Safety {
    pub draft: Option<PathBuf>,
    pub revision: u64,
    written: u64,
    pub last_change: Option<Instant>,
    pub external: bool,
    pub saving_paused: bool,
}
impl Safety {
    pub fn modified(&mut self) {
        self.last_change = Some(Instant::now());
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn remove_draft(&mut self) {
        if let Some(path) = self.draft.take() {
            let _ = fs::remove_file(path);
        }
        self.written = self.revision;
        self.last_change = None;
    }
    fn write(&mut self, doc: &document::Doc, dir: &Path) -> std::io::Result<()> {
        if self.written == self.revision {
            return Ok(());
        }
        fs::create_dir_all(dir)?;
        let path = self.draft.get_or_insert_with(|| {
            dir.join(format!(
                "{}-{}-{}.json",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
            ))
        });
        let data = serde_json::json!({"title":doc.name(),"source":doc.path,"text":doc.text,"crlf":doc.crlf});
        document::atomic_write(path, &serde_json::to_vec(&data)?)?;
        self.written = self.revision;
        Ok(())
    }
}
fn owner_live(path: &Path) -> bool {
    let Some(pid) = path
        .file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse::<u32>().ok())
    else {
        return true;
    };
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        let mut status = 0;
        let ok = GetExitCodeProcess(process, &mut status) != 0;
        CloseHandle(process);
        ok && status == 259
    }
}
impl App {
    pub fn notify(&mut self, s: impl Into<String>) {
        self.history.notice = Some((s.into(), Instant::now()));
        self.redraw();
    }
    pub fn snapshot(&self) -> serde_json::Value {
        let mut marks = self.history.marks.clone();
        let mut files = vec![];
        for t in &self.tabs {
            if let Some(p) = t.doc.path.as_ref() {
                files.push(p.clone());
                if self.prefs.resume && t.restored {
                    marks.insert(p.clone(), Mark::of(t));
                }
            }
        }
        for (slot, p) in self.history.restore.iter().rev() {
            if !files.contains(p) {
                files.insert((*slot).min(files.len()), p.clone());
            }
        }
        if !self.prefs.resume {
            marks.clear();
        }
        if marks.len() > 96 {
            marks.retain(|p, _| files.contains(p) || self.recent.contains(p));
        }
        let selected = if self.prefs.session {
            self.active().and_then(|t| t.doc.path.as_ref())
        } else {
            files.clear();
            None
        };
        serde_json::json!({"options":self.prefs,"orbPosition":self.orb.saved,"sidebar":self.sidebar,"dual":self.dual,
            "zoom":self.zoom,"recent":self.recent,"paper":self.paper,"pane":self.browser.pane,"workspace":self.browser.root,"fileOrder":self.browser.order,"marks":marks,"session":files,"selected":selected})
    }
    pub fn reopen_closed(&mut self) {
        while let Some(entry) = self.closed.pop() {
            if let Some(i) = self
                .tabs
                .iter()
                .position(|t| t.doc.path.as_ref() == Some(&entry.path))
            {
                self.recent(entry.path);
                self.activate(i);
                return;
            }
            let doc = match self.read_document(&entry.path) {
                Ok(Some(doc)) => doc,
                Ok(None) => {
                    self.closed.push(entry);
                    return;
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                    ) =>
                {
                    continue;
                }
                Err(e) => {
                    self.notify(format!(
                        "{} · {e}",
                        self.prefs.tr("无法重新打开", "Could not reopen")
                    ));
                    self.closed.push(entry);
                    return;
                }
            };
            let same = entry.stamp.is_some() && entry.stamp == doc.disk_stamp();
            let mut t = Tab::create(self.hwnd, doc, entry.mode);
            if same && entry.place.is_some() {
                t.restored = true;
                t.details = entry.details;
                t.outline.folded = entry.folded;
            }
            if entry.mode == Mode::Read {
                self.dual = entry.dual;
            }
            self.recent(entry.path);
            let index = entry.index.min(self.tabs.len());
            // activate() first hides and checkpoints the previously active tab.
            if !self.tabs.is_empty() && index <= self.current {
                self.current += 1;
            }
            self.tabs.insert(index, t);
            self.activate(index);
            if same && let Some(place) = entry.place {
                self.tabs[index].visit(place);
                self.reveal();
            }
            return;
        }
        self.notify(self.prefs.tr(
            "已关闭的文件已被移走或删除",
            "Closed files were moved or deleted",
        ));
    }

    pub fn recover_session(&mut self) {
        let files = std::mem::take(&mut self.history.files);
        let selected = self.history.selected.take();
        if self.history.secondary || !self.prefs.session || files.is_empty() {
            return;
        }

        // An explicit file launch takes priority. Keep the old tabs available
        // for manual restoration and for the next no-argument launch.
        let deferred = !self.tabs.is_empty();
        let mut seen: std::collections::HashSet<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|t| t.doc.path.clone())
            .collect();
        self.history.restore = files
            .into_iter()
            .filter(|p| seen.insert(p.clone()))
            .enumerate()
            .map(|(i, p)| (if deferred { usize::MAX } else { i }, p))
            .collect();
        self.history.restore.reverse();
        if deferred {
            return;
        }
        // Load the active document first through the normal batch loader.
        // Restoring a tab must not repopulate a cleared Recent menu.
        let queue = &mut self.history.restore;
        if let Some(i) = queue.iter().position(|(_, p)| Some(p) == selected.as_ref()) {
            let active = queue.remove(i);
            queue.push(active);
        }
        self.restore_more();
    }
    pub fn restore_drafts(&mut self) {
        if self.history.secondary {
            return;
        }
        let Some(dir) = self.draft_dir() else {
            return;
        };
        let Ok(dir) = fs::read_dir(dir) else {
            return;
        };
        let mut pending = vec![];
        for entry in dir.flatten().take(128) {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|k| k.is_file())
                || path.extension().is_none_or(|e| e != "json")
                || owner_live(&path)
            {
                continue;
            }
            if !entry.metadata().is_ok_and(|m| m.len() <= 64 * 1024 * 1024) {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            let Ok(d) = serde_json::from_slice::<Draft>(&bytes) else {
                continue;
            };
            if d.source
                .as_deref()
                .and_then(|p| document::Doc::open(p).ok())
                .is_some_and(|doc| doc.text == d.text && doc.crlf == d.crlf)
            {
                let _ = fs::remove_file(path);
                continue;
            }
            pending.push((path, d));
        }
        if pending.is_empty() {
            return;
        }
        let message = if self.prefs.english {
            format!(
                "{} unsaved draft(s) were found. Open them as separate copies?\nYour original files will remain unchanged.",
                pending.len()
            )
        } else {
            format!(
                "检测到 {} 份未保存的草稿。是否以独立副本打开？\n原文件会保留，选择“否”将在下次启动时再次提醒。",
                pending.len()
            )
        };
        if alert(self.hwnd, &message, MB_YESNO | MB_ICONQUESTION) != IDYES {
            return;
        }
        for (path, d) in pending {
            let mut doc = document::Doc::untitled(d.crlf);
            doc.recovered = Some(format!(
                "{} {}",
                self.prefs.tr("恢复", "Recovered"),
                d.title
            ));
            doc.text = d.text;
            self.add(doc, Mode::Split);
            let t = &mut self.tabs[self.current];
            t.refresh_dirty();
            // Re-home the snapshot with this process's id before retiring the old one.
            t.safety.modified();
            if self.checkpoint(self.current) {
                let _ = fs::remove_file(path);
            }
        }
    }
    fn draft_dir(&self) -> Option<PathBuf> {
        self.settings
            .as_ref()?
            .parent()
            .map(|dir| dir.join("drafts"))
    }
    pub fn checkpoint(&mut self, i: usize) -> bool {
        let Some(dir) = self.draft_dir() else {
            return false;
        };
        let Some(t) = self.tabs.get_mut(i) else {
            return false;
        };
        if t.doc.dirty() || t.doc.recovered.is_some() {
            if let Err(e) = t.safety.write(&t.doc, &dir) {
                self.notify(format!(
                    "{} · {e}",
                    self.prefs
                        .tr("未写入恢复副本", "Could not save recovery copy")
                ));
                return false;
            }
        } else {
            t.safety.remove_draft();
        }
        true
    }

    pub fn restore_more(&mut self) {
        self.history.allowance = 20;
        self.history.last_restore = None;
        self.restore_one();
        self.redraw();
    }
    fn restore_one(&mut self) {
        if self.history.allowance == 0
            || self.history.restore.is_empty()
            || self.drag.is_some()
            || self.moving.is_some()
            || self.active().is_some_and(Tab::pending_input)
            || self
                .history
                .last_restore
                .is_some_and(|t| t.elapsed().as_millis() < 130)
        {
            return;
        }
        if let Some((slot, p)) = self.history.restore.pop() {
            self.history.last_restore = Some(Instant::now());
            let current = self.current;
            if let Ok(Some(doc)) = self.read_document(&p)
                && !self.tabs.iter().any(|t| t.doc.path == doc.path)
            {
                let t = Tab::create(
                    self.hwnd,
                    doc,
                    if self.prefs.read {
                        Mode::Read
                    } else {
                        Mode::Live
                    },
                );
                let index = slot.min(self.tabs.len());
                self.tabs.insert(index, t);
                self.history.allowance -= 1;
                if self.tabs.len() == 1 {
                    self.activate(0);
                } else {
                    self.current = current + usize::from(index <= current);
                    self.hover = None;
                    self.redraw();
                }
            } else {
                // The active tab was inserted first. Compact absolute slots
                // after a missing file so the next tab still precedes it.
                for (next, _) in &mut self.history.restore {
                    if *next > slot && *next != usize::MAX {
                        *next -= 1;
                    }
                }
                self.queue_preferences();
                self.redraw();
            }
        }
    }
    pub fn upkeep(&mut self) {
        self.restore_one();
        if self
            .history
            .notice
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed().as_secs() >= 5)
        {
            self.history.notice = None;
            self.redraw();
        }
        if self
            .history
            .last_poll
            .is_some_and(|t| t.elapsed().as_millis() < 500)
        {
            return;
        }
        self.history.last_poll = Some(Instant::now());
        let mut refresh = false;
        for i in 0..self.tabs.len() {
            let t = &mut self.tabs[i];
            if i == self.current
                && !t.safety.external
                && t.doc.externally_changed()
                && !t.doc.verify_disk()
            {
                t.safety.external = true;
                t.safety.saving_paused = true;
                refresh = true;
            }
            let Some(touched) = t.safety.last_change else {
                continue;
            };
            if touched.elapsed().as_millis() >= 450 && t.safety.revision != t.safety.written {
                self.checkpoint(i);
            }
            let t = &mut self.tabs[i];
            if !self.prefs.auto_save
                || t.safety.saving_paused
                || touched.elapsed().as_millis() < self.prefs.save_ms as u128
            {
                continue;
            }
            if let Some(path) = t.doc.path.clone()
                && t.doc.dirty()
                && !t.pending_input()
            {
                match t.doc.save(&path) {
                    Ok(()) => {
                        t.saved(false);
                        refresh = true;
                    }
                    Err(err) => {
                        t.safety.saving_paused = true;
                        t.safety.external = t.doc.externally_changed();
                        self.notify(format!(
                            "{} · {err}",
                            self.prefs.tr("自动保存已暂停", "Auto-save paused")
                        ));
                        refresh = true;
                    }
                }
            }
        }
        if refresh {
            self.title();
            self.redraw();
        }
    }
    pub fn compare_external(&mut self) {
        let hwnd = self.hwnd;
        let en = self.prefs.english;
        let tr = |cn, eng| if en { eng } else { cn };
        let Some(t) = self.tab() else {
            return;
        };
        t.flush();
        let Some(path) = t.doc.path.clone() else {
            return;
        };
        let Ok(mut disk) = document::Doc::open(&path) else {
            if alert(
                hwnd,
                tr(
                    "原文件已移走或无法读取。是否另存当前文档？",
                    "The file has moved or cannot be read. Save a copy instead?",
                ),
                MB_YESNO | MB_ICONQUESTION,
            ) == IDYES
            {
                self.save(true);
            }
            return;
        };
        let mark = Mark::of(t);
        let current = &t.doc.text;
        let a: Vec<_> = current.lines().collect();
        let b: Vec<_> = disk.text.lines().collect();
        let first = a.iter().zip(&b).take_while(|(l, r)| l == r).count();
        let f = form::Form::new(
            hwnd,
            tr("文件已在外部修改", "File changed on disk"),
            760,
            475,
        );
        f.label(10, tr("当前内容", "Current content"), [16, 15, 268, 24]);
        f.label(11, tr("磁盘内容", "On disk"), [388, 15, 268, 24]);
        let style = WS_VSCROLL
            | WS_HSCROLL
            | WS_BORDER
            | WS_TABSTOP
            | (ES_READONLY | ES_MULTILINE | ES_AUTOHSCROLL) as u32;
        for (i, (x, lines)) in [(16, &a), (388, &b)].into_iter().enumerate() {
            let h = f.child(20 + i as i32, "EDIT", "", style, [x, 44, 354, 327]);
            let mut content = String::new();
            for (n, line) in lines.iter().enumerate() {
                let flag = if a.get(n) != b.get(n) { "▸" } else { " " };
                content.push_str(&format!("{flag} {:4}  {line}\r\n", n + 1));
            }
            set_text(h, &content);
            send(h, EM_LINESCROLL, 0, first.saturating_sub(2) as isize);
        }
        f.label(
            12,
            tr(
                "自动保存已暂停。重新加载会放弃当前文档中未保存的更改。",
                "Auto-save is paused. Reloading discards unsaved edits.",
            ),
            [16, 383, 725, 26],
        );
        f.button(31, tr("另存当前副本…", "Save a copy…"), [16, 419, 142, 34]);
        f.button(32, tr("重新加载", "Reload"), [457, 419, 126, 34]);
        f.button(IDCANCEL, tr("稍后处理", "Later"), [599, 419, 142, 34]);
        let mut op = 0;
        f.run(IDCANCEL, |e| {
            if let form::Event::Command(i @ (31 | 32), _) = e {
                op = i;
                true
            } else {
                false
            }
        });
        drop(f);
        if op == 31 {
            self.save(true);
        }
        if op != 32 {
            return;
        }
        let index = self.current;
        if (self.tabs[index].dirty() || self.tabs[index].live.rejected.is_some())
            && alert(
                hwnd,
                tr(
                    "确认放弃未保存的修改和未应用的输入，并读入磁盘内容？",
                    "Discard unsaved changes and unapplied input, and reload from disk?",
                ),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) != IDYES
        {
            return;
        }
        // An external editor can write again while either dialog is open.
        if !disk.verify_disk() {
            self.notify(tr(
                "对比期间文件再次发生变化，请重新对比。",
                "The file changed again. Compare it once more.",
            ));
            return;
        }
        let mode = self.tabs[index].mode;
        let next = Tab::create(hwnd, disk, mode);
        if next.mode != mode {
            self.notify(tr(
                "加载未完成，当前文档已保留。",
                "Reload failed. Your document is unchanged.",
            ));
            return;
        }
        self.stash_find();
        self.prune_places(self.tabs[index].edit);
        self.tabs[index].safety.remove_draft();
        self.tabs[index] = next;
        self.layout();
        mark.apply(&mut self.tabs[index]);
        self.tabs[index].restored = true;
        self.reveal();
        self.title();
        self.redraw();
    }
}
