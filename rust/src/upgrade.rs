//! One-time import of Inkdown 1.x localStorage. Never open the old profile
//! with a database writer. Recovery, log replay and compaction all run in RAM.
use super::{
    App,
    book::Paper,
    commands,
    native::alert,
    preferences::Prefs,
    session::Relative,
    settings::{self, MAX_RECENT},
    workspace,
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
const MAX_SESSION: usize = 1024;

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
    workspace::display(p).replace('/', "\\").to_lowercase()
}

pub(super) fn append_paths(current: &mut Vec<PathBuf>, legacy: &[PathBuf], limit: usize) {
    let available = limit.saturating_sub(current.len());
    if available == 0 {
        return;
    }
    let mut seen: HashSet<_> = current.iter().map(|p| key(p)).collect();
    current.extend(
        legacy
            .iter()
            .filter(|p| seen.insert(key(p)))
            .take(available)
            .cloned(),
    );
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
    english: Option<bool>,
    shortcuts: Value,
    paper: Option<Paper>,
    theme: Option<String>,
    zoom: Option<f64>,
    positions: Value,
}

fn from_db(db: &mut DB) -> Previous {
    let session = json(db, "session");
    let files = paths(&session["files"], MAX_SESSION);
    let active = session["activeFile"]
        .as_str()
        .and_then(path)
        .map(|p| key(&p));
    let selected = files.iter().find(|p| Some(key(p)) == active).cloned();
    Previous {
        recent: paths(&json(db, "recent"), MAX_RECENT),
        files,
        selected,
        settings: json(db, "settings"),
        english: None,
        shortcuts: json(db, "shortcuts"),
        paper: export_paper(&json(db, "export-options-v1")),
        theme: value(db, "theme"),
        zoom: value(db, "zoom").and_then(|v| v.parse::<f64>().ok()),
        positions: json(db, "reading-positions-v1"),
    }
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
        if let Some(english) = self.english {
            p.english = english;
        }
        // Only migrate explicitly stored booleans. Missing keys keep native defaults.
        if let Some(enabled) = s["autoSave"].as_bool() {
            p.auto_save = enabled;
        }
        if let Some(delay) = s["autoSaveDelay"].as_u64() {
            p.save_ms = delay;
        }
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
            // autoCheck is a Muya engine option, unrelated to app updates.
            ("autoCheckUpdate", &mut p.auto_check),
            ("preferLooseListItem", &mut p.loose),
            ("spellcheckEnabled", &mut p.spelling),
            ("disableHtml", &mut p.raw_html),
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
        if let Some(hide) = s["hideQuickInsertHint"].as_bool() {
            p.quick_hint = !hide;
        }
        if let Some(hide) = s["hideLinkPopup"].as_bool() {
            p.link_hint = !hide;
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

    fn apply(self, app: &mut App, stored: &Value) {
        // App::from_settings has filled missing fields with today's defaults.
        // Only keys actually saved by Rust (including false and {}) win.
        let mut prefs = app.prefs.clone();
        self.preferences(&mut prefs);
        if let Some(options) = stored["options"].as_object() {
            let mut merged = serde_json::json!(prefs);
            for (name, value) in options {
                merged[name] = value.clone();
            }
            let Ok(explicit) = serde_json::from_value::<Prefs>(merged) else {
                return;
            };
            prefs = explicit;
            prefs.validate();
        } else if stored["dark"].is_boolean() {
            // Early Rust builds only saved a top-level dark flag.
            prefs.theme = app.prefs.theme;
        }
        if stored["options"].get("shortcuts").is_none() {
            import_keys(&self.shortcuts, &mut prefs);
        }
        app.prefs = prefs;
        if stored.get("paper").is_none()
            && let Some(paper) = self.paper
        {
            app.paper = paper;
        }
        app.dark = app.prefs.dark();
        if stored.get("zoom").is_none()
            && let Some(scale) = self.zoom.filter(|v| v.is_finite() && *v > 0.0)
        {
            app.zoom = ((scale * 100.0).round() as i32).clamp(60, 220);
        }
        append_paths(&mut app.recent, &self.recent, MAX_RECENT);
        app.changes.legacy_recent = Some(self.recent);
        if app.prefs.session {
            if app.history.files.is_empty() {
                app.history.selected = self.selected;
            }
            append_paths(&mut app.history.files, &self.files, MAX_SESSION);
        }
        // Persist through the normal locked merge, after recover_session has
        // moved the startup paths into tabs and the deferred restore queue.
        app.queue_preferences();
        if !app.prefs.resume {
            return;
        }
        let mut marked: HashSet<_> = app.history.marks.keys().map(|p| key(p)).collect();
        for pair in self
            .positions
            .as_array()
            .into_iter()
            .flatten()
            .rev()
            .take(100)
        {
            if let Some(id) = pair[0].as_str().and_then(path).map(|p| key(&p))
                && !marked.contains(&id)
                && let Ok(place) = serde_json::from_value::<Relative>(pair[1].clone())
                && let Some(mark) = place.into_mark()
                && let Some(document) = app
                    .history
                    .files
                    .iter()
                    .chain(&app.recent)
                    .find(|v| key(v) == id)
            {
                marked.insert(id);
                app.history.marks.entry(document.clone()).or_insert(mark);
            }
        }
    }
}

pub fn first_run(app: &mut App) {
    let Some(path) = app.settings.as_deref() else {
        return;
    };
    if let Ok(stored) = settings::read_preferences(path) {
        import_once(app, &stored, previous_profile);
    }
}

fn import_once(app: &mut App, stored: &Value, load: impl FnOnce() -> Option<Previous>) {
    if app.history.secondary
        || stored[settings::LEGACY_IMPORTED] == true
        || app.changes.legacy_recent.is_some()
    {
        return;
    }
    if let Some(old) = load() {
        old.apply(app, stored);
    }
}

fn previous_profile() -> Option<Previous> {
    let base = std::env::var_os("INKDOWN_RUST_HOME").or_else(|| std::env::var_os("APPDATA"))?;
    read_profile(&PathBuf::from(base).join("Inkdown"))
}
fn read_profile(root: &Path) -> Option<Previous> {
    // A corrupt or unsupported old database must not prevent launching Inkdown.
    let mut old = std::panic::catch_unwind(|| {
        let mut db = snapshot(&root.join("Local Storage").join("leveldb"))?;
        Some(from_db(&mut db))
    })
    .ok()??;
    if let Ok(raw) = fs::read(root.join("inkdown-locale.json"))
        && let Ok(locale) = serde_json::from_slice::<Value>(&raw)
    {
        old.english = match locale["locale"].as_str() {
            Some("en") => Some(true),
            Some("zh-CN") => Some(false),
            _ => None,
        };
    }
    Some(old)
}

/// A previous Rust installation may already have migrated its history.
/// Offer a selective import without replacing any open tab or cleared history.
pub fn import_settings(app: &mut App) {
    use crate::form::{Event, Form};
    let tr = |zh: &'static str, en: &'static str| app.prefs.tr(zh, en);
    let Some(old) = previous_profile() else {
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
    fn imports_saved_editor_and_app_update_options() {
        let old = Previous {
            theme: Some("night".into()),
            settings: json!({"fontSize":18, "lineHeight":1.72,"orbMenuOpacity":0.92,
                "codeFontSize":300,"tabSize":2,"editorFontFamily":"微软雅黑",
                "orbEnabled":true, "autoSave":true, "autoSaveDelay":2300,
                "preferLooseListItem":true, "spellcheckEnabled":true, "disableHtml":true,
                "hideQuickInsertHint":true, "hideLinkPopup":true,
                "autoCheck":false, "autoCheckUpdate":true}),
            ..Previous::default()
        };
        let mut prefs = Prefs {
            auto_check: false,
            ..Prefs::default()
        };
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
        assert!(prefs.session && prefs.orb && prefs.auto_save && prefs.auto_check);
        assert_eq!(prefs.save_ms, 2300);
        assert!(prefs.loose && prefs.spelling && prefs.raw_html);
        assert!(!prefs.quick_hint && !prefs.link_hint);
    }

    #[test]
    fn engine_auto_check_and_invalid_values_never_change_the_app_switch() {
        for (initial, settings, expected) in [
            (
                true,
                json!({"autoCheck":true, "autoCheckUpdate":false}),
                false,
            ),
            (true, json!({"autoCheck":false}), true),
            (false, json!({"autoCheck":true}), false),
            (true, json!({"autoCheckUpdate":"false"}), true),
        ] {
            let mut prefs = Prefs {
                auto_check: initial,
                ..Prefs::default()
            };
            Previous {
                settings,
                ..Previous::default()
            }
            .preferences(&mut prefs);
            assert_eq!(prefs.auto_check, expected);
        }
    }

    #[test]
    fn two_full_histories_remain_reachable_and_unique() {
        let mut app = App {
            recent: (0..12)
                .map(|n| path(&format!("D:/recent-{n}.md")).unwrap())
                .collect(),
            ..Default::default()
        };
        let legacy = Previous {
            recent: (12..24)
                .map(|n| path(&format!("D:/recent-{n}.md")).unwrap())
                .collect(),
            ..Default::default()
        };
        import_once(&mut app, &json!({}), || Some(legacy));
        assert_eq!(app.recent.len(), 24);
        assert!(app.recent[23].ends_with("recent-23.md"));
        assert!(!app.prefs.auto_save);
    }
    #[test]
    #[ignore = "read-only legacy profile inspection"]
    fn inspect_legacy_profile() {
        let root =
            PathBuf::from(std::env::var_os("INKDOWN_QA_LEGACY").expect("set INKDOWN_QA_LEGACY"));
        let old = read_profile(&root).expect("readable Chromium local storage");
        let counts = (old.recent.len(), old.files.len(), old.selected.is_some());
        let mut app = App::default();
        import_once(&mut app, &json!({}), || Some(old));
        assert_eq!(
            (
                app.recent.len(),
                app.history.files.len(),
                app.history.selected.is_some()
            ),
            counts
        );
        eprintln!(
            "restored recent={}, tabs={}, selected={}, marks={}",
            counts.0,
            counts.1,
            counts.2,
            app.history.marks.len()
        );
        assert!(counts.0 > 0 || counts.1 > 0);
    }
    #[test]
    fn electron_16_storage_restores_the_active_tab_and_reading_position() {
        // Synthetic Chromium file:// origin. Never resolve an actual profile or document.
        let mut db = DB::open("fixture", in_memory()).unwrap();
        for (name, data) in [
            ("recent", json!(["D:/新建.md", "D:/other.txt"])),
            (
                "session",
                json!({"files":["D:/other.txt","D:/新建.md","d:/OTHER.txt"],
                               "activeFile":"d:/新建.MD"}),
            ),
            (
                "settings",
                json!({"autoCheckUpdate":false,"autoCheck":true,"autoSave":false}),
            ),
            (
                "reading-positions-v1",
                json!([["d:/新建.md",
                {"heading":"title","fraction":0.25,"progress":0.5}]]),
            ),
        ] {
            let mut bytes = vec![0];
            bytes.extend(data.to_string().encode_utf16().flat_map(u16::to_le_bytes));
            db.put(format!("_file://\0\x01inkdown-{name}").as_bytes(), &bytes)
                .unwrap();
        }
        db.put(b"_file://\0\x01inkdown-theme", b"\x01night")
            .unwrap();
        db.put(b"_file://\0\x01inkdown-zoom", b"\x011.2").unwrap();
        let mut app = App::default();
        app.prefs.auto_check = true;
        import_once(&mut app, &json!({}), || Some(from_db(&mut db)));
        assert_eq!((app.prefs.theme, app.zoom), (4, 120));
        assert!(!app.prefs.auto_check && !app.prefs.auto_save);
        assert_eq!(
            app.recent,
            [
                PathBuf::from(r"\\?\D:\新建.md"),
                PathBuf::from(r"\\?\D:\other.txt")
            ]
        );
        assert_eq!(
            app.history.files,
            [app.recent[1].clone(), app.recent[0].clone()]
        );
        assert_eq!(app.history.selected.as_ref(), Some(&app.recent[0]));
        let mark = &app.history.marks[&app.recent[0]];
        assert_eq!(json!(mark)["relative"]["fraction"], 0.25);
    }

    #[test]
    fn beta_keeps_explicit_preferences_recent_order_and_active_tab() {
        let stored = json!({"options":{"auto_check":false,"auto_save":false,"theme":1,"font_size":19,
                             "english":false,"shortcuts":{}}, "paper":{"size":2},"zoom":90,
                             "recent":["D:/beta.md","D:/x.md"]});
        let mut app = App {
            prefs: serde_json::from_value(stored["options"].clone()).unwrap(),
            recent: crate::settings::recent_list(&stored),
            zoom: 90,
            paper: Paper {
                size: 2,
                ..Paper::default()
            },
            ..App::default()
        };
        app.history.files = vec![PathBuf::from("D:/beta.md")];
        app.history.selected = Some(app.history.files[0].clone());
        app.history
            .marks
            .insert(app.history.files[0].clone(), Default::default());
        import_once(&mut app, &stored, || {
            Some(Previous {
                settings: json!({"fontSize":15,"autoSave":true,"autoCheckUpdate":true,"tabSize":3}),
                theme: Some("night".into()),
                english: Some(true),
                zoom: Some(1.5),
                paper: Some(Paper::default()),
                shortcuts: json!({"edit:find":"Ctrl+Alt+F"}),
                recent: paths(&json!(["d:/X.MD", "D:/old.md"]), 12),
                files: paths(&json!(["d:/BETA.md", "D:/old.md"]), 12),
                selected: path("D:/old.md"),
                positions: json!([["d:/beta.md",{"heading":null,"fraction":0.5,"progress":0.5}]]),
            })
        });
        assert_eq!(
            (app.prefs.theme, app.prefs.font_size, app.prefs.tab),
            (1, 19, 3)
        );
        assert!(!app.prefs.auto_check && !app.prefs.auto_save && !app.prefs.english);
        assert!(app.prefs.shortcuts.is_empty());
        assert_eq!((app.zoom, app.paper.size), (90, 2));
        assert_eq!(
            app.recent,
            [
                PathBuf::from("D:/beta.md"),
                PathBuf::from("D:/x.md"),
                PathBuf::from(r"\\?\D:\old.md")
            ]
        );
        assert_eq!(
            app.history.files,
            [app.recent[0].clone(), app.recent[2].clone()]
        );
        assert_eq!(app.history.selected.as_ref(), Some(&app.recent[0]));
        assert_eq!(app.history.marks.len(), 1);
        assert!(json!(app.history.marks.values().next().unwrap())["relative"].is_null());
    }

    #[test]
    fn beta_without_update_key_inherits_opt_out_but_disabled_restore_stays_disabled() {
        let stored = json!({"options":{"session":false,"resume":false,"auto_save":true}});
        let mut app = App {
            prefs: serde_json::from_value(stored["options"].clone()).unwrap(),
            ..Default::default()
        };
        app.prefs.auto_check = true;
        import_once(&mut app, &stored, || {
            Some(Previous {
                settings: json!({"autoCheckUpdate":false,"autoSave":false}),
                recent: paths(&json!(["D:/old.md"]), 12),
                files: paths(&json!(["D:/old.md"]), 12),
                selected: path("D:/old.md"),
                positions: json!([["d:/old.md",{"heading":null,"fraction":0.5,"progress":0.5}]]),
                ..Previous::default()
            })
        });
        assert!(app.prefs.auto_save && !app.prefs.auto_check);
        assert_eq!(app.recent.len(), 1);
        assert!(app.history.files.is_empty() && app.history.selected.is_none());
        assert!(app.history.marks.is_empty());
    }

    #[test]
    fn migrated_or_secondary_windows_never_probe_the_old_profile() {
        let mut app = App::default();
        import_once(
            &mut app,
            &json!({"legacyImportedV2":true,"recent":[]}),
            || unreachable!(),
        );
        app.history.secondary = true;
        import_once(&mut app, &json!({}), || unreachable!());
        assert!(app.changes.legacy_recent.is_none());
    }
}
