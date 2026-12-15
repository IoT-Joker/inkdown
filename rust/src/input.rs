//! Native input assists. Generate one undoable edit per user operation. Leave
//! ordinary character input and IME composition entirely to RichEdit.
use super::*;
use editing::{Change, bytes, lines, units};
use preferences::Prefs;
use std::ops::Range;

fn list_prefix(line: &str) -> Option<(usize, String)> {
    let mut base = line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut quote_at = None;
    while line[base..].starts_with('>') {
        quote_at = Some(base);
        base += 1;
        base += line[base..].len() - line[base..].trim_start_matches([' ', '\t']).len();
    }
    let rest = &line[base..];
    let count = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (n, next) = if matches!(rest.as_bytes().first(), Some(b'-' | b'*' | b'+'))
        && rest.as_bytes().get(1).is_some_and(u8::is_ascii_whitespace)
    {
        (2, rest[..2].to_owned())
    } else if (1..=9).contains(&count)
        && matches!(rest.as_bytes().get(count), Some(b'.' | b')'))
        && rest
            .as_bytes()
            .get(count + 1)
            .is_some_and(u8::is_ascii_whitespace)
    {
        let value = rest[..count].parse::<u32>().ok()? + 1;
        (
            count + 2,
            format!("{value:0count$}{}", &rest[count..count + 2]),
        )
    } else {
        let start = quote_at?;
        return Some((
            if rest.trim().is_empty() { start } else { base },
            if rest.trim().is_empty() {
                String::new()
            } else {
                line[..base].to_string()
            },
        ));
    };
    let mut tail = rest[n..].trim_start_matches([' ', '\t']);
    let task = tail.starts_with("[ ]") || tail.starts_with("[x]") || tail.starts_with("[X]");
    if task {
        tail = &tail[3..];
    }
    if tail.trim().is_empty() {
        return Some((base, String::new()));
    }
    Some((
        line.len() - tail.len(),
        format!("{}{next}{}", &line[..base], if task { "[ ] " } else { "" }),
    ))
}
fn in_fence(s: &str) -> bool {
    let mut open = None;
    for l in s.lines() {
        let line = l.trim_start();
        let Some(marker @ ('\u{60}' | '~')) = line.chars().next() else {
            continue;
        };
        let width = line.len() - line.trim_start_matches(marker).len();
        if width < 3 {
            continue;
        }
        match open {
            None => open = Some((marker, width)),
            Some((c, n)) if marker == c && width >= n && line[width..].trim().is_empty() => {
                open = None
            }
            _ => (),
        }
    }
    open.is_some()
}
fn enter(text: &str, r: Range<usize>, live: bool, hard: bool, force: bool, step: usize) -> Change {
    let line = lines(text, r.clone());
    let r = if force { line.end..line.end } else { r };
    let left = &text[line.start..r.start];
    let right = &text[r.end..line.end.max(r.end)];
    let indent = &left[..left.len() - left.trim_start_matches([' ', '\t']).len()];
    if in_fence(&text[..r.start]) {
        let extra = if left.trim_end().ends_with(['{', '[', '(', ':']) {
            " ".repeat(step)
        } else {
            String::new()
        };
        let mut content = format!("\n{indent}{extra}");
        let cp = content.len();
        if !extra.is_empty() && right.trim_start().starts_with(['}', ']', ')']) {
            content += &format!("\n{indent}");
        }
        return Change::new(text, r, content, cp..cp);
    }
    if !force
        && !hard
        && let Some((marker, mut prefix)) = list_prefix(left)
    {
        if prefix.is_empty() && right.trim().is_empty() {
            return Change::insert(text, line.start + marker..r.end, String::new());
        }
        if prefix.is_empty()
            && let Some((_, value)) = list_prefix(&format!("{left}x"))
        {
            prefix = value;
        }
        return Change::insert(text, r, format!("\n{prefix}"));
    }
    let value = if live && hard {
        String::from("  \n")
    } else if live || force {
        String::from("\n\n")
    } else {
        format!("\n{indent}")
    };
    Change::insert(text, r, value)
}
fn indent_lines(text: &str, r: Range<usize>, back: bool, tab: usize, indent: usize) -> Change {
    let lines = lines(text, r.clone());
    let list = list_prefix(
        text[lines.start..lines.end]
            .split('\n')
            .next()
            .unwrap_or_default(),
    )
    .is_some();
    let width = if list { indent } else { tab };
    if r.is_empty() && !back && !list {
        let col = units(&text[lines.start..r.start]) as usize;
        return Change::insert(text, r, " ".repeat(width - col % width));
    }
    let mut buf = String::new();
    let mut diff = 0;
    for (i, line) in text[lines.clone()].split('\n').enumerate() {
        if i != 0 {
            buf.push('\n');
        }
        if back {
            let n = if line.starts_with('\t') {
                1
            } else {
                line.bytes().take_while(|&b| b == b' ').count().min(width)
            };
            if i == 0 {
                diff = -(n as i32);
            }
            buf.push_str(&line[n..]);
        } else {
            buf.push_str(&" ".repeat(width));
            buf.push_str(line);
            if i == 0 {
                diff = width as i32;
            }
        }
    }
    let len = buf.len();
    let mut c = Change::new(text, lines, buf, 0..len);
    if r.is_empty() {
        let n = (units(&text[..r.start]) + diff).max(c.from);
        c.after = (n, n);
    }
    c
}

fn pair(p: &Prefs, c: char) -> Option<char> {
    let v = match c {
        '(' if p.pair => ')',
        '[' if p.pair => ']',
        '{' if p.pair => '}',
        '\'' | '"' if p.pair_quote => c,
        '\u{60}' | '*' | '_' | '~' | '$' if p.pair_md => c,
        _ => return None,
    };
    Some(v)
}
#[repr(C)]
struct TextRange {
    range: [i32; 2],
    ptr: *mut u16,
}
fn adjacent(h: HWND, cp: i32) -> (Option<char>, Option<char>) {
    let mut buf = [0u16; 8];
    let range = TextRange {
        range: [(cp - 1).max(0), cp + 1],
        ptr: buf.as_mut_ptr(),
    };
    send(h, WM_USER + 75, 0, (&range as *const TextRange) as isize);
    let ch = |i: usize| char::from_u32(buf[i] as u32).filter(|c| *c != '\0');
    if cp == 0 {
        (None, ch(0))
    } else {
        (ch(0), ch(1))
    }
}
fn pair_key(h: HWND, prefs: &Prefs, c: char) -> bool {
    let close = pair(prefs, c);
    if close.is_none() && !(prefs.pair && matches!(c, ')' | ']' | '}')) && c != '\u{8}' {
        return false;
    }
    let (a, b) = selection(h);
    if c == '\u{8}' && (a != b || a == 0) {
        return false;
    }
    let (before, after) = adjacent(h, a);
    if c == '\u{8}' {
        if after.is_some() && before.and_then(|v| pair(prefs, v)) == after {
            Change {
                from: a - 1,
                to: a + 1,
                value: String::new(),
                after: (a - 1, a - 1),
            }
            .apply(h);
            return true;
        }
        return false;
    }
    if a == b && after == Some(c) && close.is_none_or(|other| other == c) {
        select(h, a + 1, a + 1);
        return true;
    }
    let Some(end) = close else {
        return false;
    };
    if a == b
        && (after.is_some_and(char::is_alphanumeric)
            || before == Some('\\')
            || close == Some(c) && before.is_some_and(char::is_alphanumeric))
    {
        return false;
    }
    // A lone * or ~ often starts a list/fence. Only wrap an explicit selection.
    if a == b && matches!(c, '*' | '_' | '~') {
        return false;
    }
    let middle = if a == b {
        String::new()
    } else {
        document::lf(&selection_text(h, b - a))
    };
    Change {
        from: a,
        to: b,
        value: format!("{c}{middle}{end}"),
        after: (a + 1, b + 1),
    }
    .apply(h);
    true
}
impl App {
    pub fn assist(&mut self, msg: &MSG) -> bool {
        if !matches!(msg.message, WM_KEYDOWN | WM_CHAR) || down(VK_MENU) {
            return false;
        }
        let Some(t) = self.active() else {
            return false;
        };
        if msg.hwnd != t.active() || t.mode == Mode::Read || composing(msg.hwnd) {
            return false;
        }
        let ctrl = down(VK_CONTROL);
        let back = down(VK_SHIFT);
        if msg.message == WM_CHAR {
            if ctrl || t.mode == Mode::Live {
                return false;
            }
            return char::from_u32(msg.wParam as u32)
                .is_some_and(|ch| pair_key(msg.hwnd, &self.prefs, ch));
        }
        let key = msg.wParam as u16;
        if key != VK_TAB && key != VK_RETURN
            || ctrl && (key == VK_TAB || commands::by_key(&self.prefs, key).is_some())
        {
            return false;
        }
        if key == VK_TAB && self.tab_between_cells(back) {
            return true;
        }
        let t = &mut self.tabs[self.current];
        t.map_live_selection();
        t.flush();
        let sel = selection(t.edit);
        let r = bytes(&t.doc.text, sel);
        if t.mode == Mode::Live
            && key == VK_RETURN
            && t.page
                .runs
                .iter()
                .any(|run| run.cell && sel.0 >= run.source && sel.0 <= run.source + run.len)
        {
            let change = Change::insert(&t.doc.text, r, "<br>".into());
            t.apply_source_change(&change);
            return true;
        }
        let change = if key == VK_TAB {
            indent_lines(&t.doc.text, r, back, self.prefs.tab, self.prefs.indent)
        } else {
            let mut change = enter(
                &t.doc.text,
                r.clone(),
                t.mode == Mode::Live,
                back,
                ctrl,
                self.prefs.indent,
            );
            if self.prefs.loose
                && !back
                && !ctrl
                && change.value.starts_with('\n')
                && !change.value.starts_with("\n\n")
                && let Some((_, prefix)) =
                    list_prefix(&t.doc.text[lines(&t.doc.text, r.clone()).start..r.start])
                && !prefix.trim().is_empty()
                && change.value[1..] == prefix
            {
                change.value.insert(0, '\n');
                change.after.0 += 1;
                change.after.1 += 1;
            }
            change
        };
        t.apply_source_change(&change);
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn apply(s: &str, c: Change) -> String {
        let mut out = s.to_owned();
        out.replace_range(bytes(s, (c.from, c.to)), &c.value);
        out
    }
    #[test]
    fn smart_lines() {
        let newline = |s: &str| apply(s, enter(s, s.len()..s.len(), false, false, false, 2));
        assert_eq!(newline("- [x] 完成🙂"), "- [x] 完成🙂\n- [ ] ");
        assert_eq!(newline("- [ ] "), "");
        assert_eq!(newline("> 01. 嵌套"), "> 01. 嵌套\n> 02. ");
        assert_eq!(newline("> - "), "> ");
        assert_eq!(newline("  > "), "  ");
        assert_eq!(newline("~~~text\n- a"), "~~~text\n- a\n");
        assert_eq!(newline("~~~rust\n  foo {"), "~~~rust\n  foo {\n    ");
        let multiple = "甲\n乙🙂";
        let indented = apply(
            multiple,
            indent_lines(multiple, 0..multiple.len(), false, 4, 2),
        );
        assert_eq!(indented, "    甲\n    乙🙂");
        assert_eq!(
            apply(
                &indented,
                indent_lines(&indented, 0..indented.len(), true, 4, 2)
            ),
            multiple
        );
    }
    #[test]
    fn native_pairs() {
        with_hidden_parent(|parent| {
            let h = rich(parent, true);
            let prefs = Prefs::default();
            set_text(h, "🙂a");
            select(h, 2, 3);
            assert!(pair_key(h, &prefs, '('));
            assert_eq!(raw_text(h), "🙂(a)");
            select(h, 4, 4);
            assert!(pair_key(h, &prefs, ')'));
            assert!(pair_key(h, &prefs, '['));
            assert_eq!(raw_text(h), "🙂(a)[]");
            assert!(pair_key(h, &prefs, '\u{8}'));
            assert_eq!(raw_text(h), "🙂(a)");
        });
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;
    #[test]
    fn live_edit_continuations() {
        with_hidden_parent(|parent| {
            for (initial, expected) in [
                ("# 标题", "# 标题\n\n甲"),
                ("- 第一项", "- 第一项\n- 甲"),
                ("- [x] 完成", "- [x] 完成\n- [ ] 甲"),
                ("3. 标题", "3. 标题\n4. 甲"),
                ("正文", "正文\n\n甲"),
            ] {
                let mut doc = document::Doc::untitled(false);
                doc.text = initial.into();
                let mut t = Tab::create(parent, doc, Mode::Live);
                t.layout(
                    RECT {
                        left: 0,
                        top: 0,
                        right: 1024,
                        bottom: 760,
                    },
                    96,
                    100,
                    false,
                );
                let c = enter(initial, initial.len()..initial.len(), true, false, false, 2);
                t.apply_source_change(&c);
                let cursor = selection(t.view);
                let view = raw_text(t.view);
                let runs = t.page.runs.clone();
                send(t.view, EM_REPLACESEL, 1, wide("甲").as_ptr() as isize);
                t.flush();
                assert_eq!(
                    t.doc.text,
                    expected,
                    "before={initial:?} {view:?} sel={cursor:?} {runs:?} after={:?}",
                    raw_text(t.view)
                );
            }
        });
    }
}
