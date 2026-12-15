//! Layout in PDF points. Both preview and print consume these same pages.
//! Font metrics and drawing use the same glyph IDs as the embedded PDF fonts.
use crate::{
    art::Art,
    book::{Align, Block, Book, Face, Paper, Paragraph, Span},
};
use std::{
    path::PathBuf,
    sync::{Arc, LazyLock},
};
use ttf_parser::{Face as Font, GlyphId};

pub static FONT_BYTES: LazyLock<Vec<Vec<u8>>> = LazyLock::new(|| {
    let root = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
        .join("Fonts");
    [
        "msyh.ttc",
        "msyhbd.ttc",
        "consola.ttf",
        "consolab.ttf",
        "segoeui.ttf",
        "segoeuib.ttf",
        "seguisym.ttf",
        "seguiemj.ttf",
        "simsun.ttc",
    ]
    .iter()
    .map(|n| std::fs::read(root.join(n)).unwrap_or_default())
    .collect()
});
static FONTS: LazyLock<Vec<Option<Font<'static>>>> = LazyLock::new(|| {
    FONT_BYTES
        .iter()
        .map(|bytes| Font::parse(bytes, 0).ok())
        .collect()
});
pub fn font(id: usize) -> Option<&'static Font<'static>> {
    FONTS.get(id)?.as_ref()
}
pub fn advance(face: &Font<'_>, gid: GlyphId, size: f32) -> f32 {
    size * face.glyph_hor_advance(gid).unwrap_or(face.units_per_em()) as f32
        / face.units_per_em() as f32
}
fn metrics(c: char, style: &Face, size: f32) -> (usize, char, f32) {
    let b = usize::from(style.bold);
    let default = if style.code { 2 + b } else { b };
    let mut fallback = (4, '?', size * 0.5);
    for idx in [default, b, 4 + b, 6, 7, 8, 0] {
        if let Some(f) = font(idx) {
            if let Some(glyph) = f.glyph_index(c) {
                return (idx, c, advance(f, glyph, size));
            }
            if let Some(g) = f.glyph_index('□') {
                fallback = (idx, '□', advance(f, g, size));
            }
        }
    }
    fallback
}
#[derive(Clone)]
pub struct Text {
    pub value: String,
    pub face: Face,
    pub font: usize,
    pub size: f32,
}
impl Text {
    pub fn color(&self) -> u32 {
        self.face.color.unwrap_or(if self.face.href.is_some() {
            0x3755b8
        } else if self.face.code {
            0x434876
        } else {
            0x242b3e
        })
    }
}
#[derive(Clone)]
pub enum Paint {
    Label(Text),
    Image(Arc<Art>),
    Fill(u32),
}
#[derive(Clone)]
pub struct Item {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub paint: Paint,
}
impl Item {
    fn rect(x: f32, y: f32, w: f32, h: f32, c: u32) -> Self {
        Self {
            x,
            y,
            w,
            h,
            paint: Paint::Fill(c),
        }
    }
}
#[derive(Default, Clone)]
struct Line {
    items: Vec<Item>,
    w: f32,
    up: f32,
    down: f32,
}
impl Line {
    fn h(&self) -> f32 {
        self.up + self.down
    }
    fn push(&mut self, c: char, font: usize, size: f32, advance: f32, style: &Face, leading: f32) {
        if let Some(last) = self.items.last_mut()
            && let Paint::Label(label) = &mut last.paint
            && label.font == font
            && label.face == *style
            && label.size == size
        {
            label.value.push(c);
            last.w += advance;
        } else {
            let bias = match style.shift {
                1 => -size * 0.48,
                -1 => size * 0.28,
                _ => 0.,
            };
            self.items.push(Item {
                x: self.w,
                y: bias,
                w: advance,
                h: size,
                paint: Paint::Label(Text {
                    value: c.to_string(),
                    face: style.clone(),
                    font,
                    size,
                }),
            });
            self.up = self.up.max(size - bias + leading * 0.45);
            self.down = self.down.max(size * 0.29 + bias + leading * 0.55);
        }
        self.w += advance;
    }
    fn carry(&mut self, max_width: f32) -> Option<(char, usize, f32, f32, Face)> {
        let last = self.items.last_mut()?;
        let Paint::Label(t) = &mut last.paint else {
            return None;
        };
        let ch = t.value.chars().next_back()?;
        let f = font(t.font)?;
        let width = advance(f, f.glyph_index(ch)?, t.size);
        if self.w - width <= 0. || width > max_width {
            return None;
        }
        t.value.pop();
        last.w -= width;
        self.w -= width;
        let result = (ch, t.font, t.size, width, t.face.clone());
        if t.value.is_empty() {
            self.items.pop();
        }
        Some(result)
    }
    fn paint(&self, output: &mut Vec<Item>, left: f32, top: f32, width: f32, align: Align) {
        let dx = left
            + match align {
                Align::Left => 0.,
                Align::Center => (width - self.w) / 2.,
                Align::Right => width - self.w,
            }
            .max(0.);
        let baseline = top + self.up;
        for item in &self.items {
            let mut p = item.clone();
            p.x += dx;
            p.y += baseline;
            if let Paint::Label(t) = &p.paint {
                if t.face.mark || t.face.code && t.face.color.is_none() {
                    output.push(Item::rect(
                        p.x,
                        p.y - p.h,
                        p.w,
                        p.h * 1.29,
                        if t.face.mark { 0xffefb0 } else { 0xf0f3fa },
                    ));
                }
                if t.face.underline || t.face.strike || t.face.href.is_some() {
                    output.push(Item::rect(
                        p.x,
                        p.y + if t.face.strike {
                            -p.h * 0.34
                        } else {
                            p.h * 0.13
                        },
                        p.w,
                        0.53,
                        t.color(),
                    ));
                }
            }
            output.push(p);
        }
    }
}
fn wrap(p: &Paragraph, size: f32, width: f32, height: f32, bold: bool) -> Vec<Line> {
    let size = size.min(width * 0.92).min(height * 0.46);
    let leading = size
        * if p.heading != 0 {
            0.15
        } else if p.code {
            0.16
        } else {
            0.29
        };
    let mut lines = vec![];
    let mut line = Line::default();
    let finish = |line: &mut Line, lines: &mut Vec<Line>| {
        if line.up == 0. {
            line.up = size;
            line.down = size * 0.5;
        }
        lines.push(std::mem::take(line));
    };
    for span in &p.spans {
        match span {
            Span::Text(value, face) => {
                let mut face = face.clone();
                face.bold |= bold || p.heading != 0;
                let sz = if face.shift != 0 {
                    size * 0.74
                } else if face.code && !p.code {
                    size * 0.93
                } else {
                    size
                };
                let mut word = Vec::with_capacity(24);
                let mut total = 0.;
                let emit = |word: &mut Vec<(usize, char, f32)>,
                            total: &mut f32,
                            line: &mut Line,
                            lines: &mut Vec<Line>| {
                    if word.is_empty() {
                        return;
                    }
                    if line.w > 0. && line.w + *total > width && *total <= width {
                        let close = word
                            .first()
                            .is_some_and(|(_, c, _)| "，。；：！？、）》】」』”’…".contains(*c));
                        let carry = if !p.code && close {
                            line.carry(width - *total)
                        } else {
                            None
                        };
                        finish(line, lines);
                        if let Some((c, id, sz, w, f)) = carry {
                            line.push(c, id, sz, w, &f, leading);
                        }
                    }
                    for (id, ch, w) in word.drain(..) {
                        if line.w > 0. && line.w + w > width {
                            finish(line, lines);
                        }
                        if !p.code && line.w == 0. && ch == ' ' {
                            continue;
                        }
                        line.push(ch, id, sz, w, &face, leading);
                    }
                    *total = 0.;
                };
                for c in value.chars() {
                    let one = !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
                    if one || word.len() > 96 {
                        emit(&mut word, &mut total, &mut line, &mut lines);
                    }
                    if c == '\n' {
                        finish(&mut line, &mut lines);
                        continue;
                    }
                    if matches!(c, '\u{200d}' | '\u{fe0e}' | '\u{fe0f}' | '\r') {
                        continue;
                    }
                    let m = metrics(if c == '\t' { ' ' } else { c }, &face, sz);
                    for _ in 0..if c == '\t' { 4 } else { 1 } {
                        total += m.2;
                        word.push(m);
                    }
                    if one {
                        emit(&mut word, &mut total, &mut line, &mut lines);
                    }
                }
                emit(&mut word, &mut total, &mut line, &mut lines);
            }
            Span::Image(asset, _, preferred, inline) => {
                let ratio = if *inline { size / 12. } else { 1. };
                let natural = preferred.unwrap_or(asset.w as f32) * 0.75 * ratio;
                let w = natural
                    .min(width)
                    .min(height * 0.85 * asset.w as f32 / asset.h as f32);
                let h = w * asset.h as f32 / asset.w as f32;
                if line.w > 0. && (!inline || line.w + w > width) {
                    finish(&mut line, &mut lines);
                }
                let shift = if *inline { h * 0.24 } else { 0. };
                line.up = line.up.max(h - shift + 2.);
                line.down = line.down.max(shift + 2.);
                line.items.push(Item {
                    x: line.w,
                    y: shift - h,
                    w,
                    h,
                    paint: Paint::Image(asset.clone()),
                });
                line.w += w;
                if !inline {
                    finish(&mut line, &mut lines);
                }
            }
        }
    }
    if !line.items.is_empty() || lines.is_empty() {
        finish(&mut line, &mut lines);
    }
    lines
}
pub struct Bookmark {
    pub level: usize,
    pub page: usize,
    pub y: f32,
    pub title: String,
    pub anchor: String,
}
pub struct Layout {
    pub paper: Paper,
    pub marks: Vec<Bookmark>,
    pub pages: Vec<Vec<Item>>,
}
struct Flow {
    layout: Layout,
    left: f32,
    top: f32,
    bottom: f32,
    width: f32,
    y: f32,
}
impl Flow {
    fn out(&mut self) -> &mut Vec<Item> {
        self.layout.pages.last_mut().unwrap()
    }
    fn next(&mut self) {
        self.layout.pages.push(vec![]);
        self.y = self.top;
    }
    fn reserve(&mut self, h: f32) {
        if self.y > self.top && self.y + h > self.bottom + 0.01 {
            self.next();
        }
    }
    fn para(&mut self, p: &Paragraph) {
        let base = self.layout.paper.font;
        let indent = (p.indent as f32 * base * 1.4 + if p.quote.is_some() { base } else { 0. })
            .min(self.width * 0.45);
        let pad = if p.code { base * 0.59 } else { 0. };
        let inset = pad + indent;
        let width = (self.width - inset - pad).max(20.);
        let x = self.left + inset;
        let size = base * p.scale();
        let lines = wrap(p, size, width, self.bottom - self.top, p.heading > 0);
        let head = p.heading > 0;
        let before = if head {
            base * 0.74
        } else if p.bullet {
            1.
        } else {
            base * 0.24
        };
        let after = if head {
            base * 0.45
        } else if p.bullet {
            1.
        } else {
            base * 0.39
        };
        let need = if head {
            lines.iter().map(Line::h).sum::<f32>() + base * 2.5
        } else {
            lines[0].h() + pad * 2.
        };
        self.reserve(need + before);
        if self.y > self.top {
            self.y += before;
        }
        if !p.anchor.is_empty() || head {
            self.layout.marks.push(Bookmark {
                level: p.heading,
                page: self.layout.pages.len() - 1,
                y: self.y,
                title: p.plain(),
                anchor: p.anchor.clone(),
            });
        }
        for alias in &p.aliases {
            self.layout.marks.push(Bookmark {
                level: 0,
                page: self.layout.pages.len() - 1,
                y: self.y,
                title: String::new(),
                anchor: alias.clone(),
            });
        }
        for (i, line) in lines.iter().enumerate() {
            let start = if i == 0 { pad } else { 0. };
            let tail = if i + 1 == lines.len() { pad } else { 0. };
            let h = line.h() + start + tail;
            self.reserve(h);
            let (l, y, w) = (self.left, self.y, self.width);
            if p.code {
                self.out()
                    .push(Item::rect(l + indent, y, w - indent, h, 0xf2f5f9));
            }
            if let Some(color) = p.quote {
                self.out().push(Item::rect(l, y, 2.6, h, color));
            }
            line.paint(self.out(), x, y + start, width, p.align);
            self.y += h;
        }
        if matches!(p.heading, 1 | 2) {
            let rule = Item::rect(self.left, self.y + 1., self.width, 0.65, 0xd2dbe6);
            self.out().push(rule);
            self.y += 2.;
        }
        self.y += after;
    }
    fn draw_row(
        &mut self,
        cells: &[Vec<Line>],
        row: &[Paragraph],
        head: bool,
        col_width: f32,
        pad: f32,
    ) {
        let n = cells.iter().map(Vec::len).max().unwrap_or_default();
        let mut start = 0;
        while start < n {
            let mut end = start + 1;
            let highest = |a, b| {
                cells
                    .iter()
                    .map(|cell| cell.iter().take(b).skip(a).map(Line::h).sum::<f32>())
                    .fold(0., f32::max)
            };
            while end < n && highest(start, end + 1) + 2. * pad <= self.bottom - self.top {
                end += 1;
            }
            let h = highest(start, end) + 2. * pad;
            self.reserve(h);
            let (l, y, w) = (self.left, self.y, self.width);
            let items = self.out();
            if head {
                items.push(Item::rect(l, y, w, h, 0xecf1f9));
            }
            for dy in [0., h] {
                items.push(Item::rect(l, y + dy, w, 0.65, 0xc8d0de));
            }
            for (col, lines) in cells.iter().enumerate() {
                let x = l + col as f32 * col_width;
                items.push(Item::rect(x, y, 0.65, h, 0xc8d0de));
                let mut yy = y + pad;
                for line in lines.iter().take(end).skip(start) {
                    line.paint(items, x + pad, yy, col_width - pad * 2., row[col].align);
                    yy += line.h();
                }
            }
            items.push(Item::rect(l + w, y, 0.65, h, 0xc8d0de));
            self.y += h;
            start = end;
        }
    }
    fn table(&mut self, rows: &[Vec<Paragraph>]) {
        let count = rows.iter().map(Vec::len).max().unwrap_or_default();
        if count == 0 {
            return;
        }
        let col_width = self.width / count as f32;
        let pad = 5.5_f32.min(col_width * 0.12);
        let size = (self.layout.paper.font * 0.9).min((col_width - 2. * pad) * 0.81);
        let mut header = None;
        let mut header_h = 0.;
        self.y += 5.;
        for (idx, row) in rows.iter().enumerate() {
            let cells: Vec<_> = row
                .iter()
                .map(|p| {
                    wrap(
                        p,
                        size,
                        col_width - pad * 2.,
                        self.bottom - self.top,
                        idx == 0,
                    )
                })
                .collect();
            let h = cells
                .iter()
                .map(|ls| ls.iter().map(Line::h).sum::<f32>())
                .fold(0., f32::max)
                + 2. * pad;
            if idx == 0 {
                header = Some(cells.clone());
                header_h = h;
                self.reserve(h + size * 2.7);
            } else if self.y + h > self.bottom
                && h + header_h <= self.bottom - self.top
                && let Some(head) = &header
            {
                self.next();
                self.draw_row(head, &rows[0], true, col_width, pad);
            }
            self.draw_row(&cells, row, idx == 0, col_width, pad);
        }
        self.y += 8.;
    }
}
impl Layout {
    pub fn build(book: &Book, mut paper: Paper) -> Result<Self, String> {
        paper.validate();
        if font(0).is_none() && font(4).is_none() {
            return Err("缺少可用的系统字体。".into());
        }
        let [left, top, right, bottom] = paper.bounds();
        let layout = Self {
            paper,
            marks: vec![],
            pages: vec![vec![]],
        };
        let mut flow = Flow {
            layout,
            left,
            top,
            bottom,
            width: right - left,
            y: top,
        };
        for (i, block) in book.blocks.iter().enumerate() {
            if flow.layout.pages.len() > 1600 {
                return Err("文档超过 1600 页，请分段导出。".into());
            }
            match block {
                Block::Para(p) => {
                    if p.heading > 0
                        && let Some(Block::Para(next)) = book.blocks.get(i + 1)
                    {
                        let f = paper.font;
                        let available = bottom - top;
                        let next_h = if next
                            .spans
                            .iter()
                            .any(|s| matches!(s, Span::Image(_, _, _, false)))
                            || next.code && next.plain().lines().count() <= 20
                        {
                            let pad = if next.code { f * 0.59 } else { 0. };
                            wrap(
                                next,
                                f * next.scale(),
                                flow.width - 2. * pad,
                                available,
                                false,
                            )
                            .iter()
                            .map(Line::h)
                            .sum::<f32>()
                                + 2. * pad
                        } else if next.heading > 0 {
                            f * 6.
                        } else {
                            0.
                        };
                        if next_h > 0. {
                            let hh = wrap(p, f * p.scale(), flow.width, available, true)
                                .iter()
                                .map(Line::h)
                                .sum::<f32>()
                                + f * 1.56
                                + 3.;
                            if hh + next_h <= available {
                                flow.reserve(hh + next_h);
                            }
                        }
                    }
                    flow.para(p);
                }
                Block::Rule => {
                    flow.reserve(15.);
                    let line = Item::rect(left, flow.y + 7., flow.width, 0.8, 0xc8d0de);
                    flow.out().push(line);
                    flow.y += 15.;
                }
                Block::Table(rows) => flow.table(rows),
            }
        }
        if paper.numbers {
            let (w, h) = paper.dimensions();
            for (i, page) in flow.layout.pages.iter_mut().enumerate() {
                let p = Paragraph {
                    spans: vec![Span::Text(
                        (i + 1).to_string(),
                        Face {
                            color: Some(0x58657b),
                            ..Default::default()
                        },
                    )],
                    ..Default::default()
                };
                let lines = wrap(&p, 9., w, 30., false);
                lines[0].paint(page, 0., h - 20., w, Align::Center);
            }
        }
        Ok(flow.layout)
    }
}
