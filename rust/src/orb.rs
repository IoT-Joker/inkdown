//! Optional native radial insert menu. The center always stays under the
//! pointer. Only the center initiates a drag, and a clicked category locks.
use super::*;
use std::f32::consts::{FRAC_PI_2, TAU};
#[cfg(test)]
use std::time::Duration;

struct Menu {
    icon: &'static str,
    cn: &'static str,
    en: &'static str,
    entries: &'static [(&'static str, &'static str, &'static str)],
}
const MENUS: &[Menu] = &[
    Menu {
        icon: "H",
        cn: "标题",
        en: "Heading",
        entries: &[
            ("h1", "一级标题", "Heading 1"),
            ("h2", "二级标题", "Heading 2"),
            ("h3", "三级标题", "Heading 3"),
            ("h4", "四级标题", "Heading 4"),
            ("h5", "五级标题", "Heading 5"),
            ("h6", "六级标题", "Heading 6"),
            ("p", "正文", "Body"),
        ],
    },
    Menu {
        icon: "Aa",
        cn: "文字",
        en: "Text",
        entries: &[
            ("strong", "加粗", "Bold"),
            ("emphasis", "斜体", "Italic"),
            ("strike", "删除线", "Strike"),
            ("inlineCode", "行内码", "Code"),
            ("highlight", "高亮", "Mark"),
            ("inlineMath", "行内公式", "Math"),
            ("superscript", "上标", "Super"),
            ("subscript", "下标", "Sub"),
            ("underline", "下划线", "Line"),
            ("kbd", "按键", "Key"),
            ("link", "链接", "Link"),
            ("clear", "清除格式", "Clear"),
        ],
    },
    Menu {
        icon: "≡",
        cn: "列表",
        en: "List",
        entries: &[
            ("ul", "无序列表", "Bullets"),
            ("ol", "有序列表", "Numbers"),
            ("task", "任务列表", "Tasks"),
            ("quote", "引用", "Quote"),
            ("nestedList", "嵌套列表", "Nested"),
        ],
    },
    Menu {
        icon: "</>",
        cn: "代码",
        en: "Code",
        entries: &[
            ("code", "代码块", "Code"),
            ("codeJs", "JavaScript", "JavaScript"),
            ("codePy", "Python", "Python"),
            ("mermaid", "Mermaid", "Mermaid"),
            ("plantuml", "PlantUML", "PlantUML"),
            ("vega", "Vega-Lite", "Vega-Lite"),
            ("math", "公式块", "Math"),
            ("inlineDiffAdd", "新增标记", "Added"),
            ("inlineDiffDel", "删除标记", "Deleted"),
        ],
    },
    Menu {
        icon: "▦",
        cn: "表格",
        en: "Table",
        entries: &[
            ("table-2x2", "2 × 2", "2 × 2"),
            ("table-2x3", "2 × 3", "2 × 3"),
            ("table-3x3", "3 × 3", "3 × 3"),
            ("table-3x4", "3 × 4", "3 × 4"),
            ("table-4x4", "4 × 4", "4 × 4"),
            ("table", "自定义…", "Custom…"),
        ],
    },
    Menu {
        icon: "¶",
        cn: "结构",
        en: "Blocks",
        entries: &[
            ("frontmatter", "元数据", "YAML"),
            ("callout", "提示块", "Note"),
            ("tip", "建议", "Tip"),
            ("warning", "警告", "Warning"),
            ("details", "折叠块", "Details"),
            ("footnote", "脚注", "Footnote"),
            ("toc", "目录", "Contents"),
            ("refLink", "引用链接", "Reference"),
            ("hr", "分隔线", "Divider"),
        ],
    },
    Menu {
        icon: "◫",
        cn: "媒体",
        en: "Media",
        entries: &[
            ("image", "插入图片", "Image"),
            ("link", "链接", "Link"),
            ("video", "视频", "Video"),
            ("audio", "音频", "Audio"),
            ("htmlBlock", "HTML 块", "HTML"),
        ],
    },
    Menu {
        icon: "◷",
        cn: "日期",
        en: "Date",
        entries: &[
            ("datetime", "日期时间", "Date / time"),
            ("date", "今天", "Today"),
            ("weekday", "星期", "Weekday"),
        ],
    },
    Menu {
        icon: "⋯",
        cn: "常用",
        en: "Quick",
        entries: &[
            ("action:file:save", "保存", "Save"),
            ("action:file:exportPdf", "导出 PDF", "PDF"),
            ("action:file:exportDocx", "导出 Word", "Word"),
            ("action:edit:find", "查找", "Find"),
            ("action:view:toggleTheme", "切换主题", "Theme"),
            ("action:view:toggleSidebar", "侧边栏", "Sidebar"),
        ],
    },
];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Hit {
    Root,
    Category(usize),
    Item(usize),
    #[default]
    Outside,
}
const CORE: f32 = 28.;
const MID: f32 = 97.;
const RADIUS: f32 = 166.;
fn angle(i: usize, n: usize) -> f32 {
    TAU * i as f32 / n as f32 - FRAC_PI_2
}
fn sector(x: f32, y: f32, n: usize) -> usize {
    (((y.atan2(x) + FRAC_PI_2).rem_euclid(TAU) * n as f32 / TAU + 0.5) as usize) % n
}
#[derive(Default)]
struct State {
    open: bool,
    category: Option<usize>,
    hover: Hit,
    locked: bool,
    since: Option<Instant>,
    main_anim: Option<Instant>,
    sub_anim: Option<Instant>,
    held: Option<(POINT, POINT, Hit)>,
    moving: bool,
    avoid_reopen: bool,
}
impl State {
    fn hit(&self, x: f32, y: f32) -> Hit {
        let r = x.hypot(y);
        if r <= CORE {
            return Hit::Root;
        }
        if self.open && r <= MID {
            return Hit::Category(sector(x, y, MENUS.len()));
        }
        if self.open
            && r <= RADIUS
            && let Some(m) = self.category
        {
            return Hit::Item(sector(x, y, MENUS[m].entries.len()));
        }
        Hit::Outside
    }
    fn move_over(&mut self, hit: Hit, now: Instant) -> bool {
        if hit == Hit::Outside && self.hover == hit {
            self.avoid_reopen = false;
        }
        if self.hover == hit {
            return false;
        }
        self.hover = hit;
        self.since = Some(now);
        if hit == Hit::Outside {
            self.avoid_reopen = false;
        }
        true
    }
    fn expand(&mut self, now: Instant) {
        self.open = true;
        self.main_anim = Some(now);
    }
    fn choose(&mut self, i: usize, now: Instant, lock: bool) {
        if self.category != Some(i) {
            self.sub_anim = Some(now);
        }
        self.category = Some(i);
        self.locked = lock;
    }
    fn hide(&mut self) {
        *self = Self {
            avoid_reopen: true,
            ..Self::default()
        };
    }
    fn tick(&mut self, now: Instant) -> bool {
        if self.held.is_some() || self.moving {
            return false;
        }
        let Some(start) = self.since else {
            return false;
        };
        let elapsed = now.saturating_duration_since(start).as_millis();
        match self.hover {
            Hit::Root if !self.open && !self.avoid_reopen && elapsed >= 120 => self.expand(now),
            Hit::Category(i)
                if !self.locked
                    && self.category != Some(i)
                    && elapsed >= if self.category.is_none() { 55 } else { 235 } =>
            {
                self.choose(i, now, false)
            }
            Hit::Outside if self.open && elapsed >= 285 => self.hide(),
            _ => return false,
        }
        self.since = None;
        true
    }
    fn activate(&mut self, hit: Hit, now: Instant) -> Option<&'static str> {
        let mut result = None;
        match hit {
            Hit::Root if !self.open => self.expand(now),
            Hit::Root => self.hide(),
            Hit::Category(i) => self.choose(i, now, !(self.locked && self.category == Some(i))),
            Hit::Item(i) => {
                result = Some(MENUS[self.category?].entries.get(i)?.0);
                self.hide();
            }
            Hit::Outside => self.hide(),
        }
        result
    }
}

fn mix(a: u32, b: u32, k: f32) -> u32 {
    let t = (k.clamp(0., 1.) * 256.) as u32;
    let ch = |bits: u32| ((((a >> bits) & 255) * (256 - t) + ((b >> bits) & 255) * t) >> 8) << bits;
    ch(16) | ch(8) | ch(0)
}
fn premul(c: u32, a: u32) -> u32 {
    (a << 24) | mix(0, c, a as f32 / 255.)
}
fn tween(start: &mut Option<Instant>, now: Instant, animated: bool) -> f32 {
    let Some(t) = *start else {
        return 1.;
    };
    let d = now.saturating_duration_since(t).as_secs_f32() / 0.145;
    if !animated || d >= 1. {
        *start = None;
        1.
    } else {
        1. - (1. - d).powi(3)
    }
}
struct Surface {
    dc: HDC,
    saved: HGDIOBJ,
    dib: HBITMAP,
    data: *mut u32,
    side: i32,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.saved);
            DeleteObject(self.dib);
            DeleteDC(self.dc);
        }
    }
}
impl Surface {
    fn new(size: i32) -> Option<Self> {
        unsafe {
            let mut data = null_mut();
            let info = print::info(size as u32, size as u32);
            let dib = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut data, null_mut(), 0);
            if dib.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                DeleteObject(dib);
                return None;
            }
            let saved = SelectObject(dc, dib);
            SetBkMode(dc, TRANSPARENT as i32);
            Some(Self {
                dc,
                saved,
                dib,
                data: data.cast(),
                side: size,
            })
        }
    }
    fn label(&self, font: HFONT, s: &str, xy: (f32, f32), width: f32, color: u32, scale: f32) {
        let x = (xy.0 * scale).round() as i32 + self.side / 2;
        let y = (xy.1 * scale).round() as i32 + self.side / 2;
        let w = (width * scale * 0.5) as i32;
        let h = (13. * scale) as i32;
        let mut r = RECT {
            left: x - w,
            top: y - h,
            right: x + w,
            bottom: y + h,
        };
        unsafe {
            let prev = SelectObject(self.dc, font);
            SetTextColor(self.dc, rgb(color));
            DrawTextW(
                self.dc,
                wide(s).as_ptr(),
                -1,
                &mut r,
                DT_VCENTER | DT_SINGLELINE | DT_CENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            SelectObject(self.dc, prev);
        }
    }
    fn render(
        s: &State,
        prefs: &preferences::Prefs,
        zoom: f32,
        main: f32,
        sub: f32,
    ) -> Option<Self> {
        let opened = s.open;
        let second = s.category.filter(|_| opened);
        let hover = s.hover;
        let root = if opened { CORE - 1. } else { 22. };
        let mid = root + (MID - root) * main;
        let outer = if second.is_some() {
            mid + (RADIUS - mid) * sub
        } else if opened {
            mid
        } else {
            root
        };
        let radius = if second.is_some() {
            RADIUS
        } else if opened {
            MID
        } else {
            root
        };
        let dim = 2. * ((radius + 12.) * zoom).ceil();
        let target = Self::new(dim as i32)?;
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(target.data, (target.side * target.side) as usize)
        };
        let dark = prefs.dark();
        let (edge, fill, subfill, accent, hot, selected, fg, top, bottom, pressed) = if dark {
            (
                0x464f66, 0x262c39, 0x222733, 0xc1ceff, 0x3c455a, 0x414f81, 0xf1f4ff, 0x4d5c78,
                0x202836, 0x8cafff,
            )
        } else {
            (
                0xd4ddec, 0xf6f9fd, 0xffffff, 0x3759ac, 0xe6efff, 0xd6e4ff, 0x202f4d, 0xffffff,
                0xc8d6e9, 0x557dde,
            )
        };
        let outer_count = second.map_or(1, |g| MENUS[g].entries.len());
        let center = dim / 2.;
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let x = ((i % target.side as usize) as f32 + 0.5 - center) / zoom;
            let y = ((i / target.side as usize) as f32 + 0.5 - center) / zoom;
            let r = (x * x + y * y).sqrt();
            if r > outer + 0.65 {
                let dist = (x * x + (y - 2.6) * (y - 2.6)).sqrt() - outer;
                let alpha = if opened { 54. } else { 42. };
                *pixel = premul(
                    0x162651,
                    ((1. - dist.max(0.) / 10.).max(0.).powi(2) * alpha) as u32,
                );
                continue;
            }
            let color = if r < root {
                let lum = (((x + root * 0.28).powi(2) + (y + root * 0.40).powi(2)).sqrt()
                    / (root * 1.4))
                    .powf(1.55);
                let value = mix(top, bottom, lum);
                let value = mix(value, top, ((r / root - 0.83) * 4.).max(0.) * 0.80);
                let value = if hover == Hit::Root {
                    mix(value, hot, 0.28)
                } else {
                    value
                };
                mix(
                    value,
                    if s.locked || s.moving { pressed } else { edge },
                    (r - root + 1.25) * 1.3,
                )
            } else if !opened {
                edge
            } else {
                let inner = r < mid;
                let n = if inner { MENUS.len() } else { outer_count };
                let theta = (y.atan2(x) + FRAC_PI_2).rem_euclid(TAU) * n as f32 / TAU + 0.5;
                let index = theta as usize % n;
                let gap = theta.fract().min(1. - theta.fract()) * r * TAU / n as f32;
                let active = inner && second == Some(index);
                let highlighted = hover
                    == if inner {
                        Hit::Category(index)
                    } else {
                        Hit::Item(index)
                    };
                let base = if active {
                    selected
                } else if highlighted {
                    hot
                } else if inner {
                    fill
                } else {
                    subfill
                };
                let distance = gap
                    .min((r - mid).abs())
                    .min((outer - r).abs())
                    .min((r - root).abs());
                let w = if active || highlighted { 1.2 } else { 0.58 };
                mix(
                    base,
                    if active || highlighted { pressed } else { edge },
                    (w + 0.5 - distance) * zoom,
                )
            };
            let a = ((outer + 0.5 / zoom - r) * zoom).clamp(0., 1.);
            *pixel = if a >= 1. {
                color | 0xff000000
            } else {
                premul(color, (a * 255.) as u32)
            };
        }
        let scale = |n: i32| ((n as f32 * zoom).round() as i32).max(8);
        let cn = !prefs.english;
        let font_size = prefs.orb_font;
        let core = ui::font(
            scale(if opened { 17 } else { 18 }),
            400,
            "Segoe MDL2 Assets",
        );
        target.label(
            core,
            if opened { "\u{e711}" } else { "\u{e70f}" },
            (0., 0.),
            36.,
            if dark { 0xd1dffa } else { 0x4e6896 },
            zoom,
        );
        unsafe {
            DeleteObject(core);
        }
        if opened && main > 0.8 {
            let icon = ui::font(scale(16), 600, "Segoe UI Symbol");
            let font = ui::font(
                scale(if cn {
                    font_size.min(15)
                } else {
                    font_size.min(11)
                }),
                550,
                "Microsoft YaHei UI",
            );
            for (i, m) in MENUS.iter().enumerate() {
                let a = angle(i, MENUS.len());
                let r = 64. * main;
                let (x, y) = (a.cos() * r, a.sin() * r);
                let chosen = second == Some(i);
                target.label(icon, m.icon, (x, y - 8.), 47., accent, zoom);
                let color = if chosen { accent } else { fg };
                target.label(
                    font,
                    if cn { m.cn } else { m.en },
                    (x, y + 9.),
                    if cn { 43. } else { 52. },
                    color,
                    zoom,
                );
            }
            unsafe {
                DeleteObject(icon);
                DeleteObject(font);
            }
            if let Some(index) = second
                && sub > 0.82
            {
                let entries = MENUS[index].entries;
                let small = ui::font(scale(font_size.min(11)), 500, "Microsoft YaHei UI");
                let regular = ui::font(scale(font_size.min(15)), 500, "Microsoft YaHei UI");
                for (i, (_, zh, en)) in entries.iter().enumerate() {
                    let a = angle(i, entries.len());
                    let r = (MID + outer) * 0.5;
                    let value = if cn { zh } else { en };
                    let compact = (value.len() >= 8 && value.is_ascii())
                        || (value.chars().count() >= 4 && font_size >= 15);
                    let color = if hover == Hit::Item(i) { accent } else { fg };
                    target.label(
                        if compact { small } else { regular },
                        value,
                        (a.cos() * r, a.sin() * r),
                        66.,
                        color,
                        zoom,
                    );
                }
                unsafe {
                    DeleteObject(small);
                    DeleteObject(regular);
                }
            }
        }
        // GDI text drawing zeroes the alpha of the affected pixels.
        unsafe {
            GdiFlush();
        }
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(target.data, (target.side * target.side) as usize)
        };
        for pixel in pixels.iter_mut() {
            if *pixel != 0 && *pixel >> 24 == 0 {
                *pixel |= 0xff000000;
            }
        }
        Some(target)
    }
    fn show(&self, h: HWND, center: POINT, opacity: u8) -> bool {
        unsafe {
            let d = self.side;
            let x = center.x - d / 2;
            let y = center.y - d / 2;
            SetWindowPos(h, HWND_TOP, x, y, d, d, SWP_NOACTIVATE);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: opacity,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE { cx: d, cy: d };
            let src = POINT { x: 0, y: 0 };
            let ok = UpdateLayeredWindow(
                h,
                null_mut(),
                null(),
                &size,
                self.dc,
                &src,
                0,
                &blend,
                ULW_ALPHA,
            );
            if ok != 0 {
                ShowWindow(h, SW_SHOWNOACTIVATE);
            }
            ok != 0
        }
    }
}

const TIMER: usize = 42;
const SS_NOTIFY: u32 = 0x100;
#[derive(Default)]
pub struct Orb {
    hwnd: HWND,
    state: State,
    shown: bool,
    center: POINT,
    area: RECT,
    zoom: f32,
    pub saved: Option<(f32, f32)>,
    rendered: bool,
}
impl Orb {
    fn hit(&self, p: POINT) -> Hit {
        self.state.hit(
            (p.x - self.center.x) as f32 / self.zoom,
            (p.y - self.center.y) as f32 / self.zoom,
        )
    }
    fn clamp(&self, mut p: POINT) -> POINT {
        let margin = ((RADIUS + 2.) * self.zoom).ceil() as i32;
        let r = self.area;
        p.x =
            p.x.clamp(r.left + margin, (r.right - margin).max(r.left + margin));
        p.y =
            p.y.clamp(r.top + margin, (r.bottom - margin).max(r.top + margin));
        p
    }
    fn paint(&mut self, prefs: &preferences::Prefs) {
        if !self.shown || self.hwnd.is_null() {
            return;
        }
        let now = Instant::now();
        let main = tween(&mut self.state.main_anim, now, prefs.animations);
        let sub = tween(&mut self.state.sub_anim, now, prefs.animations);
        if let Some(b) = Surface::render(&self.state, prefs, self.zoom, main, sub) {
            self.rendered = b.show(
                self.hwnd,
                self.center,
                ((prefs.orb_opacity as u16 * 255) / 100) as u8,
            );
        }
        unsafe {
            let h = GetParent(self.hwnd);
            if self.state.main_anim.is_some()
                || self.state.sub_anim.is_some()
                || self.state.since.is_some()
            {
                SetTimer(h, TIMER, 16, None);
            } else {
                KillTimer(h, TIMER);
            }
        }
    }
    fn position(&mut self, r: RECT, dpi: i32) {
        self.area = r;
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        let scale = dpi as f32 / 96.;
        self.zoom = scale.min(w.min(h) as f32 / (2. * (RADIUS + 4.))).max(0.25);
        let p = if let Some((x, y)) = self.saved {
            POINT {
                x: r.left + (x * w as f32).round() as i32,
                y: r.top + (y * h as f32).round() as i32,
            }
        } else {
            POINT {
                x: r.right - (181. * scale) as i32,
                y: r.top + (172. * scale) as i32,
            }
        };
        self.center = self.clamp(p);
    }
    fn cancel(&mut self) {
        if self.state.held.is_some() && unsafe { GetCapture() } == self.hwnd {
            unsafe {
                ReleaseCapture();
            }
        }
        self.state.hide();
    }
}
impl App {
    pub fn layout_orb(&mut self) {
        let enabled = self.prefs.orb && self.active().is_some_and(|t| t.mode != Mode::Read);
        self.orb.cancel();
        self.orb.shown = enabled;
        if !enabled {
            if !self.orb.hwnd.is_null() {
                hide(self.orb.hwnd);
            }
            unsafe {
                KillTimer(self.hwnd, TIMER);
            }
            return;
        }
        if self.orb.hwnd.is_null() {
            self.orb.hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_NOACTIVATE,
                    wide("STATIC").as_ptr(),
                    null(),
                    WS_CHILD | WS_CLIPSIBLINGS | SS_NOTIFY,
                    0,
                    0,
                    0,
                    0,
                    self.hwnd,
                    null_mut(),
                    GetModuleHandleW(null()),
                    null(),
                )
            };
        }
        let mut r = self.area();
        if self.active().is_some_and(|t| t.mode == Mode::Split) && r.right - r.left >= self.s(710) {
            r.right = (r.right + r.left) / 2;
        }
        self.orb.position(r, self.dpi);
        self.orb.state = State::default();
        self.orb.paint(&self.prefs);
    }
    pub fn orb_timer(&mut self) {
        let orb = &mut self.orb;
        if !orb.shown {
            return;
        }
        let now = Instant::now();
        if orb.state.held.is_some() && unsafe { GetCapture() } != orb.hwnd {
            orb.cancel();
            orb.paint(&self.prefs);
            return;
        }
        let mut changed = false;
        if orb.state.held.is_none() {
            let mut p = POINT::default();
            let inside = unsafe { GetCursorPos(&mut p) != 0 && WindowFromPoint(p) == orb.hwnd };
            if inside {
                unsafe {
                    ScreenToClient(self.hwnd, &mut p);
                }
            }
            let hit = if inside { orb.hit(p) } else { Hit::Outside };
            changed = orb.state.move_over(hit, now);
        }
        changed |= orb.state.tick(now);
        if orb.state.main_anim.is_some() || orb.state.sub_anim.is_some() || changed {
            orb.paint(&self.prefs);
        } else if orb.state.held.is_none() {
            let wait = match orb.state.hover {
                Hit::Outside => orb.state.open,
                Hit::Root => !orb.state.open && !orb.state.avoid_reopen,
                Hit::Category(i) => orb.state.category != Some(i) && !orb.state.locked,
                _ => false,
            };
            if !wait {
                orb.state.since = None;
                unsafe {
                    KillTimer(self.hwnd, TIMER);
                }
            }
        }
    }
    pub fn orb_message(&mut self, msg: &MSG) -> bool {
        if !self.orb.shown {
            return false;
        }
        let orb = &mut self.orb;
        if msg.hwnd != orb.hwnd {
            let escape = msg.message == WM_KEYDOWN && msg.wParam as u16 == VK_ESCAPE;
            if (orb.state.open || orb.state.held.is_some())
                && (escape
                    || matches!(
                        msg.message,
                        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MOUSEWHEEL | WM_KEYDOWN
                    ))
            {
                orb.cancel();
                orb.paint(&self.prefs);
                return escape;
            }
            if matches!(msg.message, WM_MOUSEMOVE | WM_NCMOUSEMOVE)
                && orb.state.move_over(Hit::Outside, Instant::now())
            {
                unsafe {
                    SetTimer(self.hwnd, TIMER, 16, None);
                }
            }
            return false;
        }
        if !matches!(
            msg.message,
            WM_LBUTTONDOWN
                | WM_LBUTTONDBLCLK
                | WM_LBUTTONUP
                | WM_MOUSEMOVE
                | WM_RBUTTONUP
                | WM_RBUTTONDOWN
        ) {
            return false;
        }
        let mut p = msg.pt;
        unsafe {
            ScreenToClient(self.hwnd, &mut p);
        }
        let hit = orb.hit(p);
        let now = Instant::now();
        let mut action = None;
        let mut persist = false;
        match msg.message {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if hit != Hit::Outside {
                    orb.state.held = Some((p, orb.center, hit));
                    unsafe {
                        SetCapture(orb.hwnd);
                    }
                }
            }
            WM_MOUSEMOVE => {
                if let Some((start, origin, Hit::Root)) = orb.state.held {
                    let dx = p.x - start.x;
                    let dy = p.y - start.y;
                    if orb.state.moving || (dx.abs() + dy.abs()) as f32 > orb.zoom * 5. {
                        orb.state.moving = true;
                        orb.state.open = false;
                        orb.state.category = None;
                        orb.center = orb.clamp(POINT {
                            x: origin.x + dx,
                            y: origin.y + dy,
                        });
                        unsafe {
                            SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                        }
                        orb.paint(&self.prefs);
                        return true;
                    }
                }
                unsafe {
                    SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                }
                if !orb.state.move_over(hit, now) {
                    return true;
                }
            }
            WM_LBUTTONUP => {
                let Some((_, _, start)) = orb.state.held.take() else {
                    return true;
                };
                unsafe {
                    ReleaseCapture();
                }
                if orb.state.moving {
                    let r = orb.area;
                    orb.saved = Some((
                        (orb.center.x - r.left) as f32 / (r.right - r.left).max(1) as f32,
                        (orb.center.y - r.top) as f32 / (r.bottom - r.top).max(1) as f32,
                    ));
                    persist = true;
                    orb.state.hide();
                } else if start == hit {
                    action = orb.state.activate(hit, now);
                }
            }
            WM_RBUTTONUP => {
                orb.cancel();
                self.command("view:orb");
                self.notify(self.prefs.tr(
                    "已关闭工具圆盘，可在「视图」或偏好设置中重新开启",
                    "Floating tools are off. Use View or Preferences to restore them.",
                ));
                return true;
            }
            _ => (),
        }
        orb.paint(&self.prefs);
        if persist {
            self.persist();
        }
        if let Some(id) = action {
            if let Some(cmd) = id.strip_prefix("action:") {
                self.command(cmd);
            } else {
                self.insert(id);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn orb_navigation() {
        let mut s = State::default();
        let start = Instant::now();
        let ms = |n| start + Duration::from_millis(n);
        s.move_over(Hit::Root, start);
        s.held = Some((POINT::default(), POINT::default(), Hit::Root));
        assert!(!s.tick(ms(300)));
        s.held = None;
        assert!(s.tick(ms(301)));
        s.move_over(Hit::Category(3), ms(350));
        assert!(s.tick(ms(420)));
        s.move_over(Hit::Root, ms(450));
        s.move_over(Hit::Category(8), ms(490));
        assert!(!s.tick(ms(650)));
        assert_eq!(s.category, Some(3));
        s.activate(Hit::Category(3), ms(670));
        s.move_over(Hit::Category(0), ms(710));
        assert!(!s.tick(ms(1180)));
        assert_eq!(s.category, Some(3));
        assert_eq!(s.activate(Hit::Item(3), ms(1300)), Some("mermaid"));
        assert!(!s.open);
        let mut total = 0;
        for (i, m) in MENUS.iter().enumerate() {
            s.expand(start);
            s.choose(i, start, false);
            let a = angle(i, MENUS.len());
            assert_eq!(s.hit(61. * a.cos(), 61. * a.sin()), Hit::Category(i));
            for (j, (id, _, _)) in m.entries.iter().enumerate() {
                let b = angle(j, m.entries.len());
                assert_eq!(s.hit(125. * b.cos(), 125. * b.sin()), Hit::Item(j));
                if let Some(cmd) = id.strip_prefix("action:") {
                    assert!(commands::spec(cmd).is_some(), "{cmd}");
                } else {
                    assert!(editing::markup("", (0, 0), id, "-").is_some(), "{id}");
                }
                total += 1;
            }
        }
        assert!(total >= 60);
    }
    #[test]
    fn native_orb() {
        with_hidden_parent(|parent| {
            let mut app = App {
                hwnd: parent,
                dpi: 96,
                zoom: 100,
                ..Default::default()
            };
            app.prefs.orb = true;
            app.add(document::Doc::untitled(false), Mode::Source);
            assert!(app.orb.rendered, "layered child error {}", unsafe {
                GetLastError()
            });
            let old = app.orb.center;
            assert!(old.x > 0 && old.y > 0);
            app.change(Mode::Read);
            assert!(!app.orb.shown);
            app.change(Mode::Live);
            assert!(app.orb.shown);
            let Some(dir) = std::env::var_os("INKDOWN_QA_UI") else {
                return;
            };
            let mut state = State::default();
            let now = Instant::now();
            state.expand(now);
            for (name, theme, english, cat) in [
                ("orb-light", 0, false, 3),
                ("orb-dark", 1, false, 1),
                ("orb-en", 0, true, 5),
            ] {
                state.choose(cat, now, true);
                state.hover = Hit::Item(3);
                let prefs = preferences::Prefs {
                    theme,
                    english,
                    ..Default::default()
                };
                let surface = Surface::render(&state, &prefs, 1., 1., 1.).unwrap();
                let size = surface.side as u32;
                let pixels =
                    unsafe { std::slice::from_raw_parts(surface.data, (size * size) as usize) };
                let bg = if theme == 1 { 0x131520 } else { 0xffffff };
                let img = image::RgbImage::from_fn(size, size, |x, y| {
                    let v = pixels[(y * size + x) as usize];
                    let bg = mix(bg, 0, (v >> 24) as f32 / 255.);
                    let c = (v & 0xffffff) + bg;
                    image::Rgb([(c >> 16) as u8, (c >> 8) as u8, c as u8])
                });
                img.save(Path::new(&dir).join(format!("{name}.png")))
                    .unwrap();
            }
        });
    }
}
