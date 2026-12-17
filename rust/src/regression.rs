//! Keep desktop integration checks isolated from the real user profile.
use super::*;

fn fixture(h: HWND) -> App {
    let mut app = App {
        hwnd: h,
        dpi: 96,
        zoom: 100,
        sidebar: true,
        search: control(h, "EDIT", ES_AUTOHSCROLL as u32),
        lookup: search::Search::new(control(h, "EDIT", ES_AUTOHSCROLL as u32)),
        browser: workspace::Browser {
            input: control(h, "EDIT", ES_AUTOHSCROLL as u32),
            ..Default::default()
        },
        ..Default::default()
    };
    app.update_dpi();
    app
}
#[test]
fn active_outline_and_startup_readonly() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        app.open(&base.join("comprehensive-test.md"));
        assert_eq!(app.active().unwrap().mode, Mode::Read);
        let h = app.active().unwrap().view;
        let value = raw_text(h);
        send(h, WM_CHAR, 0x7532, 0);
        assert_eq!(value, raw_text(h));
        assert!(
            !app.available("edit:replace")
                && !app.available("edit:paste")
                && !app.available("paragraph:h1")
        );
        assert_eq!(app.active().unwrap().outline.rows.len(), 54);
        app.open(&base.join("demo.md"));
        let second = app.active().unwrap().page.outline.len();
        assert_eq!(second, app.active().unwrap().outline.rows.len());
        assert_ne!(second, 54);
        app.activate(0);
        assert_eq!(app.active().unwrap().outline.rows.len(), 54);
        app.close(0);
        assert_eq!(app.active().unwrap().outline.rows.len(), second);
        app.close(0);
        assert!(app.active().is_none());
        assert_eq!(app.area().left, 0);
        app.command("file:reopenClosed");
        assert_eq!(app.active().unwrap().outline.rows.len(), second);
        assert!(!app.active().unwrap().dirty());
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
#[ignore = "opt-in native performance benchmark"]
fn native_performance() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let toc = 1600;
        let data=(0..toc).map(|i|format!("## 第{i}节 压力测试\n\n这是一段带有中文、English、🙂 和 **加粗** 的测试文本。\n\n- 列表一\n- 列表二\n\n")).collect::<String>();
        let start = Instant::now();
        // The stress test never opens, writes or deletes files.
        for i in 0..2 {
            let mut doc = document::Doc::untitled(false);
            doc.text = format!("#{}\n\n{data}", i + 1);
            app.add(doc, Mode::Read);
        }
        let open = start.elapsed();
        assert!(
            app.tabs.iter().all(|t| raw_text(t.edit).is_empty()),
            "read mode must not fill source controls"
        );
        let mut metrics = Vec::new();
        for (i, t) in app.tabs.iter_mut().enumerate() {
            assert_eq!(t.page.outline.len(), toc);
            t.goto(toc / (i + 2));
            t.history.clear();
        }
        let revisions = app
            .tabs
            .iter()
            .map(|t| t.render_revision)
            .collect::<Vec<_>>();
        let anchors = app.tabs.iter().map(|t| top(t.view)).collect::<Vec<_>>();
        for i in 0..42 {
            let start = Instant::now();
            app.activate(i % 2);
            app.tick();
            if i >= 2 {
                metrics.push(start.elapsed().as_micros());
            }
            let t = app.active().unwrap();
            assert_eq!(
                t.render_revision,
                revisions[i % 2],
                "cached tab must not re-render"
            );
            assert_eq!(top(t.view), anchors[i % 2], "tab position drift");
            assert_eq!(t.outline.rows.len(), toc);
        }
        metrics.sort();
        let jump = Instant::now();
        for i in 0..50 {
            app.action(Action::Goto(i * 31));
        }
        let nav = jump.elapsed();
        let tick = Instant::now();
        for _ in 0..500 {
            app.tick();
        }
        let idle = tick.elapsed();
        let start = Instant::now();
        assert!(app.tab().unwrap().ensure_source());
        let materialize = start.elapsed();
        app.change(Mode::Live);
        let edit = start.elapsed();
        assert_eq!(
            app.tabs[app.current].render_revision,
            revisions[app.current]
        );
        assert_eq!(
            raw_text(app.tabs[app.current].edit),
            app.tabs[app.current].doc.text
        );
        let start = Instant::now();
        app.change(Mode::Read);
        let read = start.elapsed();
        assert_eq!(
            app.tabs[app.current].render_revision,
            revisions[app.current]
        );
        eprintln!("PERF edit={edit:?} source_load={materialize:?} read={read:?}");
        eprintln!(
            "PERF bytes={} sections={toc} two_open={open:?} switch_us median={} p95={} max={} goto_us_avg={} idle_us_avg={}",
            data.len(),
            metrics[20],
            metrics[37],
            metrics[39],
            nav.as_micros() / 50,
            idle.as_micros() / 500
        );
        unsafe {
            DeleteObject(app.search_font);
        }
        drop(app);
    });
}

#[test]
fn mode_switch_keeps_caret_and_protected_input() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let mut d = document::Doc::untitled(false);
        d.text = "# 章一\n\n正文 **粗体🙂** 和 [链接](./demo.md)\n\n下一段".into();
        app.add(d, Mode::Read);
        let t = app.tab().unwrap();
        let view = raw_text(t.view);
        let start = editing::units(&view[..view.find("粗体").unwrap()]);
        select(t.view, start, start + 4);
        assert_eq!(t.selected_markdown(t.view), "**粗体🙂**");
        app.change(Mode::Live);
        let t = app.active().unwrap();
        assert_eq!(selection(t.view), (start, start + 4));
        app.change(Mode::Split);
        let t = app.active().unwrap();
        let sel = selection(t.edit);
        assert_eq!(&t.doc.text[editing::bytes(&t.doc.text, sel)], "粗体🙂");
        app.change(Mode::Source);
        assert_eq!(selection(app.active().unwrap().edit), sel);
        app.change(Mode::Live);
        let t = app.tab().unwrap();
        let original = t.doc.text.clone();
        let body = raw_text(t.view);
        let end = editing::units(&body[..body.find("链接").unwrap()]);
        select(t.view, start, end + 1);
        send(
            t.view,
            EM_REPLACESEL,
            1,
            wide("保留本次输入").as_ptr() as isize,
        );
        t.flush();
        assert_eq!(t.doc.text, original);
        assert_eq!(t.live.rejected.as_deref(), Some("保留本次输入"));
        assert_eq!(raw_text(t.view), body);
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn live_spanning_plain_paragraphs_is_one_undo() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let mut d = document::Doc::untitled(false);
        d.text = "甲乙\n\n丙丁".into();
        app.add(d, Mode::Live);
        let t = app.tab().unwrap();
        let raw = raw_text(t.view);
        assert_eq!(raw, "甲乙\n丙丁");
        select(t.view, 1, 4);
        send(t.view, EM_REPLACESEL, 1, wide("替换").as_ptr() as isize);
        t.flush();
        t.render();
        assert_eq!(t.doc.text, "甲替换丁");
        send(t.edit, WM_UNDO, 0, 0);
        t.show_source_change();
        assert_eq!(t.doc.text, "甲乙\n\n丙丁");
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn live_heading_updates_outline_and_undo() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let mut d = document::Doc::untitled(false);
        d.text = "示例标题\n\n普通段落".into();
        app.add(d, Mode::Live);
        assert!(app.active().unwrap().outline.rows.is_empty());
        select(app.active().unwrap().view, 0, 4);
        app.command("paragraph:h2");
        app.tick();
        let t = app.active().unwrap();
        assert_eq!(t.page.outline[0].title, "示例标题");
        assert_eq!(t.outline.rows, vec![0]);
        send(t.edit, WM_UNDO, 0, 0);
        app.tab().unwrap().show_source_change();
        app.tick();
        assert!(app.active().unwrap().outline.rows.is_empty());
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn outline_jump_after_a_table_edit_stays_at_the_clicked_heading() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let mut doc = document::Doc::untitled(false);
        doc.text = format!(
            "# 开始\n\n{}\n\n## 步骤 12\n\n{}\n\n## 总表\n\n| 参数 | 结果 |\n| --- | --- |\n| 电流 | 待检查 |\n",
            "前文\n\n".repeat(20),
            "测试段落\n\n".repeat(45)
        );
        let original = doc.text.clone();
        app.add(doc, Mode::Live);
        app.action(Action::Goto(2));
        let h = app.active().unwrap().view;
        let raw = raw_text(h);
        let pos = editing::units(&raw[..raw.find("待检查").unwrap()]);
        select(h, pos, pos + 3);
        send(h, EM_REPLACESEL, 1, wide("通过").as_ptr() as isize);
        app.tick();
        let from = top(h);
        assert!(app.active().unwrap().pending_input());

        app.action(Action::Goto(1));
        app.tick();
        let tab = app.active().unwrap();
        let heading = tab.page.outline[1].view;
        assert_eq!(tab.chapter, Some(1));
        assert_eq!(top(h), heading);
        assert_eq!(tab.doc.text, original.replace("待检查", "通过"));
        assert!(!tab.pending_input() && !tab.stale_preview());
        assert_eq!(selection(h), (heading, heading));
        app.action(Action::Back);
        assert_eq!(top(h), from);
        app.action(Action::Forward);
        assert_eq!(top(h), heading);
        app.command("edit:undo");
        assert_eq!(app.active().unwrap().doc.text, original);
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn outline_jump_follows_the_visible_heading_when_source_inserts_a_section() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let mut doc = document::Doc::untitled(false);
        doc.text = format!("# 首节\n\n## 目标\n\n{}", "段落\n\n".repeat(60));
        app.add(doc, Mode::Split);
        let edit = app.active().unwrap().edit;
        select(edit, 0, 0);
        send(edit, EM_REPLACESEL, 1, wide("# 新增\r\r").as_ptr() as isize);
        app.action(Action::Goto(1));
        app.tick();
        let tab = app.active().unwrap();
        assert_eq!(tab.chapter, Some(2));
        assert_eq!(tab.page.outline[2].title, "目标");
        assert_eq!(top(tab.view), tab.page.outline[2].view);
        assert_eq!(selection(edit).0, tab.page.outline[2].source);
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn outline_jump_keeps_the_heading_visible_after_a_partial_wheel_scroll() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        app.prefs.font_size = 21;
        app.prefs.line_height = 170;
        app.zoom = 80;
        let mut doc = document::Doc::untitled(false);
        doc.text = (0..12).map(|i| format!(
            "## 步骤 {i}\n\n操作说明\n\n| 参数 | 结果 |\n| --- | --- |\n| 电流 | 已检查 |\n\n"
        )).collect();
        app.add(doc, Mode::Read);
        let h = app.active().unwrap().view;
        let rev = app.active().unwrap().render_revision;
        for (delta, i) in [(87, 5), (43, 2), (173, 6), (-87, 3)] {
            scroll_by_pixels(h, delta);
            app.action(Action::Goto(i));
            let tab = app.active().unwrap();
            let y = char_y(h, tab.page.outline[i].view).unwrap();
            assert!(y.abs() <= 3, "heading {i} landed at y={y}");
            assert_eq!(tab.render_revision, rev);
        }
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn outline_jump_and_history_take_priority_over_typewriter_recentering() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        app.typewriter = true;
        let mut doc = document::Doc::untitled(false);
        doc.text = (0..20)
            .map(|i| format!("## 第 {i} 节\n\n{}", "正文\n\n".repeat(6)))
            .collect();
        app.add(doc, Mode::Live);
        for mode in [Mode::Live, Mode::Split, Mode::Source] {
            app.change(mode);
            for (action, i) in [
                (Action::Goto(6), 6),
                (Action::Goto(12), 12),
                (Action::Back, 6),
                (Action::Forward, 12),
            ] {
                app.action(action);
                app.tick();
                app.tick();
                let t = app.active().unwrap();
                let hd = &t.page.outline[i];
                let cp = if mode == Mode::Live {
                    hd.view
                } else {
                    hd.source
                };
                assert_eq!(t.chapter, Some(i), "{mode:?}");
                assert_eq!(top(t.active()), cp, "{mode:?}");
            }
        }
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn preview_edits_use_exact_source_only() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let mut d = document::Doc::untitled(false);
        d.text = "看 **文字🙂** 与 [链接](demo.md)".into();
        app.add(d, Mode::Split);
        let (h, edit) = (app.tabs[0].view, app.tabs[0].edit);
        select(h, 2, 6);
        assert_eq!(app.preview_edit_target(h), Some(edit));
        assert_eq!(selection_text(edit, 4), "文字🙂");
        select(h, 1, 10);
        assert!(app.preview_edit_target(h).is_none());
        assert!(raw_text(edit).contains("**文字🙂**"));
        assert_eq!(raw_text(h), "看 文字🙂 与 链接");
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn reopen_restores_tab_order_and_view_without_moving_the_active_editor() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        app.prefs.resume = false;
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        app.open(&base.join("comprehensive-test.md"));
        app.open(&base.join("demo.md"));
        let other = app.tabs[1].edit;
        for (mode, dual) in [
            (Mode::Source, false),
            (Mode::Split, false),
            (Mode::Read, true),
            (Mode::Live, false),
        ] {
            app.activate(0);
            app.dual = dual;
            app.change(mode);
            app.layout();
            app.action(Action::Goto(24));
            let h = app.tabs[0].active();
            let pos = top(h);
            assert!(pos > 0);
            select(h, pos + 2, pos + 5);
            app.close(0);
            assert_eq!(app.active().unwrap().edit, other);
            app.dual = !dual;
            app.command("file:reopenClosed");
            assert_eq!(app.current, 0);
            assert_eq!(app.tabs[1].edit, other);
            let restored = app.active().unwrap();
            assert_eq!(restored.mode, mode);
            assert_eq!(restored.spread.is_some(), dual);
            assert_eq!(selection(restored.active()), (pos + 2, pos + 5));
            assert!((top(restored.active()) - pos).abs() < 20);
            assert!(!restored.dirty());
        }
        app.close(0);
        app.close(0);
        app.closed.last_mut().unwrap().path = base.join("missing-closed-tab.md");
        app.command("file:reopenClosed");
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].doc.name(), "comprehensive-test.md");
        DeleteObject(app.search_font);
    });
}

#[test]
fn session_keeps_order_marks_and_active_document() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        let long = base.join("comprehensive-test.md").canonicalize().unwrap();
        let short = base.join("demo.md").canonicalize().unwrap();
        assert!(app.prefs.session);
        let order = vec![long.clone(), short.clone()];
        app.history.files = order.clone();
        app.history.selected = Some(short.clone());
        app.history.marks.insert(
            long.clone(),
            serde_json::from_str(r#"{"source":2100,"anchor":"","offset":0}"#).unwrap(),
        );
        app.recover_session();
        assert_eq!(app.current, 0);
        assert_eq!(app.tabs.len(), 1);
        assert!(
            app.recent.is_empty(),
            "restoring tabs must respect cleared history"
        );
        assert_eq!(app.snapshot()["session"], serde_json::json!(order));
        app.history.last_restore = None;
        app.upkeep();
        assert_eq!(app.current, 1);
        assert_eq!(app.snapshot()["session"], serde_json::json!(order));
        assert_eq!(
            app.snapshot()["marks"][long.to_str().unwrap()]["source"],
            2100
        );
        app.activate(0);
        assert!(top(app.tabs[0].view) > 0);
        assert_eq!(app.tabs[0].outline.rows.len(), 54);
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn missing_earlier_file_keeps_remaining_tab_order_during_restore() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        let a = base.join("demo.md").canonicalize().unwrap();
        let b = base.join("comprehensive-test.md").canonicalize().unwrap();
        app.history.files = vec![base.join("nonexistent-fixture.md"), a.clone(), b.clone()];
        app.history.selected = Some(b.clone());
        app.recover_session();
        app.history.last_restore = None;
        app.upkeep();
        assert_eq!(app.snapshot()["session"], serde_json::json!([a, b]));
        app.history.last_restore = None;
        app.upkeep();
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.current, 1);
        assert_eq!(app.active().unwrap().doc.path.as_ref(), Some(&b));
        assert_eq!(app.snapshot()["session"], serde_json::json!([a, b]));
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn explicit_launch_defers_old_tabs_without_losing_or_duplicating_them() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        let a = base.join("demo.md").canonicalize().unwrap();
        let b = base.join("comprehensive-test.md").canonicalize().unwrap();
        app.history.files = vec![a.clone(), b.clone(), a.clone()];
        app.history.selected = Some(a.clone());
        app.open(&b);
        app.recover_session();
        app.upkeep();
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.history.restore.len(), 1);
        assert_eq!(app.snapshot()["session"], serde_json::json!([b, a]));
        assert_eq!(app.snapshot()["selected"], serde_json::json!(b));
        app.close(0);
        assert_eq!(app.snapshot()["session"], serde_json::json!([a]));
        app.action(Action::Restore);
        assert_eq!(app.active().unwrap().doc.path.as_ref(), Some(&a));
        assert!(app.history.restore.is_empty());
        assert_eq!(app.recent, [b]);
        app.close(0);
        assert!(app.snapshot()["session"].as_array().unwrap().is_empty());
        assert!(app.snapshot()["selected"].is_null());
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn disabled_session_keeps_recent_but_does_not_reopen_or_save_tabs() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        app.prefs = serde_json::from_str(r#"{"session":false}"#).unwrap();
        let a = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/demo.md")
            .canonicalize()
            .unwrap();
        app.history.files = vec![a.clone()];
        app.history.selected = Some(a.clone());
        app.recover_session();
        assert!(app.tabs.is_empty() && app.history.restore.is_empty());
        app.open(&a);
        assert_eq!(app.snapshot()["session"], serde_json::json!([]));
        assert!(app.snapshot()["selected"].is_null());
        assert_eq!(app.recent, [a]);
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn find_does_not_move_a_typing_caret() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let mut d = document::Doc::untitled(false);
        d.text = "原文 & 原文 & 原文".into();
        app.add(d, Mode::Source);
        app.begin_find(false);
        set_text(app.search, "原文");
        app.search_at(0);
        let edit = app.active().unwrap().edit;
        assert_eq!(selection(edit), (0, 2));
        send(edit, EM_REPLACESEL, 1, wide("新的").as_ptr() as isize);
        app.tick();
        assert!(!app.lookup.ready());
        assert!(app.lookup.stale.is_none());
        assert_eq!(selection(edit), (2, 2));
        app.search_at(1);
        assert_eq!(selection(edit), (5, 7));
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn back_and_forward_group_cross_file_anchors() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        app.open(&base.join("demo.md"));
        app.follow("comprehensive-test.md#表格");
        assert_eq!(app.current, 1);
        let chapter = app.tabs[1].chapter.unwrap();
        assert_eq!(app.tabs[1].page.outline[chapter].title, "表格");
        let original = top(app.tabs[1].view);
        assert!(original > 0);
        app.command("view:back");
        assert_eq!(app.current, 0);
        assert!(app.forward_enabled());
        app.command("view:forward");
        assert_eq!(app.current, 1);
        assert_eq!(top(app.tabs[1].view), original);
        app.follow("#代码块");
        let after = top(app.tabs[1].view);
        assert!(after > original);
        app.command("view:back");
        assert_eq!(top(app.tabs[1].view), original);
        app.command("view:forward");
        assert_eq!(top(app.tabs[1].view), after);
        app.command("view:back");
        app.action(Action::Goto(0));
        assert!(!app.forward_enabled());
        app.close(0);
        assert!(
            !app.tabs[0]
                .history
                .iter()
                .any(|p| p.owner != app.tabs[0].edit)
        );
        for mode in [Mode::Split, Mode::Source, Mode::Read] {
            app.command("view:toggleSource");
            assert_eq!(app.active().unwrap().mode, mode);
        }
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn unsaved_window_transfer_is_confirmed_and_revision_guarded() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        app.action(Action::New);
        app.change(Mode::Source);
        let edit = app.active().unwrap().edit;
        send(edit, EM_REPLACESEL, 1, wide("尚未保存🙂").as_ptr() as isize);
        let abandoned = app.prepare_move(0).unwrap();
        drop(abandoned);
        app.poll_move();
        assert_eq!(app.tabs[0].doc.text, "尚未保存🙂");
        assert!(app.tabs[0].dirty());
        for success in [false, true] {
            select(edit, 2, 4);
            let incoming = app.prepare_move(0).unwrap();
            if !success {
                send(edit, EM_REPLACESEL, 1, wide("另改").as_ptr() as isize);
            }
            let worker = std::thread::spawn(move || {
                with_peer_window(|other| {
                    let mut child = fixture(other);
                    let accepted = child.accept_move(incoming);
                    assert_eq!(accepted, success);
                    assert!(child.tabs[0].dirty());
                    assert_eq!(selection(child.tabs[0].edit), (2, 4));
                    assert_eq!(child.tabs[0].mode, Mode::Source);
                    assert_eq!(
                        child.tabs[0].doc.text,
                        if success {
                            "尚未另改🙂"
                        } else {
                            "尚未保存🙂"
                        }
                    );
                    unsafe {
                        DeleteObject(child.search_font);
                    }
                });
            });
            let limit = Instant::now() + std::time::Duration::from_secs(8);
            while app.moving.is_some() && Instant::now() < limit {
                app.poll_move();
                std::thread::yield_now();
            }
            assert!(app.moving.is_none());
            worker.join().unwrap();
            assert_eq!(app.tabs.is_empty(), success);
            if !success {
                assert_eq!(raw_text(edit), "尚未另改🙂");
            }
        }
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn tab_specific_search_preserves_position_and_options() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        for s in ["A a A a", "电机1 电机2"] {
            let mut d = document::Doc::untitled(false);
            d.text = s.into();
            app.add(d, Mode::Source);
        }
        app.begin_find(true);
        app.lookup.opts.regexp = true;
        set_text(app.search, r"电机\d");
        set_text(app.lookup.replace, "新");
        app.search_at(0);
        app.search_at(1);
        assert_eq!(app.lookup.summary, "2 / 2");
        app.activate(0);
        assert!(!app.finding);
        app.begin_find(false);
        app.lookup.opts.regexp = false;
        set_text(app.search, "a");
        app.search_at(0);
        assert_eq!(app.lookup.summary, "1 / 4");
        app.activate(1);
        assert!(
            app.lookup.resuming && app.finding && app.lookup.replacing && app.lookup.opts.regexp
        );
        assert_eq!(text(app.lookup.replace), "新");
        let sel = selection(app.tabs[1].edit);
        app.search_at(0);
        assert_eq!(selection(app.tabs[1].edit), sel);
        assert_eq!(app.lookup.summary, "2 / 2");
        app.search_at(1);
        assert_eq!(app.lookup.summary, "1 / 2");
        app.activate(0);
        app.search_at(1);
        assert_eq!(app.lookup.summary, "2 / 4");
        assert!(!app.lookup.replacing);
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn split_points_to_the_same_diagram_on_both_sides() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        app.open(&base.join("comprehensive-test.md"));
        app.change(Mode::Split);
        let t = app.tab().unwrap();
        for (kind, token) in [
            ("mermaid", "A[打开文档]"),
            ("plantuml", "actor User"),
            ("vega-lite", "\"category\": \"A\""),
        ] {
            let (view, source, _) = t
                .page
                .figures
                .iter()
                .find(|(_, _, k)| k == kind)
                .unwrap()
                .clone();
            let cp = editing::units(&t.doc.text[..t.doc.text.find(token).unwrap()]);
            assert_eq!(t.page.partner(cp, false), view, "{kind}");
            t.point_partner(cp, false);
            assert_eq!(selection(t.view), (view, view));
            let (a, b) = t.locator_range().unwrap();
            assert!(a <= view && b > view, "{kind} {a} {b} {view}");
            assert!(t.locator_bounds().is_some(), "{kind}");
            t.point_partner(view, true);
            assert_eq!(selection(t.edit), (source, source));
            assert!(t.hint.is_none());
            let mut p = POINT::default();
            let mut rect = RECT::default();
            unsafe {
                GetClientRect(t.edit, &mut rect);
            }
            send(
                t.edit,
                WM_USER + 38,
                (&mut p as *mut POINT) as usize,
                source as isize,
            );
            assert!(
                (p.y - rect.bottom / 2).abs() < 55,
                "{kind} y={} expected {}",
                p.y,
                rect.bottom / 2
            );
        }
        assert!(!t.dirty());
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn restore_in_batches_and_protect_autosave() {
    with_hidden_parent(|parent| {
        use std::fs;
        let root = std::env::temp_dir().join(format!("inkdown-session-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut app = fixture(parent);
        app.settings = Some(root.join("test.json"));
        app.prefs.session = true;
        app.prefs.auto_save = true;
        app.prefs.save_ms = 500;
        let mut files = vec![];
        for n in 1..=23 {
            let path = root.join(format!("test-{n}.md"));
            fs::write(&path, format!("# 第 {n} 节\n\n实际内容")).unwrap();
            files.push(path.canonicalize().unwrap());
        }
        app.history.files = files.clone();
        app.history.selected = Some(files[21].clone());
        app.recover_session();
        for _ in 0..25 {
            app.history.last_restore = None;
            app.upkeep();
        }
        assert_eq!(app.tabs.len(), 20);
        assert_eq!(app.history.restore.len(), 3);
        assert_eq!(app.snapshot()["session"], serde_json::json!(files));
        app.action(Action::Restore);
        for _ in 0..3 {
            app.history.last_restore = None;
            app.upkeep();
        }
        assert_eq!(app.current, 21);
        assert_eq!(app.tabs.len(), 23);
        app.change(Mode::Source);
        let edit = app.active().unwrap().edit;
        let change = |app: &mut App, s: &str| {
            select(edit, 0, 0);
            send(edit, EM_REPLACESEL, 1, wide(s).as_ptr() as isize);
            let t = app.tab().unwrap();
            t.flush();
            t.safety.last_change = Some(Instant::now() - std::time::Duration::from_secs(3));
            app.history.last_poll = None;
            app.upkeep();
        };
        change(&mut app, "成功 ");
        assert!(fs::read_to_string(&files[21]).unwrap().starts_with("成功 "));
        assert!(!app.active().unwrap().dirty());
        fs::write(&files[21], "external change").unwrap();
        change(&mut app, "保留更改 ");
        let t = app.active().unwrap();
        assert!(t.dirty() && t.safety.saving_paused && t.safety.external);
        let draft = t.safety.draft.clone().unwrap();
        assert!(
            fs::read_to_string(&draft)
                .unwrap()
                .contains("保留更改 成功")
        );
        assert_eq!(fs::read_to_string(&files[21]).unwrap(), "external change");
        app.prefs.auto_save = false;
        app.activate(0);
        app.change(Mode::Source);
        let first = app.active().unwrap().edit;
        select(first, 0, 0);
        send(first, EM_REPLACESEL, 1, wide("批量保存 ").as_ptr() as isize);
        app.command("file:saveAll");
        assert_eq!(fs::read_to_string(&files[21]).unwrap(), "external change");
        assert!(
            fs::read_to_string(&files[0])
                .unwrap()
                .starts_with("批量保存 ")
        );
        assert!(!app.tabs[0].dirty());
        assert_eq!(app.current, 21);
        assert!(app.tabs[21].safety.external && app.tabs[21].dirty());
        assert!(draft.exists());
        app.tab().unwrap().safety.remove_draft();
        assert!(!draft.exists());
        unsafe {
            DeleteObject(app.search_font);
        }
        drop(app);
        for p in files {
            fs::remove_file(p).unwrap();
        }
        fs::remove_dir(root.join("drafts")).unwrap();
        fs::remove_dir(root).unwrap();
    });
}

#[test]
fn match_overlay_preserves_selection_and_undo() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        let mut doc = document::Doc::untitled(false);
        doc.text = "甲🙂 乙🙂 乙🙂 乙🙂 乙🙂\n\n".repeat(2000);
        app.add(doc, Mode::Source);
        let h = app.active().unwrap().edit;
        app.begin_find(false);
        set_text(app.search, "乙🙂");
        app.search_at(0);
        let saved = (
            selection(h),
            send(h, EM_GETMODIFY, 0, 0),
            send(h, EM_CANUNDO, 0, 0),
            top(h),
        );
        assert_eq!(saved.0, (4, 7));
        let dc = GetDC(h);
        let visible = app.paint_matches(h, dc);
        assert!(
            (3..300).contains(&visible),
            "screen should not draw all 8000 matches: {visible}"
        );
        assert_eq!(
            saved,
            (
                selection(h),
                send(h, EM_GETMODIFY, 0, 0),
                send(h, EM_CANUNDO, 0, 0),
                top(h)
            )
        );
        app.action(Action::Done);
        assert_eq!(app.paint_matches(h, dc), 0);
        ReleaseDC(h, dc);
        assert_eq!(app.active().unwrap().doc.text, raw_text(h));
        DeleteObject(app.search_font);
    });
}

#[test]
fn lazy_reading_keeps_markdown_and_edit_history() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let mut d = document::Doc::untitled(false);
        d.text = "# 一章\n\nA🙂B和**加粗**\n\n- [x] 任务\n\n行尾\n".into();
        let text = d.text.clone();
        app.add(d, Mode::Read);
        let (view, edit, revision) = (
            app.tabs[0].view,
            app.tabs[0].edit,
            app.tabs[0].render_revision,
        );
        app.tick();
        app.tabs[0].flush();
        assert!(raw_text(edit).is_empty());
        assert_eq!(app.tabs[0].doc.text, text);
        let shown = raw_text(view);
        let a = editing::units(&shown[..shown.find("🙂").unwrap()]);
        select(view, a, a + 2);
        app.change(Mode::Live);
        assert_eq!(selection(view), (a, a + 2));
        assert_eq!(raw_text(edit), text);
        assert_eq!(app.tabs[0].render_revision, revision);
        send(view, EM_REPLACESEL, 1, wide("测试").as_ptr() as isize);
        app.change(Mode::Read);
        assert_eq!(app.tabs[0].doc.text, text.replace('🙂', "测试"));
        let shown = raw_text(view);
        send(view, WM_CHAR, 65, 0);
        assert_eq!(raw_text(view), shown);
        app.change(Mode::Live);
        app.command("edit:undo");
        assert_eq!(app.tabs[0].doc.text, text);
        app.change(Mode::Read);
        assert_eq!(app.tabs[0].doc.text, text);
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn unicode_stream_loads_literal_source_without_rtf_interpretation() {
    with_hidden_parent(|parent| {
        for src in [
            String::new(),
            "{\\rtf1\\ansi Test}\n\n末尾🙂\n".to_owned(),
            format!("{}\n\n{}", "🙂\n中文 & <> ".repeat(2200), "x".repeat(34000)),
        ] {
            let mut doc = document::Doc::untitled(false);
            doc.text = src.clone();
            let t = Tab::create(parent, doc, Mode::Source);
            assert_eq!(t.mode, Mode::Source);
            assert_eq!(raw_text(t.edit), src);
            assert_eq!(send(t.edit, EM_CANUNDO, 0, 0), 0);
        }
    })
}

// Both RichEdit controls are twice as tall as a page. Even if Windows resets
// native window regions on a theme change, the header must remain clickable.
#[test]
fn dual_pages_stay_inside_document_when_theme_changes() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        app.dual = true;
        app.open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../README.md"));
        app.action(Action::Goto(4));
        for (w, h) in [(2560, 1376), (1250, 760)] {
            unsafe {
                SetWindowPos(
                    parent,
                    null_mut(),
                    0,
                    0,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            for _ in 0..5 {
                app.choose_theme((app.prefs.theme + 1) % 5);
                let area = app.area();
                let t = app.active().unwrap();
                for ctl in [t.view, t.spread.as_ref().unwrap().right] {
                    send(ctl, WM_THEMECHANGED, 0, 0);
                    unsafe {
                        SetWindowRgn(ctl, null_mut(), 1);
                        let pane = GetParent(ctl);
                        let mut r = RECT::default();
                        GetWindowRect(pane, &mut r);
                        let mut p = POINT {
                            x: r.left,
                            y: r.top,
                        };
                        ScreenToClient(parent, &mut p);
                        assert!(
                            p.y >= area.top && p.y + r.bottom - r.top <= area.bottom,
                            "viewport at {}..{}, document {}..{}",
                            p.y,
                            p.y + r.bottom - r.top,
                            area.top,
                            area.bottom
                        );
                        assert_ne!(GetWindowLongW(pane, GWL_STYLE) as u32 & WS_VISIBLE, 0);
                    }
                }
            }
        }
        let left = app.active().unwrap().view;
        app.action(Action::Dual);
        unsafe {
            assert_eq!(GetParent(left), parent);
            DeleteObject(app.search_font);
        }
    });
}

// Inspect the advance on screen. The status and the source control can both
// have the right zoom while RichEdit displays the preview at its default size.
fn run_width(h: HWND, run: &str) -> i32 {
    let text = raw_text(h);
    let start = editing::units(&text[..text.find(run).unwrap()]);
    let at = |cp: i32| {
        let mut p = POINT::default();
        assert!(
            send(
                h,
                WM_USER + 38,
                (&mut p as *mut POINT) as usize,
                cp as isize
            ) >= 0
        );
        p
    };
    let a = at(start);
    let b = at(start + editing::units(run));
    assert_eq!(a.y, b.y, "{run} should fit on one line");
    assert!(b.x > a.x);
    b.x - a.x
}

#[test]
fn zoom_keeps_the_reading_column_width() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        app.prefs.column = 620;
        for table in ["\n\n| A | B |\n|---|---|\n| 1 | 2 |", ""] {
            let mut doc = document::Doc::untitled(false);
            doc.text = format!("{}{table}", "正文中文".repeat(60));
            app.add(doc, Mode::Read);
            let h = app.active().unwrap().view;
            let start = || {
                let mut p = POINT::default();
                send(h, WM_USER + 38, (&mut p as *mut POINT) as usize, 0);
                p.x
            };
            let x = start();
            let len = send(h, EM_LINELENGTH, 0, 0);
            for pct in [150, 100, 80, 200, 100] {
                app.change_zoom(pct - app.zoom, None);
                assert!(
                    (start() - x).abs() <= 2,
                    "{pct}% left margin {x} -> {}",
                    start()
                );
                if pct == 100 {
                    // A vertical scrollbar can change the line by one glyph.
                    assert!((send(h, EM_LINELENGTH, 0, 0) - len).abs() <= 2);
                }
            }
        }
        DeleteObject(app.search_font);
    });
}

#[test]
fn zoom_scales_rendered_text_even_with_tables() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        let mut doc = document::Doc::untitled(false);
        doc.text = "# 中文标题样例\n\n普通段落文字\n\n```c\nint value;\n```\n\n| 名称 | 值 |\n|---|---|\n| 表格内容示例 | 1 |\n\n后续正文文本".into();
        app.add(doc, Mode::Read);
        let runs = ["中文标题", "普通段落", "int ", "表格内容", "后续正文"];
        let h = app.active().unwrap().view;
        let base = runs.map(|run| run_width(h, run));
        for pct in [110, 150, 200, 100, 80, 60, 100] {
            let steps = (pct - app.zoom) / 10;
            app.zoom_wheel(steps * WHEEL_DELTA as i32, POINT::default());
            for (run, normal) in runs.into_iter().zip(base) {
                let actual = run_width(h, run);
                // GDI rounds glyph widths to whole pixels.
                assert!(
                    (100 * actual - pct * normal).abs() <= 600,
                    "{run} at {pct}%: {normal} -> {actual}"
                );
            }
        }
        DeleteObject(app.search_font);
    });
}

#[test]
fn zoom_survives_preview_refresh_in_each_view() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        let mut doc = document::Doc::untitled(false);
        doc.text = "正文示例文字\n\n| A | B |\n|---|---|\n| 1 | 2 |".into();
        app.add(doc, Mode::Read);
        let base = run_width(app.active().unwrap().view, "正文示例");
        app.change_zoom(50, None);
        for (mode, dual) in [
            (Mode::Read, true),
            (Mode::Split, false),
            (Mode::Live, false),
        ] {
            app.dual = dual;
            app.change(mode);
            app.layout();
            let t = app.tab().unwrap();
            // Live input can invalidate cached layout before the edit timer renders.
            if mode == Mode::Live {
                t.invalidate();
            }
            t.render();
            for h in std::iter::once(t.view).chain(t.spread.as_ref().map(|s| s.right)) {
                let actual = run_width(h, "正文示例");
                assert!(
                    (actual - base * 3 / 2).abs() <= 4,
                    "{mode:?} after refresh: {base} -> {actual}"
                );
            }
        }
        DeleteObject(app.search_font);
    });
}

#[test]
fn zoom_from_source_applies_to_cached_preview() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        let mut doc = document::Doc::untitled(false);
        doc.text = "正文示例文字".into();
        app.add(doc, Mode::Read);
        let normal = run_width(app.active().unwrap().view, "正文示例");
        app.change(Mode::Source);
        let code = run_width(app.active().unwrap().edit, "正文示例");
        app.change_zoom(50, None);
        app.change(Mode::Split);
        let tab = app.active().unwrap();
        for (h, base) in [(tab.edit, code), (tab.view, normal)] {
            let actual = run_width(h, "正文示例");
            assert!(
                (actual - base * 3 / 2).abs() <= 4,
                "from source: {base} -> {actual}"
            );
        }
        DeleteObject(app.search_font);
    });
}

#[test]
fn synchronous_wheel_zooms_the_document_in_every_view() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        let mut doc = document::Doc::untitled(false);
        doc.text = "# Zoom\n\n中文与 ABC。\n".repeat(48);
        app.add(doc, Mode::Read);
        for (mode, dual) in [
            (Mode::Read, false),
            (Mode::Read, true),
            (Mode::Live, false),
            (Mode::Source, false),
            (Mode::Split, false),
        ] {
            app.dual = dual;
            app.change(mode);
            app.layout();
            let t = app.active().unwrap();
            let mut controls = vec![t.active()];
            if let Some(s) = &t.spread {
                controls.push(s.right);
            }
            if mode == Mode::Split {
                controls.push(t.view);
            }
            APP.with_borrow_mut(|slot| *slot = Some(app));
            for &target in &controls {
                for (delta, expected) in [(30i16, 100), (90, 110), (240, 130), (-360, 100)] {
                    send(
                        target,
                        WM_MOUSEWHEEL,
                        ((delta as u16 as usize) << 16) | wheel::CTRL,
                        (300 << 16) | 500,
                    );
                    APP.with_borrow(|slot| {
                        assert_eq!(slot.as_ref().unwrap().zoom, expected, "{mode:?}")
                    });
                    if expected != 100 {
                        for &h in &controls {
                            let (mut num, mut den) = (0u32, 0u32);
                            send(
                                h,
                                WM_USER + 224,
                                (&mut num as *mut u32) as usize,
                                (&mut den as *mut u32) as isize,
                            );
                            assert!(
                                den > 0 && num * 100 == den * expected as u32,
                                "{mode:?} {num}/{den}"
                            );
                        }
                    }
                }
            }
            app = APP.with_borrow_mut(|slot| slot.take().unwrap());
        }
        DeleteObject(app.search_font);
    });
}

#[test]
fn pointer_zoom_preserves_document_position_and_ignores_partial_ticks() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        let mut doc = document::Doc::untitled(false);
        doc.text=(0..640).map(|n|format!("## Heading {n}\n\n测试段落 {n} 1234 🙂 TEST text and words for wheel anchor.\n\n")).collect();
        // Include a width-dependent block so zoom needs to stream the whole preview.
        doc.text
            .push_str("\n| Name | Value |\n|---|---|\n| Size | 123 |\n");
        app.add(doc, Mode::Read);
        for (mode, dual, right) in [
            (Mode::Read, false, false),
            (Mode::Read, true, true),
            (Mode::Split, false, true),
            (Mode::Split, false, false),
            (Mode::Source, false, false),
            (Mode::Live, false, false),
        ] {
            app.dual = dual;
            app.change(mode);
            app.layout();
            app.action(Action::Goto(373));
            let area = app.area();
            let mut p = POINT {
                x: area.left + (area.right - area.left) * if right { 3 } else { 1 } / 4,
                y: (area.top + area.bottom) / 2,
            };
            ClientToScreen(parent, &mut p);
            let t = app.active().unwrap();
            let h = if dual {
                t.spread.as_ref().unwrap().right
            } else if right {
                t.view
            } else {
                t.active()
            };
            let cp = hit(h, p);
            let y = char_y(h, cp).unwrap();
            assert!(cp > 0);
            let before = selection(h);
            let mut msg = MSG {
                hwnd: t.active(),
                message: WM_MOUSEWHEEL,
                wParam: (60 << 16) | 8,
                pt: p,
                ..Default::default()
            };
            assert!(app.intercept(&msg));
            assert_eq!(app.zoom, 100);
            assert!(app.intercept(&msg));
            assert_eq!(app.zoom, 110);
            let mut numer = 0u32;
            let mut denom = 0u32;
            send(
                h,
                WM_USER + 224,
                (&mut numer as *mut u32) as usize,
                (&mut denom as *mut u32) as isize,
            );
            assert!(
                denom != 0 && numer * 100 == 110 * denom,
                "{mode:?} {numer}/{denom}"
            );
            let after = char_y(h, cp).unwrap();
            assert!(
                (after - y).abs() < 45,
                "{mode:?} dual={dual} right={right} cp={cp} y={y} after={after}"
            );
            assert_eq!(selection(h), before);
            msg.wParam = (((-120i16) as u16 as usize) << 16) | 8;
            assert!(app.intercept(&msg));
            assert_eq!(app.zoom, 100);
        }
        app.change_zoom(500, None);
        assert_eq!(app.zoom, 220);
        app.change_zoom(-400, None);
        assert_eq!(app.zoom, 60);
        app.action(Action::Zoom(0));
        assert_eq!(app.zoom, 100);
        DeleteObject(app.search_font);
    });
}

#[test]
fn click_left_highlights_matching_preview_without_modifying_document() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        app.open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/comprehensive-test.md"));
        app.change(Mode::Split);
        for token in [
            "普通提示",
            "24.00",
            "target_rpm",
            "actor User",
            "\"category\": \"A\"",
            "手动回归清单",
        ] {
            let t = app.tab().unwrap();
            let cp = editing::units(&t.doc.text[..t.doc.text.find(token).unwrap()]);
            select(t.edit, cp, cp);
            let edit = t.edit;
            let view = t.view;
            let msg = MSG {
                hwnd: edit,
                message: WM_LBUTTONUP,
                ..Default::default()
            };
            app.intercept(&msg);
            let t = app.active().unwrap();
            let mapped = t.page.partner(cp, false);
            let (a, b) = t.locator_range().unwrap();
            assert!(
                (a..b).contains(&mapped),
                "{token}: {mapped} outside {a}..{b}"
            );
            let y = char_y(view, mapped).unwrap();
            let r = t
                .locator_bounds()
                .unwrap_or_else(|| panic!("{token} at y {y}"));
            assert!(
                (r.top - 8..r.bottom + 8).contains(&y),
                "{token}: {y}, hint {}..{}",
                r.top,
                r.bottom
            );
            let dc = GetDC(view);
            assert!(app.paint_locator(view, dc));
            ReleaseDC(view, dc);
            assert_eq!(selection(edit), (cp, cp));
            assert_eq!(selection(view), (mapped, mapped));
            assert!(!t.dirty());
            let t = app.tab().unwrap();
            t.hint.as_mut().unwrap().since -= std::time::Duration::from_secs(2);
            t.tick();
            assert!(t.hint.is_none());
        }
        DeleteObject(app.search_font);
    });
}

#[test]
fn preferences_and_recent_survive_restart_and_independent_windows() {
    use std::fs;
    with_hidden_parent(|parent| unsafe {
        let folder = std::env::temp_dir().join(format!(
            "inkdown-profile-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("preferences.json");
        let doc = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../examples/demo.md")
            .canonicalize()
            .unwrap();
        let other = doc.with_file_name("comprehensive-test.md");
        let read =
            || serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap();
        let create = || App::from_settings(parent, Some(path.clone()));
        let mut main = create();
        main.prefs.session = true;
        main.open(&doc);
        main.action(Action::Zoom(20));
        main.action(Action::Dual);
        main.choose_theme(4);
        assert_eq!(read()["options"]["theme"], 4);
        assert!(main.changes.queued.is_none());
        let mut second = create();
        assert!(second.dark && second.dual && second.zoom == 120);
        assert_eq!(second.recent, vec![doc.clone()]);
        second.history.secondary = true;
        second.open(&other);
        second.changes.queued = Some(Instant::now() - std::time::Duration::from_millis(420));
        second.flush_preferences();
        assert_eq!(read()["recent"][0], serde_json::json!(other));
        let mut p = second.prefs.clone();
        p.theme = 3;
        p.font_size = 18;
        p.orb = true;
        second.apply_prefs(p);
        main.action(Action::Side);
        main.persist();
        assert_eq!(read()["session"], serde_json::json!([doc]));
        let mut restarted = create();
        assert_eq!(restarted.prefs.theme, 3);
        assert!(!restarted.dark && !restarted.sidebar && restarted.dual && restarted.prefs.orb);
        assert_eq!(restarted.prefs.font_size, 18);
        assert_eq!(restarted.zoom, 120);
        assert_eq!(restarted.recent, vec![other.clone(), doc.clone()]);
        restarted.open(&other);
        restarted.open(&doc);
        restarted.open(&other);
        assert_eq!(restarted.tabs.len(), 2);
        assert_eq!(restarted.recent, vec![other.clone(), doc.clone()]);
        restarted.forget_recent(0);
        assert_eq!(read()["recent"], serde_json::json!([doc]));
        assert!(other.is_file());
        main.clear_recent();
        second.persist();
        assert!(read()["recent"].as_array().unwrap().is_empty());
        for app in [main, second, restarted] {
            DeleteObject(app.search_font);
            drop(app);
        }
        fs::remove_file(&path).unwrap();
        fs::remove_file(path.with_extension("lock")).unwrap();
        fs::remove_dir(&folder).unwrap();
    });
}

#[test]
fn zoom_and_theme_preserve_preview_for_diagrams_and_dual_tabs() {
    with_hidden_parent(|parent| unsafe {
        let mut app = fixture(parent);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples");
        app.open(&base.join("demo.md"));
        app.open(&base.join("comprehensive-test.md"));
        app.change(Mode::Split);
        let t = app.tab().unwrap();
        let cp = editing::units(&t.doc.text[..t.doc.text.find("actor User").unwrap()]);
        select(t.edit, cp, cp);
        t.point_partner(cp, false);
        let area = app.area();
        let point = POINT {
            x: area.right - (area.right - area.left) / 4,
            y: (area.top + area.bottom) / 2,
        };
        for by in [10, 10, -30, 0] {
            app.change_zoom(by, Some(point));
            let t = app.active().unwrap();
            let object = t.page.partner(cp, false);
            assert!(
                t.page
                    .figures
                    .iter()
                    .any(|f| f.0 == object && f.2 == "plantuml")
            );
            assert!(t.locator_bounds().is_some());
            assert_eq!(selection(t.edit), (cp, cp));
            assert!(!t.dirty());
        }
        app.action(Action::Dual);
        let panes = app.active().unwrap().spread.as_ref().unwrap().panes;
        app.activate(0);
        for pane in panes {
            assert_eq!(GetWindowLongW(pane, GWL_STYLE) as u32 & WS_VISIBLE, 0);
        }
        app.choose_theme(4);
        app.activate(1);
        app.activate(0);
        app.activate(1);
        let t = app.active().unwrap();
        assert_eq!(t.prefs.theme, 4);
        assert!(t.spread.is_some());
        for pane in panes {
            assert_ne!(GetWindowLongW(pane, GWL_STYLE) as u32 & WS_VISIBLE, 0);
        }
        assert_eq!(top(t.view), top(t.spread.as_ref().unwrap().right));
        assert_eq!(send(t.view, EM_GETMODIFY, 0, 0), 0);
        DeleteObject(app.search_font);
    });
}

fn wheel_at(app: &App, right: bool, delta: i16) -> MSG {
    let area = app.area();
    let mut pt = POINT {
        x: area.left + (area.right - area.left) * if right { 3 } else { 1 } / 4,
        y: (area.top + area.bottom) / 2,
    };
    let t = app.active().unwrap();
    let target = if right && t.mode == Mode::Split {
        t.view
    } else if right && t.spread.is_some() {
        t.spread.as_ref().unwrap().right
    } else {
        t.active()
    };
    unsafe {
        ClientToScreen(app.hwnd, &mut pt);
    }
    MSG {
        message: WM_MOUSEWHEEL,
        hwnd: target,
        wParam: (delta as u16 as usize) << 16,
        lParam: (((pt.y as u16 as u32) << 16) | pt.x as u16 as u32) as isize,
        pt,
        ..Default::default()
    }
}

#[test]
fn wheel_switches_panes_and_reverses_immediately() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        let mut doc = document::Doc::default();
        doc.text = (0..1600)
            .map(|i| format!("## Part {i}\n\nDocument body {i}.\n\n"))
            .collect();
        app.add(doc, Mode::Read);
        app.prefs.sync = false;
        for (mode, right) in [
            (Mode::Read, false),
            (Mode::Live, false),
            (Mode::Split, false),
            (Mode::Split, true),
            (Mode::Source, false),
        ] {
            app.change(mode);
            app.action(Action::Goto(0));
            let msg = wheel_at(&app, right, -120);
            let mut pt = msg.pt;
            unsafe {
                ScreenToClient(parent, &mut pt);
            }
            let pane = msg.hwnd;
            let before = selection(pane);
            let y = scroll_position(pane).y;
            let area = app.area();
            app.document_wheel(pt, area, -120, 3);
            let moved = scroll_position(pane).y;
            assert!(moved > y, "{mode:?}, right={right}");
            app.document_wheel(pt, area, 120, 3);
            assert!(scroll_position(pane).y < moved);
            assert_eq!(selection(pane), before);
        }
        app.change(Mode::Read);
        app.action(Action::Goto(1350));
        let mut msg = wheel_at(&app, false, -120);
        let mut burst = vec![msg; 71].into_iter();
        assert!(wheel::collect(&mut msg, || burst.next()).is_none());
        assert_eq!((msg.wParam >> 16) as i16, -8640);
        let mut reverse = wheel_at(&app, false, 120);
        let mut next = Some(reverse);
        let pending = wheel::collect(&mut msg, || next.take()).unwrap();
        assert_eq!(pending.wParam, reverse.wParam);
        let mut zoom = reverse;
        zoom.wParam |= 8;
        let mut next = Some(zoom);
        assert_eq!(
            wheel::collect(&mut reverse, || next.take()).unwrap().wParam,
            zoom.wParam
        );
        let y = scroll_position(msg.hwnd).y;
        assert!(y > 65535);
        let mut pt = msg.pt;
        unsafe {
            ScreenToClient(parent, &mut pt);
        }
        app.document_wheel(pt, app.area(), -120, 3);
        assert!(scroll_position(msg.hwnd).y > y);
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
#[ignore = "native wheel benchmark"]
fn wheel_burst_performance() {
    with_hidden_parent(|parent| {
        let mut app = fixture(parent);
        for sample in [true, false] {
            if sample {
                app.open(
                    &Path::new(env!("CARGO_MANIFEST_DIR"))
                        .join("../examples/comprehensive-test.md"),
                );
            } else {
                let mut doc = document::Doc::default();
                doc.text = (0..1600)
                    .map(|i| {
                        format!(
                            "## Section {i}\n\n{}\n\n",
                            "长文滚轮测试 abc 123 ".repeat(6)
                        )
                    })
                    .collect();
                app.add(doc, Mode::Read);
            }
            for dual in [false, true] {
                app.dual = dual;
                app.layout();
                for batch in [1, 72] {
                    app.action(Action::Goto(0));
                    let msg = wheel_at(&app, dual, -120);
                    let view = app.active().unwrap().view;
                    let start = scroll_position(view).y;
                    let begin = Instant::now();
                    for _ in 0..72 / batch {
                        let mut first = msg;
                        let mut queue = std::iter::repeat_n(msg, batch - 1);
                        assert!(wheel::collect(&mut first, || queue.next()).is_none());
                        assert!(app.intercept(&first));
                    }
                    let elapsed = begin.elapsed();
                    let end = scroll_position(view).y;
                    assert!(end > start || wheel::system_lines() == 0);
                    // Exercise RichEdit timers after the last wheel event.
                    let quiet = Instant::now();
                    while quiet.elapsed().as_millis() < 250 {
                        let mut m = MSG::default();
                        if unsafe { PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) } != 0 {
                            unsafe {
                                TranslateMessage(&m);
                                DispatchMessageW(&m);
                            }
                            assert_eq!(
                                scroll_position(view).y,
                                end,
                                "late scroll after {:?}",
                                quiet.elapsed()
                            );
                        } else {
                            std::thread::sleep(std::time::Duration::from_millis(1));
                        }
                    }
                    app.tab().unwrap().tick();
                    let after = scroll_position(view).y;
                    eprintln!(
                        "WHEEL sample={sample} dual={dual} batch={batch} burst72={elapsed:?} y={start}->{end}->{after}"
                    );
                    assert_eq!(end, after);
                    if dual {
                        assert_eq!(end, scroll_position(msg.hwnd).y);
                    }
                }
            }
        }
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}
