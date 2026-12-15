use super::*;

fn draw(app: &mut App) {
    let r = app.bounds();
    assert!(app.fill_frame(r.right, r.bottom));
}

fn frame(app: &App, action: Action) -> RECT {
    app.hits
        .iter()
        .find(|(_, a)| *a == action)
        .expect("missing control")
        .0
}

#[test]
fn header_hit_targets_stay_still_and_do_not_overlap() {
    with_hidden_parent(|parent| {
        let mut app = App::from_settings(parent, None);
        for _ in 0..3 {
            let mut doc = document::Doc::default();
            doc.text = "# Heading\n\nDocument\n".into();
            app.add(doc, Mode::Read);
        }
        app.history.restore.push((3, PathBuf::from("pending.md")));
        for (dpi, width, english, side) in [
            (96, 790, true, true),
            (120, 790, false, true),
            (144, 915, true, true),
            (192, 1120, false, true),
            (96, 790, true, false),
            (96, 1560, true, true),
        ] {
            app.dpi = dpi;
            app.prefs.english = english;
            app.sidebar = side;
            unsafe {
                SetWindowPos(
                    parent,
                    null_mut(),
                    0,
                    0,
                    app.s(width),
                    app.s(594),
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
            app.layout();
            let mut positions = None;
            for mode in [Mode::Read, Mode::Live, Mode::Split, Mode::Source] {
                app.change(mode);
                draw(&mut app);
                assert!(app.hits.iter().any(|(_, a)| *a == RevealChapter));
                let controls = [
                    Switch(Mode::Read),
                    Switch(Mode::Live),
                    Switch(Mode::Split),
                    Switch(Mode::Source),
                    Dual,
                ];
                let left = controls.map(|a| frame(&app, a).left);
                assert_eq!(positions.get_or_insert(left), &left);
                assert!(left[0] >= app.area().left + app.s(74));
                for (i, (r, a)) in app.hits.iter().enumerate() {
                    if r.top >= app.s(HEADER) {
                        continue;
                    }
                    assert!(r.left >= 0 && r.right <= app.bounds().right && r.right > r.left);
                    assert!(
                        app.hit_action((r.left + r.right) / 2, (r.top + r.bottom) / 2) == Some(*a)
                    );
                    for (other, b) in &app.hits[..i] {
                        if matches!((a,b),(Close(x),Tab(y)) if x==y) {
                            continue;
                        }
                        assert!(
                            r.left >= other.right
                                || r.right <= other.left
                                || r.top >= other.bottom
                                || r.bottom <= other.top,
                            "overlap at width={width} dpi={dpi} mode={mode:?}, control {i} x={}..{} vs {}..{}",
                            r.left,
                            r.right,
                            other.left,
                            other.right
                        );
                    }
                }
            }
        }
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn locate_section_opens_only_its_ancestors_and_keeps_the_reading_position() {
    with_hidden_parent(|parent| {
        let mut app = App::from_settings(parent, None);
        let mut doc = document::Doc::default();
        doc.text = (0..45)
            .map(|i| format!("## Part {i}\n\n### Overview\n\nBody {i}\n\n"))
            .collect();
        app.add(doc, Mode::Read);
        app.action(Goto(41));
        let t = app.active().unwrap();
        let old_top = top(t.view);
        let item = t.page.outline[40].anchor.clone();
        let other = t.page.outline[42].anchor.clone();
        app.side_task(workspace::Task::Expand(false));
        set_text(app.browser.input, "Part 1");
        app.side_changed();
        app.action(Side);
        draw(&mut app);
        assert!(app.hits.iter().any(|(_, a)| *a == RevealChapter));
        app.action(RevealChapter);
        draw(&mut app);
        let t = app.active().unwrap();
        assert!(app.sidebar && app.browser.query().is_empty());
        assert!(!t.outline.folded.contains(&item));
        assert!(t.outline.folded.contains(&other));
        assert!(app.hits.iter().any(|(_, a)| *a == Goto(41)));
        assert_eq!(t.chapter, Some(41));
        assert_eq!(top(t.view), old_top);
        assert_eq!(t.history.len(), 1);
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn controls_release_space_on_start_and_find_fields_remain_inside_bounds() {
    with_hidden_parent(|parent| {
        let mut app = App::from_settings(parent, None);
        app.recent = vec![PathBuf::from("test.md")];
        draw(&mut app);
        assert!(app.area().left == 0);
        for a in [New, Open, RecentList, Recent(0), Settings, Theme] {
            let r = frame(&app, a);
            assert!(app.hit_action(r.left + 2, r.top + 2) == Some(a));
        }
        app.action(New);
        app.begin_find(true);
        draw(&mut app);
        let area = app.area();
        for field in [app.search, app.lookup.replace] {
            let r = frame(&app, FocusField(field));
            assert!(
                r.left > area.left && r.right < frame(&app, Lookup(0)).left && r.bottom < area.top
            );
            app.action(FocusField(field));
            assert_eq!(unsafe { GetFocus() }, field);
        }
        assert!(
            app.hit_action(frame(&app, Done).left + 1, frame(&app, Done).top + 1) == Some(Done)
        );
        app.action(Done);
        draw(&mut app);
        assert!(!app.hits.iter().any(|(_, a)| *a == FocusField(app.search)));
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}

#[test]
fn native_press_release_and_outline_jump() {
    with_hidden_parent(|parent| {
        let mut app = App::from_settings(parent, None);
        let mut doc = document::Doc::default();
        doc.text = (0..60)
            .map(|i| format!("## Section {i}\n\nParagraph\n\n"))
            .collect();
        app.add(doc, Mode::Read);
        draw(&mut app);
        let edge = app.rows() - 1;
        app.action(Goto(edge));
        assert!(app.active().unwrap().outline.first >= 3);
        app.action(Goto(0));
        draw(&mut app);
        let point = |a| {
            let r = frame(&app, a);
            (((r.top + r.bottom) / 2) << 16 | ((r.left + r.right) / 2)) as isize
        };
        let edit = point(Switch(Mode::Live));
        let src = point(Switch(Mode::Source));
        let last = point(Goto(edge));
        APP.with_borrow_mut(|slot| *slot = Some(app));
        let dispatch = |msg, pt| unsafe {
            window_proc(parent, msg, 0, pt);
        };
        dispatch(WM_LBUTTONDOWN, last);
        dispatch(WM_LBUTTONUP, last);
        APP.with_borrow(|slot| {
            let t = slot.as_ref().unwrap().active().unwrap();
            assert_eq!(t.chapter, Some(edge));
            assert_eq!(t.outline.first, 0);
        });
        dispatch(WM_LBUTTONDOWN, edit);
        dispatch(WM_LBUTTONUP, src);
        APP.with_borrow(|slot| {
            assert_eq!(slot.as_ref().unwrap().active().unwrap().mode, Mode::Read)
        });
        dispatch(WM_LBUTTONDOWN, edit);
        dispatch(WM_LBUTTONUP, edit);
        let app = APP.with_borrow_mut(Option::take).unwrap();
        assert_eq!(app.active().unwrap().mode, Mode::Live);
        assert!(app.pressed.is_none());
        unsafe {
            DeleteObject(app.search_font);
        }
    });
}
