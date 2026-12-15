use super::*;
use form::{Event, Form};
use preferences::Prefs;

pub struct Spec {
    pub group: usize,
    pub id: &'static str,
    cn: &'static str,
    en: &'static str,
    key: &'static str,
}
impl Spec {
    pub fn title(&self, prefs: &Prefs) -> &'static str {
        if prefs.english { self.en } else { self.cn }
    }
    pub(crate) fn binding<'a>(&'a self, prefs: &'a Prefs) -> &'a str {
        prefs
            .shortcuts
            .get(self.id)
            .map_or(self.key, |k| k.as_str())
    }
    pub fn menu(&self, prefs: &Prefs) -> String {
        let mut label = self.title(prefs).to_string();
        let keys = self.binding(prefs);
        if !keys.is_empty() {
            label.push('\t');
            label.push_str(keys);
        }
        label
    }
    fn listed(&self, prefs: &Prefs, query: &str) -> bool {
        let fields = [self.cn, self.en, self.id, self.binding(prefs)].map(str::to_lowercase);
        query
            .split_whitespace()
            .all(|word| fields.iter().any(|v| v.contains(word)))
    }
}
macro_rules! cmd {
    ($group:expr,$id:expr,$cn:expr,$en:expr,$key:expr) => {
        Spec {
            group: $group,
            id: $id,
            cn: $cn,
            en: $en,
            key: $key,
        }
    };
}
pub const ALL: &[Spec] = &[
    cmd!(0, "file:new", "新建", "New", "Ctrl+N"),
    cmd!(0, "file:open", "打开文件…", "Open…", "Ctrl+O"),
    cmd!(
        0,
        "file:openFolder",
        "打开文件夹…",
        "Open folder…",
        "Ctrl+Shift+O"
    ),
    cmd!(0, "file:save", "保存", "Save", "Ctrl+S"),
    cmd!(0, "file:saveAs", "另存为…", "Save as…", "Ctrl+Shift+S"),
    cmd!(0, "file:saveAll", "全部保存", "Save all", "Ctrl+Alt+S"),
    cmd!(0, "file:closeTab", "关闭标签页", "Close tab", "Ctrl+W"),
    cmd!(
        0,
        "file:reopenClosed",
        "重新打开关闭的标签页",
        "Reopen closed tab",
        "Ctrl+Shift+T"
    ),
    cmd!(
        0,
        "file:newWindow",
        "在新窗口打开",
        "Open in new window",
        ""
    ),
    cmd!(0, "file:switcher", "快速切换…", "Quick switch…", "Ctrl+E"),
    cmd!(0, "file:nextTab", "下一个标签页", "Next tab", "Ctrl+Tab"),
    cmd!(
        0,
        "file:previousTab",
        "上一个标签页",
        "Previous tab",
        "Ctrl+Shift+Tab"
    ),
    cmd!(0, "file:exportHtml", "导出为 HTML…", "Export HTML…", ""),
    cmd!(0, "file:exportPdf", "导出为 PDF…", "Export PDF…", ""),
    cmd!(0, "file:exportDocx", "导出为 Word…", "Export Word…", ""),
    cmd!(0, "file:print", "打印…", "Print…", "Ctrl+P"),
    cmd!(0, "app:preferences", "偏好设置…", "Preferences…", "Ctrl+,"),
    cmd!(
        0,
        "app:importLegacy",
        "从原版导入…",
        "Import from Inkdown 1.x…",
        ""
    ),
    cmd!(0, "file:quit", "退出", "Exit", "Alt+F4"),
    cmd!(1, "edit:undo", "撤销", "Undo", "Ctrl+Z"),
    cmd!(1, "edit:redo", "重做", "Redo", "Ctrl+Shift+Z"),
    cmd!(1, "edit:cut", "剪切", "Cut", "Ctrl+X"),
    cmd!(1, "edit:copy", "复制", "Copy", "Ctrl+C"),
    cmd!(1, "edit:paste", "粘贴", "Paste", "Ctrl+V"),
    cmd!(
        1,
        "edit:pastePlain",
        "粘贴为纯文本",
        "Paste as plain text",
        "Ctrl+Shift+V"
    ),
    cmd!(1, "edit:selectAll", "全选", "Select all", "Ctrl+A"),
    cmd!(
        1,
        "edit:copyMarkdown",
        "复制为 Markdown",
        "Copy Markdown",
        ""
    ),
    cmd!(1, "edit:copyHtml", "复制为 HTML", "Copy HTML", ""),
    cmd!(
        1,
        "edit:insertTime",
        "插入日期与时间",
        "Insert date and time",
        ""
    ),
    cmd!(
        1,
        "edit:duplicate",
        "复制当前段落",
        "Duplicate paragraph",
        "Ctrl+D"
    ),
    cmd!(
        1,
        "edit:insertParagraph",
        "在下方插入段落",
        "Insert paragraph below",
        ""
    ),
    cmd!(
        1,
        "edit:deleteParagraph",
        "删除当前段落",
        "Delete paragraph",
        "Ctrl+Shift+D"
    ),
    cmd!(1, "edit:lineLF", "换行符 LF", "Line endings LF", ""),
    cmd!(1, "edit:lineCRLF", "换行符 CRLF", "Line endings CRLF", ""),
    cmd!(1, "edit:find", "查找…", "Find…", "Ctrl+F"),
    cmd!(1, "edit:replace", "查找替换…", "Replace…", "Ctrl+H"),
    cmd!(
        1,
        "edit:findInFolder",
        "在文件夹中查找…",
        "Find in folder…",
        "Ctrl+Shift+F"
    ),
    cmd!(2, "paragraph:h1", "一级标题", "Heading 1", "Ctrl+1"),
    cmd!(2, "paragraph:h2", "二级标题", "Heading 2", "Ctrl+2"),
    cmd!(2, "paragraph:h3", "三级标题", "Heading 3", "Ctrl+3"),
    cmd!(2, "paragraph:h4", "四级标题", "Heading 4", "Ctrl+4"),
    cmd!(2, "paragraph:h5", "五级标题", "Heading 5", "Ctrl+5"),
    cmd!(2, "paragraph:h6", "六级标题", "Heading 6", "Ctrl+6"),
    cmd!(2, "paragraph:p", "正文", "Paragraph", "Ctrl+0"),
    cmd!(2, "paragraph:ul", "无序列表", "Bullet list", "Ctrl+Shift+8"),
    cmd!(
        2,
        "paragraph:ol",
        "有序列表",
        "Numbered list",
        "Ctrl+Shift+7"
    ),
    cmd!(2, "paragraph:task", "任务列表", "Task list", "Ctrl+Shift+9"),
    cmd!(2, "paragraph:quote", "引用", "Quote", "Ctrl+Shift+Q"),
    cmd!(2, "paragraph:code", "代码块", "Code block", "Ctrl+Shift+K"),
    cmd!(2, "paragraph:math", "公式块", "Math block", "Ctrl+Shift+M"),
    cmd!(2, "paragraph:table", "插入表格…", "Insert table…", ""),
    cmd!(2, "paragraph:hr", "分隔线", "Horizontal rule", ""),
    cmd!(2, "paragraph:frontMatter", "文档前言", "Front matter", ""),
    cmd!(2, "paragraph:callout", "提示块", "Note", ""),
    cmd!(2, "paragraph:tip", "建议块", "Tip", ""),
    cmd!(2, "paragraph:warning", "警告块", "Warning", ""),
    cmd!(2, "paragraph:details", "折叠区块", "Details", ""),
    cmd!(2, "paragraph:toc", "文档目录", "Table of contents", ""),
    cmd!(
        2,
        "paragraph:mermaid",
        "Mermaid 流程图",
        "Mermaid flowchart",
        ""
    ),
    cmd!(
        2,
        "paragraph:plantuml",
        "PlantUML 时序图",
        "PlantUML sequence",
        ""
    ),
    cmd!(
        2,
        "paragraph:vega",
        "Vega-Lite 柱状图",
        "Vega-Lite chart",
        ""
    ),
    cmd!(3, "format:strong", "加粗", "Bold", "Ctrl+B"),
    cmd!(3, "format:emphasis", "斜体", "Italic", "Ctrl+I"),
    cmd!(3, "format:underline", "下划线", "Underline", "Ctrl+U"),
    cmd!(3, "format:strike", "删除线", "Strikethrough", "Alt+Shift+5"),
    cmd!(
        3,
        "format:inlineCode",
        "行内代码",
        "Inline code",
        "Ctrl+Shift+`"
    ),
    cmd!(3, "format:highlight", "高亮", "Highlight", "Ctrl+Shift+H"),
    cmd!(
        3,
        "format:inlineMath",
        "行内公式",
        "Inline math",
        "Ctrl+Shift+E"
    ),
    cmd!(3, "format:superscript", "上标", "Superscript", ""),
    cmd!(3, "format:subscript", "下标", "Subscript", ""),
    cmd!(3, "format:kbd", "键帽", "Keyboard shortcut", ""),
    cmd!(3, "format:link", "插入链接", "Insert link", "Ctrl+L"),
    cmd!(
        3,
        "format:image",
        "插入图片…",
        "Insert image…",
        "Ctrl+Shift+I"
    ),
    cmd!(3, "format:footnote", "脚注", "Footnote", ""),
    cmd!(3, "format:clear", "清除格式", "Clear formatting", "Ctrl+\\"),
    cmd!(
        4,
        "view:toggleSidebar",
        "显示或隐藏侧边栏",
        "Toggle sidebar",
        "Ctrl+Shift+L"
    ),
    cmd!(
        4,
        "view:toggleOutline",
        "文档大纲",
        "Outline",
        "Ctrl+Shift+1"
    ),
    cmd!(4, "view:files", "文件浏览器", "Files", "Ctrl+Shift+2"),
    cmd!(
        4,
        "app:commandPalette",
        "命令面板…",
        "Command palette…",
        "Ctrl+Shift+P"
    ),
    cmd!(4, "view:live", "编辑", "Edit", ""),
    cmd!(
        4,
        "view:toggleReading",
        "阅读与编辑切换",
        "Read or edit",
        "Ctrl+R"
    ),
    cmd!(
        4,
        "view:toggleSource",
        "循环切换视图",
        "Cycle view",
        "Ctrl+/"
    ),
    cmd!(
        4,
        "view:toggleSplit",
        "源码预览",
        "Source preview",
        "Ctrl+Alt+P"
    ),
    cmd!(4, "view:dual", "双页", "Two pages", "Ctrl+Alt+2"),
    cmd!(4, "view:back", "返回原位置", "Go back", "Alt+Left"),
    cmd!(4, "view:forward", "前进", "Go forward", "Alt+Right"),
    cmd!(4, "view:toggleFocus", "专注模式", "Focus mode", "F8"),
    cmd!(
        4,
        "view:toggleTypewriter",
        "打字机模式",
        "Typewriter mode",
        "F9"
    ),
    cmd!(4, "view:toggleTheme", "选择主题…", "Choose theme…", ""),
    cmd!(4, "view:orb", "工具圆盘", "Floating tools", ""),
    cmd!(4, "view:zoomIn", "放大", "Zoom in", "Ctrl+="),
    cmd!(4, "view:zoomOut", "缩小", "Zoom out", "Ctrl+-"),
    cmd!(
        4,
        "view:zoomReset",
        "还原缩放",
        "Actual size",
        "Ctrl+Shift+0"
    ),
    cmd!(4, "view:fullscreen", "全屏", "Fullscreen", "F11"),
    cmd!(
        5,
        "help:shortcuts",
        "键盘快捷键…",
        "Keyboard shortcuts…",
        "Ctrl+Shift+/"
    ),
    cmd!(5, "help:repo", "项目主页", "Project website", ""),
    cmd!(5, "help:feedback", "问题反馈", "Report a problem", ""),
    cmd!(5, "help:update", "检查更新", "Check for updates", ""),
    cmd!(
        5,
        "help:about",
        "关于 Inkdown Rust",
        "About Inkdown Rust",
        ""
    ),
];
const CN: [&str; 6] = [
    "文件(&F)",
    "编辑(&E)",
    "段落(&P)",
    "格式(&O)",
    "视图(&V)",
    "帮助(&H)",
];
const EN: [&str; 6] = ["&File", "&Edit", "&Paragraph", "F&ormat", "&View", "&Help"];
const FIRST: usize = 1000;
const RECENT: usize = 1500;
const CLEAR: usize = 1520;

pub fn chord(k: u16) -> Option<String> {
    shortcut(k, down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT))
}

fn shortcut(k: u16, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    if !ctrl && !alt && !(VK_F1..=VK_F24).contains(&k) {
        return None;
    }
    let mut keys = String::new();
    if ctrl {
        keys.push_str("Ctrl+");
    }
    if alt {
        keys.push_str("Alt+");
    }
    if shift {
        keys.push_str("Shift+");
    }
    match k {
        VK_0..=VK_9 | VK_A..=VK_Z => keys.push(char::from(k as u8)),
        VK_F1..=VK_F24 => keys.push_str(&format!("F{}", k - VK_F1 + 1)),
        _ => keys.push_str(match k {
            VK_TAB => "Tab",
            VK_LEFT => "Left",
            VK_RIGHT => "Right",
            VK_UP => "Up",
            VK_DOWN => "Down",
            VK_OEM_PLUS | VK_ADD => "=",
            VK_OEM_MINUS | VK_SUBTRACT => "-",
            VK_OEM_COMMA => ",",
            VK_OEM_PERIOD => ".",
            VK_OEM_2 => "/",
            VK_OEM_3 => "\u{60}",
            VK_OEM_5 => "\\",
            VK_OEM_4 => "[",
            VK_OEM_6 => "]",
            VK_SPACE => "Space",
            VK_RETURN => "Enter",
            VK_HOME => "Home",
            VK_END => "End",
            VK_DELETE => "Delete",
            VK_INSERT => "Insert",
            VK_BACK => "Backspace",
            VK_PRIOR => "PageUp",
            VK_NEXT => "PageDown",
            VK_OEM_1 => ";",
            VK_OEM_7 => "'",
            _ => return None,
        }),
    }
    Some(keys)
}
/// Match only accelerators the native key handler can actually produce.
pub fn imported_binding(raw: &str) -> Option<String> {
    if raw.len() > 80 {
        return None;
    }
    let key = raw.replace("CmdOrCtrl+", "Ctrl+");
    let ctrl = key.starts_with("Ctrl+");
    let alt = key.contains("Alt+");
    let shift = key.contains("Shift+");
    (0..=255)
        .filter_map(|k| shortcut(k, ctrl, alt, shift))
        .find(|candidate| candidate == &key)
}
pub fn by_key(prefs: &Prefs, k: u16) -> Option<&'static str> {
    let key = chord(k)?;
    ALL.iter().find(|s| s.binding(prefs) == key).map(|s| s.id)
}
pub fn spec(id: &str) -> Option<&'static Spec> {
    ALL.iter().find(|s| s.id == id)
}

pub fn caption(id: &str, title: &str, prefs: &Prefs) -> String {
    let key = spec(id).map(|s| s.binding(prefs)).unwrap_or_default();
    if key.is_empty() {
        title.into()
    } else {
        format!("{title}   {key}")
    }
}

fn recent_menu(app: &App) -> HMENU {
    let prefs = &app.prefs;
    unsafe {
        let recent = CreatePopupMenu();
        for (i, path) in app.recent.iter().enumerate() {
            let title = path
                .display()
                .to_string()
                .trim_start_matches(r"\\?\")
                .replace('&', "&&");
            AppendMenuW(recent, MF_STRING, RECENT + i, wide(&title).as_ptr());
        }
        if !app.recent.is_empty() {
            AppendMenuW(recent, MF_SEPARATOR, 0, null());
        }
        AppendMenuW(
            recent,
            MF_STRING,
            CLEAR,
            wide(prefs.tr("清空记录", "Clear list")).as_ptr(),
        );
        recent
    }
}
pub fn show_recent(app: &mut App) {
    let Some((button, _)) = app.hits.iter().find(|(_, a)| *a == Action::RecentList) else {
        return;
    };
    let mut point = POINT {
        x: button.right,
        y: button.bottom,
    };
    let chosen = unsafe {
        ClientToScreen(app.hwnd, &mut point);
        let menu = recent_menu(app);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTALIGN,
            point.x,
            point.y,
            0,
            app.hwnd,
            null(),
        );
        DestroyMenu(menu);
        choice
    };
    if chosen != 0 {
        route(app, chosen as usize);
    }
}
pub fn rebuild(app: &App) {
    let prefs = &app.prefs;
    unsafe {
        let root = CreateMenu();
        let headings = if prefs.english { EN } else { CN };
        for (group, name) in headings.iter().enumerate() {
            let menu = CreatePopupMenu();
            for (i, s) in ALL.iter().enumerate().filter(|(_, s)| s.group == group) {
                if matches!(
                    s.id,
                    "file:save"
                        | "file:closeTab"
                        | "file:exportHtml"
                        | "app:preferences"
                        | "file:quit"
                        | "edit:cut"
                        | "edit:copyMarkdown"
                        | "edit:insertTime"
                        | "edit:lineLF"
                        | "edit:find"
                        | "paragraph:ul"
                        | "paragraph:code"
                        | "paragraph:callout"
                        | "paragraph:mermaid"
                        | "format:inlineCode"
                        | "format:link"
                        | "format:clear"
                        | "app:commandPalette"
                        | "view:toggleFocus"
                        | "view:zoomIn"
                        | "help:about"
                ) {
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                }
                AppendMenuW(menu, MF_STRING, FIRST + i, wide(&s.menu(prefs)).as_ptr());
                if s.id == "file:openFolder" {
                    let recent = recent_menu(app);
                    AppendMenuW(
                        menu,
                        MF_POPUP | if app.recent.is_empty() { MF_GRAYED } else { 0 },
                        recent as usize,
                        wide(prefs.tr("最近打开", "Open recent")).as_ptr(),
                    );
                }
            }
            AppendMenuW(root, MF_POPUP, menu as usize, wide(name).as_ptr());
        }
        let old = GetMenu(app.hwnd);
        if SetMenu(app.hwnd, root) != 0 {
            if !old.is_null() {
                DestroyMenu(old);
            }
            DrawMenuBar(app.hwnd);
            refresh_update(app);
        } else {
            DestroyMenu(root);
        }
    }
}
pub fn refresh_update(app: &App) {
    let Some(i) = ALL.iter().position(|s| s.id == "help:update") else {
        return;
    };
    let s = &ALL[i];
    let status = app.updates.label(&app.prefs);
    let text = if status.is_empty() {
        s.menu(&app.prefs)
    } else {
        format!("{}\t{status}", s.title(&app.prefs))
    };
    unsafe {
        let menu = GetMenu(app.hwnd);
        if menu.is_null() {
            return;
        }
        let m = GetSubMenu(menu, s.group as i32);
        let flags = MF_BYCOMMAND
            | MF_STRING
            | if app.updates.checking() {
                MF_GRAYED
            } else {
                MF_ENABLED
            };
        ModifyMenuW(
            m,
            (FIRST + i) as u32,
            flags,
            FIRST + i,
            wide(&text).as_ptr(),
        );
    }
}
pub fn update(app: &App) {
    unsafe {
        let menu = GetMenu(app.hwnd);
        for (i, s) in ALL.iter().enumerate() {
            let item = GetSubMenu(menu, s.group as i32);
            let id = (i + FIRST) as u32;
            let flag = if app.available(s.id) {
                MF_ENABLED
            } else {
                MF_GRAYED
            };
            EnableMenuItem(item, id, MF_BYCOMMAND | flag);
            CheckMenuItem(
                item,
                id,
                MF_BYCOMMAND
                    | if app.checked(s.id) {
                        MF_CHECKED
                    } else {
                        MF_UNCHECKED
                    },
            );
        }
    }
}
pub fn route(app: &mut App, w: usize) {
    if (FIRST..FIRST + ALL.len()).contains(&w) {
        app.command(ALL[w - FIRST].id);
    } else if (RECENT..CLEAR).contains(&w) {
        app.action(Action::Recent(w - RECENT));
    } else if w == CLEAR {
        app.clear_recent();
    }
}

pub fn popup(app: &App, items: &[&str], p: POINT) -> Option<&'static str> {
    unsafe {
        let menu = CreatePopupMenu();
        for id in items {
            if id.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                continue;
            }
            if let Some(i) = ALL.iter().position(|s| s.id == *id) {
                let flags = if app.available(id) {
                    MF_ENABLED
                } else {
                    MF_GRAYED
                };
                AppendMenuW(
                    menu,
                    flags | MF_STRING,
                    FIRST + i,
                    wide(&ALL[i].menu(&app.prefs)).as_ptr(),
                );
            }
        }
        let idx = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            app.hwnd,
            null(),
        ) as usize;
        DestroyMenu(menu);
        idx.checked_sub(FIRST)
            .and_then(|j| ALL.get(j))
            .map(|s| s.id)
    }
}

/// Both the command palette and shortcut editor use the active key map.
/// Changes are staged until the user chooses Apply.
pub fn palette(app: &mut App, customize: bool) {
    let mut draft = app.prefs.clone();
    let tr = |a: &'static str, b: &'static str| app.prefs.tr(a, b);
    let title = if customize {
        tr("键盘快捷键", "Keyboard shortcuts")
    } else {
        tr("命令面板", "Command palette")
    };
    let f = Form::new(app.hwnd, title, 564, 454);
    f.label(11, tr("搜索命令", "Search"), [16, 20, 86, 23]);
    f.field(12, "", [104, 14, if customize { 297 } else { 440 }, 30]);
    if customize {
        f.button(13, tr("还原全部", "Reset all"), [414, 13, 132, 32]);
    }
    f.list(14, [16, 55, 530, 282]);
    let help = if customize {
        tr(
            "双击一项或按“修改”，然后按下新的组合键。",
            "Double-click a command or choose Change, then press the new shortcut.",
        )
    } else {
        tr(
            "↑ ↓ 选择    Enter 执行    Esc 关闭",
            "↑ ↓ Select   Enter Run   Esc Close",
        )
    };
    f.label(15, help, [18, 349, 524, 48]);
    if customize {
        f.button(16, tr("修改", "Change"), [16, 398, 90, 34]);
        f.button(17, tr("还原此项", "Reset selected"), [116, 398, 125, 34]);
    }
    f.button(IDCANCEL, tr("取消", "Cancel"), [337, 398, 96, 34]);
    f.button(
        IDOK,
        if customize {
            tr("应用", "Apply")
        } else {
            tr("执行", "Run")
        },
        [443, 398, 103, 34],
    );
    let mut shown: Vec<usize> = vec![];
    let fill = |v: &mut Vec<usize>, prefs: &Prefs, idx: usize| {
        let query = f.text(12).trim().to_lowercase();
        *v = ALL
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                (s.listed(prefs, &query) && (customize || app.available(s.id))).then_some(i)
            })
            .collect();
        let labels = if prefs.english { EN } else { CN };
        f.populate(
            14,
            v.iter().map(|&i| {
                let s = &ALL[i];
                let group = labels[s.group].split('(').next().unwrap().replace('&', "");
                format!(
                    "  {group}   /   {}       {}",
                    s.title(prefs),
                    s.binding(prefs)
                )
            }),
            idx.min(v.len().saturating_sub(1)),
        );
    };
    fill(&mut shown, &draft, 0);
    let mut capture: Option<usize> = None;
    let mut result = None;
    let mut apply = false;
    f.run(12, |event| {
        let row = f.selected(14).unwrap_or_default();
        if let Some(i) = capture
            && let Event::Key(k, _) = event
        {
            if k == VK_ESCAPE {
                capture = None;
                f.set(15, help);
                return true;
            }
            if let Some(key) = chord(k) {
                if let Some(s) = ALL
                    .iter()
                    .enumerate()
                    .find(|(j, c)| *j != i && c.binding(&draft) == key)
                    .map(|(_, c)| c)
                {
                    f.set(
                        15,
                        &format!(
                            "{}  ·  {}  {}",
                            key,
                            tr("已用于", "Already assigned to"),
                            s.title(&draft)
                        ),
                    );
                } else {
                    let id = ALL[i].id;
                    draft.shortcuts.insert(id.to_string(), key);
                    fill(&mut shown, &draft, row);
                    capture = None;
                    f.set(15, help);
                }
            }
            return true;
        }
        match event {
            Event::Command(12, EN_CHANGE) => fill(&mut shown, &draft, 0),
            Event::Key(VK_UP | VK_DOWN, 12) => {
                f.step(
                    14,
                    if matches!(event, Event::Key(VK_UP, _)) {
                        -1
                    } else {
                        1
                    },
                );
                return true;
            }
            Event::Command(13, _) if customize => {
                draft.shortcuts.clear();
                fill(&mut shown, &draft, row);
                f.set(15, help);
            }
            Event::Command(17, _) if customize => {
                if let Some(&i) = shown.get(row) {
                    let s = &ALL[i];
                    if !s.key.is_empty()
                        && ALL
                            .iter()
                            .any(|other| other.id != s.id && other.binding(&draft) == s.key)
                    {
                        f.set(
                            15,
                            tr(
                                "默认快捷键已被占用，请先修改冲突项。",
                                "Default key in use. Change the conflicting shortcut first.",
                            ),
                        );
                    } else {
                        draft.shortcuts.remove(s.id);
                        fill(&mut shown, &draft, row);
                    }
                }
            }
            Event::Command(IDOK, _) if customize => {
                apply = true;
                return true;
            }
            Event::Command(14, LBN_DBLCLK) | Event::Command(16, _) | Event::Command(IDOK, _) => {
                if let Some(&i) = shown.get(row) {
                    if customize {
                        capture = Some(i);
                        f.set(
                            15,
                            tr(
                                "按下新的快捷键，按 Esc 取消。",
                                "Press a new shortcut or Esc to cancel.",
                            ),
                        );
                        focus(f.get(14));
                    } else {
                        result = Some(ALL[i].id);
                        return true;
                    }
                }
            }
            _ => (),
        }
        false
    });
    drop(f);
    if apply {
        app.prefs.shortcuts = draft.shortcuts;
        rebuild(app);
        app.persist();
    }
    if let Some(id) = result {
        app.command(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_colliding_default_shortcuts() {
        let mut names = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for s in ALL {
            assert!(names.insert(s.id));
            if !s.key.is_empty() {
                assert!(keys.insert(s.key), "{}", s.key);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Jump {
    Tab(usize),
    File(PathBuf),
    Section(usize),
    Line(usize),
}
fn quick_items(app: &App, query: &str) -> Vec<(Jump, String)> {
    let q = query.trim().to_lowercase();
    let tr = |cn, en| app.prefs.tr(cn, en);
    let mut rows = Vec::new();
    if let Some(query) = q.strip_prefix('#') {
        if let Some(t) = app.active() {
            for (i, h) in t
                .page
                .outline
                .iter()
                .enumerate()
                .filter(|(_, h)| h.title.to_lowercase().contains(query.trim()))
                .take(500)
            {
                rows.push((
                    Jump::Section(i),
                    format!(
                        "   H{}     {}{}",
                        h.level,
                        "   ".repeat(h.level.saturating_sub(1)),
                        h.title
                    ),
                ));
            }
        }
    } else if let Some(value) = q.strip_prefix(':') {
        if let Ok(n) = value.trim().parse::<usize>()
            && n > 0
            && app.active().is_some()
        {
            rows.push((
                Jump::Line(n - 1),
                format!("   {}   {n}", tr("跳转到行", "Go to line")),
            ));
        }
    } else {
        let mut seen = std::collections::HashSet::new();
        for (i, t) in app.tabs.iter().enumerate() {
            if let Some(p) = &t.doc.path {
                seen.insert(p);
            }
            let label = format!(
                " {} {}    {}       {}",
                if i == app.current { "›" } else { " " },
                if t.dirty() { "●" } else { "  " },
                t.doc.display_name(app.prefs.english),
                t.doc
                    .path
                    .as_deref()
                    .and_then(Path::parent)
                    .map(workspace::display)
                    .unwrap_or_default()
            );
            if label.to_lowercase().contains(&q) {
                rows.push((Jump::Tab(i), label));
            }
        }
        for p in app.recent.iter().chain(
            app.browser
                .entries
                .iter()
                .filter(|e| !e.folder)
                .map(|e| &e.path),
        ) {
            if rows.len() >= 500 {
                break;
            }
            if seen.insert(p) && workspace::display(p).to_lowercase().contains(&q) {
                rows.push((
                    Jump::File(p.clone()),
                    format!(
                        "    {}     {}      {}",
                        tr("打开", "Open"),
                        workspace::name(p),
                        p.parent().map(workspace::display).unwrap_or_default()
                    ),
                ));
            }
        }
    }
    rows
}
pub fn switcher(app: &mut App) {
    let tr = |a: &'static str, b: &'static str| app.prefs.tr(a, b);
    let f = Form::new(app.hwnd, tr("快速切换", "Quick switch"), 602, 410);
    f.field(10, "", [18, 16, 564, 30]);
    send(
        f.get(10),
        EM_SETCUEBANNER,
        1,
        wide(tr("文件名、#章节标题、:行号", "File, #heading, :line")).as_ptr() as isize,
    );
    f.list(11, [18, 58, 564, 277]);
    f.label(
        12,
        tr(
            "↑ ↓ 选择    Enter 跳转    Esc 取消",
            "↑ ↓ Select    Enter Go    Esc Cancel",
        ),
        [18, 360, 359, 25],
    );
    f.button(IDOK, tr("打开", "Open"), [483, 353, 99, 34]);
    let mut rows = quick_items(app, "");
    f.populate(
        11,
        rows.iter().map(|r| r.1.clone()),
        app.current.min(rows.len().saturating_sub(1)),
    );
    let mut result = None;
    f.run(10, |event| {
        match event {
            Event::Command(10, EN_CHANGE) => {
                rows = quick_items(app, &f.text(10));
                f.populate(11, rows.iter().map(|r| r.1.clone()), 0);
                f.enable(IDOK, !rows.is_empty());
            }
            Event::Key(VK_UP | VK_DOWN, 10) => {
                f.step(
                    11,
                    if matches!(event, Event::Key(VK_UP, _)) {
                        -1
                    } else {
                        1
                    },
                );
                return true;
            }
            Event::Command(IDOK, _) | Event::Command(11, LBN_DBLCLK) => {
                result = f
                    .selected(11)
                    .and_then(|i| rows.get(i))
                    .map(|r| r.0.clone());
                return result.is_some();
            }
            _ => (),
        }
        false
    });
    drop(f);
    match result {
        Some(Jump::Tab(i)) => app.activate(i),
        Some(Jump::File(p)) => app.open(&p),
        Some(Jump::Section(i)) => app.action(Action::Goto(i)),
        Some(Jump::Line(n)) => app.goto_line(n, ""),
        None => (),
    }
}
