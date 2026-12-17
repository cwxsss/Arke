//! Tabs on top when there are many (#533, #541): titles stay readable, the strip scrolls with
//! buttons at its ends, and an inactive tab's hidden close button takes no room from its title
//! (`workspace/tabstrip.rs`).

use std::sync::Arc;

use gpui::{Bounds, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, px, size};

use super::*;
use crate::theme;

/// Every tab shows this folder name, the title measured in #533.
const NAME: &str = "Quarterly Reports 2026";

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn folder_named(name: &str, ix: usize) -> String {
    format!(r"C:\q{ix}\{name}")
}

fn folder(ix: usize) -> String {
    folder_named(NAME, ix)
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} drawn"))
}

/// `debug_bounds` takes static names.
fn tab_part(part: &str, ix: usize) -> &'static str {
    Box::leak(format!("{part}-{ix}").into_boxed_str())
}

/// Opens tabs on folders `from..to` after the ones already open, each waited on to list.
fn open_more(ws: &Entity<Workspace>, cx: &mut VisualTestContext, from: usize, to: usize) {
    open_more_named(ws, cx, NAME, from, to);
}

/// [`open_more`] on folders named `name`.
fn open_more_named(
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    name: &str,
    from: usize,
    to: usize,
) {
    for ix in from..to {
        let path = folder_named(name, ix);
        ws.update_in(cx, |ws, window, cx| {
            let at = ws.tab_views().count();
            ws.open_tab(PathBuf::from(&path), at, true, window, cx);
        });
        let view = ws.update(cx, |ws, _| ws.active_view().clone());
        wait_until(cx, &view, "load", loaded(&path));
    }
}

/// Tabs on top with `tabs` tabs open (of `folders` folders named [`NAME`]) in a window `width`
/// wide; the first tab is active.
fn strip_with_tabs(
    cx: &mut TestAppContext,
    folders: usize,
    tabs: usize,
    width: f32,
) -> (Entity<Workspace>, &mut VisualTestContext) {
    strip_with_names(cx, NAME, folders, tabs, width)
}

/// [`strip_with_tabs`] on folders named `name`.
fn strip_with_names<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
    folders: usize,
    tabs: usize,
    width: f32,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let fs = FakeFs::new();
    for ix in 0..folders {
        fs.insert_many(folder_named(name, ix), 1);
    }
    let (ws, cx) = setup_workspace_with(
        cx,
        fs,
        Arc::new(FakeShell::default()),
        &folder_named(name, 0),
    );
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(&folder_named(name, 0)));
    cx.update(|_, cx| {
        crate::settings::SettingsStore::global(cx).update(cx, |s, cx| {
            s.update(
                |st| st.tab_layout = crate::settings::TabLayout::Horizontal,
                cx,
            );
        });
    });
    open_more_named(&ws, cx, name, 1, tabs);
    ws.update_in(cx, |ws, window, cx| ws.activate(0, window, cx));
    cx.simulate_resize(size(px(width), px(700.)));
    settle(cx);
    (ws, cx)
}

/// How wide `text` is in the UI font at the tabs' size.
fn text_width(cx: &mut VisualTestContext, text: &str) -> Pixels {
    text_width_at(cx, text, theme::fs_14())
}

/// How wide `text` is in the UI font at `size`.
fn text_width_at(cx: &mut VisualTestContext, text: &str, size: Pixels) -> Pixels {
    cx.update(|window, _| {
        let run = gpui::TextRun {
            len: text.len(),
            font: theme::ui_font_at(gpui::FontWeight::NORMAL),
            color: gpui::Hsla::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        window
            .text_system()
            .shape_line(
                gpui::SharedString::from(text.to_owned()),
                size,
                &[run],
                None,
            )
            .width
    })
}

/// The first `chars` characters of the title and the ellipsis after them.
fn title_start(cx: &mut VisualTestContext, chars: usize) -> Pixels {
    let start: String = NAME.chars().take(chars).collect();
    text_width(cx, &format!("{start}\u{2026}"))
}

fn offset(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Pixels {
    ws.update(cx, |ws, _| ws.strip_offset_for_test())
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(cx);
}

fn setting_close_gestures(cx: &mut VisualTestContext, double: bool, right: bool) {
    cx.update(|_, cx| {
        crate::settings::SettingsStore::global(cx).update(cx, |s, cx| {
            s.update(
                |st| {
                    st.double_click_close_tab = double;
                    st.right_click_close_tab = right;
                },
                cx,
            );
        });
    });
    settle(cx);
}

fn double_click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    for click_count in [1, 2] {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::none(),
            click_count,
        });
    }
    settle(cx);
}

fn right_click(cx: &mut VisualTestContext, at: Point<Pixels>, modifiers: Modifiers) {
    cx.simulate_mouse_down(at, MouseButton::Right, modifiers);
    cx.simulate_mouse_up(at, MouseButton::Right, modifiers);
    settle(cx);
}

#[gpui::test]
fn double_click_closes_a_horizontal_tab_when_enabled(cx: &mut TestAppContext) {
    let (ws, cx) = strip_with_tabs(cx, 2, 2, 1200.);
    setting_close_gestures(cx, true, false);
    let at = bounds(cx, "tab-1").center();
    double_click(cx, at);
    assert_eq!(ws.update(cx, |ws, _| ws.tab_views().count()), 1);
}

#[gpui::test]
fn right_click_closes_a_horizontal_tab_when_enabled(cx: &mut TestAppContext) {
    let (ws, cx) = strip_with_tabs(cx, 2, 2, 1200.);
    setting_close_gestures(cx, false, true);
    let at = bounds(cx, "tab-1").center();
    right_click(cx, at, Modifiers::none());
    assert_eq!(ws.update(cx, |ws, _| ws.tab_views().count()), 1);
}

#[gpui::test]
fn shift_right_click_keeps_the_tab_menu_when_right_close_is_enabled(cx: &mut TestAppContext) {
    let (ws, cx) = strip_with_tabs(cx, 2, 2, 1200.);
    setting_close_gestures(cx, false, true);
    let at = bounds(cx, "tab-1").center();
    right_click(cx, at, Modifiers::shift());
    assert_eq!(ws.update(cx, |ws, _| ws.tab_views().count()), 2);
    let labels = super::side_menus::labels(cx).expect("Shift+right-click opens the tab menu");
    assert!(
        labels
            .iter()
            .any(|label| label == &t!("sidebar.close_tab").into_owned()),
        "{labels:?}"
    );
    cx.simulate_keystrokes("escape");
    settle(cx);
}

#[gpui::test]
fn close_gestures_leave_pinned_and_vertical_tabs_alone(cx: &mut TestAppContext) {
    let (ws, cx) = strip_with_tabs(cx, 2, 2, 1200.);
    setting_close_gestures(cx, true, true);
    ws.update(cx, |ws, cx| ws.toggle_pin(1, cx));
    settle(cx);
    // Pinning moves the tab into the pinned prefix, so it is tab 0 now.
    let at = bounds(cx, "tab-0").center();
    double_click(cx, at);
    right_click(cx, at, Modifiers::none());
    assert_eq!(ws.update(cx, |ws, _| ws.tab_views().count()), 2);
    cx.simulate_keystrokes("escape");
    settle(cx);

    cx.update(|_, cx| {
        crate::settings::SettingsStore::global(cx).update(cx, |s, cx| {
            s.update(
                |st| st.tab_layout = crate::settings::TabLayout::Vertical,
                cx,
            );
        });
    });
    settle(cx);
    cx.simulate_resize(size(px(1200.), px(1080.)));
    settle(cx);
    let at = bounds(cx, "tab-1").center();
    double_click(cx, at);
    right_click(cx, at, Modifiers::none());
    assert_eq!(ws.update(cx, |ws, _| ws.tab_views().count()), 2);
    cx.simulate_keystrokes("escape");
    settle(cx);
}

/// #533: twelve tabs in a 1200 px window used to shrink to "Qu…". They now stop at the minimum
/// width and the strip scrolls, so each title keeps a dozen characters on an inactive tab and
/// most of that with the close button showing.
#[gpui::test]
fn many_tabs_keep_readable_titles(cx: &mut TestAppContext) {
    let (ws, cx) = strip_with_tabs(cx, 12, 12, 1200.);
    assert!(
        ws.update(cx, |ws, _| ws.strip_max_offset_for_test()) > px(0.),
        "twelve tabs overflow the strip"
    );
    let inactive_room = title_start(cx, 12);
    let active_room = title_start(cx, 10);
    for ix in 0..12 {
        let tab = bounds(cx, tab_part("tab", ix));
        assert!(
            tab.size.width >= theme::scaled_px(160.) - px(0.5),
            "tab {ix} stops at the minimum width: {tab:?}"
        );
        let title = bounds(cx, tab_part("tab-title", ix)).size.width;
        let room = if ix == 0 { active_room } else { inactive_room };
        assert!(
            title >= room,
            "tab {ix}'s title has {title:?}, wanted at least {room:?}"
        );
    }
}

/// An inactive tab's close button is hidden and leaves the title its room; it takes it only
/// while the pointer rests on the tab (#533).
#[gpui::test]
fn an_inactive_tab_keeps_the_close_buttons_room(cx: &mut TestAppContext) {
    let (_ws, cx) = strip_with_tabs(cx, 3, 3, 1200.);
    let active = bounds(cx, "tab-title-0").size.width;
    let inactive = bounds(cx, "tab-title-1").size.width;
    let tab_active = bounds(cx, "tab-0").size.width;
    let tab_inactive = bounds(cx, "tab-1").size.width;
    assert!(
        (tab_active - tab_inactive).abs() < px(0.5),
        "the tabs are as wide: {tab_active:?} and {tab_inactive:?}"
    );
    assert!(
        inactive >= active + theme::s_20(),
        "the inactive title ({inactive:?}) has the close button's room the active one ({active:?}) gives up"
    );

    // The pointer on the inactive tab: its close button shows and the title gives way.
    let tab = bounds(cx, "tab-1");
    let at = Point::new(tab.left() + px(20.), tab.center().y);
    cx.simulate_mouse_move(at, None, Modifiers::none());
    settle(cx);
    let hovered = bounds(cx, "tab-title-1").size.width;
    assert!(
        (hovered - active).abs() < px(0.5),
        "under the pointer the title is as wide as the active one's: {hovered:?}, {active:?}"
    );

    // And back once the pointer leaves the strip.
    cx.simulate_mouse_move(Point::new(px(600.), px(500.)), None, Modifiers::none());
    settle(cx);
    let left = bounds(cx, "tab-title-1").size.width;
    assert!(
        (left - inactive).abs() < px(0.5),
        "the room comes back: {left:?}, {inactive:?}"
    );
}

/// Whether the strip can scroll back and forward, as its buttons show it.
fn edges(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (bool, bool) {
    ws.update(cx, |ws, _| ws.strip_edges_for_test())
}

/// #541: the scroll buttons show only while the tabs overflow, sit at both ends of the tabs, are
/// dimmed at the ends, and step the strip about a tab at a time.
#[gpui::test]
fn scroll_buttons_show_when_the_tabs_overflow(cx: &mut TestAppContext) {
    let (ws, cx) = strip_with_tabs(cx, 14, 3, 1200.);
    assert!(
        cx.debug_bounds("strip-scroll-left").is_none()
            && cx.debug_bounds("strip-scroll-right").is_none(),
        "three tabs fit: no buttons"
    );

    open_more(&ws, cx, 3, 14);
    ws.update_in(cx, |ws, window, cx| ws.activate(0, window, cx));
    settle(cx);
    let tabs = bounds(cx, "tab-strip-tabs");
    let left = bounds(cx, "strip-scroll-left");
    let right = bounds(cx, "strip-scroll-right");
    assert!(
        left.right() <= tabs.left() + px(0.5) && right.left() >= tabs.right() - px(0.5),
        "the buttons at both ends of the tabs: {left:?} {tabs:?} {right:?}"
    );
    assert_eq!(offset(&ws, cx), px(0.), "the first tab, active, is in view");
    assert_eq!(edges(&ws, cx), (false, true), "only forward at the start");
    // "All tabs" right after them, before "+", as in the title bar (#318).
    let all = bounds(cx, "all-tabs");
    let new_tab = bounds(cx, "strip-new-tab");
    assert!(
        all.left() >= right.right() - px(0.5) && all.right() <= new_tab.left() + px(0.5),
        "between the forward button and +: {right:?} {all:?} {new_tab:?}"
    );

    // Back at the start does nothing.
    press(cx, left.center());
    assert_eq!(offset(&ws, cx), px(0.));

    // Forward: about one tab.
    let step = bounds(cx, "tab-1").size.width + theme::s_4();
    press(cx, right.center());
    let moved = -offset(&ws, cx);
    assert!(
        moved > px(0.) && moved <= step + px(1.),
        "one press moves about a tab: {moved:?} of {step:?}"
    );
    assert_eq!(edges(&ws, cx), (true, true));

    // On to the end, where forward stops.
    let max = ws.update(cx, |ws, _| ws.strip_max_offset_for_test());
    for _ in 0..20 {
        if offset(&ws, cx) <= -max + px(0.5) {
            break;
        }
        let at = bounds(cx, "strip-scroll-right").center();
        press(cx, at);
    }
    assert!(offset(&ws, cx) <= -max + px(0.5), "the end is reached");
    assert_eq!(edges(&ws, cx), (true, false), "only back at the end");
    let end = offset(&ws, cx);
    let at = bounds(cx, "strip-scroll-right").center();
    press(cx, at);
    assert_eq!(offset(&ws, cx), end, "forward at the end does nothing");
    let last = tab_part("tab", 13);
    let last_tab = bounds(cx, last);
    assert!(
        last_tab.right() <= tabs.right() + px(1.),
        "the last tab shows: {last_tab:?} in {tabs:?}"
    );

    // Back steps toward the start again.
    let at = bounds(cx, "strip-scroll-left").center();
    press(cx, at);
    assert!(offset(&ws, cx) > end, "back moves toward the start");

    // Switching tabs still brings the active one into view.
    for ix in [5, 0] {
        ws.update_in(cx, |ws, window, cx| ws.activate(ix, window, cx));
        settle(cx);
    }
    let first = bounds(cx, "tab-0");
    assert!(
        first.left() >= tabs.left() - px(1.),
        "the active tab is scrolled into view: {first:?} in {tabs:?}"
    );

    // Fewer tabs again: the buttons go.
    for _ in 0..11 {
        ws.update_in(cx, |ws, window, cx| {
            let last = ws.tab_views().count() - 1;
            ws.close_tab(last, window, cx);
        });
    }
    settle(cx);
    assert!(
        cx.debug_bounds("strip-scroll-left").is_none()
            && cx.debug_bounds("strip-scroll-right").is_none(),
        "three tabs fit again: no buttons"
    );
    assert!(cx.debug_bounds("all-tabs").is_none(), "nor the list");
}

/// A tab on the strip shows its folder's full path on hover, as a tab in the sidebar does; the
/// tabs keep their width and the strip its scroll buttons.
#[gpui::test]
fn a_tab_on_the_strip_shows_its_path_on_hover(cx: &mut TestAppContext) {
    let (ws, cx) = strip_with_tabs(cx, 14, 14, 1200.);
    let tab = bounds(cx, "tab-1");
    assert!(
        tab.size.width >= theme::scaled_px(160.) - px(0.5),
        "{tab:?}"
    );
    assert!(cx.debug_bounds("strip-scroll-right").is_some());
    assert_eq!(
        ws.update(cx, |ws, cx| ws.tab_tip(1, cx)),
        Some(folder(1)),
        "the full path"
    );
    // Over the title, clear of the close button at the tab's end.
    let at = Point {
        x: tab.left() + px(24.),
        y: tab.center().y,
    };
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(800));
    settle(cx);
    assert!(
        cx.debug_bounds("tooltip-card").is_some(),
        "the path, on hover"
    );
    let away = Point {
        x: px(1100.),
        y: px(650.),
    };
    cx.simulate_mouse_move(away, None, Modifiers::none());
    settle(cx);
    assert!(
        cx.debug_bounds("tooltip-card").is_none(),
        "gone with the pointer"
    );
}

/// #1513: a pinned tab on top is as wide as its title needs, up to a normal tab's width, so
/// there is room for the whole name while the strip has room, and no more. It was a fixed
/// 132 px, which cut a name of ten characters whatever the window's width.
#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn a_pinned_tab_on_top_shows_its_whole_title_while_there_is_room(cx: &mut TestAppContext) {
    const TITLE: &str = "Reports 2026";
    let (ws, cx) = strip_with_names(cx, TITLE, 2, 2, 1400.);
    ws.update(cx, |ws, cx| ws.toggle_pin(0, cx));
    settle(cx);
    // Pinned tabs are drawn smaller than the others.
    let wanted = text_width_at(cx, TITLE, theme::fs_13());
    let title = bounds(cx, tab_part("tab-title", 0)).size.width;
    assert!(
        title >= wanted - px(0.5),
        "the pinned tab's title has {title:?}, the whole name takes {wanted:?}"
    );
    assert!(
        title <= wanted + px(4.),
        "and no more than it needs: {title:?} for {wanted:?}"
    );
}
#[gpui::test]
#[cfg_attr(not(windows), ignore = "written with Windows paths")]
fn a_pinned_title_in_the_three_row_layout_uses_its_measured_width(cx: &mut TestAppContext) {
    use crate::settings::{SettingsStore, TabStripPlace};
    const TITLE: &str = "项目资料 2026";
    let (ws, cx) = strip_with_names(cx, TITLE, 2, 2, 1400.);
    cx.update(|_, cx| {
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(
                |s| {
                    s.favorites_top = true;
                    s.tab_strip_place = TabStripPlace::TitleBar;
                    crate::layout::put_nav_at(s, crate::settings::NavPlace::PaneBar);
                },
                cx,
            );
        });
    });
    ws.update(cx, |ws, cx| ws.toggle_pin(0, cx));
    settle(cx);
    let wanted = text_width_at(cx, TITLE, theme::fs_13());
    let title = bounds(cx, tab_part("tab-title", 0)).size.width;
    assert!((title - wanted).abs() <= px(4.), "{title:?} for {wanted:?}");
    assert!(bounds(cx, "strip-new-tab").top() < bounds(cx, "top-navigation").top());
    cx.simulate_resize(size(px(580.), px(700.)));
    settle(cx);
    assert!(bounds(cx, "tab-1").right() <= bounds(cx, "strip-new-tab").left() + px(1.));
}
