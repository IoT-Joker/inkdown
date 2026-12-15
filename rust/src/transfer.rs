//! Two-phase tab moves. Only the document model crosses threads. Native
//! controls and undo handles are always created/destroyed by their owner.
//! The receiving window stays hidden until the source verifies the snapshot.
use super::*;
use std::{
    collections::BTreeSet,
    sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError},
    time::Duration,
};

pub struct Pending {
    pub owner: HWND,
    path: Option<PathBuf>,
    revision: u64,
    dirty: bool,
    ready: Receiver<SyncSender<()>>,
    started: Instant,
}
pub struct Incoming {
    pub visible: bool,
    doc: document::Doc,
    prefs: preferences::Prefs,
    dual: bool,
    zoom: i32,
    mode: Mode,
    mark: session::Mark,
    selection: (i32, i32),
    expanded: BTreeSet<usize>,
    folded: BTreeSet<String>,
    external: bool,
    paused: bool,
    ready: Sender<SyncSender<()>>,
}
impl App {
    pub fn prepare_move(&mut self, i: usize) -> Option<Incoming> {
        if self.moving.is_some() {
            return None;
        }
        let t = self.tabs.get_mut(i)?;
        if composing(t.active()) {
            return None;
        }
        t.flush();
        if t.live.rejected.is_some() {
            self.activate(i);
            self.notify(self.prefs.tr(
                "请先复制未应用的文字，再移动标签页。",
                "Copy the pending edit before moving this tab.",
            ));
            return None;
        }
        let (ready, rx) = mpsc::channel();
        let current = if t.mode.rendered() {
            t.live
                .pending
                .unwrap_or_else(|| t.page.source_range(selection(t.view)))
        } else {
            selection(t.edit)
        };
        self.moving = Some(Pending {
            owner: t.edit,
            path: t.doc.path.clone(),
            revision: t.safety.revision,
            dirty: t.doc.dirty(),
            ready: rx,
            started: Instant::now(),
        });
        Some(Incoming {
            doc: t.doc.clone(),
            mode: t.mode,
            visible: unsafe { IsWindowVisible(self.hwnd) != 0 },
            prefs: self.prefs.clone(),
            dual: self.dual,
            zoom: self.zoom,
            mark: session::Mark::of(t),
            selection: current,
            expanded: t.details.clone(),
            folded: t.outline.folded.clone(),
            external: t.safety.external,
            paused: t.safety.saving_paused,
            ready,
        })
    }
    pub fn detach(&mut self, i: usize) {
        let Some(token) = self.windows.clone() else {
            return;
        };
        let Some(snapshot) = self.prepare_move(i) else {
            return;
        };
        let worker = std::thread::Builder::new()
            .name("inkdown-window".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || run_window(vec![], None, Some(snapshot), token));
        if let Err(e) = worker {
            self.moving = None;
            self.notify(e.to_string());
        }
    }
    pub fn accept_move(&mut self, s: Incoming) -> bool {
        self.history.secondary = true;
        self.prefs = s.prefs;
        self.dark = self.prefs.dark();
        self.zoom = s.zoom;
        self.dual = s.dual;
        let mut t = Tab::create(self.hwnd, s.doc, s.mode);
        if t.edit.is_null()
            || t.view.is_null()
            || !t.ensure_source()
            || raw_text(t.edit) != t.doc.text
        {
            return false;
        }
        t.restored = true;
        t.details = s.expanded;
        t.outline.folded = s.folded;
        t.safety.external = s.external;
        t.safety.saving_paused = s.paused;
        let dirty = t.doc.dirty();
        if dirty {
            t.safety.modified();
        }
        self.tabs.push(t);
        self.activate(0);
        let t = &mut self.tabs[0];
        select(t.edit, s.selection.0, s.selection.1);
        if t.mode.rendered() {
            let (a, b) = t.page.view_range(s.selection);
            select(t.view, a, b);
        }
        s.mark.apply(t);
        self.reveal();
        // Ensure at least one recovery snapshot remains if the original
        // window goes away. This does not write to the document path.
        if dirty && self.settings.is_some() && !self.checkpoint(0) {
            return false;
        }
        let (approve, confirmed) = mpsc::sync_channel(0);
        s.ready.send(approve).is_ok() && confirmed.recv_timeout(Duration::from_secs(30)).is_ok()
    }
    pub fn poll_move(&mut self) {
        let Some(job) = self.moving.take() else {
            return;
        };
        let decision = job.ready.try_recv();
        if matches!(decision, Err(TryRecvError::Empty)) && job.started.elapsed().as_secs() < 30 {
            self.moving = Some(job);
            return;
        }
        let Some(i) = self.tabs.iter().position(|t| t.edit == job.owner) else {
            return;
        };
        let t = &self.tabs[i];
        if let Ok(accept) = decision
            && !t.pending_input()
            && !composing(t.active())
            && t.doc.path == job.path
            && t.safety.revision == job.revision
            && t.doc.dirty() == job.dirty
            && t.live.rejected.is_none()
            && accept.send(()).is_ok()
        {
            self.remove_tab(i, false);
        } else {
            self.notify(self.prefs.tr(
                "未完成移动，原标签和修改已保留。",
                "Move cancelled. Your original tab and edits are intact.",
            ));
        }
    }
}
