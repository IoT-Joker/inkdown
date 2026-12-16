use super::*;
use workspace::{Pane, Task, context, display, show_in_folder};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropSite {
    Tab(usize, bool),
    Sibling(usize, bool),
    Inside(usize),
    Root,
}

pub struct Drag {
    origin: POINT,
    hit: Action,
    pub active: bool,
    file: Option<PathBuf>,
    tab: Option<HWND>,
    pub mark: Option<DropSite>,
}
impl App {
    pub fn hit_action(&self, x: i32, y: i32) -> Option<Action> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.left <= x && x < r.right && r.top <= y && y < r.bottom)
            .map(|v| v.1)
    }
    pub fn press(&mut self, x: i32, y: i32) {
        let Some(hit) = self.hit_action(x, y) else {
            return;
        };
        let (file, tab) = match hit {
            Action::Tab(i) => (None, self.tabs.get(i).map(|t| t.edit)),
            Action::Browse(Task::Entry(i)) if self.browser.pane == Pane::Files => {
                (self.browser.entries.get(i).map(|e| e.path.clone()), None)
            }
            _ => return,
        };
        self.drag = Some(Drag {
            origin: POINT { x, y },
            hit,
            active: false,
            file,
            tab,
            mark: None,
        });
        unsafe {
            SetCapture(self.hwnd);
        }
    }
    fn drag_valid(&self, d: &Drag) -> bool {
        match d.hit {
            Action::Tab(i) => d.tab.is_some() && self.tabs.get(i).map(|t| t.edit) == d.tab,
            Action::Browse(Task::Entry(i)) => {
                self.browser.pane == Pane::Files
                    && d.file.is_some()
                    && self.browser.entries.get(i).map(|e| &e.path) == d.file.as_ref()
            }
            _ => false,
        }
    }
    pub fn drop_site(&self, src: Action, x: i32, y: i32) -> Option<DropSite> {
        let target = self.hit_action(x, y);
        let bounds = |a| self.hits.iter().find(|(_, hit)| *hit == a).map(|(r, _)| *r);
        match (src, target) {
            (Action::Tab(i), Some(Action::Tab(j) | Action::Close(j)))
                if i != j && j < self.tabs.len() =>
            {
                let r = bounds(Action::Tab(j))?;
                Some(DropSite::Tab(j, x >= (r.left + r.right) / 2))
            }
            (Action::Browse(Task::Entry(i)), target) if self.browser.pane == Pane::Files => {
                let from = &self.browser.entries.get(i)?.path;
                if let Some(Action::Browse(Task::Entry(j))) = target {
                    let entry = self.browser.entries.get(j)?;
                    if i == j || entry.path.starts_with(from) {
                        return None;
                    }
                    let r = bounds(Action::Browse(Task::Entry(j)))?;
                    let center = entry.folder && y >= r.top + self.s(7) && y < r.bottom - self.s(7);
                    if center {
                        return (from.parent() != Some(&entry.path)).then_some(DropSite::Inside(j));
                    }
                    if self.browser.query().trim().is_empty()
                        && from.parent() == entry.path.parent()
                    {
                        return Some(DropSite::Sibling(j, y >= (r.top + r.bottom) / 2));
                    }
                } else if target.is_none()
                    && x >= self.s(39)
                    && x < self.area().left - self.s(73)
                    && y >= self.s(ui::TREE_TOOLS)
                    && y < self.s(ui::TREE_TOOLS + 29)
                    && from.parent() != self.browser.root.as_deref()
                {
                    return Some(DropSite::Root);
                }
                None
            }
            _ => None,
        }
    }
    pub fn move_drag(&mut self, x: i32, y: i32) -> bool {
        let Some(d) = &self.drag else {
            return false;
        };
        if !d.active && (x - d.origin.x).abs().max((y - d.origin.y).abs()) < self.s(6).max(4) {
            return false;
        }
        let site = if self.drag_valid(d) {
            self.drop_site(d.hit, x, y)
        } else {
            None
        };
        let tab = matches!(d.hit, Action::Tab(_));
        let icon = if tab {
            IDC_SIZEALL
        } else if site.is_some() {
            IDC_HAND
        } else {
            IDC_NO
        };
        unsafe {
            SetCursor(LoadCursorW(null_mut(), icon));
        }
        if let Some(d) = &mut self.drag
            && (!d.active || d.mark != site)
        {
            d.active = true;
            d.mark = site;
            self.hover = None;
            self.redraw();
        }
        true
    }
    pub fn end_drag(&mut self, x: i32, y: i32) -> bool {
        let Some(d) = self.drag.take() else {
            return false;
        };
        unsafe {
            ReleaseCapture();
        }
        if d.active {
            self.redraw();
        }
        if !self.drag_valid(&d) {
            return true;
        }
        if !d.active {
            return self.hit_action(x, y) != Some(d.hit);
        }
        let target = self.drop_site(d.hit, x, y);
        match d.hit {
            Action::Tab(i) => {
                let mut p = POINT { x, y };
                let mut r = RECT::default();
                unsafe {
                    ClientToScreen(self.hwnd, &mut p);
                    GetWindowRect(self.hwnd, &mut r);
                }
                if p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom {
                    self.detach(i);
                } else if let Some(DropSite::Tab(j, after)) = target {
                    let h = self.tabs[self.current].edit;
                    let slot = j - usize::from(i < j) + usize::from(after);
                    let tab = self.tabs.remove(i);
                    self.tabs.insert(slot, tab);
                    self.queue_preferences();
                    self.current = self
                        .tabs
                        .iter()
                        .position(|t| t.edit == h)
                        .unwrap_or_default();
                }
            }
            Action::Browse(Task::Entry(i)) => {
                if let Some(DropSite::Sibling(j, after)) = target {
                    self.browser.reorder(i, j, after);
                    return true;
                }
                let folder = match target {
                    Some(DropSite::Inside(j)) => {
                        self.browser.entries.get(j).map(|e| e.path.clone())
                    }
                    Some(DropSite::Root) => self.browser.root.clone(),
                    _ => None,
                };
                if let (Some(folder), Some(from)) = (folder, d.file)
                    && let Some(name) = from.file_name()
                {
                    let dest = folder.join(name);
                    let question = if self.prefs.english {
                        format!(
                            "Move “{}” into “{}”?",
                            name.to_string_lossy(),
                            display(&folder)
                        )
                    } else {
                        format!(
                            "将「{}」移到「{}」？",
                            name.to_string_lossy(),
                            display(&folder)
                        )
                    };
                    if alert(
                        self.hwnd,
                        &question,
                        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                    ) == IDYES
                    {
                        match self.move_entry(&from, &dest) {
                            Ok(()) => {
                                self.browser.opened.insert(folder);
                                self.browser.refresh(false);
                            }
                            Err(err) => {
                                alert(self.hwnd, &err.to_string(), MB_ICONERROR);
                            }
                        }
                    }
                }
            }
            _ => (),
        }
        true
    }
    pub fn context_action(&mut self, x: i32, y: i32) {
        let mut p = POINT { x, y };
        unsafe {
            ClientToScreen(self.hwnd, &mut p);
        }
        match self.hit_action(x, y) {
            Some(Action::Tab(i) | Action::Close(i)) => self.tab_menu(i, p),
            Some(Action::Browse(Task::Entry(i))) => self.tree_menu(i, p),
            Some(Action::Goto(i)) => {
                if let Some(t) = self.active()
                    && let Some(h) = t.page.outline.get(i)
                {
                    let id = context(
                        self.hwnd,
                        p,
                        &[
                            (1, "复制标题", true),
                            (2, "复制章节链接", true),
                            (3, "复制章节 Markdown", true),
                        ],
                    );
                    let content = match id {
                        1 => h.title.clone(),
                        2 => format!("[{}](#{})", h.title, h.anchor),
                        3 => {
                            let start = editing::byte_index(&t.doc.text, h.source);
                            let end = t.page.outline[i + 1..]
                                .iter()
                                .find(|n| n.level <= h.level)
                                .map_or(t.doc.text.len(), |n| {
                                    editing::byte_index(&t.doc.text, n.source)
                                });
                            t.doc.text.get(start..end).unwrap_or_default().to_owned()
                        }
                        _ => return,
                    };
                    operations::copy_text(self.hwnd, &content);
                }
            }
            _ if x < self.area().left
                && y >= self.s(ui::HEADER)
                && self.browser.pane == Pane::Files
                && self.browser.root.is_some() =>
            {
                let id = context(
                    self.hwnd,
                    p,
                    &[
                        (1, "新建 Markdown 文档", true),
                        (2, "新建文件夹", true),
                        (4, "在资源管理器中显示", true),
                        (7, "刷新", true),
                        (8, "关闭文件夹", true),
                    ],
                );
                if id == 8 {
                    self.browser.root = None;
                    self.browser.opened.clear();
                    self.show_pane(Pane::Files);
                } else if id == 7 {
                    self.browser.refresh(false);
                } else if id != 0
                    && let Some(path) = self.browser.root.clone()
                {
                    self.tree_op(id, &path);
                }
            }
            _ => (),
        }
    }
    fn tab_menu(&mut self, i: usize, p: POINT) {
        let Some(tab) = self.tabs.get(i) else {
            return;
        };
        let path = tab.doc.path.clone();
        let tr = |cn, en| self.prefs.tr(cn, en);
        let id = context(
            self.hwnd,
            p,
            &[
                (1, tr("在新窗口打开", "Open in new window"), true),
                (0, "", false),
                (3, tr("复制文件路径", "Copy path"), path.is_some()),
                (
                    4,
                    tr("在资源管理器中显示", "Show in Explorer"),
                    path.is_some(),
                ),
                (0, "", false),
                (5, tr("关闭标签页", "Close tab"), true),
                (6, tr("关闭其他标签页", "Close others"), self.tabs.len() > 1),
                (
                    7,
                    tr("关闭右侧标签页", "Close to the right"),
                    self.tabs.len() > i + 1,
                ),
                (8, tr("关闭全部", "Close all"), true),
                (
                    9,
                    tr("重新打开关闭的标签页", "Reopen closed tab"),
                    !self.closed.is_empty(),
                ),
            ],
        );
        match id {
            1 => self.detach(i),
            3 => {
                if let Some(p) = path {
                    operations::copy_text(self.hwnd, &display(&p));
                }
            }
            4 => {
                if let Some(p) = path {
                    show_in_folder(&p);
                }
            }
            5 => self.close(i),
            6..=8 => {
                let selected = self.tabs[i].edit;
                for j in (0..self.tabs.len()).rev() {
                    if (id == 6 && j == i) || (id == 7 && j <= i) {
                        continue;
                    }
                    let n = self.tabs.len();
                    self.close(j);
                    if n == self.tabs.len() {
                        break;
                    }
                }
                if id != 8
                    && let Some(idx) = self.tabs.iter().position(|t| t.edit == selected)
                {
                    self.activate(idx);
                }
            }
            9 => self.command("file:reopenClosed"),
            _ => (),
        }
    }
    pub fn text_context(&mut self, h: HWND, p: POINT) -> bool {
        let Some(t) = self.active() else {
            return false;
        };
        let view = t.is_view(h);
        if !view && t.edit != h {
            return false;
        }
        let cp = hit(h, p);
        let (a, b) = selection(h);
        if a == b || cp < a || cp > b {
            select(h, cp, cp);
        }
        focus(h);
        let span = if view && !t.pending_input() {
            t.page.object(cp)
        } else {
            None
        };
        let editable = t.mode != Mode::Read;
        let tr = |cn, en| self.prefs.tr(cn, en);
        if view && let Some((_, _, link)) = t.page.link_at(cp) {
            let link = link.clone();
            let local = navigation::link_location(t.doc.path.as_deref(), &link);
            let mut items = vec![(1, tr("打开链接", "Open link"), true)];
            if local.is_some() {
                items.push((5, tr("在资源管理器中显示", "Show in Explorer"), true));
            }
            items.extend([
                (2, tr("复制链接地址", "Copy address"), true),
                (3, tr("复制选中文字", "Copy text"), b > a),
                (4, tr("编辑链接…", "Edit link…"), editable && span.is_some()),
            ]);
            match context(self.hwnd, p, &items) {
                1 => self.follow(&link),
                2 => {
                    operations::copy_text(self.hwnd, &link);
                }
                3 => {
                    send(h, WM_COPY, 0, 0);
                }
                4 => self.edit_element(span),
                5 => {
                    if let Some(path) = local
                        && !show_in_folder(&path)
                    {
                        self.notify(tr(
                            "无法在资源管理器中显示该文件。",
                            "Could not show this file in Explorer.",
                        ));
                    }
                }
                _ => (),
            }
            return true;
        }
        if let Some(object) = &span
            && matches!(
                object.kind,
                elements::Element::Image | elements::Element::Formula | elements::Element::Code
            )
            && !t
                .page
                .code_blocks
                .iter()
                .any(|(a, b, _)| cp >= *a && cp < *b)
        {
            match context(
                self.hwnd,
                p,
                &[
                    (1, tr("编辑内容…", "Edit…"), editable),
                    (2, tr("复制 Markdown", "Copy Markdown"), true),
                    (3, tr("在源码中定位", "Show source"), true),
                ],
            ) {
                1 => self.edit_element(span),
                2 => {
                    if let Some(text) = t.doc.text.get(object.source.clone()) {
                        operations::copy_text(self.hwnd, text);
                    }
                }
                3 => {
                    self.change(Mode::Split);
                    if let Some(t) = self.tab() {
                        t.select_source(object.source.clone());
                    }
                }
                _ => (),
            }
            return true;
        }
        if view
            && let Some((_, _, body)) = t
                .page
                .code_blocks
                .iter()
                .find(|(a, b, _)| cp >= *a && cp < *b)
        {
            let body = body.trim_end_matches('\n').to_owned();
            match context(
                self.hwnd,
                p,
                &[
                    (1, tr("复制代码", "Copy code"), true),
                    (2, tr("复制选中文字", "Copy selection"), b > a),
                    (3, tr("在源码中定位", "Show source"), true),
                    (
                        4,
                        tr("编辑代码块…", "Edit code block…"),
                        editable && span.is_some(),
                    ),
                ],
            ) {
                1 => {
                    operations::copy_text(self.hwnd, &body);
                }
                2 => {
                    send(h, WM_COPY, 0, 0);
                }
                4 => self.edit_element(span),
                3 => {
                    let src = t.page.precise(cp, true);
                    self.change(Mode::Split);
                    if let Some(t) = self.tab() {
                        select(t.edit, src, src);
                        center(t.edit, src);
                        t.scroll_acknowledge();
                    }
                }
                _ => (),
            }
            return true;
        }
        let live = t.mode == Mode::Live;
        if self.table_context(cp, p, view) {
            return true;
        }
        let items: &[&str] = if view && !live {
            &[
                "edit:copy",
                "edit:copyMarkdown",
                "edit:copyHtml",
                "edit:selectAll",
                "",
                "edit:find",
                "view:back",
                "view:toggleReading",
                "view:toggleSplit",
            ]
        } else {
            &[
                "edit:undo",
                "edit:redo",
                "",
                "edit:cut",
                "edit:copy",
                "edit:paste",
                "edit:pastePlain",
                "edit:selectAll",
                "",
                "format:strong",
                "format:emphasis",
                "format:link",
                "paragraph:table",
                "paragraph:code",
                "",
                "edit:find",
                "edit:replace",
            ]
        };
        if let Some(id) = commands::popup(self, items, p) {
            self.command(id);
        }
        true
    }
}
