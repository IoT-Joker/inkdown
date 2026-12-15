use super::*;
use form::{Event, Form};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Prefs {
    pub english: bool,
    pub theme: usize,
    pub font_size: i32,
    pub line_height: i32,
    pub code_size: i32,
    pub column: i32,
    pub face: String,
    pub code_face: String,
    pub auto_save: bool,
    pub save_ms: u64,
    pub resume: bool,
    pub session: bool,
    pub read: bool,
    pub sync: bool,
    pub pair: bool,
    pub pair_quote: bool,
    pub pair_md: bool,
    pub tab: usize,
    pub indent: usize,
    pub bullet: usize,
    pub crlf: bool,
    pub orb: bool,
    pub orb_opacity: u8,
    pub orb_font: i32,
    pub animations: bool,
    pub math: bool,
    pub diagrams: bool,
    pub alerts: bool,
    pub front: bool,
    pub numbers: bool,
    pub super_sub: bool,
    pub highlights: bool,
    pub spelling: bool,
    pub auto_check: bool,
    pub online_images: bool,
    pub footnotes: bool,
    pub math_blocks: bool,
    pub raw_html: bool,
    pub loose: bool,
    pub wrap_source: bool,
    pub link_hint: bool,
    pub quick_hint: bool,
    pub shortcuts: BTreeMap<String, String>,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            english: false,
            theme: 0,
            font_size: 16,
            line_height: 155,
            code_size: 14,
            column: 830,
            face: "Microsoft YaHei UI".into(),
            code_face: "Consolas".into(),
            auto_save: false,
            save_ms: 1500,
            resume: true,
            session: true,
            read: true,
            sync: true,
            pair: true,
            pair_quote: true,
            pair_md: true,
            tab: 4,
            indent: 2,
            bullet: 0,
            crlf: false,
            orb: false,
            orb_opacity: 96,
            orb_font: 12,
            animations: true,
            math: true,
            diagrams: true,
            alerts: true,
            front: true,
            numbers: false,
            super_sub: false,
            highlights: true,
            spelling: false,
            auto_check: false,
            online_images: false,
            footnotes: true,
            math_blocks: true,
            raw_html: false,
            loose: false,
            wrap_source: true,
            link_hint: true,
            quick_hint: true,
            shortcuts: Default::default(),
        }
    }
}
impl Prefs {
    pub fn themes(&self) -> [&'static str; 5] {
        if self.english {
            ["Light", "Dark", "GitHub", "Newsprint", "Night"]
        } else {
            ["浅色", "暗黑", "GitHub", "报纸", "夜间"]
        }
    }
    pub fn validate(&mut self) {
        self.theme = self.theme.min(4);
        self.font_size = self.font_size.clamp(12, 28);
        self.code_size = self.code_size.clamp(10, 26);
        self.line_height = self.line_height.clamp(120, 240);
        self.column = self.column.clamp(500, 1800);
        self.tab = self.tab.clamp(1, 8);
        self.indent = self.indent.clamp(1, 8);
        self.bullet = self.bullet.min(2);
        self.save_ms = self.save_ms.clamp(500, 10000);
        self.orb_opacity = self.orb_opacity.clamp(70, 100);
        self.orb_font = self.orb_font.clamp(10, 16);
        for (name, fallback) in [
            (&mut self.face, "Microsoft YaHei UI"),
            (&mut self.code_face, "Consolas"),
        ] {
            if name.is_empty()
                || name.encode_utf16().count() > 31
                || name
                    .chars()
                    .any(|c| matches!(c, ';' | '\\' | '{' | '}') || c.is_control())
            {
                *name = fallback.into();
            }
        }
    }
    pub fn bullet_mark(&self) -> &'static str {
        ["-", "*", "+"][self.bullet.min(2)]
    }
    pub fn dark(&self) -> bool {
        matches!(self.theme, 1 | 4)
    }
    pub fn tr<'a>(&self, cn: &'a str, en: &'a str) -> &'a str {
        if self.english { en } else { cn }
    }
    pub fn show(&self, owner: HWND) -> Option<Self> {
        let tr = |a: &'static str, b: &'static str| self.tr(a, b);
        let f = Form::new(owner, tr("偏好设置", "Preferences"), 672, 510);
        f.label(20, tr("外观与阅读", "Appearance"), [20, 24, 115, 24]);
        f.combo(
            21,
            &["简体中文", "English"],
            self.english as usize,
            [150, 19, 148, 180],
        );
        f.combo(22, &self.themes(), self.theme, [322, 19, 158, 180]);
        f.check(
            23,
            tr("记住阅读位置", "Resume reading"),
            self.resume,
            [500, 19, 158, 28],
        );
        f.label(24, tr("正文字体", "Font family"), [20, 64, 110, 22]);
        f.field(25, &self.face, [150, 59, 180, 27]);
        f.label(26, tr("代码字体", "Code font"), [350, 64, 105, 22]);
        f.field(27, &self.code_face, [460, 59, 188, 27]);
        for (i, (title, val)) in [
            (tr("字号", "Text size"), self.font_size),
            (tr("行高 %", "Line %"), self.line_height),
            (tr("代码字号", "Code size"), self.code_size),
            (tr("栏宽", "Width"), self.column),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 20 + i as i32 * 161;
            f.label(30 + i as i32, title, [x, 104, 82, 24]);
            f.field(40 + i as i32, &val.to_string(), [x + 84, 99, 61, 27]);
        }
        f.label(50, tr("文档与编辑", "Editing"), [20, 145, 120, 24]);
        for (i, (title, val)) in [
            (tr("阅读模式打开", "Open in reading mode"), self.read),
            (tr("恢复上次标签页", "Restore tabs"), self.session),
            (tr("源码预览同步滚动", "Sync split scrolling"), self.sync),
            (tr("括号自动补全", "Pair brackets"), self.pair),
            (tr("引号自动补全", "Pair quotes"), self.pair_quote),
            (tr("Markdown 标记补全", "Pair Markdown"), self.pair_md),
            (tr("显示工具圆盘", "Floating tools"), self.orb),
            (tr("圆盘动画", "Animate tools"), self.animations),
            (tr("代码块行号", "Code line numbers"), self.numbers),
            (tr("$ 数学公式", "Dollar math"), self.math),
            (tr("本地图表渲染", "Offline diagrams"), self.diagrams),
            (tr("识别 YAML 前言", "YAML front matter"), self.front),
            (tr("GitHub 提示块", "GitHub alerts"), self.alerts),
            (tr("上下标语法", "Super/subscripts"), self.super_sub),
            (tr("高亮语法", "Highlights"), self.highlights),
        ]
        .into_iter()
        .enumerate()
        {
            f.check(
                60 + i as i32,
                title,
                val,
                [
                    20 + (i % 3) as i32 * 215,
                    172 + (i / 3) as i32 * 29,
                    210,
                    26,
                ],
            );
        }
        f.label(80, tr("Tab 宽度", "Tab width"), [20, 330, 90, 22]);
        f.field(81, &self.tab.to_string(), [112, 325, 46, 27]);
        f.label(82, tr("缩进", "Indent"), [176, 330, 65, 22]);
        f.field(83, &self.indent.to_string(), [238, 325, 46, 27]);
        f.combo(
            84,
            &["-  List", "*  List", "+  List"],
            self.bullet,
            [310, 325, 120, 135],
        );
        f.combo(
            85,
            &["LF", "CRLF"],
            self.crlf as usize,
            [450, 325, 100, 135],
        );
        f.label(90, tr("圆盘字号", "Orb text"), [20, 371, 94, 24]);
        f.field(91, &self.orb_font.to_string(), [112, 366, 46, 27]);
        f.label(92, tr("不透明度 %", "Opacity %"), [176, 371, 95, 24]);
        f.field(93, &self.orb_opacity.to_string(), [270, 366, 56, 27]);
        f.check(
            94,
            tr("自动保存", "Auto save"),
            self.auto_save,
            [350, 366, 121, 27],
        );
        f.field(95, &self.save_ms.to_string(), [482, 366, 92, 27]);
        f.label(96, "ms", [586, 371, 45, 24]);
        f.label(
            97,
            tr(
                "自动保存只写入已有路径的文档。发现外部修改时会暂停，避免覆盖。",
                "Auto save pauses if the disk copy changes. New files must be saved manually.",
            ),
            [20, 409, 630, 39],
        );
        f.button(98, tr("更多选项…", "More options…"), [20, 458, 148, 32]);
        f.button(
            99,
            tr("右键新建 Markdown…", "Explorer New…"),
            [177, 458, 195, 32],
        );
        f.button(IDCANCEL, tr("取消", "Cancel"), [430, 458, 99, 32]);
        f.button(IDOK, tr("应用", "Apply"), [545, 458, 100, 32]);
        let mut result = None;
        let mut extras = self.clone();
        f.run(21,|e|{
            if matches!(e,Event::Command(99,_)){shell::configure(f.hwnd,f.choice(21)==1);return false;}
            if matches!(e,Event::Command(98,_)){extras.english=f.choice(21)==1;extras.advanced(f.hwnd);return false;}
            if !matches!(e,Event::Command(IDOK,_)){return false;}
            let mut p=extras.clone();
            p.english=f.choice(21)==1;p.theme=f.choice(22);p.resume=f.checked(23);
            p.face=f.text(25).trim().into();p.code_face=f.text(27).trim().into();
            macro_rules! number {
                ($id:literal,$name:ident,$min:literal,$max:literal)=>{match f.text($id).trim().parse(){
                    Ok(n) if ($min..=$max).contains(&n)=>p.$name=n,
                    _=>{alert(f.hwnd,&format!("{} {} – {}",tr("有效范围","Allowed range"),$min,$max),MB_ICONINFORMATION);
                    focus(f.get($id));return false;}
                }}
            }
            number!(40,font_size,12,28);number!(41,line_height,120,240);number!(42,code_size,10,26);number!(43,column,500,1800);
            number!(81,tab,1,8);number!(83,indent,1,8);number!(91,orb_font,10,16);number!(93,orb_opacity,70,100);number!(95,save_ms,500,10000);
            p.read=f.checked(60);p.session=f.checked(61);p.sync=f.checked(62);
            p.pair=f.checked(63);p.pair_quote=f.checked(64);p.pair_md=f.checked(65);p.orb=f.checked(66);p.animations=f.checked(67);
            p.numbers=f.checked(68);p.math=f.checked(69);p.diagrams=f.checked(70);p.front=f.checked(71);p.alerts=f.checked(72);
            p.super_sub=f.checked(73);p.highlights=f.checked(74);p.bullet=f.choice(84);p.crlf=f.choice(85)==1;p.auto_save=f.checked(94);
            p.validate();
            result=Some(p);true
        });
        result
    }
}
impl Prefs {
    fn advanced(&mut self, owner: HWND) {
        let tr = |cn, en| self.tr(cn, en);
        let f = Form::new(owner, tr("更多选项", "More options"), 542, 398);
        f.label(
            10,
            tr("编辑与阅读", "Editing and reading"),
            [20, 19, 480, 25],
        );
        for (i, (title, val)) in [
            (tr("源码自动换行", "Wrap source lines"), self.wrap_source),
            (
                tr("列表项之间留空行", "Space between list items"),
                self.loose,
            ),
            (tr("脚注与返回链接", "Footnotes"), self.footnotes),
            (
                tr("渲染 math / latex 代码块", "Fenced math / latex"),
                self.math_blocks,
            ),
            (
                tr("HTML 标签按原文显示", "Show HTML as text"),
                self.raw_html,
            ),
            (tr("系统拼写检查", "Windows spell checking"), self.spelling),
            (
                tr("鼠标悬停显示链接地址", "Show link destinations"),
                self.link_hint,
            ),
            (
                tr("新文档显示快捷操作提示", "Show tips in new files"),
                self.quick_hint,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            f.check(
                20 + i as i32,
                title,
                val,
                [20 + (i as i32 % 2) * 252, 54 + (i as i32 / 2) * 35, 246, 28],
            );
        }
        f.check(
            30,
            tr(
                "启动时检查 Rust 版更新",
                "Check for Rust updates at startup",
            ),
            self.auto_check,
            [20, 212, 468, 28],
        );
        f.check(
            32,
            tr(
                "加载在线图片（GitHub 等公共图床）",
                "Load images from GitHub and other allowed hosts",
            ),
            self.online_images,
            [20, 245, 500, 28],
        );
        f.label(31,tr("在线图片会向图床发送请求。更新通过 GitHub 检查，下载与安装由你确认。","Online images contact their hosts. GitHub updates require your approval to download and install."),[20,281,500,55]);
        f.button(IDCANCEL, tr("取消", "Cancel"), [299, 340, 99, 34]);
        f.button(IDOK, tr("确认", "OK"), [412, 340, 107, 34]);
        let mut apply = false;
        f.run(20, |e| {
            apply = matches!(e, Event::Command(IDOK, _));
            apply
        });
        if apply {
            self.wrap_source = f.checked(20);
            self.loose = f.checked(21);
            self.footnotes = f.checked(22);
            self.math_blocks = f.checked(23);
            self.raw_html = f.checked(24);
            self.spelling = f.checked(25);
            self.link_hint = f.checked(26);
            self.quick_hint = f.checked(27);
            self.auto_check = f.checked(30);
            self.online_images = f.checked(32);
        }
    }
}
