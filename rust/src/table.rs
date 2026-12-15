//! Table transformations work on the original Markdown. Preserve escaped
//! pipes and inline markup; submit one replacement to the native undo buffer.
use super::*;
use editing::{Change, byte_index};
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::ops::Range;

const MAX_COLS: usize = 128;
const MAX_ROWS: usize = 10_000;

#[derive(Debug)]
pub struct Table {
    span: Range<usize>,
    rows: Vec<Vec<String>>,
    row: usize,
    col: usize,
    anchors: Vec<Vec<usize>>,
    indent: String,
}
fn display_cell(markdown: &str) -> String {
    let mut value = String::new();
    // Parse a real table cell so markers like "#", "-" and escaped pipes
    // retain their in-cell semantics instead of becoming block delimiters.
    let md = format!("| {markdown} |\n| --- |\n");
    let mut inside = false;
    for event in Parser::new_ext(&md, markdown::options(&Default::default())) {
        match event {
            Event::Start(Tag::TableCell) => inside = true,
            Event::End(pulldown_cmark::TagEnd::TableCell) => break,
            _ if !inside => (),
            Event::Text(s) | Event::Code(s) | Event::InlineMath(s) | Event::DisplayMath(s) => {
                value.push_str(&s)
            }
            Event::SoftBreak | Event::HardBreak => value.push(' '),
            Event::InlineHtml(s) if s.to_ascii_lowercase().starts_with("<br") => value.push(' '),
            Event::FootnoteReference(s) => value.push_str(&s),
            _ => (),
        }
    }
    value.trim().replace(['\t', '\r', '\n'], " ")
}
fn segments(line: &str) -> Vec<Range<usize>> {
    let mut parts = vec![];
    let mut begin = 0;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        if c == '|' && !escaped {
            if begin != 0 || !line[begin..i].trim().is_empty() {
                parts.push(begin..i);
            }
            begin = i + 1;
        }
        escaped = c == '\\' && !escaped;
    }
    if begin == 0 || !line[begin..].trim().is_empty() {
        parts.push(begin..line.len());
    }
    parts
}
impl Table {
    pub fn at(text: &str, cp: i32) -> Option<Self> {
        let pos = byte_index(text, cp);
        let line = editing::lines(text, pos..pos);
        if !text[line].contains('|') {
            return None;
        }
        let span = Parser::new_ext(
            text,
            Options::ENABLE_TABLES | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS,
        )
        .into_offset_iter()
        .find_map(|(ev, r)| {
            (matches!(ev, Event::Start(Tag::Table(_))) && r.start <= pos && r.end >= pos)
                .then_some(r)
        })?;
        let raw = text[span.clone()].trim_end_matches('\n');
        let range = span.start..span.start + raw.len();
        let mut rows = vec![];
        let mut anchors = vec![];
        let mut start = range.start;
        let (mut row, mut col) = (0, 0);
        let indent = &text[editing::lines(text, start..start).start..start];
        if !indent.trim().is_empty() {
            return None;
        }
        let mut max = 0;
        for (i, line) in raw.split('\n').enumerate() {
            let parts = segments(line);
            if (start..=start + line.len()).contains(&pos) {
                row = i;
                col = parts
                    .iter()
                    .position(|c| pos <= start + c.end)
                    .unwrap_or(parts.len().saturating_sub(1));
            }
            max = max.max(parts.len());
            anchors.push(
                parts
                    .iter()
                    .map(|r| {
                        let s = &line[r.clone()];
                        start + r.start + s.len() - s.trim_start().len()
                    })
                    .collect::<Vec<_>>(),
            );
            rows.push(
                parts
                    .into_iter()
                    .map(|r| line[r].trim().to_owned())
                    .collect::<Vec<_>>(),
            );
            start += line.len() + 1;
        }
        if rows.len() < 2
            || max == 0
            || max > MAX_COLS
            || rows[0].len() != max
            || rows[1].len() != max
        {
            return None;
        }
        for r in &mut rows {
            r.resize(max, String::new());
        }
        Some(Self {
            span: range,
            rows,
            row,
            col,
            anchors,
            indent: indent.to_owned(),
        })
    }
    fn serialized(&self, text: &str) -> Change {
        let mut out = String::new();
        let mut selection = 0..0;
        for (i, cells) in self.rows.iter().enumerate() {
            if i > 0 {
                out.push('\n');
                out.push_str(&self.indent);
            }
            out.push('|');
            for (j, cell) in cells.iter().enumerate() {
                out.push(' ');
                if i == self.row && j == self.col {
                    selection = out.len()..out.len() + cell.len();
                }
                out.push_str(cell);
                out.push_str(" |");
            }
        }
        Change::new(text, self.span.clone(), out, selection)
    }
    fn transform(mut self, text: &str, op: usize) -> Option<Change> {
        let cols = self.rows[0].len();
        if self.row == 1 {
            self.row = 0;
        }
        match op {
            1 | 2 => {
                self.row = (self.row + usize::from(op == 2)).max(2);
                self.rows.insert(self.row, vec![String::new(); cols]);
            }
            3 if self.row >= 2 => {
                self.rows.remove(self.row);
                self.row = self.row.min(self.rows.len() - 1);
                if self.row == 1 {
                    self.row = 0;
                }
            }
            4 | 5 if cols < MAX_COLS => {
                self.col += usize::from(op == 5);
                for (i, row) in self.rows.iter_mut().enumerate() {
                    row.insert(self.col, if i == 1 { "---".into() } else { String::new() });
                }
            }
            6 if cols > 1 => {
                for row in &mut self.rows {
                    row.remove(self.col);
                }
                self.col = self.col.min(cols - 2);
            }
            7..=9 => self.rows[1][self.col] = [":---", ":---:", "---:"][op - 7].to_owned(),
            10 => {}
            19 if self.row >= 2 => {
                self.rows.insert(self.row + 1, self.rows[self.row].clone());
                self.row += 1;
            }
            20 if cols < MAX_COLS => {
                for row in &mut self.rows {
                    row.insert(self.col + 1, row[self.col].clone());
                }
                self.col += 1;
            }
            21 => self.rows[self.row][self.col].clear(),
            15 | 16 if self.row >= 2 => {
                let to = if op == 15 { self.row - 1 } else { self.row + 1 };
                if to < 2 || to >= self.rows.len() {
                    return None;
                }
                self.rows.swap(self.row, to);
                self.row = to;
            }
            17 | 18 => {
                let to = if op == 17 {
                    self.col.checked_sub(1)?
                } else {
                    self.col + 1
                };
                if to >= cols {
                    return None;
                }
                // Include the alignment row so numeric columns keep their alignment.
                for row in &mut self.rows {
                    row.swap(self.col, to);
                }
                self.col = to;
            }
            _ => return None,
        }
        Some(self.serialized(text))
    }
    // The delimiter row is metadata, never a destination, including pastes
    // starting on the header. Expand the rectangle before changing any cells.
    fn fill(mut self, text: &str, grid: Vec<Vec<String>>) -> Option<Change> {
        if self.row == 1 {
            return None;
        }
        let first = self.row.saturating_sub(1);
        let height = first + grid.len();
        let columns = grid.first()?.len();
        if columns == 0 || grid.iter().any(|r| r.len() != columns) {
            return None;
        }
        let width = self.col + columns;
        if height > MAX_ROWS || width > MAX_COLS || self.rows.len() > MAX_ROWS + 1 {
            return None;
        }
        let cols = width.max(self.rows[0].len());
        for (i, row) in self.rows.iter_mut().enumerate() {
            row.resize_with(cols, || if i == 1 { "---".into() } else { String::new() });
        }
        if height + 1 > self.rows.len() {
            self.rows
                .resize_with(height + 1, || vec![String::new(); cols]);
        }
        for (i, row) in grid.into_iter().enumerate() {
            let index = first + i;
            let dest = &mut self.rows[index + usize::from(index > 0)];
            for (j, cell) in row.into_iter().enumerate() {
                dest[self.col + j] = cell;
            }
        }
        Some(self.serialized(text))
    }
    pub fn menu(&self, hwnd: HWND, p: POINT, en: bool, read: bool) -> usize {
        let tr = |cn, en_label| if en { en_label } else { cn };
        let copy_cell = (14, tr("复制单元格内容", "Copy cell value"), self.row != 1);
        let copy_table = (11, tr("复制整表到 Excel", "Copy table for Excel"), true);
        if read {
            return workspace::context(
                hwnd,
                p,
                &[
                    copy_cell,
                    copy_table,
                    (12, tr("复制选中文字", "Copy selection"), true),
                ],
            );
        }
        let moves = [
            (15, tr("上移一行", "Move row up"), self.row > 2),
            (
                16,
                tr("下移一行", "Move row down"),
                self.row >= 2 && self.row + 1 < self.rows.len(),
            ),
            (0, "", false),
            (
                19,
                tr("向下复制当前行", "Duplicate row below"),
                self.row > 1,
            ),
            (0, "", false),
            (17, tr("左移一列", "Move column left"), self.col > 0),
            (
                18,
                tr("右移一列", "Move column right"),
                self.col + 1 < self.rows[0].len(),
            ),
            (
                20,
                tr("向右复制当前列", "Duplicate column right"),
                self.rows[0].len() < MAX_COLS,
            ),
        ];
        workspace::context_with_submenu(
            hwnd,
            p,
            &[
                (1, tr("在上方插入行", "Insert row above"), self.row > 1),
                (2, tr("在下方插入行", "Insert row below"), true),
                (3, tr("删除所在行", "Delete row"), self.row > 1),
                (0, "", false),
                (
                    4,
                    tr("在左边插入列", "Insert column left"),
                    self.rows[0].len() < MAX_COLS,
                ),
                (
                    5,
                    tr("在右边插入列", "Insert column right"),
                    self.rows[0].len() < MAX_COLS,
                ),
                (6, tr("删除所在列", "Delete column"), self.rows[0].len() > 1),
                (
                    usize::MAX,
                    tr("移动或复制行列", "Move or duplicate"),
                    moves.iter().any(|item| item.2),
                ),
                (0, "", false),
                (7, tr("左对齐", "Align left"), true),
                (8, tr("居中", "Center"), true),
                (9, tr("右对齐", "Align right"), true),
                (0, "", false),
                (10, tr("整理表格", "Format table"), true),
                copy_cell,
                copy_table,
                (12, tr("复制", "Copy"), true),
                (13, tr("粘贴", "Paste"), true),
                (
                    22,
                    tr("从此格粘贴数据区域", "Paste range here"),
                    self.row != 1,
                ),
                (21, tr("清空单元格", "Clear cell"), self.row != 1),
            ],
            &moves,
        )
    }
    fn tsv(&self) -> String {
        self.rows
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != 1)
            .map(|(_, r)| {
                r.iter()
                    .map(|c| {
                        let value = display_cell(c);
                        if value.contains('"') {
                            format!("\"{}\"", value.replace('"', "\"\""))
                        } else {
                            value
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn cell(mut self, text: &str, back: bool) -> Option<Result<(i32, i32), Change>> {
        let cols = self.rows[0].len();
        if back {
            if self.col == 0 {
                if self.row == 0 {
                    return None;
                }
                self.row = if self.row == 2 { 0 } else { self.row - 1 };
                self.col = cols - 1;
            } else {
                self.col -= 1;
            }
        } else if self.col + 1 < cols {
            self.col += 1;
        } else {
            self.col = 0;
            if self.row == self.rows.len() - 1 || self.rows.len() == 2 {
                return Some(Err(self.transform(text, 2)?));
            }
            self.row = if self.row == 0 { 2 } else { self.row + 1 };
        }
        let Some(&anchor) = self.anchors.get(self.row)?.get(self.col) else {
            // A short Markdown row has implicit empty cells. Materialize one
            // instead of falling through to the ordinary indent command.
            return Some(Err(self.serialized(text)));
        };
        let start = editing::units(&text[..anchor]);
        Some(Ok((
            start,
            start + editing::units(&self.rows[self.row][self.col]),
        )))
    }
}
// Excel doubles quotes and encloses cells containing tabs or line breaks
// in quotes. Keep the final empty field, but ignore one record terminator.
fn clipboard_grid(input: &str) -> Option<Vec<Vec<String>>> {
    let mut chars = input.chars().peekable();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row = Vec::new();
    loop {
        let mut cell = String::new();
        if chars.next_if_eq(&'"').is_some() {
            loop {
                match chars.next()? {
                    '"' if chars.next_if_eq(&'"').is_some() => cell.push('"'),
                    '"' => break,
                    c => cell.push(c),
                }
            }
        } else {
            while let Some(c) = chars.next_if(|c| !matches!(*c, '\t' | '\r' | '\n')) {
                cell.push(c);
            }
        }
        if row.len() >= MAX_COLS || rows.len() >= MAX_ROWS {
            return None;
        }
        row.push(
            cell.trim_matches(' ')
                .replace('\\', "\\\\")
                .replace('|', "\\|")
                .replace("\r\n", "\n")
                .replace(['\r', '\n'], "<br>")
                .replace('\t', "&#9;"),
        );
        match chars.next() {
            Some('\t') => continue,
            Some('\r') => {
                chars.next_if_eq(&'\n');
            }
            Some('\n') | None => (),
            _ => return None,
        }
        if rows.first().is_some_and(|head| head.len() != row.len()) {
            return None;
        }
        rows.push(std::mem::take(&mut row));
        if chars.peek().is_none() {
            return Some(rows);
        }
    }
}
pub fn from_tsv(input: &str) -> Option<String> {
    let mut rows = clipboard_grid(input)?;
    if rows.len() < 2 || rows[0].len() < 2 {
        return None;
    }
    rows.insert(1, vec!["---".to_owned(); rows[0].len()]);
    Some(
        rows.into_iter()
            .map(|r| format!("| {} |", r.join(" | ")))
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
impl App {
    // Normal paste only recognizes tabular data within a single cell. The
    // explicit menu action also accepts a single column of plain lines.
    pub(super) fn paste_table_range(&mut self, target: Option<Table>) -> bool {
        let hwnd = self.hwnd;
        let explicit = target.is_some();
        let Some(t) = self.tab() else { return false };
        if t.mode == Mode::Read {
            return false;
        }
        let table = if let Some(table) = target {
            table
        } else {
            t.flush();
            let cp = if t.mode == Mode::Live {
                if t.live.pending.is_some() {
                    t.render();
                }
                let (a, b) = selection(t.view);
                let Some(&(_, _, src)) = t
                    .page
                    .cells
                    .iter()
                    .find(|&&(start, end, _)| start <= a && b <= end)
                else {
                    return false;
                };
                src
            } else {
                let sel = selection(t.edit);
                let r = editing::bytes(&t.doc.text, sel);
                let line = editing::lines(&t.doc.text, r.start..r.start);
                if r.end > line.end
                    || !t.doc.text[line.clone()].contains('|')
                    || !segments(&t.doc.text[line.clone()])
                        .iter()
                        .any(|c| line.start + c.start <= r.start && r.end <= line.start + c.end)
                {
                    return false;
                }
                sel.0
            };
            let Some(table) = Table::at(&t.doc.text, cp) else {
                return false;
            };
            table
        };
        let input = operations::clipboard(hwnd).unwrap_or_default();
        if !explicit && !input.contains('\t') {
            return false;
        }
        if !input.is_empty()
            && let Some(grid) = clipboard_grid(&input)
            && let Some(c) = table.fill(&t.doc.text, grid)
        {
            t.apply_source_change(&c);
            self.title();
            self.redraw();
        } else {
            self.notify(self.prefs.tr(
                "无法粘贴，请检查数据是否等宽、未超限，且起点不是分隔行。",
                "Check the range dimensions and start outside the delimiter row.",
            ));
        }
        true
    }
    pub fn table_context(&mut self, cp: i32, p: POINT, view: bool) -> bool {
        let (hwnd, en) = (self.hwnd, self.prefs.english);
        let Some(t) = self.tab() else {
            return false;
        };
        let read = t.mode == Mode::Read;
        if view && (t.pending_input() || t.stale_preview()) {
            return false;
        }
        t.flush();
        let source = if view {
            let i = t.page.cells.partition_point(|&(_, end, _)| end < cp);
            let Some(&(start, _, src)) = t.page.cells.get(i) else {
                return false;
            };
            if cp < start {
                return false;
            }
            src
        } else {
            cp
        };
        let Some(table) = Table::at(&t.doc.text, source) else {
            return false;
        };
        match table.menu(hwnd, p, en, read) {
            op @ (11 | 14) => {
                let value = if op == 11 {
                    table.tsv()
                } else {
                    display_cell(&table.rows[table.row][table.col])
                };
                let message = if !operations::copy_text(hwnd, &value) {
                    self.prefs.tr("复制失败", "Copy failed")
                } else if op == 11 {
                    self.prefs.tr(
                        "已复制整张表，可粘贴到 Excel",
                        "Table copied. Paste into Excel.",
                    )
                } else {
                    self.prefs.tr("已复制单元格内容", "Cell copied")
                };
                self.notify(message);
            }
            12 => self.command("edit:copy"),
            _ if read => (),
            13 => self.command("edit:paste"),
            22 => {
                self.paste_table_range(Some(table));
            }
            op => {
                if let Some(change) = table.transform(&t.doc.text, op) {
                    t.apply_source_change(&change);
                }
            }
        }
        true
    }
    pub fn tab_between_cells(&mut self, back: bool) -> bool {
        let Some(t) = self.tab() else {
            return false;
        };
        t.map_live_selection();
        t.flush();
        let sel = selection(t.edit);
        let Some(result) = Table::at(&t.doc.text, sel.0).and_then(|t1| t1.cell(&t.doc.text, back))
        else {
            return false;
        };
        match result {
            Ok((a, b)) => {
                select(t.edit, a, b);
                if t.mode == Mode::Live {
                    let (s, e) = t.page.view_range((a, b));
                    select(t.view, s, e);
                }
                send(t.active(), EM_SCROLLCARET, 0, 0);
            }
            Err(change) => t.apply_source_change(&change),
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pasted_range_extends_header_and_body_in_one_edit() {
        let md = "前🙂\n\n| A | B |\n| --- | ---: |\n| 原 | 旧 |\n\n尾";
        let cp = editing::units(&md[..md.find('B').unwrap()]);
        let data = "\"多\r\n行\"\t\"x\"\"y\"\r\n中🙂\tA|B\r\n3\t\r\n";
        let grid = clipboard_grid(data).unwrap();
        let c = Table::at(md, cp).unwrap().fill(md, grid).unwrap();
        let mut out = md.to_owned();
        out.replace_range(editing::bytes(md, (c.from, c.to)), &c.value);
        assert_eq!(
            out,
            "前🙂\n\n| A | 多<br>行 | x\"y |\n| --- | ---: | --- |\n| 原 | 中🙂 | A\\|B |\n|  | 3 |  |\n\n尾"
        );
        assert_eq!(&out[editing::bytes(&out, c.after)], "多<br>行");
        assert_eq!(
            clipboard_grid("\"a\tb\"\t\\|").unwrap()[0],
            ["a&#9;b", "\\\\\\|"]
        );
        assert!(clipboard_grid("\"broken\tb").is_none());
        assert!(clipboard_grid("a\tb\nc").is_none());
        assert!(
            Table::at(md, cp)
                .unwrap()
                .fill(md, vec![vec![String::new(); MAX_COLS]])
                .is_none()
        );
    }
    #[test]
    fn single_column_fill_and_excel_quotes() {
        let md = "| A | B |\n| :--- | ---: |\n| 1 | 旧 |\n| 2 | 原 |";
        let cp = editing::units(&md[..md.find('旧').unwrap()]);
        let data = clipboard_grid("\"\"\"是\"\"\"\n否\n").unwrap();
        let c = Table::at(md, cp).unwrap().fill(md, data).unwrap();
        assert_eq!(
            c.value,
            "| A | B |\n| :--- | ---: |\n| 1 | \"是\" |\n| 2 | 否 |"
        );
        let copied = Table::at(&c.value, cp).unwrap().tsv();
        assert_eq!(clipboard_grid(&copied).unwrap()[1][1], "\"是\"");
        assert!(from_tsv("一\n二").is_none());
        let bar = editing::units(&md[..md.find(":---").unwrap()]);
        assert!(
            Table::at(md, bar)
                .unwrap()
                .fill(md, clipboard_grid("x").unwrap())
                .is_none()
        );
    }
    #[test]
    fn duplicate_preserves_markdown_and_clear_keeps_shape() {
        let md = "| A | B |\n| --- | ---: |\n| 甲 | **乙** |";
        let cp = editing::units(&md[..md.find('乙').unwrap()]);
        let change = |op| Table::at(md, cp).unwrap().transform(md, op).unwrap();
        assert_eq!(change(19).value, format!("{md}\n| 甲 | **乙** |"));
        assert_eq!(
            change(20).value,
            "| A | B | B |\n| --- | ---: | ---: |\n| 甲 | **乙** | **乙** |"
        );
        assert_eq!(change(21).value, "| A | B |\n| --- | ---: |\n| 甲 |  |");
    }
    #[test]
    fn moves_preserve_alignment_and_select_the_same_cell() {
        let md = "开始\n\n| 名称 | 数值 |\n| :--- | ---: |\n| 中🙂 | 22 |\n| x\\|y | 33 |\n\n尾";
        let apply = |src: &str, needle: &str, op| {
            let cp = editing::units(&src[..src.find(needle).unwrap()]);
            let c = Table::at(src, cp)?.transform(src, op)?;
            let mut result = src.to_owned();
            result.replace_range(editing::bytes(src, (c.from, c.to)), &c.value);
            assert_eq!(&result[editing::bytes(&result, c.after)], needle);
            Some(result)
        };
        for (cell, op) in [
            ("名称", 16),
            ("数值", 15),
            ("中🙂", 15),
            ("33", 16),
            ("中🙂", 17),
            ("33", 18),
        ] {
            assert!(apply(md, cell, op).is_none());
        }
        let swapped = apply(md, "中🙂", 16).unwrap();
        assert!(swapped.contains("| x\\|y | 33 |\n| 中🙂 | 22 |"));
        assert_eq!(apply(&swapped, "中🙂", 15).unwrap(), md);
        let moved = apply(md, "x\\|y", 18).unwrap();
        assert!(moved.contains("| 数值 | 名称 |\n| ---: | :--- |\n| 22 | 中🙂 |\n| 33 | x\\|y |"));
        assert_eq!(apply(&moved, "x\\|y", 17).unwrap(), md);
    }
    #[test]
    fn columns_and_rows_with_escapes() {
        let md = "正文\n\n| a | b |\n| --- | :---: |\n| 中🙂 | x\\|y |\n\n尾";
        let cp = editing::units(&md[..md.find("x\\|").unwrap()]);
        let table = Table::at(md, cp).unwrap();
        assert_eq!((table.row, table.col), (2, 1));
        assert_eq!(table.tsv(), "a\tb\n中🙂\tx|y");
        let c = table.transform(md, 4).unwrap();
        let mut text = md.to_owned();
        text.replace_range(editing::bytes(md, (c.from, c.to)), &c.value);
        assert_eq!(
            text,
            "正文\n\n| a |  | b |\n| --- | --- | :---: |\n| 中🙂 |  | x\\|y |\n\n尾"
        );
        assert!(Table::at(md, cp).unwrap().cell(md, false).unwrap().is_err());
        assert_eq!(
            from_tsv("城市\t数据\nA\t1|2").unwrap(),
            "| 城市 | 数据 |\n| --- | --- |\n| A | 1\\|2 |"
        );
        assert!(from_tsv("a\tb\nc").is_none());
        assert_eq!(
            display_cell("**加粗** [资料](doc.md)<br>示例"),
            "加粗 资料 示例"
        );
        assert_eq!(display_cell("`code` &amp; x\\|y"), "code & x|y");
        assert_eq!(display_cell(""), "");
        let parsed = markdown::render(md, None, false, 6200);
        for (idx, (_, _, src)) in parsed.cells.iter().enumerate() {
            let t = Table::at(md, *src).unwrap();
            assert_eq!(t.col, idx % 2);
            assert_eq!(t.row, if idx < 2 { 0 } else { 2 });
        }
    }
}
