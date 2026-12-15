//! Store changed preferences from all windows without letting a detached
//! window replace the primary window's workspace or session on shutdown.
use super::*;
use serde_json::{Value, json};
use std::{fs, io};

// Both the Electron client and the 2.0 preview keep 12 entries.
pub const MAX_RECENT: usize = 24;
pub(super) const LEGACY_IMPORTED: &str = "legacyImportedV2";
#[derive(Default)]
pub struct Changes {
    pub baseline: Value,
    pub queued: Option<Instant>,
    pub refresh: bool,
    pub opened: Vec<PathBuf>,
    // Some(empty) still records a successful import. These entries are older
    // than Rust history, never user opens to promote on a later save.
    pub legacy_recent: Option<Vec<PathBuf>>,
    pub removed: Vec<PathBuf>,
    pub clear: bool,
    pub moved: Vec<(PathBuf, PathBuf)>,
}

pub(super) fn read_preferences(path: &Path) -> io::Result<Value> {
    let data = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e),
    };
    if !data.is_object() || (!data["options"].is_object() && !data["options"].is_null()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "preferences.json",
        ));
    }
    Ok(data)
}

pub fn recent_list(data: &Value) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in data["recent"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(PathBuf::from)
    {
        if !files.contains(&path) {
            files.push(path);
        }
        if files.len() == MAX_RECENT {
            break;
        }
    }
    files
}

fn promote(list: &mut Vec<PathBuf>, p: &Path) {
    list.retain(|v| v != p);
    list.insert(0, p.to_owned());
    list.truncate(MAX_RECENT);
}

impl Changes {
    fn merge(&self, stored: &mut Value, local: &Value, primary: bool) -> Vec<PathBuf> {
        let mut recent = if self.clear {
            Vec::new()
        } else {
            recent_list(stored)
        };
        // Recheck under the same lock as the atomic settings write. Never
        // replay a stale import over a newer window's clear/forget operation.
        if primary
            && let Some(legacy) = &self.legacy_recent
            && stored[LEGACY_IMPORTED] != true
        {
            if !self.clear {
                upgrade::append_paths(&mut recent, legacy, MAX_RECENT);
            }
            stored[LEGACY_IMPORTED] = json!(true);
        }
        recent.retain(|v| !self.removed.contains(v));
        for (from, to) in &self.moved {
            for p in &mut recent {
                if let Ok(tail) = p.strip_prefix(from) {
                    *p = if tail.as_os_str().is_empty() {
                        to.clone()
                    } else {
                        to.join(tail)
                    };
                }
            }
        }
        for p in self.opened.iter().rev() {
            promote(&mut recent, p);
        }
        stored["recent"] = json!(recent);
        // A stale primary window must not roll back a theme or shortcut
        // selected in a second window just because the primary closes last.
        for (k, val) in local["options"].as_object().unwrap() {
            if stored["options"].get(k).is_none() || self.baseline["options"][k] != *val {
                stored["options"][k] = val.clone();
            }
        }
        for k in ["paper", "dual", "sidebar", "zoom", "orbPosition", "pane"] {
            if stored.get(k).is_none() || self.baseline[k] != local[k] {
                stored[k] = local[k].clone();
            }
        }
        if primary {
            for k in ["workspace", "fileOrder", "marks", "session", "selected"] {
                stored[k] = local[k].clone();
            }
        }
        recent
    }
}

impl App {
    pub fn queue_preferences(&mut self) {
        if self.settings.is_some() {
            self.changes.queued = Some(Instant::now());
        }
    }
    pub fn recent(&mut self, path: PathBuf) {
        self.history.restore.retain(|(_, p)| p != &path);
        let changed = self.recent.first() != Some(&path);
        promote(&mut self.recent, &path);
        promote(&mut self.changes.opened, &path);
        self.changes.removed.retain(|p| p != &path);
        if changed {
            commands::rebuild(self);
        }
        self.queue_preferences();
    }
    pub fn forget_recent(&mut self, i: usize) {
        if i >= self.recent.len() {
            return;
        }
        let path = self.recent.remove(i);
        self.changes.opened.retain(|p| p != &path);
        self.changes.removed.push(path);
        commands::rebuild(self);
        self.persist();
        self.redraw();
    }
    pub fn clear_recent(&mut self) {
        self.changes.clear = true;
        self.changes.opened.clear();
        self.recent.clear();
        commands::rebuild(self);
        self.persist();
        self.redraw();
    }
    pub fn flush_preferences(&mut self) {
        if self
            .changes
            .queued
            .is_some_and(|s| s.elapsed().as_millis() >= 350)
        {
            self.persist();
        }
        if self.changes.refresh && self.changes.queued.is_none() {
            self.changes.refresh = false;
            if let Some(path) = self.settings.as_ref()
                && let Ok(bytes) = fs::read(path)
                && let Ok(data) = serde_json::from_slice::<Value>(&bytes)
                && data["recent"].is_array()
            {
                let latest = recent_list(&data);
                if latest != self.recent {
                    self.recent = latest;
                    commands::rebuild(self);
                    self.redraw();
                }
            }
        }
    }
    fn write_preferences(&mut self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path.with_extension("lock"))?;
        // Serialize only the short read/merge/replace sequence. Never hold
        // the file lock while querying controls or rebuilding native menus.
        let local = self.snapshot();
        if let Err(e) = lock.try_lock() {
            match e {
                fs::TryLockError::Error(e) => return Err(e),
                fs::TryLockError::WouldBlock => {
                    let until = Instant::now() + std::time::Duration::from_millis(60);
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        match lock.try_lock() {
                            Ok(()) => break,
                            Err(fs::TryLockError::Error(e)) => return Err(e),
                            Err(_) if Instant::now() >= until => {
                                return Err(io::ErrorKind::WouldBlock.into());
                            }
                            _ => (),
                        }
                    }
                }
            }
        }
        let mut data = read_preferences(path)?;
        let recent = self
            .changes
            .merge(&mut data, &local, !self.history.secondary);
        document::atomic_write(path, &serde_json::to_vec(&data)?)?;
        drop(lock);
        self.changes = settings::Changes {
            baseline: local,
            ..Default::default()
        };
        if self.recent != recent {
            self.recent = recent;
            commands::rebuild(self);
            self.redraw();
        }
        Ok(())
    }
    pub fn persist(&mut self) {
        self.changes.queued = None;
        if let Some(path) = self.settings.clone()
            && let Err(e) = self.write_preferences(&path)
        {
            if e.kind() == io::ErrorKind::WouldBlock {
                self.queue_preferences();
                return;
            }
            self.notify(format!(
                "{} · {e}",
                self.prefs.tr("设置保存失败", "Could not save preferences")
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_recent_is_appended_once_and_a_later_clear_survives_stale_windows() {
        let mut stored = json!({"recent":["D:/beta.md","D:/x.md"],
            "options":{"auto_check":false},"unrelated":42});
        let local = json!({"options":{"auto_check":false},"session":[]});
        let pending = Changes {
            legacy_recent: Some(vec![
                PathBuf::from(r"\\?\d:\X.MD"),
                PathBuf::from(r"\\?\D:\old.md"),
            ]),
            ..Changes::default()
        };
        pending.merge(&mut stored, &local, true);
        assert_eq!(
            stored["recent"],
            json!(["D:/beta.md", "D:/x.md", r"\\?\D:\old.md"])
        );
        assert_eq!(stored["legacyImportedV2"], true);
        assert_eq!(stored["unrelated"], 42);
        let clear = Changes {
            clear: true,
            ..Changes::default()
        };
        clear.merge(&mut stored, &local, false);
        assert!(pending.merge(&mut stored, &local, true).is_empty());
        assert_eq!(stored["recent"], json!([]));
        assert_eq!(stored["legacyImportedV2"], true);
    }

    #[test]
    fn clearing_or_forgetting_before_the_first_flush_wins_over_import() {
        let mut stored = json!({"recent":["D:/beta.md"]});
        let local = json!({"options":{}});
        let mut pending = Changes {
            legacy_recent: Some(vec!["D:/old.md".into()]),
            removed: vec!["D:/old.md".into()],
            ..Changes::default()
        };
        assert_eq!(
            pending.merge(&mut stored, &local, true),
            [PathBuf::from("D:/beta.md")]
        );
        let mut stored = json!({"recent":["D:/beta.md"]});
        pending.clear = true;
        pending.removed.clear();
        pending.opened.push("D:/new.md".into());
        assert_eq!(
            pending.merge(&mut stored, &local, true),
            [PathBuf::from("D:/new.md")]
        );
        assert_eq!(stored["legacyImportedV2"], true);
    }

    #[test]
    fn beta_recent_has_priority_at_capacity() {
        let beta: Vec<_> = (0..MAX_RECENT)
            .map(|i| PathBuf::from(format!("D:/{i}.md")))
            .collect();
        let mut stored = json!({"recent":beta});
        let pending = Changes {
            legacy_recent: Some(vec!["D:/old.md".into()]),
            ..Changes::default()
        };
        assert_eq!(
            pending.merge(&mut stored, &json!({"options":{}}), true),
            beta
        );
        assert_eq!(stored["legacyImportedV2"], true);
    }
}
