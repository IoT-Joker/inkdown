use super::*;
use workspace::{Pane, Task};
impl App {
    fn control_hint(&self) -> Option<String> {
        let tr = |cn, en| self.prefs.tr(cn, en);
        let (id, label) = match self.hover? {
            Open => ("file:open", tr("打开文件", "Open file")),
            New => ("file:new", tr("新建文档", "New document")),
            Save => ("file:save", tr("保存", "Save")),
            Side => (
                "view:toggleSidebar",
                tr("显示或隐藏侧边栏", "Toggle sidebar"),
            ),
            Settings => ("app:preferences", tr("偏好设置", "Preferences")),
            Search => ("edit:find", tr("文档内查找", "Find in document")),
            Theme => ("view:toggleTheme", tr("切换主题", "Choose theme")),
            Switcher => ("file:switcher", tr("切换标签页", "Switch tab")),
            Close(i) if i == self.current => ("file:closeTab", tr("关闭标签页", "Close tab")),
            Close(_) => ("", tr("关闭标签页", "Close tab")),
            Restore => ("", tr("继续恢复上次打开的文档", "Restore remaining tabs")),
            RevealChapter => {
                let t = self.active()?;
                let hd = t.page.outline.get(t.chapter?)?;
                return Some(format!(
                    "{}    {}",
                    tr("在大纲中定位", "Show in outline"),
                    hd.title
                ));
            }
            Dual if self.active().is_some_and(|t| t.mode != Mode::Read) => {
                ("view:dual", tr("进入双页阅读", "Read in two pages"))
            }
            Dual => ("view:dual", tr("切换单页与双页", "Toggle two pages")),
            Back => ("view:back", tr("返回原位置", "Go back")),
            Forward => ("view:forward", tr("前进", "Go forward")),
            Zoom(0) => (
                "view:zoomReset",
                tr(
                    "还原缩放，滚动滚轮调整字号",
                    "Reset zoom or scroll to adjust",
                ),
            ),
            Zoom(n) if n > 0 => ("view:zoomIn", tr("放大", "Zoom in")),
            Zoom(_) => ("view:zoomOut", tr("缩小", "Zoom out")),
            Browse(Task::Pane(Pane::Search)) => ("", tr("在文件夹中搜索", "Search in folder")),
            Browse(Task::Expand(true)) => ("", tr("展开全部章节", "Expand all headings")),
            Browse(Task::Expand(false)) => ("", tr("收起全部章节", "Collapse all headings")),
            Browse(Task::Folder) => ("file:openFolder", tr("打开文件夹", "Open folder")),
            Browse(Task::Add) => ("", tr("在文件夹中新建文档", "New file in folder")),
            Browse(Task::Refresh) => ("", tr("刷新文件列表", "Refresh files")),
            Tab(i) => {
                return self
                    .tabs
                    .get(i)?
                    .doc
                    .path
                    .as_deref()
                    .map(workspace::display);
            }
            Lookup(6) => (
                "edit:replace",
                tr("展开或收起替换栏", "Toggle replace field"),
            ),
            Lookup(0) => ("", tr("区分大小写", "Match case")),
            Lookup(1) => ("", tr("匹配整个单词", "Whole words")),
            Lookup(2) => ("", tr("使用正则表达式", "Regular expression")),
            Lookup(3) => ("", tr("显示匹配列表", "Show matches")),
            Next(true) => (
                "",
                tr("上一个匹配项    Shift+F3", "Previous match    Shift+F3"),
            ),
            Next(false) => ("", tr("下一个匹配项    F3", "Next match    F3")),
            Done => ("", tr("关闭查找    Esc", "Close find    Esc")),
            Goto(i) => return self.active()?.page.outline.get(i).map(|h| h.title.clone()),
            _ => return None,
        };
        Some(commands::caption(id, label, &self.prefs))
    }
    pub(super) fn draw_status(&self, b: &mut Canvas, w: i32, h: i32) {
        let Some(t) = self.active() else {
            return;
        };
        let tr = |cn, en| self.prefs.tr(cn, en);
        let s = |v| self.s(v);
        let (sub, line, accent) = (b.c.sub, b.c.line, b.c.accent);
        let y = h - s(FOOTER);
        b.fill(rect(0, y, w, h - y), b.c.bar);
        b.fill(rect(0, y, w, 1), line);
        let mut left = s(10);
        for (show, action, symbol, text) in [
            (
                t.safety.external,
                Compare,
                I::Compare,
                tr("外部修改 · 对比", "Compare changes"),
            ),
            (
                t.live.rejected.is_some(),
                CopyRejected,
                I::Copy,
                tr("复制未应用文字", "Copy pending text"),
            ),
        ] {
            if show {
                let width = b.measure(text, 3) + s(42);
                b.control(
                    rect(left, y + s(2), width, s(27)),
                    action,
                    Some(symbol),
                    text,
                    true,
                );
                left += width + s(6);
            }
        }
        let state = if t.dirty() {
            tr("未保存", "Unsaved")
        } else if t.doc.path.is_none() {
            tr("新文档", "New")
        } else {
            tr("已保存", "Saved")
        };
        let chip = b.measure(state, 0) + s(29);
        let text = rect(left + s(21), y, chip - s(21), h - y);
        if t.dirty() {
            b.round(rect(left + s(5), y + s(12), s(7), s(7)), accent, 4);
        } else {
            b.icon(
                rect(left, y, s(18), h - y),
                if t.doc.path.is_none() {
                    I::Document
                } else {
                    I::Check
                },
                14,
                sub,
            );
        }
        b.label(
            text,
            state,
            0,
            if t.dirty() { accent } else { sub },
            DT_LEFT,
        );
        left += chip;
        b.fill(rect(left + s(4), y + s(9), 1, s(14)), line);
        left += s(17);
        let hint = self
            .control_hint()
            .or_else(|| self.history.notice.as_ref().map(|(s, _)| s.clone()))
            .or_else(|| self.link_hint.clone())
            .or_else(|| {
                (self.prefs.quick_hint && t.doc.path.is_none() && t.doc.text.is_empty()).then(
                    || {
                        commands::caption(
                            "app:commandPalette",
                            tr("快速插入与命令", "Commands and quick insert"),
                            &self.prefs,
                        )
                    },
                )
            });
        let label = hint
            .or_else(|| t.doc.path.as_deref().map(workspace::display))
            .unwrap_or_default();
        let selected = t
            .selected
            .map(|n| {
                if self.prefs.english {
                    format!("{n} selected    ")
                } else {
                    format!("选中 {n} 字    ")
                }
            })
            .unwrap_or_default();
        let count = format!(
            "{selected}{} {}     {}",
            t.words,
            tr("字", "words"),
            t.doc.encoding()
        );
        let width = b.measure(&count, 0).min(w - s(139) - left);
        b.label(
            rect(left, y, w - left - width - s(160), h - y),
            &label,
            0,
            sub,
            DT_LEFT | DT_PATH_ELLIPSIS,
        );
        b.label(
            rect(w - s(139) - width, y, width, h - y),
            &count,
            0,
            sub,
            DT_RIGHT,
        );
        b.fill(rect(w - s(127), y + s(9), 1, s(14)), line);
        b.tool(
            rect(w - s(123), y + s(2), s(28), s(27)),
            Zoom(-10),
            I::Minus,
            false,
        );
        let r = rect(w - s(93), y + s(2), s(54), s(27));
        let color = b.feedback(r, Zoom(0), false);
        b.label(r, &format!("{}%", self.zoom), 6, color, DT_CENTER);
        b.tool(
            rect(w - s(37), y + s(2), s(29), s(27)),
            Zoom(10),
            I::Add,
            false,
        );
    }
}
