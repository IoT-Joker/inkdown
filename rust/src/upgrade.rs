//! One-time import of Inkdown 1.x localStorage. Never open the old profile
//! with a database writer. Recovery, log replay and compaction all run in RAM.
use super::{
    App, book::Paper, commands, native::alert, preferences::Prefs, session::Relative,
    settings::MAX_RECENT, workspace,
};
use rusty_leveldb::{DB, in_memory};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK, MB_ICONINFORMATION};

const MAX_DATABASE: u64 = 32 * 1024 * 1024;

fn snapshot(source: &Path) -> Option<DB> {
    let mut options = in_memory();
    options.create_if_missing = false;
    options.paranoid_checks = true;
    let root = Path::new("inkdown");
    let mut remaining = MAX_DATABASE;
    for entry in fs::read_dir(source).ok()? {
        let entry = entry.ok()?;
        let file = entry.file_name();
        let name = file.to_str()?;
        if !(name == "CURRENT"
            || name.starts_with("MANIFEST-")
            || name.ends_with(".ldb")
            || name.ends_with(".sst")
            || name.ends_with(".log"))
        {
            continue;
        }
        if !entry.file_type().ok()?.is_file() {
            return None;
        }
        let file = fs::File::open(entry.path()).ok()?;
        let len = file.metadata().ok()?.len();
        remaining = remaining.checked_sub(len)?;
        let mut dest = options.env.open_writable_file(&root.join(name)).ok()?;
        if io::copy(&mut file.take(len), &mut dest).ok()? != len {
            return None;
        }
    }
    DB::open(root, options).ok()
}

// Chromium uses a one-byte tag followed by Latin-1 or little-endian UTF-16.
fn decode(bytes: &[u8]) -> Option<String> {
    let (&encoding, raw) = bytes.split_first()?;
    match encoding {
        1 => Some(raw.iter().copied().map(char::from).collect()),
        0 if raw.len().is_multiple_of(2) => {
            let units: Vec<_> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect();
            String::from_utf16(&units).ok()
        }
        _ => None,
    }
}

fn value(db: &mut DB, key: &str) -> Option<String> {
    let bytes = db.get(format!("_file://\0\x01inkdown-{key}").as_bytes())?;
    decode(&bytes)
}

fn json(db: &mut DB, key: &str) -> Value {
    value(db, key)
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

// Accept only absolute drive paths to supported documents. Do not access
// network shares, resolve links or read a single document during import.
fn path(input: &str) -> Option<PathBuf> {
    let path = input.replace('/', "\\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    let bytes = path.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || path[3..].contains(':')
        || path.chars().any(char::is_control)
        || path[3..]
            .split('\\')
            .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return None;
    }
    let p = PathBuf::from(format!(r"\\?\{path}"));
    workspace::document_path(&p).then_some(p)
}

fn key(p: &Path) -> String {
    workspace::display(p).to_lowercase()
}

fn paths(data: &Value, limit: usize) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    data.as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| path(v.as_str()?))
        .filter(|p| seen.insert(key(p)))
        .take(limit)
        .collect()
}

#[derive(Default)]
struct Previous {
    recent: Vec<PathBuf>,
    files: Vec<PathBuf>,
    selected: Option<PathBuf>,
    settings: Value,
    shortcuts: Value,
    paper: Option<Paper>,
    theme: Option<String>,
    zoom: Option<f64>,
    positions: Value,
}

fn read(root: &Path) -> Option<Previous> {
    let mut db = snapshot(&root.join("Local Storage").join("leveldb"))?;
    let session = json(&mut db, "session");
    let files = paths(&session["files"], 1024);
    let active = session["activeFile"]
        .as_str()
        .and_then(path)
        .map(|p| key(&p));
    let selected = files.iter().find(|p| Some(key(p)) == active).cloned();
    Some(Previous {
        recent: paths(&json(&mut db, "recent"), MAX_RECENT),
        files,
        selected,
        settings: json(&mut db, "settings"),
        shortcuts: json(&mut db, "shortcuts"),
        paper: export_paper(&json(&mut db, "export-options-v1")),
        theme: value(&mut db, "theme"),
        zoom: value(&mut db, "zoom").and_then(|v| v.parse::<f64>().ok()),
        positions: json(&mut db, "reading-positions-v1"),
    })
}

fn export_paper(value: &Value) -> Option<Paper> {
    let obj = value.as_object()?;
    if ![
        "pageSize",
        "orientation",
        "landscape",
        "marginMm",
        "fontSize",
        "pageNumbers",
    ]
    .iter()
    .any(|key| obj.contains_key(*key))
    {
        return None;
    }
    let mut paper = Paper {
        size: match value["pageSize"].as_str() {
            Some("A5") => 1,
            Some("Letter") => 2,
            _ => 0,
        },
        landscape: match value["orientation"].as_str() {
            Some("landscape") => true,
            Some("portrait") => false,
            _ => value["landscape"] == true,
        },
        numbers: value["pageNumbers"] == true,
        font: value["fontSize"].as_f64().unwrap_or(12.).clamp(6., 72.) as f32,
        margins: ["top", "right", "bottom", "left"].map(|key| {
            value["marginMm"][key]
                .as_f64()
                .unwrap_or(15.)
                .clamp(0., 50.) as f32
        }),
    };
    paper.validate();
    Some(paper)
}

fn import_keys(raw: &Value, prefs: &mut Prefs) -> usize {
    let mut proposed = std::collections::BTreeMap::new();
    for spec in commands::ALL {
        if prefs.shortcuts.contains_key(spec.id) {
            continue;
        }
        let old_id = match spec.id {
            "view:dual" => "view:toggleColumns",
            "view:back" => "reading:back",
            "view:forward" => "reading:forward",
            "help:update" => "help:checkUpdate",
            other => other,
        };
        if let Some(binding) = raw[old_id].as_str().and_then(commands::imported_binding)
            && binding != spec.binding(prefs)
        {
            proposed.insert(spec.id, binding);
        }
    }
    // Check the final map as a whole. This accepts swaps while preventing
    // conflicts cascading from a shortcut that fell back to its default.
    loop {
        let mut used = HashSet::new();
        let mut collisions = HashSet::new();
        for spec in commands::ALL {
            let key = proposed
                .get(spec.id)
                .map_or_else(|| spec.binding(prefs), String::as_str);
            if !key.is_empty() && !used.insert(key) {
                collisions.insert(key.to_owned());
            }
        }
        let before = proposed.len();
        proposed.retain(|_, v| !collisions.contains(v));
        if proposed.len() == before {
            break;
        }
    }
    let count = proposed.len();
    prefs
        .shortcuts
        .extend(proposed.into_iter().map(|(id, key)| (id.to_owned(), key)));
    count
}

impl Previous {
    fn preferences(&self, p: &mut Prefs) {
        let s = &self.settings;
        if let Some(i) = ["light", "dark", "github", "newsprint", "night"]
            .iter()
            .position(|t| Some(*t) == self.theme.as_deref())
        {
            p.theme = i;
        }
        for (name, dest, factor) in [
            ("fontSize", &mut p.font_size, 1.0),
            ("codeFontSize", &mut p.code_size, 1.0),
            ("lineHeight", &mut p.line_height, 100.0),
            ("orbFontSize", &mut p.orb_font, 1.0),
        ] {
            if let Some(n) = s[name].as_f64() {
                *dest = (n * factor).round() as i32;
            }
        }
        if let Some(n) = s["orbMenuOpacity"].as_f64() {
            p.orb_opacity = (n * 100.0).round() as u8;
        }
        for (name, dest) in [
            ("editorFontFamily", &mut p.face),
            ("codeFontFamily", &mut p.code_face),
        ] {
            if let Some(font) = s[name]
                .as_str()
                .filter(|font| !font.is_empty() && !font.contains(','))
            {
                *dest = font.to_owned();
            }
        }
        for (name, dest) in [
            ("openInReadingMode", &mut p.read),
            ("splitSyncScroll", &mut p.sync),
            ("orbEnabled", &mut p.orb),
            ("orbAnimations", &mut p.animations),
            ("autoPairBracket", &mut p.pair),
            ("autoPairQuote", &mut p.pair_quote),
            ("autoPairMarkdownSyntax", &mut p.pair_md),
            ("codeBlockLineNumbers", &mut p.numbers),
            ("githubAlerts", &mut p.alerts),
            ("frontMatter", &mut p.front),
            ("footnote", &mut p.footnotes),
            ("superSubScript", &mut p.super_sub),
            ("highlightSyntax", &mut p.highlights),
            ("texMathDollars", &mut p.math),
            ("texMathGfm", &mut p.math_blocks),
        ] {
            if let Some(v) = s[name].as_bool() {
                *dest = v;
            }
        }
        if let Some(n) = s["tabSize"].as_u64() {
            p.tab = n as usize;
        }
        if let Some(n) = s["listIndentation"].as_u64() {
            p.indent = n as usize;
        }
        if let Some(v) = s["lineEnding"].as_str() {
            p.crlf = v == "crlf";
        }
        if let Some(v) = s["bulletListMarker"].as_str() {
            p.bullet = ["-", "*", "+"].iter().position(|&m| m == v).unwrap_or(0);
        }
        p.validate();
    }

    fn apply(self, app: &mut App) {
        self.preferences(&mut app.prefs);
        import_keys(&self.shortcuts, &mut app.prefs);
        if let Some(paper) = self.paper {
            app.paper = paper;
        }
        app.dark = app.prefs.dark();
        if let Some(scale) = self.zoom.filter(|v| v.is_finite() && *v > 0.0) {
            app.zoom = ((scale * 100.0).round() as i32).clamp(60, 220);
        }
        app.recent = self.recent;
        app.changes.opened.clone_from(&app.recent);
        app.history.files = self.files;
        app.history.selected = self.selected;
        for pair in self
            .positions
            .as_array()
            .into_iter()
            .flatten()
            .rev()
            .take(100)
        {
            if let Some(p) = pair[0].as_str().and_then(path)
                && let Ok(place) = serde_json::from_value::<Relative>(pair[1].clone())
                && let Some(mark) = place.into_mark()
                && let Some(document) = app
                    .history
                    .files
                    .iter()
                    .chain(&app.recent)
                    .find(|v| key(v) == key(&p))
            {
                app.history.marks.entry(document.clone()).or_insert(mark);
            }
        }
        app.queue_preferences();
    }
}

pub fn first_run(app: &mut App) {
    if app.history.secondary
        || !app
            .settings
            .as_ref()
            .is_some_and(|p| matches!(p.try_exists(), Ok(false)))
    {
        return;
    }
    if let Some((root, old)) = previous_profile() {
        if let Ok(raw) = fs::read(root.join("inkdown-locale.json"))
            && let Ok(locale) = serde_json::from_slice::<Value>(&raw)
        {
            app.prefs.english = locale["locale"] == "en";
        }
        old.apply(app);
    }
}

fn previous_profile() -> Option<(PathBuf, Previous)> {
    let base = std::env::var_os("INKDOWN_RUST_HOME").or_else(|| std::env::var_os("APPDATA"))?;
    let root = PathBuf::from(base).join("Inkdown");
    // A corrupt or unsupported old database must not prevent launching Inkdown.
    let old = std::panic::catch_unwind(|| read(&root)).ok()??;
    Some((root, old))
}

/// A previous Rust installation may already have migrated its history.
/// Offer a selective import without replacing any open tab or cleared history.
pub fn import_settings(app: &mut App) {
    use crate::form::{Event, Form};
    let tr = |zh: &'static str, en: &'static str| app.prefs.tr(zh, en);
    let Some((_, old)) = previous_profile() else {
        alert(
            app.hwnd,
            tr(
                "未找到可读取的原版 Inkdown 配置。",
                "Could not find a readable Inkdown 1.x profile.",
            ),
            MB_ICONINFORMATION,
        );
        return;
    };
    let mut prefs = app.prefs.clone();
    let count = import_keys(&old.shortcuts, &mut prefs);
    let total = old.shortcuts.as_object().map_or(0, |v| v.len());
    let paper = old.paper.filter(|v| *v != app.paper);
    let form = Form::new(
        app.hwnd,
        tr("从原版导入", "Import from Inkdown 1.x"),
        474,
        236,
    );
    form.label(
        10,
        tr(
            "选择要合并的设置。已打开的标签和最近记录会保留。",
            "Choose settings to import. Tabs and recent files stay unchanged.",
        ),
        [20, 18, 442, 26],
    );
    form.check(
        11,
        &format!(
            "{}  ({count}/{total})",
            tr("自定义快捷键", "Custom shortcuts")
        ),
        count > 0,
        [20, 54, 430, 26],
    );
    form.enable(11, count > 0);
    form.label(
        12,
        tr(
            "跳过重复、不支持或已被占用的快捷键。",
            "Identical, unsupported or conflicting keys are skipped.",
        ),
        [40, 82, 410, 24],
    );
    form.check(
        13,
        tr(
            "用原版导出设置替换当前设置",
            "Replace current export settings",
        ),
        false,
        [20, 117, 430, 26],
    );
    form.enable(13, paper.is_some());
    let desc = if let Some(p) = paper {
        format!(
            "{}  ·  {}  ·  {} pt",
            ["A4", "A5", "Letter"][p.size],
            if p.landscape {
                tr("横向", "Landscape")
            } else {
                tr("纵向", "Portrait")
            },
            p.font
        )
    } else {
        tr(
            "未找到不同的导出设置。",
            "No different export settings found.",
        )
        .to_owned()
    };
    form.label(14, &desc, [40, 145, 410, 24]);
    form.button(IDCANCEL, tr("取消", "Cancel"), [248, 184, 94, 32]);
    form.button(IDOK, tr("导入", "Import"), [356, 184, 96, 32]);
    form.enable(IDOK, count > 0);
    let mut apply = None;
    form.run(
        if count > 0 {
            11
        } else if paper.is_some() {
            13
        } else {
            IDCANCEL
        },
        |event| {
            match event {
                Event::Command(11 | 13, _) => {
                    form.enable(IDOK, form.checked(11) || form.checked(13))
                }
                Event::Command(IDOK, _) => {
                    apply = Some((form.checked(11), form.checked(13)));
                    return true;
                }
                _ => {}
            }
            false
        },
    );
    if let Some((keys, export)) = apply {
        if keys {
            app.prefs.shortcuts = prefs.shortcuts;
            commands::rebuild(app);
        }
        if export && let Some(p) = paper {
            app.paper = p;
        }
        app.notify(app.prefs.tr("已导入所选设置", "Selected settings imported"));
        app.persist();
        app.redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn import_keyboard_preserves_swaps_and_skips_conflicts() {
        let mut prefs = Prefs::default();
        prefs
            .shortcuts
            .insert("edit:find".into(), "Ctrl+Alt+F".into());
        let raw = json!({
            "file:open":"Ctrl+S", "file:save":"CmdOrCtrl+O", "file:print":"Ctrl+N",
            "file:new":"Ctrl+W", "edit:find":"Ctrl+G", "format:strong":"Shift+B",
            "edit:undo":"Cmd+Z","view:toggleColumns":"Ctrl+Alt+PageUp", "bad":"Alt+P",
            "format:italic":"Ctrl+Shift+Delete", "edit:redo":"Ctrl+;"
        });
        assert_eq!(import_keys(&raw, &mut prefs), 4);
        assert_eq!(prefs.shortcuts["file:save"], "Ctrl+O");
        assert_eq!(prefs.shortcuts["file:open"], "Ctrl+S");
        assert_eq!(prefs.shortcuts["edit:find"], "Ctrl+Alt+F");
        assert_eq!(prefs.shortcuts["view:dual"], "Ctrl+Alt+PageUp");
        assert_eq!(prefs.shortcuts["edit:redo"], "Ctrl+;");
        assert_eq!(import_keys(&raw, &mut prefs), 0);
    }
    #[test]
    fn original_export_units_and_safe_fallbacks() {
        let p=export_paper(&json!({"pageSize":"A5","orientation":"landscape","marginMm":{"top":9.5,"right":11,"bottom":22,"left":18},"fontSize":13.5,"pageNumbers":true})).unwrap();
        assert_eq!(
            (p.size, p.landscape, p.numbers, p.font),
            (1, true, true, 13.5)
        );
        assert_eq!(p.margins, [9.5, 11., 22., 18.]);
        let p=export_paper(&json!({"pageSize":"Letter","landscape":true,"orientation":"portrait","fontSize":80,"marginMm":{"right":"5","top":-3}})).unwrap();
        assert_eq!((p.size, p.landscape, p.font), (2, false, 72.));
        assert_eq!(p.margins, [0., 15., 15., 15.]);
        assert!(export_paper(&Value::Null).is_none());
    }
    #[test]
    fn chromium_values_and_windows_paths() {
        let mut bytes = vec![0];
        bytes.extend("中文🖊".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(decode(&bytes).as_deref(), Some("中文🖊"));
        assert_eq!(decode(b"\x01caf\xe9").as_deref(), Some("café"));
        assert!(decode(&[0, 3]).is_none());
        assert!(decode(&[0, 0, 216]).is_none());
        assert!(decode(&[2]).is_none());
        let input = json!([
            "E:/示例/A.md",
            r"e:\示例\a.md",
            r"\\server\file.md",
            "E:/x.exe",
            r"\\.\pipe\test.md",
            "relative.md",
            "E:/a.md:bad.md",
            "E:/b.txt"
        ]);
        assert_eq!(
            paths(&input, 12),
            [
                PathBuf::from(r"\\?\E:\示例\A.md"),
                PathBuf::from(r"\\?\E:\b.txt")
            ]
        );
    }

    #[test]
    fn imports_reading_options_without_enabling_writes_or_updates() {
        let old = Previous {
            theme: Some("night".into()),
            settings: json!({"fontSize":18, "lineHeight":1.72,"orbMenuOpacity":0.92,
                "codeFontSize":300,"tabSize":2,"editorFontFamily":"微软雅黑",
                "orbEnabled":true, "autoSave":true, "autoCheckUpdate":true}),
            ..Previous::default()
        };
        let mut prefs = Prefs::default();
        old.preferences(&mut prefs);
        assert_eq!(
            (
                prefs.theme,
                prefs.font_size,
                prefs.line_height,
                prefs.orb_opacity
            ),
            (4, 18, 172, 92)
        );
        assert_eq!((prefs.tab, prefs.code_size), (2, 26));
        assert_eq!(prefs.face, "微软雅黑");
        assert!(prefs.session && prefs.orb && !prefs.auto_save && !prefs.auto_check);
    }

    #[test]
    #[ignore = "use an explicitly supplied legacy profile for a read-only compatibility check"]
    fn inspect_legacy_profile() {
        let path = std::env::var_os("INKDOWN_QA_LEGACY").expect("missing QA path");
        let data = read(Path::new(&path)).expect("legacy database");
        println!(
            "recent={} tabs={} selected={} settings={} marks={} theme={} zoom={}",
            data.recent.len(),
            data.files.len(),
            data.selected.is_some(),
            data.settings.is_object(),
            data.positions.as_array().map_or(0, Vec::len),
            data.theme.is_some(),
            data.zoom.is_some()
        );
        assert!(!data.recent.is_empty() || !data.files.is_empty() || data.settings.is_object());
    }
}
