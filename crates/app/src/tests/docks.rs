use super::*;

#[gpui::test]
fn dock_board_groups_references_without_file_operations(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\pins", vec![file("a.txt", 1), file("b.txt", 2)]);
    let shell = Arc::new(FakeShell::default());
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::clone(&shell), r"C:\pins");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\pins"));
    cx.simulate_resize(gpui::size(gpui::px(1390.), gpui::px(960.)));
    cx.simulate_keystrokes("ctrl-a");
    click_drawn(cx, "docks-new");
    // Keep the source row clear of the floating title bar at every density.
    let title = cx.debug_bounds("dock-title-1").unwrap().center();
    let moved = title + gpui::point(gpui::px(260.), gpui::px(164.));
    cx.simulate_mouse_down(title, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(
        moved,
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::none(),
    );
    cx.simulate_mouse_up(moved, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    let drag =
        |cx: &mut VisualTestContext, from: gpui::Point<gpui::Pixels>, target: &'static str| {
            let to = cx.debug_bounds(target).unwrap().center();
            let mods = gpui::Modifiers::none();
            cx.simulate_mouse_down(from, gpui::MouseButton::Left, mods);
            for p in [from + gpui::point(gpui::px(30.), gpui::px(2.)), to] {
                cx.simulate_mouse_move(p, Some(gpui::MouseButton::Left), mods);
                cx.run_until_parked();
            }
            assert!(
                cx.update(|_, cx| cx.has_active_drag()),
                "drag from {from:?} to {to:?}"
            );
            cx.simulate_mouse_up(to, gpui::MouseButton::Left, mods);
            cx.run_until_parked();
        };
    let pins = |cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            let state = serde_json::to_value(ws.session_snapshot(cx).docks).unwrap();
            state["panels"][0]["tabs"][0]["Board"]["pins"]
                .as_array()
                .unwrap()
                .clone()
        })
    };
    let (bounds, row) = view.update(cx, |v, _| (v.list_bounds_for_test(), v.row_height()));
    drag(
        cx,
        gpui::point(bounds.left() + gpui::px(60.), bounds.top() + row * 0.5),
        "dock-slot-1-0-0-0",
    );
    assert_eq!(pins(cx).len(), 2);
    let from = cx.debug_bounds("dock-slot-1-0-1-0").unwrap().center();
    drag(cx, from, "dock-slot-1-0-0-0");
    assert_eq!(pins(cx).len(), 1);
    assert_eq!(pins(cx)[0]["files"].as_array().unwrap().len(), 2);
    side_menus::right_click(cx, "dock-slot-1-0-0-0");
    side_menus::pick(cx, &t!("dock.ungroup"));
    assert_eq!(pins(cx).len(), 2);
    side_menus::right_click(cx, "dock-slot-1-0-0-0");
    side_menus::pick(cx, &t!("dock.remove"));
    assert_eq!(pins(cx).len(), 1);
    assert!(shell.ops().is_empty());
}
#[gpui::test]
fn docks_sidebar_creates_hides_and_reopens(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\work", vec![file("a.txt", 2)]);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\work");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\work"));
    cx.simulate_resize(gpui::size(gpui::px(1250.), gpui::px(950.)));
    cx.run_until_parked();
    click_drawn(cx, "docks-new");
    assert!(cx.debug_bounds("dock-board-1-0").is_some());
    click_drawn(cx, "dock-hide");
    assert!(cx.debug_bounds("dock-1").is_none());
    click_drawn(cx, "dock-link-1");
    assert!(cx.debug_bounds("dock-1").is_some());
    cx.simulate_keystrokes("alt-q");
    assert!(cx.debug_bounds("dock-1").is_none());
    cx.simulate_keystrokes("alt-q alt-shift-q");
    assert!(cx.debug_bounds("dock-manager").is_some());
    cx.simulate_keystrokes("escape");
    assert!(cx.debug_bounds("dock-manager").is_none());
    click_drawn(cx, "dock-add-tab");
    side_menus::pick(cx, &t!("dock.preview"));
    assert!(cx.debug_bounds("dock-preview").is_some());
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    click_drawn(cx, "dock-add-tab");
    side_menus::pick(cx, &t!("dock.collect"));
    assert!(ws.update(cx, |ws, _| ws.active_view() != &view));
    assert!(cx.debug_bounds("dock-tab-1-2").is_some());
    side_menus::right_click(cx, "dock-tab-1-2");
    side_menus::pick(cx, &t!("dock.split"));
    assert!(cx.debug_bounds("dock-board-1-0").is_some());
    side_menus::right_click(cx, "dock-tab-1-2");
    side_menus::pick(cx, &t!("dock.back"));
    assert!(ws.update(cx, |ws, _| ws.active_view() == &view));
    let start = cx.debug_bounds("dock-title-1").unwrap().center();
    let end = gpui::point(gpui::px(4.), start.y);
    let mods = gpui::Modifiers::none();
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, mods);
    cx.simulate_mouse_move(end, Some(gpui::MouseButton::Left), mods);
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, mods);
    cx.run_until_parked();
    assert!(cx.debug_bounds("dock-title-1").is_none());
    click_drawn(cx, "dock-1");
    click_drawn(cx, "dock-pin");
    let saved = ws.update(cx, |ws, cx| {
        serde_json::to_value(ws.session_snapshot(cx).docks).unwrap()
    });
    assert_eq!(saved["panels"][0]["edge"], "Left");
    assert_eq!(saved["panels"][0]["pinned"], true);
}

#[gpui::test]
fn dock_more_button_is_visible_and_marks_active_layout(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\work", vec![file("a.txt", 2)]);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\work");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\work"));
    cx.simulate_resize(gpui::size(gpui::px(1250.), gpui::px(950.)));
    click_drawn(cx, "docks-new");
    assert!(cx.debug_bounds("dock-more").is_some());
    click_drawn(cx, "dock-more");
    let (labels, checks) = ws.update(cx, |ws, _| {
        (ws.menu_labels().unwrap(), ws.menu_checks().unwrap())
    });
    let active = |label: &str| {
        labels
            .iter()
            .position(|value| value == label)
            .map(|ix| checks[ix])
            .unwrap_or(false)
    };
    let pill = t!("dock.pill").into_owned();
    let float = t!("dock.float").into_owned();
    assert!(active(&pill));
    assert!(!active(&float));
    side_menus::pick(cx, &t!("dock.right"));
    side_menus::right_click(cx, "dock-1");
    side_menus::pick(cx, &t!("dock.reserve"));
    side_menus::right_click(cx, "dock-1");
    side_menus::pick(cx, &t!("dock.tool_left"));
    side_menus::right_click(cx, "dock-1");
    let marked = ws.update(cx, |ws, _| {
        ws.menu_labels()
            .unwrap()
            .into_iter()
            .zip(ws.menu_checks().unwrap())
            .filter_map(|(label, on)| on.then_some(label))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        marked,
        [t!("dock.right"), t!("dock.reserve"), t!("dock.tool_left")]
    );
}

#[gpui::test]
fn dock_leaves_the_window_snaps_and_returns_with_its_tabs(cx: &mut TestAppContext) {
    use gpui::{Modifiers, MouseButton, point, px};
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\work", vec![]);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\work");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\work"));
    cx.simulate_resize(gpui::size(px(1000.), px(800.)));
    click_drawn(cx, "docks-new");
    let state = |cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            serde_json::to_value(ws.session_snapshot(cx).docks).unwrap()["panels"][0].clone()
        })
    };
    let drag = |cx: &mut VisualTestContext, end| {
        let start = cx.debug_bounds("dock-title-1").unwrap().center();
        let mods = Modifiers::none();
        cx.simulate_mouse_down(start, MouseButton::Left, mods);
        cx.simulate_mouse_move(end, Some(MouseButton::Left), mods);
        cx.run_until_parked();
        cx.simulate_mouse_up(end, MouseButton::Left, mods);
        cx.run_until_parked();
    };
    let start = state(cx);
    drag(cx, point(px(1060.), px(310.)));
    assert!(state(cx)["desktop"].is_object());
    assert!(cx.debug_bounds("dock-1").is_none());
    let host = cx
        .cx
        .windows()
        .into_iter()
        .find(|w| crate::workspace::docks::is_host(*w))
        .unwrap();
    let mut desk = VisualTestContext::from_window(host, &cx.cx);
    desk.update(|w, _| w.activate_window());
    desk.run_until_parked();
    assert!(desk.debug_bounds("dock-board-1-0").is_some());
    drag(&mut desk, point(px(2100.), px(120.)));
    assert_eq!(state(cx)["edge"], "Right");
    assert_eq!(state(cx)["shown"], false);
    click_drawn(&mut desk, "dock-1");
    click_drawn(&mut desk, "dock-more");
    assert!(
        ws.update(cx, |ws, _| ws.menu_labels().unwrap())
            .contains(&t!("dock.to_window").into_owned())
    );
    side_menus::pick(&mut desk, &t!("dock.to_window"));
    cx.run_until_parked();
    assert!(state(cx)["desktop"].is_null());
    assert_eq!(state(cx)["tabs"], start["tabs"]);
    assert!(cx.debug_bounds("dock-board-1-0").is_some());
    assert!(!cx.cx.windows().contains(&host));
}

#[gpui::test]
fn desktop_dock_menu_uses_screen_edges_and_tracks_the_owner(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\work", vec![]);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\work");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\work"));
    cx.simulate_resize(gpui::size(gpui::px(1000.), gpui::px(800.)));
    click_drawn(cx, "docks-new");
    click_drawn(cx, "dock-more");
    side_menus::pick(cx, &t!("dock.to_screen"));
    let hosts = |cx: &VisualTestContext| {
        cx.cx
            .windows()
            .into_iter()
            .filter(|w| crate::workspace::docks::is_host(*w))
            .collect::<Vec<_>>()
    };
    assert_eq!(hosts(cx).len(), 1);
    let mut desk = VisualTestContext::from_window(hosts(cx)[0], &cx.cx);
    desk.update(|w, _| w.activate_window());
    desk.run_until_parked();
    for (label, edge) in [
        (t!("dock.left"), "Left"),
        (t!("dock.top"), "Top"),
        (t!("dock.bottom"), "Bottom"),
        (t!("dock.right"), "Right"),
    ] {
        click_drawn(&mut desk, "dock-more");
        side_menus::pick(&mut desk, &label);
        let state = ws.update(cx, |ws, cx| {
            serde_json::to_value(ws.session_snapshot(cx).docks).unwrap()
        });
        assert_eq!(state["panels"][0]["edge"], edge);
        assert!(desk.debug_bounds("dock-title-1").is_none());
        click_drawn(&mut desk, "dock-1");
        assert!(desk.debug_bounds("dock-title-1").is_some());
    }
    click_drawn(&mut desk, "dock-hide");
    cx.run_until_parked();
    assert!(hosts(cx).is_empty());
    click_drawn(cx, "dock-link-1");
    assert_eq!(hosts(cx).len(), 1);
    // The test's extra strong handle would keep the workspace alive after closing its window.
    drop(ws);
    cx.update(|w, _| w.remove_window());
    cx.run_until_parked();
    assert!(hosts(cx).is_empty());
}
