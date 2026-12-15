use super::*;

impl App {
    pub(super) fn draw_start(&self, b: &mut Canvas, left: i32, w: i32, h: i32) {
        let s = |v| self.s(v);
        let tr = |a, c| self.prefs.tr(a, c);
        let (ink, sub, line, accent) = (b.c.ink, b.c.sub, b.c.line, b.c.accent);
        let multi = w - left >= s(745) && !self.recent.is_empty();
        let extent = if multi {
            (w - left - s(72)).min(s(876))
        } else {
            (w - left - s(48)).min(s(430))
        };
        let x = (left + w - extent) / 2;
        let bw = if multi { s(270) } else { extent };
        let y = if multi || self.recent.is_empty() {
            ((h - s(302)) / 2).max(s(68))
        } else {
            ((h - s(520)) / 2).max(s(55))
        };
        b.icon(rect(x, y, s(44), s(44)), I::Logo, 44, 0);
        b.label(
            rect(x + s(54), y, bw - s(54), s(44)),
            "Inkdown",
            5,
            ink,
            DT_LEFT,
        );
        b.label(
            rect(x, y + s(48), bw, s(26)),
            tr("Markdown 阅读与编辑", "Markdown reader and editor"),
            1,
            sub,
            DT_LEFT,
        );
        for (i, (a, icon, label, id)) in [
            (Open, I::Open, tr("打开文件", "Open file"), "file:open"),
            (New, I::Add, tr("新建文档", "New document"), "file:new"),
            (
                Browse(workspace::Task::Folder),
                I::Folder,
                tr("打开文件夹", "Open folder"),
                "file:openFolder",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(x, y + s(93 + i as i32 * 48), bw, s(42));
            let primary = i == 0;
            let mut color = ink;
            let mut hint = sub;
            b.hits.push((r, a));
            if primary {
                let on = if self.dark { b.c.bar } else { 0xffffff };
                let hot = if self.pressed == Some(a) {
                    mix(accent, ink, 36)
                } else {
                    mix(accent, ink, 17)
                };
                b.round(r, if self.hover == Some(a) { hot } else { accent }, 7);
                color = on;
                hint = on;
            } else if self.hover == Some(a) {
                b.round(
                    r,
                    if self.pressed == Some(a) {
                        b.c.active
                    } else {
                        b.c.hot
                    },
                    7,
                );
            }
            let shortcut = commands::spec(id)
                .map(|spec| spec.binding(&self.prefs))
                .unwrap_or_default();
            let key_w = b.measure(shortcut, 0).min(bw / 2);
            b.icon(
                RECT {
                    left: r.left + s(12),
                    right: r.left + s(34),
                    ..r
                },
                icon,
                18,
                color,
            );
            b.label(
                RECT {
                    left: r.left + s(44),
                    right: r.right - s(19) - key_w,
                    ..r
                },
                label,
                if primary { 2 } else { 1 },
                color,
                DT_LEFT,
            );
            b.label(
                RECT {
                    left: r.right - s(14) - key_w,
                    right: r.right - s(14),
                    ..r
                },
                shortcut,
                0,
                hint,
                DT_RIGHT,
            );
        }
        b.label(
            rect(x, y + s(242), bw, s(28)),
            tr(
                "也可以把 Markdown 文件拖到这里",
                "Or drop Markdown files here",
            ),
            6,
            sub,
            DT_LEFT,
        );
        if self.recent.is_empty() {
            return;
        }
        let space = if multi { s(44) } else { 0 };
        let rx = if multi { x + bw + 2 * space } else { x };
        let rw = extent + x - rx;
        let top = if multi { y } else { y + s(279) };
        if multi {
            b.fill(rect(rx - space, top + s(5), 1, s(266)), line);
        }
        b.label(
            rect(rx, top, rw - s(130), s(36)),
            tr("最近打开", "Recent files"),
            4,
            ink,
            DT_LEFT,
        );
        let all = rect(rx + rw - s(122), top + s(2), s(122), s(32));
        b.control(
            all,
            RecentList,
            None,
            &format!("{} ({})", tr("查看全部", "Show all"), self.recent.len()),
            false,
        );
        b.fill(rect(rx, top + s(44), rw, 1), line);
        for (i, p) in self.recent.iter().take(5).enumerate() {
            let r = rect(rx - s(6), top + s(52 + 57 * i as i32), rw + s(12), s(54));
            if r.bottom > h - s(8) {
                break;
            }
            let hot = matches!(self.hover,Some(Recent(j)|Forget(j)) if j==i);
            if hot {
                b.round(r, b.c.bar, 7);
            }
            let remove = rect(r.right - s(38), r.top + s(12), s(30), s(30));
            b.hits.push((
                RECT {
                    right: remove.left,
                    ..r
                },
                Recent(i),
            ));
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            let folder = p.parent().map(workspace::display).unwrap_or_default();
            let symbol = rect(rx + s(4), r.top + s(10), s(34), s(34));
            b.round(symbol, if hot { b.c.active } else { b.c.bar }, 6);
            b.icon(symbol, I::Document, 19, accent);
            let width = remove.left - rx - s(52);
            b.label(
                rect(rx + s(50), r.top + s(4), width, s(24)),
                &name,
                1,
                if hot { accent } else { ink },
                DT_LEFT,
            );
            b.label(
                rect(rx + s(50), r.top + s(28), width, s(20)),
                &folder,
                0,
                sub,
                DT_LEFT | DT_PATH_ELLIPSIS,
            );
            if hot {
                b.tool(remove, Forget(i), I::Close, false);
            } else {
                b.hits.push((remove, Forget(i)));
            }
        }
    }
}
