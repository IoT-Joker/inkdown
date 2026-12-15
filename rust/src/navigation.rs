//! Link policy mirrors src/shared/localLink.ts. Never pass arbitrary Markdown
//! targets to ShellExecute. Check the real path after resolving local links.
use super::*;
use workspace::{display, document_path, safe_name};
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Source,
    Document,
}
fn kind(path: &Path) -> Option<Kind> {
    if document_path(path) {
        return Some(Kind::Document);
    }
    matches!(
        path.extension()?.to_str()?.to_ascii_lowercase().as_str(),
        "c" | "h"
            | "cc"
            | "hh"
            | "cpp"
            | "hpp"
            | "cxx"
            | "hxx"
            | "inl"
            | "rs"
            | "go"
            | "java"
            | "cs"
            | "swift"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "ini"
            | "log"
    )
    .then_some(Kind::Source)
}
fn local_drive(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\')
}
fn target(base: Option<&Path>, s: &str) -> Option<(PathBuf, Kind)> {
    if s.to_ascii_lowercase().contains("%2f") {
        return None;
    }
    let decoded = percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .ok()?
        .replace('\\', "/");
    let file = if decoded
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:///"))
    {
        let file = &decoded[8..];
        if !local_drive(file) {
            return None;
        }
        file
    } else {
        &decoded
    };
    let absolute = local_drive(file);
    if file.starts_with('/') || file.is_empty() || file.ends_with('/') {
        return None;
    }
    if file[if absolute { 3 } else { 0 }..]
        .split('/')
        .any(|v| v != "." && v != ".." && !safe_name(v))
    {
        return None;
    }
    let mut path = if absolute {
        PathBuf::from(&file[..3])
    } else {
        let p = display(base?.parent()?);
        if !local_drive(&p) {
            return None;
        }
        PathBuf::from(p)
    };
    for segment in file[if absolute { 3 } else { 0 }..].split('/') {
        match segment {
            "." => (),
            ".." => {
                if !path.pop() {
                    return None;
                }
            }
            v => path.push(v),
        }
    }
    let k = kind(&path)?;
    let real = path.canonicalize().ok()?;
    if !local_drive(&display(&real)) || !real.is_file() || kind(&real) != Some(k) {
        return None;
    }
    Some((real, k))
}
impl App {
    fn external(&mut self, target: &str) {
        let ok = unsafe {
            ShellExecuteW(
                self.hwnd,
                wide("open").as_ptr(),
                wide(target).as_ptr(),
                null(),
                null(),
                SW_SHOW,
            ) as isize
                > 32
        };
        if !ok {
            self.notify(self.prefs.tr(
                "无法使用系统默认应用打开链接",
                "Cannot open this link with the default app",
            ));
        }
    }
    pub fn follow(&mut self, url: &str) {
        if url.is_empty() || url.trim() != url || url.chars().any(char::is_control) {
            return;
        }
        let lower = url.to_ascii_lowercase();
        if ["https://", "http://", "mailto:"]
            .iter()
            .any(|p| lower.starts_with(p))
        {
            self.external(url);
            return;
        }
        let (file, fragment) = url.split_once('#').unwrap_or((url, ""));
        let mut previous = None;
        if !file.is_empty() {
            let base = self.active().and_then(|t| t.doc.path.as_deref());
            let Some((p, k)) = target(base, file) else {
                self.notify(self.prefs.tr(
                    "未找到文件，或链接类型不受支持。",
                    "File missing or unsupported link type.",
                ));
                return;
            };
            if k == Kind::Source {
                self.external(&display(&p));
                return;
            }
            let origin = self.current;
            self.open(&p);
            if self.active().and_then(|t| t.doc.path.as_ref()) != Some(&p) {
                return;
            }
            if self.current != origin
                && let Some(t) = self.tabs.get_mut(origin)
            {
                t.future.clear();
                previous = Some(t.place());
            }
        }
        let moved = !fragment.is_empty() && self.follow_fragment(fragment);
        if let Some(place) = previous
            && let Some(t) = self.tab()
        {
            // A link into another file and its fragment is one navigation.
            if moved {
                t.history.pop();
            }
            t.future.clear();
            t.push_place(place, false);
            self.redraw();
        }
    }
    fn follow_fragment(&mut self, fragment: &str) -> bool {
        let decoded = percent_encoding::percent_decode_str(fragment).decode_utf8_lossy();
        let s = markdown::slug(&decoded);
        let Some(t) = self.tab() else {
            return false;
        };
        if let Some(i) = t
            .page
            .outline
            .iter()
            .position(|h| h.anchor == decoded || h.anchor == s)
        {
            t.goto(i);
            self.reveal();
            self.redraw();
        } else if let Some(Ok(n)) = decoded
            .strip_prefix('L')
            .map(|n| n.split('-').next().unwrap_or(n).parse::<usize>())
        {
            self.goto_line(n.saturating_sub(1), "");
        } else if let Some((_, cp)) = t.page.destinations.iter().find(|(a, _)| a == &decoded) {
            let cp = *cp;
            t.remember();
            t.align(cp);
            self.reveal();
            self.redraw();
        } else {
            self.notify(format!("未找到锚点 · {decoded}"));
            return false;
        }
        true
    }
    pub fn prune_places(&mut self, h: HWND) {
        if self.moving.as_ref().is_some_and(|p| p.owner == h) {
            self.moving = None;
        }
        for tab in &mut self.tabs {
            tab.history.retain(|p| p.owner != h);
            tab.future.retain(|p| p.owner != h);
        }
    }
    pub fn back_enabled(&self) -> bool {
        self.active().is_some_and(|t| !t.history.is_empty())
    }
    pub fn forward_enabled(&self) -> bool {
        self.active().is_some_and(|t| !t.future.is_empty())
    }
    pub fn navigate(&mut self, forward: bool) {
        let Some(t) = self.tab() else {
            return;
        };
        let Some(place) = (if forward {
            t.future.pop()
        } else {
            t.history.pop()
        }) else {
            return;
        };
        let previous = t.place();
        let Some(i) = self.tabs.iter().position(|t| t.edit == place.owner) else {
            return;
        };
        if i != self.current {
            self.activate(i);
        }
        let target = &mut self.tabs[i];
        target.push_place(previous, !forward);
        target.visit(place);
        self.reveal();
        self.redraw();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn link_gate() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/main.rs")
            .canonicalize()
            .unwrap();
        let (p, k) = target(Some(&base), "../../examples/comprehensive-test.md").unwrap();
        assert_eq!(k, Kind::Document);
        assert_eq!(
            target(None, &format!("file:///{}", display(&p))).unwrap().0,
            p
        );
        assert_eq!(
            target(Some(&base), "navigation.rs").unwrap().1,
            Kind::Source
        );
        for s in [
            "javascript:alert(1)",
            "file://server/docs.md",
            r"\\computer\doc.md",
            "//server/one.md",
            "file:///not_local.md",
            "c:/x.exe",
            "./x.md:script",
            "a%00.md",
            "NUL.md",
            "https:/x.md",
            "../build.cmd",
        ] {
            assert!(target(Some(&base), s).is_none());
        }
    }
}
