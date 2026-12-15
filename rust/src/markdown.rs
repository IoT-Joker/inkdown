use crate::elements::Element;
use crate::{art, preferences::Prefs};
use pulldown_cmark::{BlockQuoteKind, Event, Options, Parser, Tag, TagEnd};
use std::fmt::Write;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct Heading {
    pub title: String,
    pub level: usize,
    pub anchor: String,
    pub source: i32,
    pub view: i32,
}

#[derive(Default)]
pub struct Page {
    pub rtf: String,
    pub sized: bool,
    pub waiting: Vec<art::Key>,
    pub issues: Vec<String>,
    pub figures: Vec<(i32, i32, String)>,
    pub outline: Vec<Heading>,
    pub links: Vec<(i32, i32, String)>,
    pub overlapping_links: bool,
    pub blocks: Vec<(i32, i32)>,
    pub runs: Vec<crate::live::Run>,
    pub elements: Vec<crate::elements::Span>,
    pub tasks: Vec<(i32, i32, bool)>,
    pub cells: Vec<(i32, i32, i32)>,
    pub toggles: Vec<(i32, i32, usize)>,
    pub code_blocks: Vec<(i32, i32, String)>,
    pub destinations: Vec<(String, i32)>,
}

pub fn slug(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter_map(|c| {
            if c.is_whitespace() {
                Some('-')
            } else if c.is_alphanumeric() || c == '-' || c == '_' {
                Some(c)
            } else {
                None
            }
        })
        .collect()
}

pub fn local(base: Option<&Path>, name: &str) -> Option<PathBuf> {
    let path = Path::new(name);
    if name.is_empty() || name.contains(':') || path.has_root() || name.starts_with('\\') {
        return None;
    }
    let file = base?.parent()?.join(path);
    // Verbatim Windows paths require normalizing '..' before file access.
    file.canonicalize().ok()
}

impl Page {
    pub fn link_at(&self, cp: i32) -> Option<&(i32, i32, String)> {
        // Preserve priority for a footnote inside a longer link.
        if self.overlapping_links {
            return self.links.iter().find(|(a, b, _)| cp >= *a && cp < *b);
        }
        let i = self.links.partition_point(|(_, end, _)| *end <= cp);
        self.links.get(i).filter(|(start, _, _)| cp >= *start)
    }
    pub fn map(&self, pos: i32, from_view: bool) -> i32 {
        let get = |&(s, v): &(i32, i32)| if from_view { (v, s) } else { (s, v) };
        let i = self.blocks.partition_point(|p| get(p).0 <= pos);
        if i == 0 {
            return 0;
        }
        let (a, b) = get(&self.blocks[i - 1]);
        if let Some(next) = self.blocks.get(i) {
            let (c, d) = get(next);
            if c > a {
                return b + ((pos - a) as i64 * (d - b) as i64 / (c - a) as i64) as i32;
            }
        }
        b
    }
}

struct Output {
    page: Page,
    cp: i32,
    heading: Option<String>,
    image_budget: usize,
    online_images: bool,
    remote_count: usize,
    defer: bool,
    background: u32,
    pixels_per_twip: f64,
}

impl Output {
    fn raw(&mut self, s: &str) {
        self.page.rtf.push_str(s);
    }
    fn text(&mut self, s: &str) {
        if let Some(t) = &mut self.heading {
            t.push_str(s);
        }
        for unit in s.encode_utf16() {
            self.cp += 1;
            match unit {
                10 => self.raw("\\line "),
                9 => self.raw("\\tab "),
                92 | 123 | 125 => {
                    self.page.rtf.push('\\');
                    self.page.rtf.push(unit as u8 as char);
                }
                32..=126 => self.page.rtf.push(unit as u8 as char),
                _ => {
                    let _ = write!(self.page.rtf, "\\u{}?", unit as i16);
                }
            }
        }
    }
    fn run(&mut self, s: &str, source: i32, cell: bool) {
        let start = self.cp;
        self.text(s);
        self.page.runs.push(crate::live::Run {
            view: start,
            source,
            len: self.cp - start,
            cell,
        });
    }
    fn par(&mut self) {
        self.raw("\\par\n");
        self.cp += 1;
    }
    fn artwork(
        &mut self,
        kind: &str,
        value: &str,
        src: i32,
        width: i32,
        dark: bool,
        defer: bool,
    ) -> bool {
        self.page.sized = true;
        let key = art::Key::new(kind, value, dark);
        let problem = match art::get(key, defer, &mut self.page.waiting) {
            None => {
                if kind == "inline" {
                    self.text(value);
                } else {
                    self.text("◌  ");
                    self.text(kind);
                }
                return true;
            }
            Some(Ok(asset)) => {
                if self.bitmap(&asset, width).is_some() {
                    self.page.figures.push((self.cp - 1, src, kind.to_owned()));
                    return true;
                }
                "超出当前文档图像容量".to_owned()
            }
            Some(Err(e)) => e.chars().take(110).collect(),
        };
        self.page.issues.push(format!("{kind} · {problem}"));
        if !matches!(kind, "inline" | "math") {
            self.raw(r"\ql\cf8 ");
            self.text(&format!("{kind} · {problem}"));
            self.par();
            self.raw(r"\pard\plain\ql\f1\cf4\fs21 ");
            self.text(value.trim_end());
        }
        false
    }
    fn image(&mut self, base: Option<&Path>, src: &str, width: i32) -> Option<()> {
        if self.image_budget < 1024 {
            return None;
        }
        let remote = src.starts_with("https://");
        if remote {
            self.remote_count += 1;
            if self.remote_count > 8 {
                return None;
            }
        }
        match art::photo_with_policy(
            base,
            src,
            self.online_images,
            self.defer || remote,
            &mut self.page.waiting,
        ) {
            Some(Ok(asset)) => self.bitmap(&asset, width),
            Some(Err(_)) => None,
            None => {
                self.text("◌  …");
                Some(())
            }
        }
    }
    fn bitmap(&mut self, asset: &std::sync::Arc<art::Art>, width: i32) -> Option<()> {
        let scale = (width as f64 / asset.w).min(7900. / asset.h).min(15.);
        let tw = (asset.w * scale).round() as i32;
        let th = (asset.h * scale).round() as i32;
        let img = &asset.image;
        let pixels =
            |n: i32, max: u32| ((n as f64 * self.pixels_per_twip).floor() as u32).clamp(1, max);
        let (w, h) = (pixels(tw, img.width()), pixels(th, img.height()));
        let stride = (w * 3 + 3) & !3;
        let size = (stride * h) as usize;
        if size > self.image_budget {
            return None;
        }
        let _ = write!(
            self.page.rtf,
            "{{\\pict\\dibitmap0\\wbmbitspixel24\\wbmplanes1\\wbmwidthbytes{stride}\\picw{w}\\pich{h}\\picwgoal{tw}\\pichgoal{th} "
        );
        crate::dib::append(&mut self.page.rtf, asset, self.background, (w, h));
        self.raw("}");
        self.image_budget -= size;
        self.cp += 1;
        Some(())
    }
}

// A bare "=" inside display math would otherwise become a Setext underline.
// Keep byte offsets identical to the document. The renderer takes math from
// the original source range so the substitution never reaches the document.
pub fn parser_input(text: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    let mut input = Cow::Borrowed(text);
    if !text.contains("$$") {
        return input;
    }
    let mut start = None;
    let mut offset = 0;
    let mut fence = None;
    for line in text.split_inclusive('\n') {
        let l = line.trim();
        if let Some((ch, count)) = fence {
            if l.len() >= count && l.chars().all(|c| c == ch) {
                fence = None;
            }
        } else if l.starts_with("```") || l.starts_with("~~~") {
            let ch = l.chars().next().unwrap();
            fence = Some((ch, l.chars().take_while(|c| *c == ch).count()));
        } else if l == "$$" {
            if let Some(a) = start.take() {
                let mut pos: usize = a;
                for part in text[a..offset].split_inclusive('\n') {
                    let t = part.trim();
                    if !t.is_empty() && t.bytes().all(|b| b == b'=') {
                        let at = pos + part.len() - part.trim_start().len();
                        input.to_mut().replace_range(at..at + 1, ":");
                    }
                    pos += part.len();
                }
            } else {
                start = Some(offset + line.len());
            }
        }
        offset += line.len();
    }
    input
}

#[cfg(test)]
pub fn render(text: &str, path: Option<&Path>, dark: bool, width: i32) -> Page {
    let prefs = Prefs {
        theme: usize::from(dark),
        ..Default::default()
    };
    render_with(text, path, width, &prefs, false)
}
pub fn index(text: &str) -> Page {
    parse(
        text,
        None,
        (1200, 1. / 15.),
        &Prefs::default(),
        true,
        false,
        None,
    )
}
#[cfg(test)]
pub fn render_with(
    text: &str,
    path: Option<&Path>,
    width: i32,
    prefs: &Prefs,
    defer: bool,
) -> Page {
    parse(text, path, (width, 1. / 15.), prefs, false, defer, None)
}
pub fn options(prefs: &Prefs) -> Options {
    let mut bits = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_HEADING_ATTRIBUTES;
    if prefs.footnotes {
        bits |= Options::ENABLE_FOOTNOTES;
    }
    if prefs.alerts {
        bits |= Options::ENABLE_GFM;
    }
    if prefs.front {
        bits |= Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    }
    if prefs.math {
        bits |= Options::ENABLE_MATH;
    }
    if prefs.super_sub {
        bits |= Options::ENABLE_SUPERSCRIPT | Options::ENABLE_SUBSCRIPT;
    }
    bits
}
pub fn render_tab(t: &crate::tab::Tab, width: i32) -> Page {
    parse(
        &t.doc.text,
        t.doc.path.as_deref(),
        (width, t.pixels_per_twip()),
        &t.prefs,
        false,
        t.defer_art,
        Some(&t.details),
    )
}
fn parse(
    text: &str,
    path: Option<&Path>,
    (width, pixels_per_twip): (i32, f64),
    prefs: &Prefs,
    outline_only: bool,
    defer: bool,
    details: Option<&std::collections::BTreeSet<usize>>,
) -> Page {
    let dark = prefs.dark();
    let mut out = Output {
        page: Page::default(),
        cp: 0,
        heading: None,
        image_budget: 24 * 1024 * 1024,
        online_images: prefs.online_images,
        remote_count: 0,
        defer,
        background: crate::ui::background(prefs.theme),
        pixels_per_twip,
    };
    let base = (prefs.font_size * 3 + 1) / 2;
    let code_size = (prefs.code_size * 3 + 1) / 2;
    let line = (prefs.line_height * 2).clamp(240, 480);
    let _ = write!(
        out.page.rtf,
        r"{{\rtf1\ansi\deff0\uc1{{\fonttbl{{\f0\fnil\fcharset134 {};}}{{\f1\fmodern {};}}}}{{\colortbl;",
        font_name(&prefs.face),
        font_name(&prefs.code_face)
    );
    let palette = match prefs.theme {
        2 => [
            0x1f2328, 0x151b23, 0x0969da, 0x59636e, 0xeff1f3, 0x1a7f37, 0x9a6700, 0xcf222e,
            0xd0d7de, 0xffeb96,
        ],
        3 => [
            0x433628, 0x2c241b, 0x955128, 0x75634f, 0xf1ebdd, 0x39734e, 0x8a5609, 0xb52d3b,
            0xdbcdb9, 0xf7dd92,
        ],
        4 => [
            0xc6d7de, 0xe6f2f3, 0x7bdbcf, 0x98abb6, 0x202c32, 0x89ddb1, 0xf1c17a, 0xf49899,
            0x384c54, 0x6b4d20,
        ],
        _ if dark => [
            0xdfe3ed, 0xf4f5fc, 0xafc4ff, 0x9ba6bf, 0x323747, 0x66dbbe, 0xffc778, 0xff949c,
            0x485065, 0x675a27,
        ],
        _ => [
            0x2a3547, 0x141e30, 0x354ec4, 0x586780, 0xeff2f7, 0x107962, 0xa5630b, 0xc33e58,
            0xd9ddea, 0xffed99,
        ],
    };
    for c in palette {
        let _ = write!(
            out.page.rtf,
            "\\red{}\\green{}\\blue{};",
            c >> 16,
            (c >> 8) & 255,
            c & 255
        );
    }
    out.raw("}\n");
    let flags = options(prefs);
    let mut styles = Vec::new();
    let mut image_begin = 0;
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut quote: usize = 0;
    let mut code = false;
    let mut language = String::new();
    let mut code_begin = 0;
    let mut code_source = String::new();
    let mut skip_toc = false;
    let mut hidden = false;
    let mut summary = false;
    let mut figure: Option<(String, i32, String)> = None;
    let mut alignment = vec![];
    let mut item_start = false;
    let mut item_positions = Vec::new();
    let mut cols = 0;
    let mut col = 0;
    let mut cell = None;
    let mut image: Option<bool> = None;
    let mut link = None;
    let mut meta = false;
    let mut marked = false;
    let mut offset = 0;
    let mut src = 0;
    let mut slugs = std::collections::HashMap::<String, usize>::new();
    let input = parser_input(text);
    let mut toc_cache = None;
    let mut after_table = false;
    for (event, range) in Parser::new_ext(&input, flags).into_offset_iter() {
        if outline_only
            && out.heading.is_none()
            && !matches!(event, Event::Start(Tag::Heading { .. }))
        {
            continue;
        }
        if skip_toc {
            if matches!(event, Event::End(TagEnd::Paragraph)) {
                skip_toc = false;
            }
            continue;
        }
        if hidden
            && !matches!(&event,Event::Html(t) if t.to_ascii_lowercase().contains("</details>"))
        {
            continue;
        }
        if meta {
            if matches!(event, Event::End(TagEnd::MetadataBlock(_))) {
                meta = false;
            }
            continue;
        }
        if let Some((_, _, value)) = figure.as_mut() {
            match event {
                Event::Text(t) => value.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let (kind, source, code) = figure.take().unwrap();
                    out.raw(r"\pard\plain\qc\f0\fs21\cf4\sb90\sa120 ");
                    out.artwork(&kind, &code, source, width, dark, defer);
                    out.page
                        .add_element(Element::Code, code_begin, out.cp, range);
                    out.par();
                }
                _ => (),
            }
            continue;
        }
        if let Some(loaded) = image {
            match event {
                Event::End(TagEnd::Image) => {
                    if !loaded {
                        out.text(" ]");
                        out.raw("}");
                    }
                    out.page
                        .add_element(Element::Image, image_begin, out.cp, range);
                    image = None;
                }
                Event::Text(t) if !loaded => out.text(&t),
                _ => (),
            }
            continue;
        }
        if matches!(
            event,
            Event::Start(
                Tag::Heading { .. }
                    | Tag::Paragraph
                    | Tag::CodeBlock(_)
                    | Tag::Item
                    | Tag::Table(_)
                    | Tag::TableRow
                    | Tag::BlockQuote(_)
                    | Tag::FootnoteDefinition(_)
            )
        ) && range.start >= offset
        {
            src += text[offset..range.start].encode_utf16().count() as i32;
            offset = range.start;
            out.page.blocks.push((src, out.cp));
        }
        if range.start > offset
            && matches!(
                &event,
                Event::Text(_)
                    | Event::Code(_)
                    | Event::Html(_)
                    | Event::InlineHtml(_)
                    | Event::TaskListMarker(_)
                    | Event::Start(Tag::TableCell)
                    | Event::FootnoteReference(_)
                    | Event::InlineMath(_)
                    | Event::DisplayMath(_)
            )
        {
            src += crate::editing::units(&text[offset..range.start]);
            offset = range.start;
        }
        if matches!(
            &event,
            Event::Start(
                Tag::Strong
                    | Tag::Emphasis
                    | Tag::Strikethrough
                    | Tag::Superscript
                    | Tag::Subscript
            )
        ) {
            styles.push(out.cp);
        }
        let follows_table = after_table;
        after_table = matches!(event, Event::End(TagEnd::Table));
        let indent = (lists.len() + quote) * 325;
        match event {
            Event::Start(tag) => match tag {
                Tag::MetadataBlock(_) => meta = true,
                Tag::Heading { level, id, .. } => {
                    let level = level as usize;
                    out.heading = Some(String::new());
                    out.page.outline.push(Heading {
                        title: String::new(),
                        level,
                        anchor: id.map(|t| t.into_string()).unwrap_or_default(),
                        source: src,
                        view: out.cp,
                    });
                    let fs = [0, 38, 32, 28, 26, 24, 23][level] * base / 23;
                    let space = if out.cp == 0 { 0 } else { 230 };
                    let _ = write!(
                        out.page.rtf,
                        r"\pard\plain\f0\cf2\b\fs{fs}\sb{space}\sa155 "
                    );
                }
                Tag::Paragraph => {
                    if text[range.clone()].trim().eq_ignore_ascii_case("[toc]") {
                        let headings = toc_cache.get_or_insert_with(|| index(text).outline);
                        if !headings.is_empty() {
                            for h in headings.iter() {
                                let a = out.cp;
                                let _ = write!(
                                    out.page.rtf,
                                    r"\pard\plain\cf3\fs{base}\li{}\sa75 ",
                                    (h.level - 1) * 285
                                );
                                out.text(&h.title);
                                out.page.links.push((a, out.cp, format!("#{}", h.anchor)));
                                out.par();
                            }
                            skip_toc = true;
                            continue;
                        }
                    }
                    if !item_start {
                        let color = if quote > 0 { 4 } else { 1 };
                        let _ = write!(
                            out.page.rtf,
                            r"\pard\plain\f0\cf{color}\fs{base}\sl{line}\slmult1\li{indent}\sa135 "
                        );
                        // Paragraph spacing leaves UTF-16 positions intact.
                        if follows_table {
                            out.raw(r"\sb135 ");
                        }
                    }
                    item_start = false;
                }
                Tag::CodeBlock(kind) => {
                    language.clear();
                    code_source.clear();
                    code_begin = out.cp;
                    if let pulldown_cmark::CodeBlockKind::Fenced(info) = kind {
                        let kind = info
                            .split_whitespace()
                            .next()
                            .unwrap_or_default()
                            .to_ascii_lowercase();
                        language.clone_from(&kind);
                        if (prefs.diagrams
                            && art::is_diagram(&kind)
                            && !matches!(kind.as_str(), "math" | "latex"))
                            || (prefs.math_blocks && matches!(kind.as_str(), "math" | "latex"))
                        {
                            figure = Some((kind, src, String::new()));
                            continue;
                        }
                    }
                    code = true;
                    let _ = write!(
                        out.page.rtf,
                        r"\pard\plain\f1\fs{code_size}\cf2\li190\ri100\sb75\sa150\sl285\slmult1\cbpat5 "
                    );
                }
                Tag::BlockQuote(kind) => {
                    quote += 1;
                    let (color, label) = match kind {
                        Some(BlockQuoteKind::Tip) => (6, "▎ Tip"),
                        Some(BlockQuoteKind::Note) => (3, "▎ Note"),
                        Some(BlockQuoteKind::Important) => (3, "▎ Important"),
                        Some(BlockQuoteKind::Warning) => (7, "▎ Warning"),
                        Some(BlockQuoteKind::Caution) => (8, "▎ Caution"),
                        None => (4, ""),
                    };
                    if !label.is_empty() {
                        let _ =
                            write!(out.page.rtf, r"\pard\plain\cf{color}\b\fs{base}\sb75\sa55 ");
                        out.text(label);
                        out.par();
                    }
                }
                Tag::List(start) => {
                    if !lists.is_empty() && !out.page.rtf.ends_with("\\par\n") {
                        out.par();
                    }
                    lists.push(start);
                }
                Tag::Item => {
                    let _ = write!(
                        out.page.rtf,
                        r"\pard\plain\f0\fs{base}\cf1\li{indent}\fi-280\sa65\sl{line}\slmult1 {{\cf3\b "
                    );
                    if let Some(Some(n)) = lists.last_mut() {
                        out.text(&format!("{}.  ", *n));
                        *n += 1;
                    } else {
                        out.text("•   ");
                    }
                    out.raw("}");
                    item_start = true;
                    let line = text[range].lines().next().unwrap_or_default();
                    let body = line
                        .trim_start_matches(|c: char| c.is_ascii_digit())
                        .trim_start_matches(['.', ')', '-', '*', '+'])
                        .trim();
                    let empty = matches!(body, "" | "[ ]" | "[x]" | "[X]");
                    item_positions.push((
                        out.page.runs.len(),
                        src + crate::editing::units(line),
                        empty,
                    ));
                }
                Tag::Superscript => out.raw("{\\super "),
                Tag::Subscript => out.raw("{\\sub "),
                Tag::Strong => out.raw("{\\b "),
                Tag::Emphasis => out.raw("{\\i "),
                Tag::Strikethrough => out.raw("{\\strike "),
                Tag::Link { dest_url, .. } => {
                    link = Some((out.cp, dest_url.into_string()));
                    out.raw("{\\cf3\\ul ");
                }
                Tag::Image { dest_url, .. } => {
                    image_begin = out.cp;
                    out.page.sized = true;
                    let ok = out.image(path, &dest_url, width).is_some();
                    if !ok {
                        let name = if dest_url.starts_with("data:") {
                            "内嵌图片".into()
                        } else {
                            percent_encoding::percent_decode_str(&dest_url).decode_utf8_lossy()
                        };
                        out.page.issues.push(format!("图片 · {name}"));
                        out.raw("{\\cf4 ");
                        out.text(
                            if dest_url.starts_with("https://") && !prefs.online_images {
                                "[ 在线图片已关闭 · "
                            } else {
                                "[ 图片 · "
                            },
                        );
                    }
                    image = Some(ok);
                }
                Tag::Table(align) => {
                    out.page.sized = true;
                    cols = align.len().clamp(1, 128);
                    alignment = align;
                }
                Tag::TableHead | Tag::TableRow => {
                    let head = matches!(tag, Tag::TableHead);
                    // GT_RAWTEXT returns U+FFF9 CR before cell text and U+FFFB CR after the last cell.
                    out.cp += 2;
                    out.raw(r"\trowd\trgaph80\trleft0\trrh425");
                    for i in 1..=cols {
                        for side in ["t", "l", "b", "r"] {
                            let _ = write!(out.page.rtf, "\\clbrdr{side}\\brdrs\\brdrw9\\brdrcf9");
                        }
                        if head {
                            out.raw("\\clcbpat5");
                        }
                        let _ =
                            write!(out.page.rtf, "\\cellx{}", (width - 100) as usize * i / cols);
                    }
                    let _ = write!(out.page.rtf, r"\pard\plain\intbl\f0\cf1\fs{} ", base - 2);
                    if head {
                        out.raw("\\b ");
                    }
                    col = 0;
                }
                Tag::TableCell => {
                    cell = Some((out.cp, src));
                    out.raw(match alignment.get(col) {
                        Some(pulldown_cmark::Alignment::Center) => "\\qc ",
                        Some(pulldown_cmark::Alignment::Right) => "\\qr ",
                        _ => "\\ql ",
                    });
                }
                Tag::FootnoteDefinition(name) => {
                    let dest = format!("fn-{name}");
                    out.page.destinations.push((dest, src));
                    out.page.links.push((
                        out.cp,
                        out.cp + crate::editing::units(&name) + 2,
                        format!("#ref-{name}"),
                    ));
                    out.raw(r"\pard\plain\cf3\fs21 ");
                    out.text(&format!("[{name}]  "));
                }
                _ => (),
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) => {
                    let h = out.page.outline.last_mut().unwrap();
                    h.title = out.heading.take().unwrap();
                    if h.view == out.cp {
                        let end =
                            h.source + crate::editing::units(text[range].trim_end_matches('\n'));
                        out.run("", end, false);
                    }
                    let h = out.page.outline.last_mut().unwrap();
                    if h.anchor.is_empty() {
                        h.anchor = slug(&h.title);
                    }
                    if h.anchor.is_empty() {
                        h.anchor = String::from("section");
                    }
                    let base = h.anchor.clone();
                    let mut n = slugs.get(&base).copied().unwrap_or(0);
                    if n > 0 {
                        loop {
                            h.anchor = format!("{base}-{n}");
                            if !slugs.contains_key(&h.anchor) {
                                break;
                            }
                            n += 1;
                        }
                        slugs.insert(h.anchor.clone(), 1);
                    }
                    slugs.insert(base, n + 1);
                    out.par();
                }
                TagEnd::Paragraph => {
                    if marked {
                        out.raw("\\highlight0 ");
                        marked = false;
                    }
                    out.par();
                }
                TagEnd::CodeBlock => {
                    out.page
                        .add_element(Element::Code, code_begin, out.cp, range);
                    out.page.code_blocks.push((
                        code_begin,
                        out.cp,
                        std::mem::take(&mut code_source),
                    ));
                    out.par();
                    code = false;
                }
                TagEnd::BlockQuote(_) => quote = quote.saturating_sub(1),
                TagEnd::Item => {
                    if let Some((before, end, true)) = item_positions.pop()
                        && before == out.page.runs.len()
                    {
                        out.run("", end, false);
                    }
                    if !out.page.rtf.ends_with("\\par\n") {
                        out.par();
                    }
                    item_start = false;
                }
                TagEnd::List(_) => {
                    lists.pop();
                }
                TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Strong
                | TagEnd::Emphasis
                | TagEnd::Strikethrough => {
                    if let Some(cp) = styles.pop() {
                        out.page.add_element(Element::Style, cp, out.cp, range);
                    }
                    out.raw("}");
                }
                TagEnd::Link => {
                    if let Some((start, url)) = link.take() {
                        out.page.add_element(Element::Link, start, out.cp, range);
                        out.page.links.push((start, out.cp, url));
                    }
                    out.raw("}");
                }
                TagEnd::TableCell => {
                    if let Some((start, source)) = cell.take() {
                        out.page.cells.push((start, out.cp, source));
                        if start == out.cp {
                            out.run("", source, true);
                        }
                    }
                    out.raw("\\cell ");
                    out.cp += 1;
                    col += 1;
                }
                TagEnd::TableRow | TagEnd::TableHead => {
                    while col < cols {
                        out.raw("\\cell ");
                        out.cp += 1;
                        col += 1;
                    }
                    out.raw("\\row\n");
                    out.cp += 2;
                }
                TagEnd::Table => out.raw("\\pard "),
                _ => (),
            },
            Event::Text(t) if code => {
                let v = t.strip_suffix('\n').unwrap_or(&t);
                code_source.push_str(&t);
                if text[range.clone()].starts_with(v) {
                    out.code_text(v, &language, src, prefs.numbers);
                } else {
                    out.text(v);
                }
            }
            Event::Text(t) => {
                if prefs.highlights && t.contains("==") && (marked || t.matches("==").count() >= 2)
                {
                    let mut cp = src;
                    for (i, s) in t.split("==").enumerate() {
                        if i != 0 {
                            marked = !marked;
                            out.raw(if marked {
                                "\\highlight10 "
                            } else {
                                "\\highlight0 "
                            });
                        }
                        out.run(s, cp, cell.is_some());
                        cp += crate::editing::units(s) + 2;
                    }
                } else if text[range.clone()] == *t {
                    out.inline_diff(&t, src, cell.is_some());
                } else {
                    out.text(&t);
                }
            }
            Event::DisplayMath(_) | Event::InlineMath(_) => {
                let display = matches!(event, Event::DisplayMath(_));
                let element_start = out.cp;
                let original = &text[range.clone()];
                let delimiter = if display { "$$" } else { "$" };
                let source = original
                    .strip_prefix(delimiter)
                    .and_then(|s| s.strip_suffix(delimiter))
                    .unwrap_or(original);
                if let Some(h) = out.heading.as_mut() {
                    h.push_str(original);
                }
                if display && cell.is_none() {
                    out.raw(r"\qc ");
                }
                if !out.artwork(
                    if display { "math" } else { "inline" },
                    source,
                    src,
                    width,
                    dark,
                    defer,
                ) {
                    out.raw(r"{\f1\cf3\fs22 ");
                    out.text(original);
                    out.raw("}");
                }
                out.page
                    .add_element(Element::Formula, element_start, out.cp, range);
            }
            Event::Code(t) => {
                let start_cp = out.cp;
                out.raw("{\\f1\\cf3\\fs22\\highlight5 ");
                if let Some(start) = text[range.clone()].find(t.as_ref()) {
                    out.run(
                        &t,
                        src + crate::editing::units(&text[range.start..range.start + start]),
                        cell.is_some(),
                    );
                } else {
                    out.text(&t);
                }
                out.page
                    .add_element(Element::Style, start_cp, out.cp, range);
                out.raw("}");
            }
            Event::TaskListMarker(done) => {
                out.page.tasks.push((out.cp, src, done));
                out.text(if done { "☑  " } else { "☐  " });
            }
            Event::Rule => {
                out.raw(r"\pard\plain\cf9\sa130 ");
                out.text("──────────────────────────────");
                out.par();
            }
            Event::SoftBreak => out.text(" "),
            Event::HardBreak => out.text("\n"),
            Event::FootnoteReference(t) => {
                out.page.destinations.push((format!("ref-{t}"), src));
                out.page.links.push((
                    out.cp,
                    out.cp + crate::editing::units(&t) + 2,
                    format!("#fn-{t}"),
                ));
                out.raw("{\\super\\cf3 ");
                out.text(&format!("[{t}]"));
                out.raw("}");
            }
            Event::InlineHtml(t) | Event::Html(t) if prefs.raw_html => {
                let line = t.trim_end_matches('\n');
                if text[range].starts_with(line) {
                    out.run(line, src, cell.is_some());
                } else {
                    out.text(line);
                }
                if line.len() != t.len() {
                    out.par();
                }
            }
            Event::InlineHtml(t) => match t.as_ref() {
                "<br>" | "<br/>" | "<br />" => out.text("\n"),
                "<kbd>" => out.raw(r"\f1\highlight5 "),
                "</kbd>" => out.raw(r"\f0\highlight0 "),
                _ if t.trim_start().to_ascii_lowercase().starts_with("<img ") => {
                    out.html_image(&t, path, width)
                }
                "<u>" => out.raw("\\ul "),
                "</u>" => out.raw("\\ulnone "),
                "<sup>" => out.raw("\\super "),
                "<sub>" => out.raw("\\sub "),
                "</sup>" | "</sub>" => out.raw("\\nosupersub "),
                _ => out.text(&t),
            },
            Event::Html(t) => {
                for html in t.lines().map(str::trim) {
                    let lower = html.to_ascii_lowercase();
                    if lower.starts_with("<img ") {
                        out.raw(r"\pard\plain\qc\sa150 ");
                        out.html_image(html, path, width);
                        out.par();
                    } else if lower.starts_with("<details") {
                        let id = range.start;
                        let open = lower.contains(" open");
                        let visible = details.is_none_or(|set| open ^ set.contains(&id))
                            || !text[id..].contains("</details>");
                        let rest = &text[id..];
                        let title = rest
                            .split_once("<summary>")
                            .and_then(|(_, s)| s.split_once("</summary>"))
                            .map(|(s, _)| s)
                            .filter(|s| s.len() <= 512 && !s.contains('\n'))
                            .unwrap_or("详情");
                        let a = out.cp;
                        out.raw(r"\pard\plain\cf3\b\fs23\sa120 ");
                        out.text(if visible { "▾  " } else { "▸  " });
                        out.text(title);
                        out.page.toggles.push((a, out.cp, id));
                        out.par();
                        hidden = !visible;
                        summary = true;
                    } else if lower.contains("</details>") {
                        hidden = false;
                        summary = false;
                    } else if summary && lower.starts_with("<summary>") {
                        summary = false;
                    } else if !html.is_empty()
                        && !lower.starts_with("<!--")
                        && !lower.starts_with("<div")
                        && !lower.starts_with("</div")
                    {
                        let _ = write!(out.page.rtf, r"\pard\plain\cf1\fs{base} ");
                        out.text(html);
                        out.par();
                    }
                }
            }
        }
    }
    let end = crate::editing::units(text);
    if text.is_empty() || text.ends_with("\n\n") {
        let _ = write!(
            out.page.rtf,
            r"\pard\plain\f0\cf1\fs{base}\sl{line}\slmult1\sa135 "
        );
        out.run("", end, false);
        if !text.is_empty() {
            out.par();
        }
    }
    out.page.blocks.push((end, out.cp));
    out.raw("}");
    out.page.overlapping_links = out.page.links.windows(2).any(|w| w[0].1 > w[1].0);
    if outline_only {
        out.page.rtf = String::new();
        out.page.blocks.clear();
        out.page.links.clear();
    }
    out.page
}

pub fn attr<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    static ATTRS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"(?i)\s+([A-Za-z][\w-]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'<>]+))"#)
            .expect("html attributes")
    });
    let caps = ATTRS
        .captures_iter(tag)
        .find(|c| c[1].eq_ignore_ascii_case(key))?;
    (2..=4).find_map(|i| caps.get(i)).map(|v| v.as_str())
}
pub fn image_path(base: Option<&Path>, url: &str) -> Option<PathBuf> {
    let decoded = percent_encoding::percent_decode_str(url)
        .decode_utf8()
        .ok()?;
    let name = decoded.strip_prefix("file:///").unwrap_or(&decoded);
    let path = Path::new(name);
    let b = name.as_bytes();
    if b.len() > 2
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b[2], b'/' | b'\\')
        && !name[2..].contains(':')
    {
        path.canonicalize().ok()
    } else {
        local(base, name)
    }
}
fn font_name(value: &str) -> String {
    let mut s = String::new();
    for u in value.encode_utf16() {
        if (32..127).contains(&u) && !matches!(u, 59 | 92 | 123 | 125) {
            s.push(u as u8 as char);
        } else {
            let _ = write!(s, "\\u{}?", u as i16);
        }
    }
    s
}
impl Output {
    fn html_image(&mut self, t: &str, path: Option<&Path>, width: i32) {
        let Some(src) = attr(t, "src") else {
            return;
        };
        let max_width = attr(t, "width")
            .and_then(|v| v.trim_end_matches("px").parse::<i32>().ok())
            .map_or(width, |n| (n.clamp(1, 5000) * 15).min(width));
        self.page.sized = true;
        if self.image(path, src, max_width).is_none() {
            let src = if src.starts_with("data:") {
                "内嵌图片"
            } else {
                src
            };
            self.page.issues.push(format!("图片 · {src}"));
            self.text(&format!("[ 图片 · {} ]", attr(t, "alt").unwrap_or(src)));
        }
    }
    fn code_text(&mut self, s: &str, lang: &str, source: i32, numbers: bool) {
        let mut cp = source;
        let mut line = 1;
        let mut newline = true;
        crate::syntax::colorize(s, lang, |token| {
            for piece in token.text.split_inclusive('\n') {
                if numbers && newline {
                    self.raw(r"{\cf4 ");
                    self.text(&format!("{line:>3}  "));
                    self.raw("}");
                    line += 1;
                }
                let _ = write!(self.page.rtf, "{{\\cf{} ", token.color);
                self.run(piece, cp, false);
                cp += crate::editing::units(piece);
                self.raw("}");
                newline = piece.ends_with('\n');
            }
        });
    }
    fn inline_diff(&mut self, s: &str, source: i32, cell: bool) {
        let mut rest = s;
        let mut pos = source;
        while let Some(i) = rest.find(['{']) {
            let tail = &rest[i..];
            let (op, style) = if tail.starts_with("{+") {
                ("+}", r"{\cf6\ul ")
            } else if tail.starts_with("{-") {
                ("-}", r"{\cf8\strike ")
            } else {
                break;
            };
            let Some(end) = tail[2..].find(op).map(|v| v + 2) else {
                break;
            };
            self.run(&rest[..i], pos, cell);
            self.raw(style);
            self.run(
                &tail[2..end],
                pos + crate::editing::units(&rest[..i]) + 2,
                cell,
            );
            self.raw("}");
            pos += crate::editing::units(&rest[..i + end + 2]);
            rest = &tail[end + 2..];
        }
        if !rest.is_empty() {
            self.run(rest, pos, cell);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comprehensive_sample() {
        let p = render(
            include_str!("../../examples/comprehensive-test.md"),
            None,
            false,
            9800,
        );
        assert!(p.outline.len() > 40 && p.outline.iter().all(|h| !h.title.contains("bmatrix")));
        assert_eq!(p.outline[0].title, "Inkdown 综合测试文档");
        assert!(
            p.outline
                .iter()
                .all(|h| !h.title.contains("围栏嵌套内") && !h.title.contains("这行是代码块内容"))
        );
        assert!(p.outline.iter().any(|h| h.anchor == "重复标题-1"));
        assert!(
            p.figures
                .iter()
                .filter(|(_, _, kind)| kind == "math")
                .count()
                >= 5,
            "{:?}",
            p.issues
        );
        assert_eq!(
            p.figures
                .iter()
                .filter(|(_, _, k)| matches!(&k[..], "mermaid" | "plantuml" | "vega-lite"))
                .count(),
            5
        );
        assert!(p.rtf.contains("\\trowd") && p.rtf.contains("Caution"));
        assert!(
            p.blocks
                .windows(2)
                .all(|p| p[0].0 <= p[1].0 && p[0].1 <= p[1].1)
        );
    }
    #[test]
    fn long_html_source_offsets_and_links() {
        let content = "🙂中文 <u>下划线</u> [跳转](#a)\n\n".repeat(2400);
        let end = crate::editing::units(content.trim_end());
        let p = render_with(
            &content,
            None,
            6000,
            &Prefs {
                raw_html: true,
                ..Default::default()
            },
            false,
        );
        assert_eq!(p.links.len(), 2400);
        assert!(!p.overlapping_links);
        for (i, (a, b, href)) in p.links.iter().enumerate() {
            assert_eq!(p.link_at(*a), Some(&p.links[i]));
            assert_eq!(p.link_at(*b - 1).unwrap().2, *href);
            assert!(p.link_at(*b).is_none());
        }
        let at = content.rfind("</u>").unwrap();
        let cp = crate::editing::units(&content[..at]);
        assert!(
            p.runs
                .iter()
                .any(|r| r.source <= cp && r.source + r.len >= cp + 4)
        );
        assert!(cp < end);
        let page = index("# 重复\n\n# 重复\n\n# 重复-1\n\n# 🙂\n\n# 🙂\n");
        assert_eq!(
            page.outline
                .iter()
                .map(|h| h.anchor.as_str())
                .collect::<Vec<_>>(),
            ["重复", "重复-1", "重复-1-1", "section", "section-1"]
        );
    }
    #[test]
    fn offsets_and_escaping() {
        let s = "🙂\n\n## **小节** \u{60}CODE\u{60}\n\n[跳转](#小节-code)\n\n{\\field}";
        let p = render(s, None, false, 8800);
        assert_eq!(p.outline[0].source, 4);
        assert_eq!(p.outline[0].title, "小节 CODE");
        assert_eq!(p.links[0].2, "#小节-code");
        assert_eq!(p.map(4, false), p.outline[0].view);
        assert!(p.rtf.contains(r"\{\\field\}"));
    }
}
