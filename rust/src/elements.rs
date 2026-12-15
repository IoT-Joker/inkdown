//! Exact source ranges for rendered objects and inline markup. Never derive
//! image paths, link destinations or diagram input from visible captions.
use super::*;
use editing::{Change, bytes, units};
use form::{Event, Form};
use pulldown_cmark::{LinkType, Parser, Tag};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Element {
    Link,
    Image,
    Code,
    Formula,
    Style,
}
#[derive(Debug, Clone)]
pub struct Span {
    pub kind: Element,
    pub view: Range<i32>,
    pub source: Range<usize>,
}
impl markdown::Page {
    pub fn add_element(&mut self, kind: Element, start: i32, end: i32, source: Range<usize>) {
        if end > start && !source.is_empty() {
            self.elements.push(Span {
                kind,
                view: start..end,
                source,
            });
        }
    }
    pub fn object(&self, cp: i32) -> Option<Span> {
        self.elements
            .iter()
            .find(|span| span.kind != Element::Style && span.view.contains(&cp))
            .cloned()
    }
    pub fn selected_source(&self, text: &str, selection: (i32, i32)) -> Range<usize> {
        let mut r = bytes(text, self.source_range(selection));
        if selection.0 == selection.1 {
            return r;
        }
        for span in &self.elements {
            if span.view.start >= selection.0
                && span.view.end <= selection.1
                && span.source.end <= text.len()
            {
                if span.view.start == selection.0 && span.view.end == selection.1 {
                    r = span.source.clone();
                } else {
                    r.start = r.start.min(span.source.start);
                    r.end = r.end.max(span.source.end);
                }
            }
        }
        r
    }
}
impl Tab {
    pub fn selected_markdown(&mut self, h: HWND) -> String {
        self.flush();
        if self.mode == Mode::Live && self.live.pending.is_some() {
            self.render();
        }
        let (a, b) = selection(h);
        if a == b {
            return self.doc.text.clone();
        }
        let range = if self.is_view(h) {
            self.page.selected_source(&self.doc.text, (a, b))
        } else {
            bytes(&self.doc.text, (a, b))
        };
        if range.is_empty() {
            return selection_text(h, b - a);
        }
        self.doc.text[range].to_string()
    }
    pub fn select_source(&mut self, r: Range<usize>) {
        let a = units(&self.doc.text[..r.start]);
        let b = a + units(&self.doc.text[r]);
        select(self.edit, a, b);
        focus(self.edit);
        center(self.edit, a);
        self.scroll_acknowledge();
    }
}
#[derive(Default)]
struct Link {
    label: String,
    url: String,
    title: String,
    image: bool,
}
fn link_at(text: &str, r: &Range<usize>) -> Option<(Range<usize>, Link)> {
    let mut found = None;
    for (event, span) in
        Parser::new_ext(text, markdown::options(&Default::default())).into_offset_iter()
    {
        if span.start > r.start {
            break;
        }
        if span.end < r.end {
            continue;
        }
        let (dest, title, image) = match event {
            pulldown_cmark::Event::Start(Tag::Link {
                link_type: LinkType::Inline,
                dest_url,
                title,
                ..
            }) => (dest_url, title, false),
            pulldown_cmark::Event::Start(Tag::Image {
                link_type: LinkType::Inline,
                dest_url,
                title,
                ..
            }) => (dest_url, title, true),
            _ => continue,
        };
        let label = text[span.clone()]
            .strip_prefix(if image { "![" } else { "[" })?
            .rsplit_once("](")?
            .0
            .to_string();
        // A linked picture has two nested destinations. Prefer the innermost
        // span that contains the requested range, preserving the outer link.
        found = Some((
            span,
            Link {
                label,
                url: dest.into_string(),
                title: title.into_string(),
                image,
            },
        ));
    }
    found
}

fn image_alt(url: &str) -> Option<String> {
    let url = url.trim().split(['?', '#']).next()?;
    if url.is_empty() || url.starts_with("data:") || url.ends_with(['/', '\\']) {
        return None;
    }
    let path = percent_encoding::percent_decode_str(url)
        .decode_utf8()
        .ok()?;
    let stem = Path::new(&*path).file_stem()?.to_str()?;
    Some(stem.replace(['\r', '\n', '\t'], " "))
}

// Escape new plain-text captions. Existing Markdown labels stay verbatim.
fn literal_alt(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(
            c,
            '\\' | '[' | ']' | '|' | '*' | '_' | '`' | '<' | '>' | '~' | '$'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub(super) fn image_change(text: &str, r: Range<usize>, tags: &[String]) -> Change {
    let selected = &text[r.clone()];
    let in_cell = text[editing::lines(text, r.start..r.start)].contains('|')
        && table::Table::at(text, units(&text[..r.start])).is_some();
    let mut value = tags.join(if in_cell { "<br>" } else { "\n\n" });
    if tags.len() == 1
        && !selected.is_empty()
        && let Some((_, mut new)) = link_at(&value, &(0..value.len()))
    {
        if selected.starts_with("![")
            && let Some((_, old)) = link_at(selected, &(0..selected.len()))
            && old.image
        {
            new.label = old.label;
            new.title = old.title;
            value = new.markup();
        } else if !selected.contains('\n') && selected.len() <= 1024 {
            new.label = literal_alt(selected.trim());
            value = new.markup();
        }
    }
    Change::insert(text, r, value)
}
fn encode_destination(s: &str) -> String {
    s.trim()
        .replace('\\', "/")
        .replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('"', "%22")
        .replace('|', "%7C")
}
impl Link {
    fn markup(&self) -> String {
        let img = if self.image { "!" } else { "" };
        let label = if self.label.is_empty() && !self.image {
            self.url.as_str()
        } else {
            self.label.as_str()
        };
        let title = if self.title.is_empty() {
            String::new()
        } else {
            format!(
                " \"{}\"",
                self.title
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('|', "\\|")
            )
        };
        format!("{img}[{label}]({}{title})", encode_destination(&self.url))
    }
    fn dialog(
        mut self,
        parent: HWND,
        prefs: &preferences::Prefs,
        doc: Option<&Path>,
        existing: bool,
    ) -> Option<String> {
        let tr = |a, b| prefs.tr(a, b);
        let heading = if self.image {
            tr("编辑图片", "Edit image")
        } else if existing {
            tr("编辑链接", "Edit link")
        } else {
            tr("插入链接", "Insert link")
        };
        let f = Form::new(parent, heading, 560, 300);
        f.label(
            10,
            if self.image {
                tr("图片说明", "Alt text")
            } else {
                tr("显示文字", "Text")
            },
            [20, 24, 103, 22],
        );
        f.field(11, &self.label, [130, 19, 408, 28]);
        f.label(12, tr("目标地址", "Destination"), [20, 71, 102, 22]);
        f.field(13, &self.url, [130, 66, 327, 28]);
        f.button(14, tr("浏览…", "Browse…"), [464, 66, 74, 28]);
        f.label(15, tr("标题（可选）", "Title"), [20, 118, 107, 22]);
        f.field(16, &self.title, [130, 112, 408, 28]);
        f.label(
            17,
            if self.image {
                tr(
                    "浏览可更换图片，移除只删除文档中的引用。",
                    "Browse to replace. Removing the image keeps the file.",
                )
            } else {
                tr(
                    "可以使用相对路径、网页地址或 #章节锚点。编辑时按住 Ctrl 单击打开。",
                    "Use a path, URL or #heading. Ctrl + click opens the link while editing.",
                )
            },
            [20, 159, 515, 36],
        );
        if self.image {
            f.button(
                19,
                tr("用文件名作说明", "Use filename as alt"),
                [20, 197, 165, 30],
            );
            f.button(20, tr("移除图片", "Remove image"), [175, 241, 132, 34]);
        }
        if existing {
            f.button(18, tr("只保留文字", "Keep text only"), [20, 241, 144, 34]);
        }
        f.button(IDCANCEL, tr("取消", "Cancel"), [321, 241, 99, 34]);
        f.button(IDOK, tr("应用", "Apply"), [434, 241, 104, 34]);
        let mut result = None;
        f.run(if self.label.is_empty() { 11 } else { 13 }, |ev| {
            match ev {
                Event::Command(14, _) => {
                    let filter = if self.image {
                        "Images\0*.jpg;*.png;*.svg;*.webp;*.gif;*.jpeg;*.bmp;*.ico\0"
                    } else {
                        "Markdown\0*.md;*.mdx;*.markdown;*.txt\0All files\0*.*\0"
                    };
                    if let Some(p) = choose_file(f.hwnd, false, "", filter, "") {
                        let real = p.canonicalize().unwrap_or(p);
                        let relative = doc
                            .and_then(Path::parent)
                            .and_then(|d| real.strip_prefix(d).ok())
                            .unwrap_or(&real);
                        let path = workspace::display(relative)
                            .replace('\\', "/")
                            .replace('%', "%25")
                            .replace('#', "%23");
                        f.set(13, &path);
                        if f.text(11).is_empty() {
                            if self.image
                                && let Some(alt) = image_alt(&path)
                            {
                                f.set(11, &literal_alt(&alt));
                            } else {
                                f.set(11, &workspace::name(&real));
                            }
                        }
                    }
                }
                Event::Command(19, _) if self.image => {
                    if let Some(alt) = image_alt(&f.text(13)) {
                        f.set(11, &literal_alt(&alt));
                        focus(f.get(11));
                    } else {
                        f.set(
                            17,
                            tr(
                                "无法提取文件名，请手动填写说明。",
                                "No filename. Enter the alt text manually.",
                            ),
                        );
                    }
                }
                Event::Command(20, _) if self.image => {
                    result = Some(String::new());
                    return true;
                }
                Event::Command(18, _) => {
                    result = Some(f.text(11));
                    return true;
                }
                Event::Command(IDOK, _) => {
                    let url = f.text(13);
                    if url.trim().is_empty() || url.chars().any(char::is_control) {
                        f.set(
                            17,
                            tr("请填写有效的链接地址。", "Enter a valid link destination."),
                        );
                        focus(f.get(13));
                        return false;
                    }
                    let label = f.text(11);
                    self.label = if self.image && label != self.label {
                        // Keep explicitly escaped punctuation when editing a caption.
                        let mut escaped = false;
                        let mut safe = String::new();
                        for c in label.chars() {
                            if !escaped && matches!(c, '[' | ']' | '|') {
                                safe.push('\\');
                            }
                            safe.push(c);
                            escaped = c == '\\' && !escaped;
                        }
                        if escaped {
                            safe.push('\\');
                        }
                        safe
                    } else {
                        label
                    };
                    self.url = url.trim().into();
                    self.title = f.text(16);
                    result = Some(self.markup());
                    return true;
                }
                _ => (),
            }
            false
        });
        result
    }
}
fn block_dialog(owner: HWND, prefs: &preferences::Prefs, source: &str) -> Option<String> {
    let tr = |a, b| prefs.tr(a, b);
    let f = Form::new(
        owner,
        tr("编辑 Markdown 块", "Edit Markdown block"),
        668,
        470,
    );
    f.label(
        10,
        tr(
            "保留围栏和语言名称。Ctrl + Enter 应用，Esc 取消。",
            "Keep the fences and language name. Ctrl + Enter applies, Esc cancels.",
        ),
        [20, 18, 627, 30],
    );
    let edit = f.child(
        11,
        "RichEdit50W",
        "",
        WS_TABSTOP
            | WS_VSCROLL
            | WS_BORDER
            | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32,
        [20, 51, 626, 344],
    );
    send(edit, WM_USER + 89, 1, 0);
    send(edit, WM_USER + 53, 0, 16 * 1024 * 1024);
    send(
        edit,
        WM_USER + 67,
        0,
        rgb(ui::background(prefs.theme)) as isize,
    );
    set_text(edit, &source.replace('\n', "\r\n"));
    source_style(edit, prefs);
    send(edit, EM_SETMARGINS, 3, 10 | (10 << 16));
    f.button(IDCANCEL, tr("取消", "Cancel"), [427, 414, 99, 34]);
    f.button(IDOK, tr("应用", "Apply"), [540, 414, 106, 34]);
    let mut result = None;
    f.run(11, |ev| {
        match ev {
            Event::Key(VK_RETURN, 11) if !down(VK_CONTROL) => {
                send(edit, WM_CHAR, 13, 0);
                return true;
            }
            Event::Key(VK_RETURN, 11) => {
                send(f.get(IDOK), BM_CLICK, 0, 0);
                return true;
            }
            Event::Command(IDOK, _) => {
                result = Some(raw_text(edit));
                return true;
            }
            _ => (),
        }
        false
    });
    result
}
impl App {
    pub fn edit_element(&mut self, span: Option<Span>) {
        let Some(t) = self.tab() else {
            return;
        };
        if t.mode == Mode::Read {
            return;
        }
        t.map_live_selection();
        t.flush();
        let r = span.as_ref().map_or_else(
            || bytes(&t.doc.text, selection(t.edit)),
            |s| s.source.clone(),
        );
        let original = t.doc.text.clone();
        let Some(selected) = original.get(r.clone()) else {
            return;
        };
        let is_link = span
            .as_ref()
            .is_none_or(|s| matches!(s.kind, Element::Link | Element::Image));
        let path = t.doc.path.clone();
        let (range, new) = if is_link && let Some((range, link)) = link_at(&original, &r) {
            (
                range,
                link.dialog(self.hwnd, &self.prefs, path.as_deref(), true),
            )
        } else if span.is_some() {
            let content = selected.trim_end_matches('\n');
            (
                r.start..r.start + content.len(),
                block_dialog(self.hwnd, &self.prefs, content),
            )
        } else {
            let link = Link {
                label: selected.replace('\n', " "),
                ..Default::default()
            };
            (
                r,
                link.dialog(self.hwnd, &self.prefs, path.as_deref(), false),
            )
        };
        let Some(t) = self.tab() else {
            return;
        };
        if let Some(value) = new
            && original == t.doc.text
            && original[range.clone()] != value
        {
            let change = Change::insert(&original, range, value);
            t.apply_source_change(&change);
            self.title();
            self.redraw();
        } else {
            t.restore_focus();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replace_selected_image_keeps_caption_and_outer_link() {
        let text = "[![示意🙂](old.png \"标题\")](page.md)";
        let start = text.find('!').unwrap();
        let end = text.find("](page").unwrap();
        let (r, img) = link_at(text, &(start..end)).unwrap();
        assert!(img.image);
        assert_eq!(r, start..end);
        let c = image_change(text, r, &["![新图](assets/new%20file.png)".into()]);
        let mut out = text.to_owned();
        out.replace_range(bytes(text, (c.from, c.to)), &c.value);
        assert_eq!(out, "[![示意🙂](assets/new%20file.png \"标题\")](page.md)");
        let (_, outer) = link_at(text, &(0..text.len())).unwrap();
        assert!(!outer.image);
        assert_eq!(outer.markup(), text);
    }
    #[test]
    fn image_caption_and_table_insertion() {
        assert_eq!(
            image_alt("assets/测%20试%23.png?v=2").as_deref(),
            Some("测 试#")
        );
        assert!(image_alt("data:image/png;base64,AA").is_none());
        let caption = "图[1]|🙂";
        let tags = ["![a](a.png)".into(), "![b](b.png)".into()];
        let c = image_change(caption, 0..caption.len(), &tags[..1]);
        assert_eq!(c.value, "![图\\[1\\]\\|🙂](a.png)");
        let md = "| 图 |\n| --- |\n| x |";
        let pos = md.find('x').unwrap();
        assert_eq!(
            image_change(md, pos..pos, &tags).value,
            "![a](a.png)<br>![b](b.png)"
        );
    }
    #[test]
    fn links_and_copy_selection() {
        let text = "# 测试\n\n内容 **粗体🙂** 和 [电机](../path/a%20b.h \"文件\")\n\n~~~python\nprint(1)\n~~~";
        let page = markdown::render(text, None, false, 6000);
        let strong = page
            .elements
            .iter()
            .find(|s| s.kind == Element::Style)
            .unwrap();
        assert_eq!(
            &text[page.selected_source(text, (strong.view.start, strong.view.end))],
            "**粗体🙂**"
        );
        let (a, b, _) = page.links[0];
        let r = page.selected_source(text, (a, b));
        let (r, link) = link_at(text, &r).unwrap();
        assert_eq!(link.markup(), text[r]);
        let code = page.object(page.code_blocks[0].0).unwrap();
        assert!(text[code.source].starts_with("~~~python"));
        assert_eq!(
            encode_destination(r"E:\文档\a (1).md"),
            "E:/文档/a%20%281%29.md"
        );
    }
}
