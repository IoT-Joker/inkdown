//! Resolve links relative to the current document. Only allow known file types,
//! checking both the requested path and the final local file before opening.
use super::*;
use workspace::{display, document_path, safe_name, show_in_folder};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Document,
    Source,
    Html,
    Project,
    Pdf,
    Zip,
}

fn kind(path: &Path) -> Option<Kind> {
    if document_path(path) {
        return Some(Kind::Document);
    }
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "c" | "h" | "cc" | "hh" | "cpp" | "hpp" | "cxx" | "hxx" | "inl" | "rs" | "go" | "java"
        | "cs" | "swift" | "json" | "toml" | "yaml" | "yml" | "ini" | "log" => Some(Kind::Source),
        "htm" | "html" => Some(Kind::Html),
        "kicad_pro" | "kicad_sch" | "kicad_pcb" | "eprj3" => Some(Kind::Project),
        "pdf" => Some(Kind::Pdf),
        "zip" => Some(Kind::Zip),
        _ => None,
    }
}
fn local_drive(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'/' | b'\\')
}
fn local_path(base: Option<&Path>, s: &str) -> Option<PathBuf> {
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
    Some(path)
}

#[derive(Debug, PartialEq)]
enum LinkError {
    Invalid,
    Unsupported,
    Missing,
}

impl LinkError {
    fn message(&self, prefs: &preferences::Prefs) -> &'static str {
        match self {
            Self::Invalid => prefs.tr(
                "无法打开此路径，请检查本地链接。",
                "Invalid or blocked local path.",
            ),
            Self::Unsupported => {
                prefs.tr("不支持打开此类文件。", "This file type is not supported.")
            }
            Self::Missing => prefs.tr(
                "找不到文件或无法访问，请检查附件路径。",
                "File missing or inaccessible. Check the attachment path.",
            ),
        }
    }
}

fn target(base: Option<&Path>, file: &str) -> Result<(PathBuf, Kind), LinkError> {
    let path = local_path(base, file).ok_or(LinkError::Invalid)?;
    let k = kind(&path).ok_or(LinkError::Unsupported)?;
    let real = path.canonicalize().map_err(|_| LinkError::Missing)?;
    if !local_drive(&display(&real)) || !real.is_file() || kind(&real) != Some(k) {
        return Err(LinkError::Invalid);
    }
    Ok((real, k))
}

pub(super) fn link_location(base: Option<&Path>, url: &str) -> Option<PathBuf> {
    let file = url.split('#').next()?;
    target(base, file).ok().map(|(path, _)| path)
}

fn pdf_page(fragment: &str) -> Option<u32> {
    let page = fragment.strip_prefix("page=")?.split('&').next()?;
    page.parse().ok().filter(|&n| n > 0)
}

// Ask the shell so per-user associations and app registrations are respected.
fn has_handler(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    let ext = wide(&format!(".{ext}"));
    let mut len = 0;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_IGNOREUNKNOWN,
            ASSOCSTR_PROGID,
            ext.as_ptr(),
            null(),
            null_mut(),
            &mut len,
        )
    };
    hr >= 0 && len > 1
}

fn open_attachment(hwnd: HWND, path: &Path, kind: Kind) -> bool {
    let file = wide(&display(path));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        hwnd,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpVerb: windows_sys::w!("open"),
        lpFile: file.as_ptr(),
        nShow: SW_SHOW,
        ..Default::default()
    };
    // Browse the ZIP as a compressed folder. Never extract or run its contents.
    if kind == Kind::Zip {
        info.fMask |= SEE_MASK_CLASSNAME;
        info.lpClass = windows_sys::w!("CompressedFolder");
    }
    unsafe { ShellExecuteExW(&mut info) != 0 }
}

impl App {
    fn open_link_file(&mut self, path: &Path, kind: Kind, fragment: &str) {
        let associated = kind == Kind::Zip || has_handler(path);
        if !associated || !open_attachment(self.hwnd, path, kind) {
            let msg = if !show_in_folder(path) {
                self.prefs.tr(
                    "无法打开文件，请检查默认应用和文件路径。",
                    "Cannot open file. Check its path and default app.",
                )
            } else if !associated {
                self.prefs.tr(
                    "未设置默认应用，已在资源管理器中选中文件。",
                    "No default app. Selected the file in Explorer.",
                )
            } else {
                self.prefs.tr(
                    "无法直接打开，已在资源管理器中选中文件。",
                    "Could not open directly. Selected the file in Explorer.",
                )
            };
            self.notify(msg);
        } else if kind == Kind::Pdf
            && let Some(n) = pdf_page(fragment)
        {
            self.notify(if self.prefs.english {
                format!("PDF reference: page {n}")
            } else {
                format!("PDF 引用位置 · 第 {n} 页")
            });
        }
    }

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
            let p = match target(base, file) {
                Ok((p, Kind::Document)) => p,
                Ok((p, k)) => return self.open_link_file(&p, k, fragment),
                Err(err) => return self.notify(err.message(&self.prefs)),
            };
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
    fn local_attachments_resolve_from_markdown_links() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!("inkdown-links-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let base = dir.join("入门.md");
        let files = [
            ("04-看懂电流回路.html", Kind::Html),
            ("LED 5V.kicad_pro", Kind::Project),
            ("指示灯.eprj3", Kind::Project),
            ("练习.ZIP", Kind::Zip),
            ("离线.HTM", Kind::Html),
            ("原理图.kicad_sch", Kind::Project),
            ("板.kicad_pcb", Kind::Project),
            ("参考 手册.pdf", Kind::Pdf),
        ];
        let md = "[练习](04-看懂电流回路.html) [工程](LED%205V.kicad_pro) [嘉立创](指示灯.eprj3) [压缩包](练习.ZIP) [页面](离线.HTM) [图](原理图.kicad_sch) [板](板.kicad_pcb) [书](<参考 手册.pdf#page=332>)";
        let page = markdown::render(md, Some(&base), false, 8000);
        assert_eq!(page.links.len(), files.len());
        for ((start, _, href), (file, kind)) in page.links.iter().zip(files) {
            let path = dir.join(file);
            fs::write(&path, b"").unwrap();
            let expected = path.canonicalize().unwrap();
            let actual = target(Some(&base), href.split('#').next().unwrap());
            let menu_path = link_location(Some(&base), href);
            fs::remove_file(path).unwrap();
            assert_eq!(&page.link_at(*start).unwrap().2, href);
            assert_eq!(menu_path.as_ref(), Some(&expected), "{href}");
            assert_eq!(actual, Ok((expected, kind)), "{href}");
        }
        fs::remove_dir(&dir).unwrap();
        assert_eq!(pdf_page("page=332&zoom=100"), Some(332));
        assert_eq!(pdf_page("page=0"), None);
        assert_eq!(target(Some(&base), "gone.html"), Err(LinkError::Missing));
    }

    #[test]
    fn attachment_types_exclude_programs_and_shortcuts() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("doc.md");
        for url in [
            "file.html.exe",
            "run.bat",
            "run.ps1",
            "file.pdf.lnk",
            "install.msi",
            "page.hta",
            "run.js",
            "download.url",
            "a.zip%2ecmd",
        ] {
            assert_eq!(
                target(Some(&base), url),
                Err(LinkError::Unsupported),
                "{url}"
            );
        }
        for url in [
            "file://server/doc.html",
            r"\\server\doc.htm",
            "C:/demo.html:stream",
            "bad%00.pdf",
            "//server/a.zip",
            "file:///C:/test%2fsub.html",
        ] {
            assert_eq!(target(Some(&base), url), Err(LinkError::Invalid), "{url}");
        }
        for url in [
            "https://example.org/page.html",
            "#intro",
            "mailto:a@example.org",
        ] {
            assert!(link_location(Some(&base), url).is_none());
        }
    }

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
            assert!(target(Some(&base), s).is_err());
        }
    }
}
