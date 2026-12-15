//! Markdown editing operations. The model is LF/UTF-8; native RichEdit
//! selection offsets count UTF-16 code units with a single unit per new line.
use super::*;
use std::ops::Range;

pub fn units(s: &str) -> i32 {
    s.encode_utf16().count() as i32
}

pub fn byte_index(s: &str, cp: i32) -> usize {
    let mut left = cp.max(0) as usize;
    for (i, c) in s.char_indices() {
        if left < c.len_utf16() {
            return i;
        }
        left -= c.len_utf16();
    }
    s.len()
}

pub fn bytes(s: &str, sel: (i32, i32)) -> Range<usize> {
    let a = byte_index(s, sel.0);
    a..a + byte_index(&s[a..], sel.1.saturating_sub(sel.0))
}

#[derive(Debug)]
pub struct Change {
    pub from: i32,
    pub to: i32,
    pub value: String,
    pub after: (i32, i32),
}
impl Change {
    pub fn new(text: &str, range: Range<usize>, value: String, selected: Range<usize>) -> Self {
        let from = units(&text[..range.start]);
        let to = from + units(&text[range]);
        let a = from + units(&value[..selected.start]);
        let b = a + units(&value[selected]);
        Self {
            from,
            to,
            value,
            after: (a, b),
        }
    }
    pub fn insert(text: &str, range: Range<usize>, value: String) -> Self {
        let n = value.len();
        Self::new(text, range, value, n..n)
    }
    pub fn apply(&self, hwnd: HWND) {
        send(hwnd, WM_USER + 88, 0, 0);
        select(hwnd, self.from, self.to);
        let value = wide(&self.value.replace('\n', "\r"));
        send(hwnd, EM_REPLACESEL, 1, value.as_ptr() as isize);
        send(hwnd, WM_USER + 88, 0, 0);
        select(hwnd, self.after.0, self.after.1);
        send(hwnd, EM_SCROLLCARET, 0, 0);
    }
}

pub fn lines(text: &str, range: Range<usize>) -> Range<usize> {
    let a = text[..range.start].rfind('\n').map_or(0, |v| v + 1);
    let end = if !range.is_empty() && text[..range.end].ends_with('\n') {
        range.end - 1
    } else {
        range.end
    };
    let b = end + text[end..].find('\n').unwrap_or(text.len() - end);
    a..b
}

pub fn wrap(text: &str, range: Range<usize>, before: &str, after: &str, hint: &str) -> Change {
    let original = &text[range.clone()];
    if text[..range.start].ends_with(before)
        && text[range.end..].starts_with(after)
        && !(before == "*" && text[..range.start].ends_with("**"))
    {
        return Change::new(
            text,
            range.start - before.len()..range.end + after.len(),
            original.to_string(),
            0..original.len(),
        );
    }
    if let Some(inner) = original
        .strip_prefix(before)
        .and_then(|s| s.strip_suffix(after))
    {
        return Change::new(text, range, inner.to_string(), 0..inner.len());
    }
    let selected = if original.is_empty() { hint } else { original };
    let value = format!("{before}{selected}{after}");
    Change::new(
        text,
        range,
        value,
        before.len()..before.len() + selected.len(),
    )
}

fn tick_width(s: &str) -> usize {
    s.split(|c| c != '`').map(str::len).max().unwrap_or(0) + 1
}

fn inline_code(text: &str, r: Range<usize>) -> Change {
    use pulldown_cmark::{Event, Parser};
    let raw = &text[r.clone()];
    // Toggle either the whole span or the text inside its delimiters. A
    // selection containing several adjacent spans must stay intact.
    if text.contains('`') {
        for (event, span) in
            Parser::new_ext(text, markdown::options(&Default::default())).into_offset_iter()
        {
            if span.start > r.start {
                break;
            }
            if span.end < r.end || !matches!(event, Event::Code(_)) {
                continue;
            }
            let code = &text[span.clone()];
            let n = code.len() - code.trim_start_matches('`').len();
            if n == 0 || code.len() < 2 * n {
                continue;
            }
            let inner = &code[n..code.len() - n];
            let pad = usize::from(
                inner.starts_with(' ')
                    && inner.ends_with(' ')
                    && !inner.trim_matches(' ').is_empty(),
            );
            let content = span.start + n + pad..span.end - n - pad;
            if r == span || r == content {
                let value = text[content].to_owned();
                let len = value.len();
                return Change::new(text, span, value, 0..len);
            }
        }
    }
    let content = if raw.is_empty() { "code" } else { raw };
    let fence = "`".repeat(tick_width(content));
    let pad = if content.starts_with('`')
        || content.ends_with('`')
        || content.starts_with(' ')
            && content.ends_with(' ')
            && !content.trim_matches(' ').is_empty()
    {
        " "
    } else {
        ""
    };
    let a = fence.len() + pad.len();
    Change::new(
        text,
        r,
        format!("{fence}{pad}{content}{pad}{fence}"),
        a..a + content.len(),
    )
}

// Use parser offsets, so adjacent and nested styles can be removed in one
// edit without stripping punctuation inside code, URLs or escaped text.
fn clear_styles(source: &str, mut range: Range<usize>) -> Change {
    use pulldown_cmark::{Event, Parser, Tag};
    let mut cuts = Vec::new();
    let mut html = Vec::new();
    let mut protected = Vec::new();
    let mut wrappers = Vec::new();
    for (ev, r) in
        Parser::new_ext(source, markdown::options(&Default::default())).into_offset_iter()
    {
        if r.start > range.end && html.is_empty() {
            break;
        }
        if r.end < range.start && !matches!(&ev, Event::InlineHtml(_)) {
            continue;
        }
        let s = &source[r.clone()];
        let width = match ev {
            Event::Start(Tag::Strong) => 2,
            Event::Start(Tag::Emphasis | Tag::Superscript | Tag::Subscript) => 1,
            Event::Start(Tag::Strikethrough) => {
                if s.starts_with("~~") {
                    2
                } else {
                    1
                }
            }
            Event::Code(_) => {
                let n = s.len() - s.trim_start_matches('`').len();
                let inner = s.get(n..s.len().saturating_sub(n)).unwrap_or_default();
                n + usize::from(
                    inner.starts_with(' ')
                        && inner.ends_with(' ')
                        && !inner.trim_matches(' ').is_empty(),
                )
            }
            Event::Start(Tag::CodeBlock(_) | Tag::MetadataBlock(_)) => {
                protected.push(r);
                continue;
            }
            Event::InlineHtml(_) => {
                match s {
                    "<u>" | "<sup>" | "<sub>" | "<kbd>" | "<mark>" => html.push((s, r)),
                    "</u>" | "</sup>" | "</sub>" | "</kbd>" | "</mark>" => {
                        if html.last().is_some_and(|(open, _)| open[1..] == s[2..])
                            && let Some((_, start)) = html.pop()
                        {
                            wrappers.push((start, r));
                        }
                    }
                    _ => (),
                }
                continue;
            }
            Event::Text(_)
                if s.contains("==")
                    && !protected.last().is_some_and(|span| span.contains(&r.start)) =>
            {
                let mut markers = s.match_indices("==");
                while let (Some((a, _)), Some((b, _))) = (markers.next(), markers.next()) {
                    if b > a + 2 {
                        wrappers.push((r.start + a..r.start + a + 2, r.start + b..r.start + b + 2));
                    }
                }
                continue;
            }
            _ => continue,
        };
        if width > 0 && r.len() > 2 * width {
            wrappers.push((r.start..r.start + width, r.end - width..r.end));
        }
    }
    // Live selections omit invisible delimiters. Include both ends only
    // when their entire contents are selected, never for a partial word.
    wrappers.sort_unstable_by_key(|(open, _)| std::cmp::Reverse(open.start));
    for (open, close) in &wrappers {
        if open.end == range.start && close.start == range.end {
            range = open.start..close.end;
        }
    }
    for (open, close) in wrappers {
        if range.start <= open.start && close.end <= range.end {
            cuts.extend([open, close]);
        }
    }
    let mut start = range.start;
    for line in source[range.clone()].split_inclusive('\n') {
        let body = line.trim_start_matches([' ', '\t']);
        let pos = start + line.len() - body.len();
        let n = body.len() - strip_marker(body).len();
        if n > 0
            && (start == 0 || source[..start].ends_with('\n'))
            && !protected
                .get(protected.partition_point(|r| r.end <= pos))
                .is_some_and(|r| r.contains(&pos))
        {
            cuts.push(pos..pos + n);
        }
        start += line.len();
    }
    cuts.sort_unstable_by_key(|r| r.start);
    let mut out = String::with_capacity(range.len());
    let mut last = range.start;
    for cut in cuts {
        if last <= cut.start {
            out.push_str(&source[last..cut.start]);
            last = cut.end;
        }
    }
    out.push_str(&source[last..range.end]);
    let len = out.len();
    Change::new(source, range, out, 0..len)
}

fn strip_marker(s: &str) -> &str {
    for marker in [
        "- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "- ", "* ", "+ ", "> ",
    ] {
        if let Some(v) = s.strip_prefix(marker) {
            return v;
        }
    }
    let hash = s.trim_start_matches('#');
    if (1..=6).contains(&(s.len() - hash.len()))
        && let Some(t) = hash.strip_prefix(' ')
    {
        return t;
    }
    let n = s.trim_start_matches(|c: char| c.is_ascii_digit());
    if n.len() < s.len()
        && let Some(rest) = n.strip_prefix(". ").or_else(|| n.strip_prefix(") "))
    {
        return rest;
    }
    s
}

fn paragraph(text: &str, r: Range<usize>, id: &str, bullet: &str) -> Change {
    let range = lines(text, r.clone());
    let mut value = String::new();
    let mut index = 0;
    let mut first_prefix = 0;
    for (i, line) in text[range.clone()].split('\n').enumerate() {
        if i != 0 {
            value.push('\n');
        }
        let line_body = line.trim_start_matches([' ', '\t']);
        let indent = line.len() - line_body.len();
        value.push_str(&line[..indent]);
        let body = strip_marker(line_body);
        if line_body.is_empty() && !range.is_empty() {
            continue;
        }
        index += 1;
        match id {
            "ul" => value.push_str(&format!("{bullet} ")),
            "ol" => value.push_str(&format!("{index}. ")),
            "task" => value.push_str("- [ ] "),
            "quote" => value.push_str("> "),
            "p" => (),
            _ => {
                let n = (id.as_bytes()[1] - b'0') as usize;
                value.push_str(&"#".repeat(n));
                value.push(' ');
            }
        }
        if i == 0 {
            first_prefix = value.len();
        }
        value.push_str(body);
    }
    let selected = if r.is_empty() {
        let n = value.len();
        if n == first_prefix && id.starts_with('h') {
            value.push_str("标题");
            n..value.len()
        } else {
            n..n
        }
    } else {
        first_prefix..value.len()
    };
    Change::new(text, range, value, selected)
}

pub fn table(rows: usize, cols: usize) -> String {
    let cols = cols.clamp(1, 30);
    let mut out = String::from("|");
    for i in 1..=cols {
        out.push_str(&format!(" 列 {i} |"));
    }
    out.push_str("\n|");
    out.push_str(&" --- |".repeat(cols));
    for _ in 0..rows.clamp(1, 100) {
        out.push_str("\n|");
        out.push_str(&"     |".repeat(cols));
    }
    out
}

pub fn block(text: &str, r: Range<usize>, content: &str, highlight: &str) -> Change {
    let a = if r.start == 0 || text[..r.start].ends_with("\n\n") {
        ""
    } else if text[..r.start].ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let b = if text[r.end..].starts_with("\n\n") {
        ""
    } else if text[r.end..].starts_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let value = format!("{a}{content}{b}");
    let at = if highlight.is_empty() {
        value.len()
    } else {
        a.len() + content.find(highlight).unwrap_or(0)
    };
    Change::new(text, r, value, at..at + highlight.len())
}

fn clock_text(id: &str) -> String {
    let mut t = SYSTEMTIME::default();
    unsafe {
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
    }
    let date = format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay);
    match id {
        "date" => date,
        "weekday" => format!(
            "{date} 星期{}",
            ["日", "一", "二", "三", "四", "五", "六"][t.wDayOfWeek as usize]
        ),
        _ => format!("{date} {:02}:{:02}", t.wHour, t.wMinute),
    }
}

pub fn markup(text: &str, sel: (i32, i32), id: &str, bullet: &str) -> Option<Change> {
    let r = bytes(text, sel);
    let selected = &text[r.clone()];
    let with_hint = |hint: &str| {
        if selected.is_empty() {
            hint.to_string()
        } else {
            selected.to_string()
        }
    };
    let pair = match id {
        "strong" => Some(("**", "**", "粗体")),
        "emphasis" => Some(("*", "*", "斜体")),
        "underline" => Some(("<u>", "</u>", "下划线")),
        "strike" => Some(("~~", "~~", "删除线")),
        "inlineCode" => return Some(inline_code(text, r)),
        "inlineMath" => Some(("$", "$", "x^2")),
        "highlight" => Some(("==", "==", "高亮")),
        "superscript" => Some(("<sup>", "</sup>", "2")),
        "subscript" => Some(("<sub>", "</sub>", "1")),
        "kbd" => Some(("<kbd>", "</kbd>", "Ctrl")),
        "inlineDiffAdd" => Some(("{+", " +}", "新增")),
        "inlineDiffDel" => Some(("{-", " -}", "删除")),
        _ => None,
    };
    if let Some((a, b, hint)) = pair {
        return Some(wrap(text, r, a, b, hint));
    }
    let ch = match id {
        "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "task" | "quote" => {
            paragraph(text, r, id, bullet)
        }
        "clear" => {
            let range = if r.is_empty() { lines(text, r) } else { r };
            clear_styles(text, range)
        }
        "duplicate" | "insertParagraph" | "deleteParagraph" => {
            let p = lines(text, r);
            match id {
                "insertParagraph" => Change::new(text, p.end..p.end, "\n".into(), 1..1),
                "deleteParagraph" => Change::insert(
                    text,
                    if p.end < text.len() {
                        p.start..p.end + 1
                    } else {
                        p.start.saturating_sub(1)..p.end
                    },
                    String::new(),
                ),
                _ => Change::insert(text, p.end..p.end, format!("\n{}", &text[p])),
            }
        }
        "image" | "link" => {
            let image = id == "image";
            let label = with_hint(if image {
                "图片说明"
            } else {
                "链接文字"
            });
            let url = if image { "./image.png" } else { "https://" };
            let start = format!("{}[{label}](", if image { "!" } else { "" });
            Change::new(
                text,
                r,
                format!("{start}{url})"),
                start.len()..start.len() + url.len(),
            )
        }
        "footnote" => {
            let mut n = 1;
            while text.contains(&format!("[^{n}]")) {
                n += 1;
            }
            let s = format!("[^{n}]");
            let value = format!(
                "{}{s}{}\n\n{s}: 脚注内容",
                selected,
                text[r.end..].trim_end_matches('\n')
            );
            let n = value.len();
            Change::new(text, r.start..text.len(), value, n - "脚注内容".len()..n)
        }
        "datetime" | "date" | "weekday" => Change::insert(text, r, clock_text(id)),
        "code" | "codeJs" | "codePy" | "math" | "mermaid" | "plantuml" | "vega" => {
            let (language, hint) = match id {
                "codeJs" => ("javascript", "console.log('Hello')"),
                "codePy" => ("python", "print('Hello')"),
                "mermaid" => ("mermaid", "flowchart LR\n    A[开始] --> B[结束]"),
                "plantuml" => ("plantuml", "@startuml\nAlice -> Bob: Hello\n@enduml"),
                "vega" => (
                    "vega-lite",
                    r#"{"data":{"values":[{"x":"A","y":25},{"x":"B","y":40}]},"mark":"bar","encoding":{"x":{"field":"x","type":"nominal"},"y":{"field":"y","type":"quantitative"}}}"#,
                ),
                "math" => ("", "E = mc^2"),
                _ => ("", "代码"),
            };
            let contents = with_hint(hint);
            let fence = if id == "math" {
                "$$".to_owned()
            } else {
                "`".repeat(tick_width(&contents).max(3))
            };
            let prefix = format!("{fence}{language}\n");
            let mut change = block(text, r, &format!("{prefix}{contents}\n{fence}"), "");
            // A selection such as "java" can also appear in the language tag.
            let leading = change.value.bytes().take_while(|&c| c == b'\n').count() as i32;
            let start = change.from + leading + units(&prefix);
            change.after = (start, start + units(&contents));
            change
        }
        "frontMatter" | "frontmatter" => {
            if text.starts_with("---\n") {
                return None;
            }
            block(text, 0..0, "---\ntitle: 标题\ntags: []\n---", "标题")
        }
        "toc" => block(text, r, "[TOC]", ""),
        "hr" => block(text, r, "---", ""),
        "callout" | "tip" | "warning" => {
            let contents = with_hint("提示内容").replace('\n', "\n> ");
            let kind = match id {
                "tip" => "TIP",
                "warning" => "WARNING",
                _ => "NOTE",
            };
            block(text, r, &format!("> [!{kind}]\n> {contents}"), &contents)
        }
        "details" => block(
            text,
            r,
            &format!(
                "<details>\n<summary>摘要</summary>\n\n{}\n\n</details>",
                with_hint("折叠内容")
            ),
            "摘要",
        ),
        "nestedList" => block(text, r, "- 列表项\n  - 子项", "列表项"),
        "refLink" => block(
            text,
            r,
            &format!("[{}][ref]\n\n[ref]: https://", with_hint("链接文字")),
            "https://",
        ),
        "video" | "audio" => block(
            text,
            r,
            &format!("<{id} controls src=\"文件路径\"></{id}>"),
            "文件路径",
        ),
        "htmlBlock" => block(
            text,
            r,
            &format!("<div>\n{}\n</div>", with_hint("内容")),
            "",
        ),
        "table" => block(text, r, &table(3, 3), "列 1"),
        _ if id.starts_with("table-") => {
            let (rows, cols) = id[6..].split_once('x')?;
            block(
                text,
                r,
                &table(rows.parse().ok()?, cols.parse().ok()?),
                "列 1",
            )
        }
        _ => return None,
    };
    Some(ch)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn applied(s: &str, c: &Change) -> String {
        let mut result = s.to_owned();
        result.replace_range(bytes(s, (c.from, c.to)), &c.value);
        result
    }
    #[test]
    fn inline_code_uses_safe_delimiters_and_round_trips() {
        for s in ["a`b", "`开头🙂", "结尾``", " x ", "   ", "`"] {
            let c = markup(s, (0, units(s)), "inlineCode", "-").unwrap();
            let out = applied(s, &c);
            assert_eq!(&out[bytes(&out, c.after)], s);
            let revert = markup(&out, c.after, "inlineCode", "-").unwrap();
            assert_eq!(applied(&out, &revert), s);
        }
        let c = markup("java", (0, 4), "codeJs", "-").unwrap();
        assert_eq!(&c.value[bytes(&c.value, c.after)], "java");
        assert_eq!(c.after.0, units("```javascript\n"));
    }
    #[test]
    fn clear_mixed_styles_keeps_literal_content_and_links() {
        let s = "# **甲🙂** 和 *乙* ~~丙~~\n- [x] <u>**丁**</u> `**原文**` [网页](a_b)\n\n~~~md\n- **代码**\n~~~";
        let c = markup(s, (0, units(s)), "clear", "-").unwrap();
        let out = applied(s, &c);
        assert_eq!(
            out,
            "甲🙂 和 乙 丙\n丁 **原文** [网页](a_b)\n\n~~~md\n- **代码**\n~~~"
        );
        assert_eq!(c.after, (0, units(&out)));
        let adjacent = "**甲** 和 **乙**";
        assert_eq!(clear_styles(adjacent, 0..adjacent.len()).value, "甲 和 乙");
        let formatted = "前 **<u>甲🙂</u>** 后";
        let start = formatted.find('甲').unwrap();
        let c = clear_styles(formatted, start..start + "甲🙂".len());
        assert_eq!(applied(formatted, &c), "前 甲🙂 后");
        let partial = clear_styles(formatted, start..start + "甲".len());
        assert_eq!(applied(formatted, &partial), formatted);
        let code = "~~~md\n- **a** ==b==\n~~~";
        assert_eq!(clear_styles(code, 0..code.len()).value, code);
    }
    #[test]
    fn toggle_on_utf16_selection() {
        let text = "标🙂题\n中文";
        let c = markup(text, (5, 7), "strong", "-").unwrap();
        let result = applied(text, &c);
        assert_eq!(result, "标🙂题\n**中文**");
        let undo = markup(&result, c.after, "strong", "-").unwrap();
        assert_eq!(applied(&result, &undo), text);
    }
    #[test]
    fn insert_below_current_paragraph() {
        let s = "中文🙂\n第二段\n第三段";
        let c = markup(s, (2, 2), "insertParagraph", "-").unwrap();
        assert_eq!((c.from, c.to, c.after), (4, 4, (5, 5)));
        let mut out = s.to_string();
        out.replace_range(bytes(s, (c.from, c.to)), &c.value);
        assert_eq!(out, "中文🙂\n\n第二段\n第三段");
    }
    #[test]
    fn block_edits_and_multiline() {
        let original = "甲\n乙\n丙";
        let c = markup(original, (0, 4), "ol", "-").unwrap();
        assert_eq!(applied(original, &c), "1. 甲\n2. 乙\n丙");
        let c = markup(original, (2, 3), "codePy", "-").unwrap();
        assert_eq!(
            applied(original, &c),
            "甲\n\n\u{60}\u{60}\u{60}python\n乙\n\u{60}\u{60}\u{60}\n\n丙"
        );
        assert_eq!(table(2, 3).lines().count(), 4);
    }
}
