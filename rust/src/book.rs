//! Export document shared by the native paginator, Word and standalone HTML.
//! No external scripts, browser engine, or background URL fetches are used.
use crate::{
    art::{self, Art, xml},
    markdown,
    preferences::Prefs,
};
use pulldown_cmark::{Alignment, BlockQuoteKind, CodeBlockKind, Event, Parser, Tag, TagEnd};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
#[serde(default)]
pub struct Paper {
    pub size: usize,
    pub landscape: bool,
    pub margins: [f32; 4],
    pub font: f32,
    pub numbers: bool,
}
pub const MM: f32 = 72. / 25.4;
impl Default for Paper {
    fn default() -> Self {
        Self {
            size: 0,
            landscape: false,
            margins: [15.; 4],
            font: 12.,
            numbers: false,
        }
    }
}
impl Paper {
    pub fn validate(&mut self) {
        self.size = self.size.min(2);
        for v in &mut self.margins {
            *v = if v.is_finite() { v.clamp(0., 50.) } else { 15. };
        }
        self.font = if self.font.is_finite() {
            self.font.clamp(6., 72.)
        } else {
            12.
        };
    }
    pub fn dimensions(self) -> (f32, f32) {
        let (w, h) = match self.size {
            1 => (148. * MM, 210. * MM),
            2 => (612., 792.),
            _ => (210. * MM, 297. * MM),
        };
        if self.landscape { (h, w) } else { (w, h) }
    }
    pub fn bounds(self) -> [f32; 4] {
        let (w, h) = self.dimensions();
        let [t, r, b, l] = self.margins.map(|m| m * MM);
        [l, t, w - r, h - b.max(if self.numbers { 22. } else { 0. })]
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Face {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    pub mark: bool,
    pub color: Option<u32>,
    pub shift: i8,
    pub href: Option<String>,
}
#[derive(Clone)]
pub enum Span {
    Text(String, Face),
    Image(Arc<Art>, String, Option<f32>, bool),
}
#[derive(Default, Clone)]
pub struct Paragraph {
    pub aliases: Vec<String>,
    pub spans: Vec<Span>,
    pub heading: usize,
    pub anchor: String,
    pub indent: usize,
    pub code: bool,
    pub bullet: bool,
    pub quote: Option<u32>,
    pub align: Align,
}
impl Paragraph {
    pub fn plain(&self) -> String {
        self.spans
            .iter()
            .map(|span| match span {
                Span::Text(s, _) | Span::Image(_, s, _, _) => s.as_str(),
            })
            .collect()
    }
    pub fn scale(&self) -> f32 {
        if self.code {
            0.89
        } else {
            [1., 1.83, 1.49, 1.25, 1.12, 1., 0.94][self.heading.min(6)]
        }
    }
}
pub enum Block {
    Para(Paragraph),
    Table(Vec<Vec<Paragraph>>),
    Rule,
}
#[derive(Default)]
pub struct Book {
    pub title: String,
    pub blocks: Vec<Block>,
    pub issues: Vec<String>,
}
#[derive(Default)]
struct Builder {
    online_images: bool,
    remote_count: usize,
    remote_start: Option<std::time::Instant>,
    book: Book,
    current: Paragraph,
    face: Face,
    table: Vec<Vec<Paragraph>>,
    align: Vec<Alignment>,
    in_table: bool,
    quote: Vec<u32>,
    lists: Vec<Option<u64>>,
    memory: usize,
}
impl Builder {
    fn text(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        if let Some(Span::Text(old, style)) = self.current.spans.last_mut()
            && style == &self.face
        {
            old.push_str(s);
        } else {
            self.current
                .spans
                .push(Span::Text(s.to_owned(), self.face.clone()));
        }
    }
    fn flush(&mut self) {
        if self.current.spans.is_empty() {
            return;
        }
        self.current.quote = self.quote.last().copied();
        self.current.indent = self.lists.len().saturating_sub(1);
        self.book
            .blocks
            .push(Block::Para(std::mem::take(&mut self.current)));
    }
    fn picture(&mut self, asset: art::Rendered, label: &str, width: Option<f32>, inline: bool) {
        if let Ok(img) = &asset
            && self.memory + img.image.as_bytes().len() <= 128 * 1024 * 1024
        {
            self.memory += img.image.as_bytes().len();
            if !inline && !self.in_table && self.current.spans.is_empty() {
                self.current.align = Align::Center;
            }
            self.current
                .spans
                .push(Span::Image(img.clone(), label.to_owned(), width, inline));
            return;
        }
        let reason = asset.err().unwrap_or_else(|| "图形容量已满".into());
        let message = format!(
            "[{} · {}]",
            label,
            reason.chars().take(100).collect::<String>()
        );
        self.book.issues.push(message.clone());
        let prev = self.face.color.replace(0xaf394f);
        self.text(&message);
        self.face.color = prev;
    }
    fn photo(&mut self, base: Option<&Path>, src: &str, alt: &str, width: Option<f32>) {
        let img = if src.starts_with("https://") && self.online_images {
            self.remote_count += 1;
            let start = *self
                .remote_start
                .get_or_insert_with(std::time::Instant::now);
            if self.remote_count > 8 {
                Err("在线图片超过单篇上限".into())
            } else {
                loop {
                    if let Some(result) = art::photo_with_policy(base, src, true, true, &mut vec![])
                    {
                        break result;
                    }
                    if start.elapsed().as_secs() >= 10 {
                        break Err("在线图片未就绪".into());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(40));
                }
            }
        } else {
            art::photo_with_policy(base, src, false, false, &mut vec![])
                .unwrap_or_else(|| Err("图片无法读取".into()))
        };
        let fallback = if src.starts_with("data:") {
            "内嵌图片"
        } else {
            src
        };
        self.picture(
            img,
            if alt.is_empty() { fallback } else { alt },
            width,
            false,
        );
    }
    fn graph(&mut self, kind: &str, src: &str) {
        let key = art::Key::new(kind, src, false);
        let result = art::get(key, false, &mut vec![]).unwrap_or_else(|| Err("渲染未完成".into()));
        let failed = result.is_err();
        self.picture(result, kind, None, kind == "inline");
        if failed {
            self.text("\n");
            self.text(src);
        }
    }
    fn rich_text(&mut self, text: &str, highlights: bool) {
        if let Some((i, add)) = text
            .find("{+")
            .map(|i| (i, true))
            .or_else(|| text.find("{-").map(|i| (i, false)))
            && let Some(n) = text[i + 2..]
                .find(if add { "+}" } else { "-}" })
                .map(|n| i + 2 + n)
        {
            self.marked_text(&text[..i], highlights);
            let face = self.face.clone();
            self.face.strike = !add;
            self.face.underline = add;
            self.face.color = Some(if add { 0x007950 } else { 0xba334e });
            self.text(&text[i + 2..n]);
            self.face = face;
            self.marked_text(&text[n + 2..], highlights);
        } else {
            self.marked_text(text, highlights);
        }
    }
    fn marked_text(&mut self, text: &str, highlights: bool) {
        if !highlights || text.matches("==").count() < 2 {
            self.text(text);
            return;
        }
        for (i, part) in text.split("==").enumerate() {
            self.face.mark = i % 2 == 1;
            self.text(part);
        }
        self.face.mark = false;
    }
    fn html(&mut self, tag: &str, path: Option<&Path>) {
        for line in tag.lines().map(str::trim) {
            let lower = line.to_ascii_lowercase();
            match lower.as_str() {
                "<br>" | "<br/>" | "<br />" => self.text("\n"),
                "<u>" => self.face.underline = true,
                "</u>" => self.face.underline = false,
                "<kbd>" => self.face.code = true,
                "</kbd>" => self.face.code = false,
                "<sup>" => self.face.shift = 1,
                "<sub>" => self.face.shift = -1,
                "</sup>" | "</sub>" => self.face.shift = 0,
                _ if lower.starts_with("<img ") => {
                    if let Some(src) = markdown::attr(line, "src") {
                        let width = markdown::attr(line, "width")
                            .and_then(|v| v.trim_end_matches("px").parse::<u32>().ok())
                            .map(|n| n.clamp(1, 8192) as f32);
                        self.photo(
                            path,
                            src,
                            markdown::attr(line, "alt").unwrap_or_default(),
                            width,
                        );
                    }
                }
                _ if lower.starts_with("<summary>") => {
                    self.face.bold = true;
                    self.text(
                        line.trim_start_matches("<summary>")
                            .trim_end_matches("</summary>"),
                    );
                    self.face.bold = false;
                }
                _ if !line.starts_with('<') => self.text(line),
                _ => (),
            }
        }
    }
}
pub fn safe_link(value: &str) -> bool {
    let v = value.to_ascii_lowercase();
    ["https://", "http://", "mailto:", "#"]
        .iter()
        .any(|p| v.starts_with(p))
        && !v.chars().any(char::is_control)
}
impl Book {
    pub fn parse(text: &str, path: Option<&Path>, title: &str, prefs: &Prefs) -> Self {
        let mut b = Builder {
            online_images: prefs.online_images,
            ..Default::default()
        };
        b.book.title = title.to_owned();
        let headings = markdown::index(text).outline;
        let mut index = 0;
        let mut skip = false;
        let mut code: Option<(String, String)> = None;
        let mut image: Option<(String, String)> = None;
        let mut meta = false;
        let input = markdown::parser_input(text);
        for (ev, range) in Parser::new_ext(&input, markdown::options(prefs)).into_offset_iter() {
            if skip {
                if matches!(ev, Event::End(TagEnd::Paragraph)) {
                    skip = false;
                }
                continue;
            }
            if meta {
                if matches!(ev, Event::End(TagEnd::MetadataBlock(_))) {
                    meta = false;
                }
                continue;
            }
            if let Some((_, content)) = &mut code {
                match ev {
                    Event::Text(s) => content.push_str(&s),
                    Event::End(TagEnd::CodeBlock) => {
                        let (kind, s) = code.take().unwrap();
                        if art::is_diagram(&kind)
                            && if matches!(&kind[..], "math" | "latex") {
                                prefs.math_blocks
                            } else {
                                prefs.diagrams
                            }
                        {
                            b.graph(&kind, &s);
                        } else {
                            b.current.code = true;
                            b.face.code = true;
                            for (i, line) in s.trim_end_matches('\n').split('\n').enumerate() {
                                if i > 0 {
                                    b.text("\n");
                                }
                                if prefs.numbers {
                                    b.text(&format!("{:>3}  ", i + 1));
                                }
                                crate::syntax::colorize(line, &kind, |t| {
                                    b.face.color = Some(match t.color {
                                        3 => 0x5643bc,
                                        4 => 0x63708b,
                                        6 => 0x107961,
                                        7 => 0xa3630b,
                                        8 => 0xb43856,
                                        _ => 0x30374a,
                                    });
                                    b.text(t.text);
                                });
                            }
                            b.face = Face::default();
                        }
                        b.flush();
                    }
                    _ => (),
                }
                continue;
            }
            if let Some((_, alt)) = &mut image {
                match ev {
                    Event::Text(t) | Event::Code(t) => alt.push_str(&t),
                    Event::End(TagEnd::Image) => {
                        let (src, alt) = image.take().unwrap();
                        b.photo(path, &src, &alt, None);
                    }
                    _ => (),
                }
                continue;
            }
            match ev {
                Event::Start(tag) => match tag {
                    Tag::MetadataBlock(_) => meta = true,
                    Tag::Heading { level, .. } => {
                        b.flush();
                        b.current.heading = level as usize;
                        b.current.anchor = headings
                            .get(index)
                            .map_or_else(|| format!("part-{}", index + 1), |h| h.anchor.clone());
                        index += 1;
                    }
                    Tag::Paragraph => {
                        if text[range].trim().eq_ignore_ascii_case("[toc]") && !headings.is_empty()
                        {
                            b.flush();
                            for h in &headings {
                                b.face.href = Some(format!("#{}", h.anchor));
                                b.text(&format!(
                                    "{}{}",
                                    "　".repeat(h.level.saturating_sub(1)),
                                    h.title
                                ));
                                b.face.href = None;
                                b.flush();
                            }
                            skip = true;
                        }
                    }
                    Tag::List(start) => {
                        b.flush();
                        b.lists.push(start);
                    }
                    Tag::Item => {
                        b.flush();
                        b.current.bullet = true;
                        let mark = if let Some(Some(n)) = b.lists.last_mut() {
                            let label = format!("{n}.  ");
                            *n += 1;
                            label
                        } else {
                            "•  ".into()
                        };
                        b.text(&mark);
                    }
                    Tag::BlockQuote(k) => {
                        b.flush();
                        let (label, color) = match k {
                            Some(BlockQuoteKind::Note) => ("Note", 0x2462b9),
                            Some(BlockQuoteKind::Tip) => ("Tip", 0x127455),
                            Some(BlockQuoteKind::Important) => ("Important", 0x6b48ca),
                            Some(BlockQuoteKind::Warning) => ("Warning", 0x99650c),
                            Some(BlockQuoteKind::Caution) => ("Caution", 0xb43651),
                            None => ("", 0x8492aa),
                        };
                        b.quote.push(color);
                        if !label.is_empty() {
                            b.face.color = Some(color);
                            b.face.bold = true;
                            b.text(label);
                            b.face = Face::default();
                            b.flush();
                        }
                    }
                    Tag::CodeBlock(kind) => {
                        b.flush();
                        let lang = match kind {
                            CodeBlockKind::Fenced(name) => name
                                .split_whitespace()
                                .next()
                                .unwrap_or_default()
                                .to_ascii_lowercase(),
                            _ => String::new(),
                        };
                        code = Some((lang, String::new()));
                    }
                    Tag::Table(a) => {
                        b.flush();
                        b.align = a;
                        b.in_table = true;
                    }
                    Tag::TableHead | Tag::TableRow => b.table.push(vec![]),
                    Tag::TableCell => {
                        let col = b.table.last().map_or(0, Vec::len);
                        b.current.align = match b.align.get(col) {
                            Some(Alignment::Center) => Align::Center,
                            Some(Alignment::Right) => Align::Right,
                            _ => Align::Left,
                        };
                    }
                    Tag::FootnoteDefinition(label) => {
                        b.flush();
                        b.current.anchor = format!("fn-{label}");
                        b.face.href = Some(format!("#ref-{label}"));
                        b.text(&format!("[{label}]  "));
                        b.face.href = None;
                    }
                    Tag::Strong => b.face.bold = true,
                    Tag::Emphasis => b.face.italic = true,
                    Tag::Strikethrough => b.face.strike = true,
                    Tag::Superscript => b.face.shift = 1,
                    Tag::Subscript => b.face.shift = -1,
                    Tag::Link { dest_url, .. } => b.face.href = Some(dest_url.into_string()),
                    Tag::Image { dest_url, .. } => {
                        image = Some((dest_url.into_string(), String::new()))
                    }
                    _ => (),
                },
                Event::End(tag) => match tag {
                    TagEnd::Paragraph
                    | TagEnd::Heading(_)
                    | TagEnd::HtmlBlock
                    | TagEnd::Item
                    | TagEnd::FootnoteDefinition => b.flush(),
                    TagEnd::List(_) => {
                        b.flush();
                        b.lists.pop();
                    }
                    TagEnd::BlockQuote(_) => {
                        b.flush();
                        b.quote.pop();
                    }
                    TagEnd::Strong => b.face.bold = false,
                    TagEnd::Emphasis => b.face.italic = false,
                    TagEnd::Strikethrough => b.face.strike = false,
                    TagEnd::Superscript | TagEnd::Subscript => b.face.shift = 0,
                    TagEnd::Link => b.face.href = None,
                    TagEnd::TableCell => {
                        if let Some(row) = b.table.last_mut() {
                            row.push(std::mem::take(&mut b.current));
                        }
                    }
                    TagEnd::Table => {
                        b.book
                            .blocks
                            .push(Block::Table(std::mem::take(&mut b.table)));
                        b.in_table = false;
                    }
                    _ => (),
                },
                Event::Text(t) => b.rich_text(&t, prefs.highlights),
                Event::Code(t) => {
                    b.face.code = true;
                    b.text(&t);
                    b.face.code = false;
                }
                Event::InlineHtml(t) | Event::Html(t) if prefs.raw_html => b.text(&t),
                Event::InlineHtml(t) | Event::Html(t) => b.html(&t, path),
                Event::SoftBreak => b.text(" "),
                Event::HardBreak => b.text("\n"),
                Event::Rule => {
                    b.flush();
                    b.book.blocks.push(Block::Rule);
                }
                Event::FootnoteReference(label) => {
                    let key = format!("ref-{label}");
                    if !b.current.aliases.contains(&key) {
                        b.current.aliases.push(key);
                    }
                    b.face.href = Some(format!("#fn-{label}"));
                    b.face.shift = 1;
                    b.text(&format!("[{label}]"));
                    b.face.shift = 0;
                    b.face.href = None;
                }
                Event::TaskListMarker(done) => {
                    b.current.spans.clear();
                    b.text(if done { "☑  " } else { "☐  " });
                }
                Event::InlineMath(_) | Event::DisplayMath(_) => {
                    let display = matches!(ev, Event::DisplayMath(_));
                    let token = if display { "$$" } else { "$" };
                    let raw = &text[range];
                    b.graph(
                        if display { "math" } else { "inline" },
                        raw.strip_prefix(token)
                            .and_then(|v| v.strip_suffix(token))
                            .unwrap_or(raw),
                    );
                }
            }
        }
        b.flush();
        b.book
    }
}

pub fn png(asset: &Art) -> Result<Vec<u8>, String> {
    let mut data = std::io::Cursor::new(Vec::new());
    asset
        .image
        .write_to(&mut data, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(data.into_inner())
}
fn spans_html(out: &mut String, p: &Paragraph) -> Result<(), String> {
    use base64::Engine;
    use std::fmt::Write;
    for span in &p.spans {
        match span {
            Span::Image(asset, alt, preferred, inline) => {
                let width = preferred.unwrap_or(asset.w as f32).round() as u32;
                let class = if *inline { "inline" } else { "figure" };
                let _ = write!(
                    out,
                    r#"<img class="{class}" alt="{}" width="{width}" src="data:image/png;base64,"#,
                    xml(alt)
                );
                base64::engine::general_purpose::STANDARD.encode_string(png(asset)?, out);
                out.push_str("\"/>");
            }
            Span::Text(s, f) => {
                let url = f.href.as_deref().filter(|url| safe_link(url));
                if let Some(url) = url {
                    let _ = write!(out, r#"<a href="{}">"#, xml(url));
                }
                if let Some(color) = f.color {
                    let _ = write!(out, r#"<span style="color:#{color:06x}">"#);
                }
                let mut tags = vec![];
                for (on, tag) in [
                    (f.bold, "strong"),
                    (f.italic, "em"),
                    (f.code && !p.code, "code"),
                    (f.strike, "del"),
                    (f.underline, "u"),
                    (f.mark, "mark"),
                    (f.shift > 0, "sup"),
                    (f.shift < 0, "sub"),
                ] {
                    if on {
                        tags.push(tag);
                        let _ = write!(out, "<{tag}>");
                    }
                }
                out.push_str(&if p.code {
                    xml(s)
                } else {
                    xml(s).replace('\n', "<br>")
                });
                for tag in tags.iter().rev() {
                    let _ = write!(out, "</{tag}>");
                }
                if f.color.is_some() {
                    out.push_str("</span>");
                }
                if url.is_some() {
                    out.push_str("</a>");
                }
            }
        }
    }
    Ok(())
}
pub fn html(book: &Book, options: Paper) -> Result<Vec<u8>, String> {
    use std::fmt::Write;
    let (w, h) = options.dimensions();
    let [t, r, b, l] = options.margins;
    let font = options.font;
    let numbers = if options.numbers {
        "@bottom-center {content:counter(page);font-size:9pt;color:#677085}"
    } else {
        ""
    };
    let mut out = format!(
        r#"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'">
<title>{}</title><style>
@page {{size:{w:.2}pt {h:.2}pt;margin:{t}mm {r}mm {b}mm {l}mm;{numbers}}}
body{{margin:auto;max-width:54rem;padding:2rem 4vw;font:{font}pt/1.7 "Segoe UI","Microsoft YaHei",sans-serif;color:#232b40;overflow-wrap:anywhere;background:white}}
h1,h2,h3,h4,h5,h6{{line-height:1.32;margin:1.25em 0 .6em;break-after:avoid}}
h1,h2{{border-bottom:1px solid #dbe1ec;padding-bottom:.38em}}p{{margin:.72em 0}}a{{color:#414bbd;text-decoration:none}}a:hover{{text-decoration:underline}}
hr{{height:0;border:none;border-top:1px solid #ced7e4}}img{{max-width:100%;height:auto}}.inline{{vertical-align:middle}}.figure{{display:block;margin:.6em auto}}
table{{border-collapse:collapse;width:100%;font-size:.92em;table-layout:fixed}}thead{{display:table-header-group}}th,td{{border:1px solid #ccd4df;padding:.4em .68em}}th{{background:#f1f4fa}}tr{{break-inside:avoid}}
code,pre{{font-family:Consolas,monospace;background:#f1f4fa;border-radius:.28em}}code{{padding:.1em .23em}}pre{{white-space:pre-wrap;padding:1em;tab-size:4;font-size:.9em;line-height:1.5}}pre code{{padding:0}}.item{{margin:.26em 0}}
@media print{{body{{max-width:none;padding:0}}*{{print-color-adjust:exact}}}}
</style></head><body><main>"#,
        xml(&book.title)
    );
    for block in &book.blocks {
        match block {
            Block::Rule => out.push_str("<hr>"),
            Block::Para(p) => {
                let tag = if p.code {
                    "pre".to_string()
                } else if p.heading > 0 {
                    format!("h{}", p.heading)
                } else {
                    "p".into()
                };
                let _ = write!(out, "<{tag}");
                if !p.anchor.is_empty() {
                    let _ = write!(out, " id=\"{}\"", xml(&p.anchor));
                }
                if p.bullet {
                    out.push_str(" class=\"item\"");
                }
                let _ = write!(out, " style=\"margin-left:{}em;", p.indent * 2);
                if let Some(color) = p.quote {
                    let _ = write!(
                        out,
                        "border-left:.24em solid #{color:06x};padding-left:.8em;"
                    );
                }
                out.push_str("\">");
                for alias in &p.aliases {
                    let _ = write!(out, "<span id=\"{}\"></span>", xml(alias));
                }
                if p.code {
                    out.push_str("<code>");
                }
                spans_html(&mut out, p)?;
                if p.code {
                    out.push_str("</code>");
                }
                let _ = writeln!(out, "</{tag}>");
            }
            Block::Table(rows) => {
                out.push_str("<table>");
                for (i, row) in rows.iter().enumerate() {
                    if i == 0 {
                        out.push_str("<thead>");
                    }
                    if i == 1 {
                        out.push_str("<tbody>");
                    }
                    let tag = if i == 0 { "th" } else { "td" };
                    out.push_str("<tr>");
                    for cell in row {
                        let _ = write!(out, "<{tag} style=\"text-align:{:?}\">", cell.align);
                        spans_html(&mut out, cell)?;
                        let _ = write!(out, "</{tag}>");
                    }
                    out.push_str("</tr>");
                    if i == 0 {
                        out.push_str("</thead>");
                    }
                }
                if rows.len() > 1 {
                    out.push_str("</tbody>");
                }
                out.push_str("</table>");
            }
        }
    }
    out.push_str("</main></body></html>");
    Ok(out.into_bytes())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn html_does_not_execute_markdown() {
        let doc = Book::parse(
            "# 章节\n\n<script>open()</script>\n\n[click](javascript:alert)\n\n![lost](gone.png)\n\n[back](#章节)",
            None,
            "X & Y",
            &Prefs::default(),
        );
        let html = String::from_utf8(html(&doc, Paper::default()).unwrap()).unwrap();
        assert_eq!(doc.issues.len(), 1);
        assert!(html.contains("X &amp; Y") && html.contains("href=\"#章节\""));
        assert!(!html.contains("<script") && !html.contains("javascript:"));
    }
}
