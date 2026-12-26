//! The layout editor on the real window (`workspace/edit_layout.rs`, R-1 D): it opens from the
//! pen, the pane bar's menu and the command palette over the window as it is drawn, which takes
//! no clicks or keys meanwhile; its handles sit over the window's own buttons and headings, and
//! it draws its own pane bar with every button; Done keeps what changed and Esc puts it all
//! back; a drag moves a button live, the others making room and a line marking where it lands;
//! the tab strip's place is chosen in the dock; the bin hides and refuses; everything works from
//! the keyboard, and screen readers hear what moved; a split tab shows both panes, the other
//! faded; and the tip shows the first time only.

use std::borrow::Cow;
use std::sync::Arc;

use gpui::{Bounds, Modifiers, MouseButton, Pixels, point, px, size};

use super::*;
use crate::layout::{EditLayout, Item};
use crate::settings::{
    NavPlace, Settings, SettingsStore, SidebarSection, TabLayout, TabStripPlace,
};

const HERE: &str = r"C:\w";

fn settle(cx: &mut VisualTestContext) {
    for _ in 0..4 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn change(cx: &mut VisualTestContext, f: impl FnOnce(&mut Settings) + 'static) {
    cx.update(|_, cx| SettingsStore::global(cx).update(cx, |s, cx| s.update(f, cx)));
    settle(cx);
}

fn current(cx: &mut VisualTestContext) -> Settings {
    cx.update(|_, cx| SettingsStore::global(cx).read(cx).settings.clone())
}

fn drawn(cx: &mut VisualTestContext, selector: &str) -> bool {
    let id: &'static str = selector.to_owned().leak();
    cx.debug_bounds(id).is_some()
}

fn bounds(cx: &mut VisualTestContext, selector: &str) -> Bounds<Pixels> {
    let id: &'static str = selector.to_owned().leak();
    cx.debug_bounds(id)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

/// Whether the editor's handle `piece` sits over the window's own `real` control.
fn over(cx: &mut VisualTestContext, piece: &str, real: &str) -> bool {
    bounds(cx, piece).contains(&bounds(cx, real).center())
}

fn click(cx: &mut VisualTestContext, selector: &str) {
    let at = bounds(cx, selector).center();
    cx.simulate_click(at, Modifiers::none());
    settle(cx);
}

/// Whether a screen reader was told `text` (a status line read as it changes).
fn told(cx: &mut VisualTestContext, text: &str) -> bool {
    screen::connect(cx);
    settle(cx);
    screen::Screen::read(cx)
        .with_role("Status")
        .any(|n| n.label() == text)
}

/// What a screen reader reads as focused.
fn focused(cx: &mut VisualTestContext) -> Option<String> {
    screen::connect(cx);
    screen::Screen::read(cx)
        .focused()
        .map(|n| n.label().to_owned())
}

/// Tab until a screen reader reads `label` as focused.
fn tab_to(cx: &mut VisualTestContext, label: &str) {
    for _ in 0..60 {
        if focused(cx).as_deref() == Some(label) {
            return;
        }
        cx.simulate_keystrokes("tab");
        settle(cx);
    }
    panic!("Tab never reached {label}: on {:?}", focused(cx));
}

/// Takes what is drawn at `from` and holds it over the middle of `to`, as the mouse does;
/// returns where it is held.
fn hold(cx: &mut VisualTestContext, from: &str, to: &str) -> gpui::Point<Pixels> {
    let (from, to) = (bounds(cx, from), bounds(cx, to));
    cx.simulate_mouse_down(from.center(), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        from.center() + point(px(8.), px(-2.)),
        Some(MouseButton::Left),
        Modifiers::none(),
    );
    settle(cx);
    cx.simulate_mouse_move(to.center(), Some(MouseButton::Left), Modifiers::none());
    settle(cx);
    to.center()
}

/// Drags what is drawn at `from` to the middle of `to` and lets it go there.
fn drag(cx: &mut VisualTestContext, from: &str, to: &str) {
    let at = hold(cx, from, to);
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(cx);
}

/// A wide window on [`HERE`], the editor's tip already seen.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, Entity<Explorer>, &mut VisualTestContext) {
    let fs = FakeFs::new();
    fs.insert_dir(
        HERE,
        (0..3).map(|i| file(&format!("f{i}.txt"), 1)).collect(),
    );
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::new(FakeShell::default()), HERE);
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(HERE));
    cx.simulate_resize(size(px(1600.), px(900.)));
    change(cx, |st| st.layout_tip_seen = true);
    (ws, view, cx)
}

/// A window with folders in the file list, and the top favorites row enabled.
fn open_with_folders(
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, Entity<Explorer>, &mut VisualTestContext) {
    let fs = FakeFs::new();
    fs.insert_dir(HERE, vec![dir("a"), dir("b"), file("note.txt", 1)]);
    fs.insert_dir(r"C:\w\a", Vec::new());
    fs.insert_dir(r"C:\w\b", Vec::new());
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::new(FakeShell::default()), HERE);
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(HERE));
    cx.simulate_resize(size(px(1600.), px(900.)));
    change(cx, |st| {
        st.layout_tip_seen = true;
        st.favorites_top = true;
    });
    (ws, view, cx)
}

/// Selects the first file alone: Open, Cut, Copy, Rename and Delete show in the bar.
fn select_one(cx: &mut VisualTestContext, view: &Entity<Explorer>) {
    view.update(cx, |v, cx| {
        v.selection.clear();
        v.selection.select_name("f0.txt".into());
        cx.notify();
    });
    settle(cx);
}

/// The pen in the navigation group opens the editor.
fn edit(cx: &mut VisualTestContext) {
    click(cx, "edit-layout");
    assert!(drawn(cx, "layout-editor"), "the editor is open");
}

/// The pane bar's actions as stored.
fn actions(cx: &mut VisualTestContext) -> Vec<String> {
    current(cx).pane_bar_order.into_iter().take(9).collect()
}

/// What screen readers call a pane bar button on the editor's bar: with the state it shows in,
/// for one the bar draws only in some state.
fn read_as(key: &str, state: &str) -> String {
    t!("layout.moved", name = t!(key), position = t!(state)).into_owned()
}

#[gpui::test]
fn top_favorites_uses_three_rows_and_cancel_restores_the_layout(cx: &mut TestAppContext) {
    let (_, _, cx) = open(cx);
    change(cx, |s| {
        s.favorites = Some(vec![PathBuf::from(r"C:\home\Desktop")]);
        s.pinned = vec![PathBuf::from(HERE)];
    });
    let before = current(cx);
    edit(cx);
    click(cx, "layout-favorites-top");
    assert!(current(cx).favorites_top);
    assert!(drawn(cx, "top-favorites"));
    assert!(bounds(cx, "layout-top-navigation").bottom() <= bounds(cx, "layout-pane-bar").top());
    assert!(
        bounds(cx, "layout-region-nav-pane").bottom() <= bounds(cx, "layout-region-actions").top()
    );
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(current(cx).favorites_top, before.favorites_top);
    assert_eq!(current(cx).tab_layout, before.tab_layout);
    assert_eq!(current(cx).nav_pane_bar, before.nav_pane_bar);
    edit(cx);
    click(cx, "layout-favorites-top");
    click(cx, "layout-done");
    let title = bounds(cx, "strip-new-tab");
    let nav = bounds(cx, "pane-nav");
    let path = bounds(cx, "path-bar");
    let search = bounds(cx, "filter-box");
    let favorites = bounds(cx, "top-favorites");
    let navigation = bounds(cx, "top-navigation");
    let title_row = bounds(cx, "title-row");
    let title_gap = navigation.top() - title_row.bottom();
    let original = ((title_row.size.height - title.size.height)
        + (navigation.size.height - crate::theme::h_ctl()))
        / 2.;
    assert!(title.bottom() <= nav.top());
    assert!(
        title_gap > px(0.) && (title_gap - original).abs() <= px(0.5),
        "extra gap {title_gap:?} should equal the existing gap {original:?}"
    );
    assert!(nav.right() <= path.left() && path.right() <= search.left());
    assert!(path.bottom() <= favorites.top());
    assert!(favorites.bottom() <= bounds(cx, "sidebar-column").top());
    assert!(favorites.bottom() <= px(104.) + title_gap);
    assert!(search.size.width <= px(267.));
    assert!(bounds(cx, "sidebar-toggle").right() <= favorites.left());
    assert!(bounds(cx, "sidebar Desktop").top() >= favorites.bottom());
    assert!(!drawn(cx, "open-home"));
    assert!(!drawn(cx, "top-favorite-1"));
    click(cx, "sidebar-toggle");
    assert!(current(cx).sidebar_collapsed);
    click(cx, "sidebar-toggle");
    assert!(!current(cx).sidebar_collapsed);
    assert!(drawn(cx, "top-favorite-0"));
    assert!(drawn(cx, "new-folder"));
    cx.simulate_keystrokes("ctrl-f");
    settle(cx);
    assert!(drawn(cx, "path-bar") && drawn(cx, "filter-box"));
    cx.simulate_keystrokes("escape");
    settle(cx);
    edit(cx);
    click(cx, "layout-favorites-side");
    click(cx, "layout-done");
    assert!(!drawn(cx, "top-favorites"));
}

#[gpui::test]
fn top_favorites_new_folder_uses_the_configured_name_with_a_selection(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(HERE, vec![file("f0.txt", 1), file("f1.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    *shell.clock.lock() = Some([2026, 12, 16, 8, 3, 7]);
    apply_to_fake_fs(&fs, &shell);
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::clone(&shell), HERE);
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "folder", loaded(HERE));
    cx.simulate_resize(size(px(1200.), px(800.)));
    select_one(cx, &view);
    assert!(!drawn(cx, "new-folder"));
    change(cx, |s| {
        s.tab_layout = TabLayout::Horizontal;
        s.tab_strip_place = TabStripPlace::TitleBar;
        s.favorites_top = true;
        s.new_folder_name = "项目资料".into();
        s.new_name_format = crate::settings::NewNameFormat::IsoDatePrefix;
        crate::layout::put_nav_at(s, NavPlace::PaneBar);
    });
    select_one(cx, &view);
    assert!(bounds(cx, "new-folder").right() <= bounds(cx, "sel-open").left());
    assert!(bounds(cx, "top-favorites").right() <= bounds(cx, "new-folder").left());
    change(cx, |s| crate::layout::set_hidden(s, Item::NewFolder, true));
    assert!(!drawn(cx, "new-folder"));
    change(cx, |s| crate::layout::set_hidden(s, Item::NewFolder, false));
    cx.simulate_keystrokes("ctrl-a");
    settle(cx);
    assert_eq!(view.update(cx, |v, _| v.selection.len()), 2);
    click(cx, "new-folder");
    wait_until(cx, &view, "folder rename", |v| v.renaming.is_some());
    assert_eq!(
        shell.ops(),
        [FileOp::NewFolder {
            parent: PathBuf::from(HERE),
            name: "2026-12-16 项目资料".to_owned(),
        }]
    );
}

#[gpui::test]
fn top_favorites_opens_the_pin_the_home_destination_and_custom_tab(cx: &mut TestAppContext) {
    use crate::settings::NewTabAction;
    let fs = FakeFs::new();
    for folder in [HERE, r"C:\pin", r"C:\start", r"C:\new"] {
        fs.insert_many(folder, 1);
    }
    let (ws, cx) = setup_workspace(cx, fs, HERE);
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "folder", loaded(HERE));
    cx.simulate_resize(size(px(1080.), px(700.)));
    change(cx, |s| {
        s.tab_layout = TabLayout::Horizontal;
        s.tab_strip_place = TabStripPlace::TitleBar;
        s.favorites_top = true;
        s.favorites = Some(vec![PathBuf::from(r"C:\pin")]);
        s.home_button_folder = Some(PathBuf::from(r"C:\start"));
        s.new_tab = NewTabAction::CustomFolder;
        s.new_tab_folder = Some(PathBuf::from(r"C:\new"));
        crate::layout::put_nav_at(s, NavPlace::PaneBar);
    });
    let target = bounds(cx, "top-favorite-0");
    let edge = point(target.center().x, target.top() + px(1.));
    cx.simulate_click(edge, Modifiers::none());
    wait_until(cx, &view, "favorite", loaded(r"C:\pin"));
    settle(cx);
    let target = bounds(cx, "top-favorite-0");
    let fill = bounds(cx, "top-favorite-highlight-0");
    assert_eq!(target.size.height, crate::theme::h_ctl());
    assert_eq!(fill.size.height, crate::theme::h_ctl_sm());
    assert!((target.center().y - fill.center().y).abs() <= px(0.5));
    assert!(fill.top() > bounds(cx, "top-navigation").bottom());
    assert!(fill.bottom() < bounds(cx, "sidebar-column").top());
    click(cx, "nav-home");
    wait_until(cx, &view, "home folder", loaded(r"C:\start"));
    click(cx, "strip-new-tab");
    let other = ws.update(cx, |ws, _| ws.active_view().clone());
    assert_ne!(view.entity_id(), other.entity_id());
    wait_until(cx, &other, "new tab folder", loaded(r"C:\new"));
}

/// A folder added from the file-list menu is appended after the existing top-bar favorites,
/// including when the favorites already span tiles and the list.
#[gpui::test]
fn top_favorites_add_from_a_folder_menu_keeps_the_existing_order(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open_with_folders(cx);
    change(cx, |st| {
        st.favorites = Some(vec![PathBuf::from(r"C:\seed-tile")]);
        st.pinned = vec![PathBuf::from(r"C:\seed-list")];
    });
    right_click(&view, cx, Some(0));
    run_command(&view, cx, MenuCommand::TogglePin);
    settle(cx);
    let settings = current(cx);
    assert_eq!(settings.tiles(&[]), [PathBuf::from(r"C:\seed-tile")]);
    assert_eq!(
        settings.pinned,
        [PathBuf::from(r"C:\seed-list"), PathBuf::from(r"C:\w\a")]
    );
    for ix in 0..3 {
        assert!(drawn(cx, &format!("top-favorite-{ix}")));
    }
    assert!(bounds(cx, "top-favorite-0").right() <= bounds(cx, "top-favorite-1").left());
    assert!(bounds(cx, "top-favorite-1").right() <= bounds(cx, "top-favorite-2").left());
}

/// Dropping a folder on an existing top-bar favorite or on the row's trailing gap appends it to
/// the favorites. The source folder stays in the file list, so the drag is an add operation.
#[gpui::test]
fn folders_dropped_on_top_favorites_are_added_at_the_right(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open_with_folders(cx);
    change(cx, |st| {
        st.favorites = Some(vec![PathBuf::from(r"C:\seed")]);
    });
    let drop_row = |cx: &mut VisualTestContext, row, target| {
        tab_drag::start_row_drag(cx, &view, row);
        let to = bounds(cx, target).center();
        tab_drag::move_to(cx, to);
        tab_drag::release_at(cx, to, Modifiers::none());
        settle(cx);
    };
    drop_row(cx, 0, "top-favorite-0");
    let paths = |cx: &mut VisualTestContext| {
        let settings = current(cx);
        let mut all = settings.tiles(&[]);
        all.extend(settings.pinned);
        all
    };
    let seed = PathBuf::from(r"C:\seed");
    let a = PathBuf::from(r"C:\w\a");
    assert_eq!(paths(cx), [seed.clone(), a.clone()]);
    assert!(drawn(cx, "row-0"), "the source folder remains in the list");
    assert!(
        drawn(cx, "top-favorite-1"),
        "the appended favorite is visible"
    );

    drop_row(cx, 1, "top-favorites");
    drop_row(cx, 0, "top-favorites");
    drop_row(cx, 2, "top-favorites");
    assert_eq!(paths(cx), [seed, a, PathBuf::from(r"C:\w\b")]);
    assert!(drawn(cx, "top-favorite-2"), "a blank-row drop appends too");
    change(cx, |st| {
        st.favorites = Some(Vec::new());
        st.pinned.clear();
    });
    drop_row(cx, 0, "top-favorites");
    assert_eq!(paths(cx), [PathBuf::from(r"C:\w\a")]);
}

#[gpui::test]
fn sorting_top_favorites_crosses_tiles_and_rows_and_can_be_cancelled(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    change(cx, |st| {
        st.favorites_top = true;
        st.favorites = Some(vec![PathBuf::from(r"C:\a")]);
        st.pinned = vec![PathBuf::from(r"C:\b"), PathBuf::from(r"C:\c")];
    });
    let order = |cx: &mut VisualTestContext| {
        let s = current(cx);
        s.tiles(&[]).into_iter().chain(s.pinned).collect::<Vec<_>>()
    };
    let before = order(cx);
    drag(cx, "top-favorite-2", "top-favorite-0");
    assert_eq!(
        order(cx),
        [before[2].clone(), before[0].clone(), before[1].clone()]
    );
    drag(cx, "top-favorite-0", "top-favorites");
    assert_eq!(order(cx), before);
    drag(cx, "top-favorite-0", "top-favorite-1");
    assert_eq!(
        order(cx),
        [before[1].clone(), before[0].clone(), before[2].clone()]
    );
    let sorted = order(cx);
    let at = hold(cx, "top-favorite-2", "top-favorite-0");
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(cx);
    assert_eq!(order(cx), sorted);
}

/// Opened from a button's "Edit layout…", the editor lies over the window as it is: the panes,
/// the list and the bar stay drawn, its handles over the window's headings, its own bar over
/// the pane's. Shift+Alt moves a button there as outside it, the real bar drawing it in its new
/// place too, and Esc puts the arrangement back as it found it. Opened again from the pen, Done
/// keeps the move.
#[gpui::test]
fn done_keeps_the_changes_and_esc_puts_them_back(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    select_one(cx, &view);
    side_menus::right_click(cx, "toggle-preview");
    side_menus::pick(cx, &t!("layout.edit_menu"));
    settle(cx);
    assert!(drawn(cx, "layout-editor"));
    assert!(
        drawn(cx, "pane-row") && drawn(cx, "row-0"),
        "the window stays"
    );
    assert!(
        over(cx, "layout-pane-bar", "sel-cut"),
        "its bar over the pane's"
    );
    assert!(over(cx, "layout-piece-network", "network-header"));
    let cut = read_as("sel.cut", "layout.tag_selection");
    tab_to(cx, &cut);
    cx.simulate_keystrokes("alt-shift-left");
    settle(cx);
    assert_eq!(
        actions(cx),
        [
            "paste",
            "new_folder",
            "peer",
            "cut",
            "open",
            "copy",
            "rename",
            "batch_rename",
            "delete"
        ]
    );
    assert!(told(cx, &crate::layout::moved_text(Item::Cut, 3, 9)));
    assert_eq!(focused(cx), Some(cut.clone()), "the keyboard stays on it");
    assert!(
        bounds(cx, "sel-cut").left() < bounds(cx, "sel-open").left(),
        "the bar draws it where it went"
    );
    assert!(
        bounds(cx, "layout-piece-cut").left() < bounds(cx, "layout-piece-open").left(),
        "and the editor's bar"
    );

    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(!drawn(cx, "layout-editor"));
    assert!(current(cx).pane_bar_order.is_empty(), "put back");
    assert!(bounds(cx, "sel-open").left() < bounds(cx, "sel-cut").left());

    edit(cx);
    tab_to(cx, &cut);
    cx.simulate_keystrokes("alt-shift-left");
    settle(cx);
    click(cx, "layout-done");
    assert!(!drawn(cx, "layout-editor"));
    assert_eq!(actions(cx)[3], "cut", "kept");
}

/// The Shelf is a section of its own (#1028): picked up in the editor, it goes where it is let go.
/// It used to follow the pointer and then stay where it was (#1027).
#[gpui::test]
fn the_shelf_goes_where_it_is_let_go(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    edit(cx);
    assert!(drawn(cx, "layout-piece-shelf"), "the Shelf has its handle");
    hold(cx, "layout-piece-shelf", "layout-piece-this_pc");
    assert!(cx.update(|_, cx| cx.has_active_drag()), "it is picked up");
    let at = bounds(cx, "layout-piece-this_pc").center();
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(cx);
    click(cx, "layout-done");
    let order = current(cx).sidebar_order;
    let place = |key: &str| order.iter().position(|k| k == key);
    let (shelf, this_pc) = (place("shelf"), place("this_pc"));
    assert!(
        shelf.zip(this_pc).is_some_and(|(s, p)| s.abs_diff(p) == 1),
        "it went next to This PC: {order:?}"
    );
}

/// While the editor is open the window under it shows but doesn't act: a click on a file
/// doesn't select it, and the list's keys don't move in it.
#[gpui::test]
fn the_window_under_the_editor_takes_no_clicks_or_keys(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    edit(cx);
    click(cx, "row-0");
    cx.simulate_keystrokes("down ctrl-a");
    settle(cx);
    assert_eq!(view.update(cx, |v, _| v.selection.len()), 0);
    assert!(drawn(cx, "layout-editor"), "still open");
}

/// Held over another button, a dragged one takes its place in the real bar at once (the others
/// make room) and a line marks where it lands; let go, it stays there and screen readers hear
/// where.
#[gpui::test]
fn a_drag_moves_a_real_button_live_with_an_insertion_line(cx: &mut TestAppContext) {
    let (_ws, view, cx) = open(cx);
    select_one(cx, &view);
    edit(cx);
    assert!(!drawn(cx, "layout-insertion"));
    let at = hold(cx, "layout-piece-delete", "layout-piece-open");
    let moved = [
        "paste",
        "new_folder",
        "peer",
        "delete",
        "open",
        "cut",
        "copy",
        "rename",
        "batch_rename",
    ];
    assert_eq!(actions(cx), moved, "in its new place while held");
    assert!(drawn(cx, "layout-insertion"), "a line marks where it lands");
    assert!(
        bounds(cx, "sel-delete").left() < bounds(cx, "sel-open").left(),
        "the real bar made room"
    );
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(cx);
    assert!(!drawn(cx, "layout-insertion"));
    assert_eq!(actions(cx), moved);
    assert!(told(cx, &crate::layout::moved_text(Item::Delete, 3, 9)));
}

/// With nothing selected, the pane doesn't draw the selection's buttons nor the split view's:
/// the editor's bar draws them all the same, in their places, each read with the state it shows
/// in, and they drag into place like the rest. No list of their own is left under the bar.
#[gpui::test]
fn every_pane_bar_button_is_on_the_editors_bar(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    edit(cx);
    assert!(!drawn(cx, "layout-unshown"));
    let bar = bounds(cx, "layout-pane-bar");
    for piece in [
        "layout-piece-cut",
        "layout-piece-open",
        "layout-piece-sync",
        "layout-piece-new_folder",
        "layout-piece-sort",
    ] {
        assert!(
            bar.contains(&bounds(cx, piece).center()),
            "{piece} is on it"
        );
    }
    assert!(
        bounds(cx, "layout-piece-new_folder").left() < bounds(cx, "layout-piece-cut").left(),
        "in the order arranged"
    );
    screen::connect(cx);
    settle(cx);
    let cut = read_as("sel.cut", "layout.tag_selection");
    assert!(
        screen::Screen::read(cx)
            .with_role("Button")
            .any(|n| n.label() == cut),
        "read with the state it shows in"
    );
    drag(cx, "layout-piece-cut", "layout-piece-new_folder");
    assert_eq!(actions(cx)[..3], ["paste", "cut", "new_folder"]);
}

/// The dock offers the tabs' three places as pictures, with the tabs in the sidebar too (#388):
/// the title bar takes them from the sidebar at once, their own row takes them back, and the
/// sidebar again, from the mouse or the keyboard; screen readers hear where they went.
#[gpui::test]
fn the_tab_strip_goes_to_the_title_bar_and_back(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    edit(cx);
    assert_eq!(current(cx).tab_layout, TabLayout::Vertical);
    click(cx, "layout-strip-title");
    assert_eq!(
        current(cx).tab_layout,
        TabLayout::Horizontal,
        "moved on top"
    );
    assert_eq!(current(cx).tab_strip_place, TabStripPlace::TitleBar);
    assert!(
        drawn(cx, "title-drag"),
        "the window has the tabs in its title bar"
    );
    let tabs = t!("sidebar.tabs").into_owned();
    let said =
        |place: &str| t!("layout.moved", name = tabs.clone(), position = t!(place)).into_owned();
    assert!(told(cx, &said("layout.place_title_bar")));

    tab_to(cx, &t!("layout.place_own_row"));
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(current(cx).tab_strip_place, TabStripPlace::OwnRow);
    assert!(told(cx, &said("layout.place_own_row")));
    click(cx, "layout-done");
    // The panes' title row is "title-row" too; only the window's own (tabs in the title bar)
    // has the drag area.
    assert!(!drawn(cx, "title-drag"), "the tabs stay in their own row");
    assert!(drawn(cx, "tab-strip"));

    // And back to the sidebar, without leaving the editor for the sidebar's own button.
    edit(cx);
    click(cx, "layout-tabs-side");
    assert_eq!(current(cx).tab_layout, TabLayout::Vertical);
    assert!(told(cx, &said("settings.tabs_side")));
    click(cx, "layout-done");
    assert!(!drawn(cx, "tab-strip"), "the tabs are in the sidebar");
}

/// Dragged to the bin, a button or a section is hidden: the window stops drawing it, but in
/// the editor it keeps its place, faded; a click there shows it again. The tabs can't be hidden:
/// let go on the bin, they stay and it says why. Back can (#948). Done keeps what is still
/// hidden, and once closed the faded places are gone.
#[gpui::test]
fn the_bin_hides_and_a_click_shows(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    edit(cx);
    drag(cx, "layout-piece-sort", "layout-tray");
    assert_eq!(current(cx).pane_bar_hidden, ["sort"]);
    assert!(drawn(cx, "layout-piece-sort"), "kept in its place");
    assert!(told(cx, &crate::layout::hidden_text(Item::Sort, true)));
    drag(cx, "layout-piece-network", "layout-tray");
    assert_eq!(current(cx).hidden_sections, [SidebarSection::Network]);
    assert!(!drawn(cx, "network-header"));
    assert!(drawn(cx, "hidden-section-network"), "faded where it was");
    assert!(over(cx, "layout-piece-network", "hidden-section-network"));

    let refused = t!("layout.cant_hide", name = t!("sidebar.tabs")).into_owned();
    let at = hold(cx, "layout-piece-tabs", "layout-tray");
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    settle(cx);
    assert_eq!(
        current(cx).hidden_sections,
        [SidebarSection::Network],
        "the tabs stay"
    );
    assert!(told(cx, &refused));
    drag(cx, "layout-piece-back", "layout-tray");
    assert_eq!(current(cx).nav_hidden, ["back"]);
    click(cx, "layout-piece-back");
    assert!(current(cx).nav_hidden.is_empty());

    click(cx, "layout-piece-sort");
    assert!(current(cx).pane_bar_hidden.is_empty());
    assert!(told(cx, &crate::layout::hidden_text(Item::Sort, false)));
    click(cx, "layout-done");
    assert_eq!(current(cx).hidden_sections, [SidebarSection::Network]);
    assert!(!drawn(cx, "hidden-section-network"));
}

/// From the command palette's entry, without the mouse: Shift+Alt moves Back among the
/// buttons beside it and, past the end, on to the pane bar, alone; Tab goes on to Forward,
/// Delete on Refresh hides it (it stays where it is, faded), Enter shows it again; a screen
/// reader hears each, the keyboard staying where the item is. Esc puts it all back.
#[gpui::test]
fn the_editor_works_from_the_keyboard(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    assert!(
        crate::commands::find("edit_layout").is_some(),
        "in the palette"
    );
    cx.dispatch_action(EditLayout);
    settle(cx);
    assert!(drawn(cx, "layout-editor"));
    let back = t!("layout.back").into_owned();
    let refresh = t!("layout.refresh").into_owned();
    assert_eq!(focused(cx), Some(back.clone()), "on the first item");
    let place =
        |cx: &mut VisualTestContext, item| crate::layout::nav_item_place(item, &current(cx));

    cx.simulate_keystrokes("alt-shift-end");
    settle(cx);
    assert_eq!(
        crate::layout::nav_order(NavPlace::SidebarTop, &current(cx)).last(),
        Some(&Item::Back)
    );
    cx.simulate_keystrokes("alt-shift-right");
    settle(cx);
    assert_eq!(place(cx, Item::Back), NavPlace::PaneBar);
    assert_eq!(place(cx, Item::Forward), NavPlace::SidebarTop, "alone");
    let moved = t!(
        "layout.moved",
        name = &back,
        position = t!("layout.place_pane_bar")
    )
    .into_owned();
    assert!(told(cx, &moved));
    assert_eq!(focused(cx), Some(back), "the keyboard stays on it");
    assert!(drawn(cx, "pane-nav"), "the real bar has it");
    assert!(over(cx, "layout-piece-back", "back"));

    tab_to(cx, &refresh);
    cx.simulate_keystrokes("delete");
    settle(cx);
    assert_eq!(current(cx).nav_hidden, ["refresh"]);
    assert!(told(cx, &crate::layout::hidden_text(Item::Refresh, true)));
    let hidden_refresh = t!(
        "layout.moved",
        name = refresh.clone(),
        position = t!("layout.hidden_tag")
    )
    .into_owned();
    assert_eq!(focused(cx), Some(hidden_refresh), "still on it, hidden");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(current(cx).nav_hidden.is_empty());
    assert!(told(cx, &crate::layout::hidden_text(Item::Refresh, false)));
    assert_eq!(focused(cx), Some(refresh));

    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(!drawn(cx, "layout-editor"));
    assert_eq!(place(cx, Item::Back), NavPlace::SidebarTop);
    assert!(!drawn(cx, "pane-nav"));
}

/// #1690: wherever the editor opens, the keyboard is on something it shows, at once and all the way
/// round: over Home, which has no pane bar to arrange and closes by the sidebar's Back, and with
/// the sidebar collapsed, which has neither Back nor headings. It used to start on Back, drawn or
/// not, and then nothing was read and no ring showed.
#[gpui::test]
fn the_keyboard_is_always_on_something_the_editor_shows(cx: &mut TestAppContext) {
    /// What is read as focused, which is an item or a button of the editor: the editor itself, a
    /// group, says nothing of where the keyboard is.
    fn on(cx: &mut VisualTestContext, when: &str) -> String {
        screen::connect(cx);
        let screen = screen::Screen::read(cx);
        let at = screen.focused().expect("something has the keyboard");
        assert_ne!(at.role(), "Group", "{when}: on no item: {}", at.label());
        at.label().to_owned()
    }
    let (_ws, _view, cx) = open(cx);
    let walk = |cx: &mut VisualTestContext, place: &str| {
        cx.dispatch_action(EditLayout);
        settle(cx);
        assert!(drawn(cx, "layout-editor"), "{place}");
        let mut walked = vec![on(cx, place)];
        loop {
            cx.simulate_keystrokes("tab");
            settle(cx);
            let at = on(cx, &format!("{place}, after {walked:?}"));
            if at == walked[0] {
                break;
            }
            walked.push(at);
            assert!(walked.len() < 60, "{place}: never round: {walked:?}");
        }
        cx.simulate_keystrokes("escape");
        settle(cx);
        walked
    };
    let sidebar = t!("sidebar.network").into_owned();
    let bar = t!("layout.split").into_owned();
    let buttons = [t!("confirm.cancel"), t!("layout.done")].map(Cow::into_owned);
    let has = |walked: &[String], name: &str| walked.iter().any(|w| w == name);

    let walked = walk(cx, "a folder");
    assert!(has(&walked, &sidebar) && has(&walked, &bar), "{walked:?}");

    change(cx, |st| st.sidebar_collapsed = true);
    let walked = walk(cx, "the sidebar collapsed");
    assert!(!has(&walked, &sidebar) && has(&walked, &bar), "{walked:?}");
    assert!(buttons.iter().all(|b| has(&walked, b)), "{walked:?}");
    change(cx, |st| st.sidebar_collapsed = false);

    open_home(cx, true);
    settle(cx);
    let walked = walk(cx, "Home");
    assert_eq!(walked[0], t!("layout.back"), "Back, as over a folder");
    assert!(has(&walked, &sidebar) && !has(&walked, &bar), "{walked:?}");
    assert!(buttons.iter().all(|b| has(&walked, b)), "{walked:?}");
}

/// The arrows go from one to the next as Tab does, Home and End to the first and the last (#1690).
#[gpui::test]
fn the_arrows_walk_the_editor_too(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    cx.dispatch_action(EditLayout);
    settle(cx);
    for (keys, name) in [
        ("right", "layout.forward"),
        ("down", "layout.refresh"),
        ("left", "layout.forward"),
        ("up", "layout.back"),
        ("end", "layout.done"),
        ("home", "layout.back"),
    ] {
        cx.simulate_keystrokes(keys);
        settle(cx);
        assert_eq!(focused(cx), Some(t!(name).into_owned()), "{keys}");
    }
    assert!(
        crate::layout::is_all_builtin(&current(cx)),
        "the arrows alone move nothing"
    );
}

/// Closed, the editor gives the keyboard back to where it was: the sidebar, or the pane row's
/// button, not always the list (#1690).
#[gpui::test]
fn the_keyboard_goes_back_where_it_was(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    for area in ["sidebar", "toolbar"] {
        for _ in 0..6 {
            if sidebar_keys::keyboard_region(cx) == area {
                break;
            }
            cx.simulate_keystrokes("f6");
            settle(cx);
        }
        let before = sidebar_keys::keyboard_stop(cx);
        assert!(before.starts_with(area), "{before}");
        cx.dispatch_action(EditLayout);
        settle(cx);
        assert!(drawn(cx, "layout-editor"));
        cx.simulate_keystrokes("escape");
        settle(cx);
        assert_eq!(sidebar_keys::keyboard_stop(cx), before);
    }
}

/// The preview shows the editor's bar as the pane draws it in one state: with files selected,
/// the selection's buttons and not Paste or New folder; back to every button.
#[gpui::test]
fn the_preview_shows_the_bar_of_one_state(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    edit(cx);
    assert!(drawn(cx, "layout-piece-paste") && drawn(cx, "layout-piece-cut"));
    click(cx, "layout-scene-selected");
    assert!(drawn(cx, "layout-piece-cut") && !drawn(cx, "layout-piece-paste"));
    assert!(!drawn(cx, "layout-piece-sync"));
    click(cx, "layout-scene-all");
    assert!(drawn(cx, "layout-piece-paste") && drawn(cx, "layout-piece-sync"));
}

/// With the tabs on top and every section hidden, the sidebar has nothing to show: its column
/// goes, the panes take the window's width, its top row's buttons go to the pane bar and the
/// title row starts with the mark and Settings. While the layout editor is open the column comes
/// back with the hidden sections faded, so one can be shown again; shown, the column stays.
#[gpui::test]
fn an_empty_sidebar_goes_and_comes_back_to_edit(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    change(cx, |st| {
        st.tab_layout = TabLayout::Horizontal;
        for section in [
            SidebarSection::Home,
            SidebarSection::Favorites,
            SidebarSection::Tags,
            SidebarSection::RecycleBin,
            SidebarSection::Shelf,
            SidebarSection::PaperFolders,
            SidebarSection::Docks,
            SidebarSection::ThisPc,
            SidebarSection::Network,
        ] {
            st.set_hidden(section, true);
        }
    });
    assert!(!drawn(cx, "sidebar-column"), "nothing to show");
    assert!(drawn(cx, "window-lead") && drawn(cx, "title-settings"));
    assert!(drawn(cx, "pane-nav"), "Back and Forward in the pane bar");
    let nav = bounds(cx, "pane-nav");
    assert!(nav.left() < px(60.), "the panes take the width: {nav:?}");

    click(cx, "edit-layout");
    assert!(drawn(cx, "sidebar-column"), "back while editing");
    assert!(drawn(cx, "hidden-section-network"));
    assert!(drawn(cx, "hidden-section-tags"));
    click(cx, "layout-piece-network");
    assert!(
        current(cx)
            .hidden_sections
            .iter()
            .all(|s| *s != SidebarSection::Network)
    );
    click(cx, "layout-done");
    assert!(drawn(cx, "sidebar-column") && drawn(cx, "network-header"));
    assert!(!drawn(cx, "window-lead"));
}

/// A split tab shows both panes while the editor is open: it arranges the active one's bar,
/// and draws the same bar over the other's, following.
#[gpui::test]
fn a_split_tab_shows_both_panes_while_editing(cx: &mut TestAppContext) {
    let (ws, view, cx) = open(cx);
    view.update(cx, |_, cx| cx.emit(ExplorerEvent::ToggleSplit));
    settle(cx);
    assert_eq!(ws.update(cx, |ws, _| ws.pane_views().len()), 2);
    edit(cx);
    assert!(drawn(cx, "pane-gutter"), "both panes");
    let bar = bounds(cx, "layout-pane-bar");
    let other = bounds(cx, "layout-pane-bar-other");
    let gutter = bounds(cx, "pane-gutter").center().x;
    assert!(
        (bar.right() <= gutter) != (other.right() <= gutter),
        "one on each side: {bar:?} {other:?} {gutter:?}"
    );
    drag(cx, "layout-piece-sort", "layout-tray");
    assert_eq!(current(cx).pane_bar_hidden, ["sort"], "for both");
    click(cx, "layout-done");
    assert_eq!(ws.update(cx, |ws, _| ws.pane_views().len()), 2);
}

/// The first time the editor opens, a tip says how it works, recorded as shown at once; closed,
/// the editor stays open, and it doesn't show again (Esc doesn't bring it back).
#[gpui::test]
fn the_tip_shows_the_first_time_only(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    change(cx, |st| st.layout_tip_seen = false);
    edit(cx);
    assert!(drawn(cx, "layout-tip") && drawn(cx, "layout-dock"));
    assert!(
        !drawn(cx, "layout-hint"),
        "the tip stands in for the plain hint"
    );
    assert!(current(cx).layout_tip_seen, "recorded as shown");
    click(cx, "layout-tip-close");
    assert!(!drawn(cx, "layout-tip") && drawn(cx, "layout-editor"));
    assert!(drawn(cx, "layout-hint"), "the plain hint stays");
    cx.simulate_keystrokes("escape");
    settle(cx);
    assert!(current(cx).layout_tip_seen);
    edit(cx);
    assert!(!drawn(cx, "layout-tip") && drawn(cx, "layout-hint"));
}

/// The dock lies under the window's content, which it pushes up: it covers neither the file
/// list nor its status row, and it holds what the bar doesn't draw now and the tray. The
/// content the editor doesn't arrange is dimmed down to the dock, the regions carry their
/// names, and the pen's tooltip doesn't stay up through the mode. In a narrow, short window the
/// dock stays inside the window.
#[gpui::test]
fn the_dock_pushes_the_content_up_and_the_rest_is_dimmed(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    // The pointer rests on the pen, as when it is clicked: its tooltip may show.
    let pen = bounds(cx, "edit-layout").center();
    cx.simulate_mouse_move(pen, None, Modifiers::none());
    settle(cx);
    edit(cx);
    assert!(!drawn(cx, "tooltip-card"), "no tooltip while editing");
    let dock = bounds(cx, "layout-dock");
    assert!(
        bounds(cx, "status-row").bottom() <= dock.top() + px(0.5),
        "the status row is above the dock"
    );
    for part in ["layout-scene-all", "layout-tray", "layout-reset"] {
        assert!(
            dock.contains(&bounds(cx, part).center()),
            "{part} is in the dock"
        );
    }
    assert!(drawn(cx, "layout-scrim"), "the file list is dimmed");
    assert!(
        drawn(cx, "layout-edge"),
        "the window says it is being edited"
    );
    assert!(bounds(cx, "layout-scrim").bottom() <= dock.top() + px(0.5));
    for region in [
        "layout-region-sidebar",
        "layout-region-actions",
        "layout-region-nav",
        "layout-pane-bar",
    ] {
        assert!(drawn(cx, region), "{region} is outlined");
    }

    cx.simulate_resize(size(px(720.), px(480.)));
    settle(cx);
    let dock = bounds(cx, "layout-dock");
    let window = cx.update(|window, _| window.viewport_size());
    assert!(dock.right() <= window.width + px(0.5) && dock.bottom() <= window.height + px(0.5));
    assert!(
        dock.contains(&bounds(cx, "layout-done").center()),
        "Done stays reachable"
    );
}

/// The regions' and places' names never overlap one another and stay in the window, with the
/// tabs at the side or on top and in a short window; the sidebar's outline reaches its rows
/// under the last heading and stays in the window.
#[gpui::test]
fn the_region_names_stay_apart_and_in_the_window(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    let tags = [
        "layout-region-nav-tag",
        "layout-region-nav-pane-tag",
        "layout-region-sidebar-tag",
        "layout-region-pane-bar-tag",
        "layout-place-pane-bar-tag",
        "layout-place-sidebar-top-tag",
    ];
    let check = |cx: &mut VisualTestContext, case: &str| {
        let window = cx.update(|window, _| window.viewport_size());
        let shown: Vec<(&str, Bounds<Pixels>)> = tags
            .iter()
            .filter_map(|tag| cx.debug_bounds(tag).map(|at| (*tag, at)))
            .collect();
        assert!(shown.len() >= 3, "{case}: the regions are named");
        for (ix, (name, one)) in shown.iter().enumerate() {
            assert!(
                one.top() >= px(-0.5) && one.bottom() <= window.height + px(0.5),
                "{case}: {name} is in the window: {one:?}"
            );
            for (other_name, other) in &shown[ix + 1..] {
                assert!(
                    !one.intersects(other),
                    "{case}: {name} {one:?} overlaps {other_name} {other:?}"
                );
            }
        }
        let sidebar = bounds(cx, "layout-region-sidebar");
        assert!(
            sidebar.bottom() <= window.height,
            "{case}: the sidebar's outline is in"
        );
        let rows = bounds(cx, "sidebar-places-frame");
        assert!(
            sidebar.bottom() + px(0.5) >= rows.bottom().min(window.height - px(1.)),
            "{case}: the sidebar's outline reaches its rows"
        );
    };
    edit(cx);
    check(cx, "tabs at the side");
    click(cx, "layout-done");
    change(cx, |st| st.tab_layout = TabLayout::Horizontal);
    edit(cx);
    check(cx, "tabs on top");
    cx.simulate_resize(size(px(720.), px(480.)));
    settle(cx);
    check(cx, "short window");
}

#[gpui::test]
fn top_favorite_groups_fold_without_changing_favorite_slots(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    change(cx, |st| {
        st.favorites_top = true;
        st.favorites = Some(Vec::new());
        st.pinned = vec![
            PathBuf::from(r"C:\a"),
            PathBuf::from(r"C:\b"),
            PathBuf::from(r"C:\c"),
        ];
        let group = st
            .add_favorite_group(std::path::Path::new(r"C:\a"))
            .unwrap();
        st.move_favorite_to_group(std::path::Path::new(r"C:\c"), Some(&group));
    });
    let before = current(cx).pinned;
    assert!(drawn(cx, "top-favorite-group-0"));
    assert!(bounds(cx, "top-favorite-2").right() <= bounds(cx, "top-favorite-1").left());
    click(cx, "top-favorite-group-0");
    assert!(!drawn(cx, "top-favorite-0") && !drawn(cx, "top-favorite-2"));
    assert!(drawn(cx, "top-favorite-1"));
    click(cx, "top-favorite-group-0");
    assert!(drawn(cx, "top-favorite-0") && drawn(cx, "top-favorite-2"));
    assert_eq!(current(cx).pinned, before);
}

#[gpui::test]
fn grouping_from_the_bar_menu_names_the_group_and_can_be_undone(cx: &mut TestAppContext) {
    let (_ws, _view, cx) = open(cx);
    change(cx, |st| {
        st.favorites_top = true;
        st.favorites = Some(vec![PathBuf::from(r"C:\pin")]);
        st.pinned = Vec::new();
    });
    side_menus::right_click(cx, "top-favorite-0");
    side_menus::pick(cx, &t!("sidebar.create_group"));
    settle(cx);
    cx.simulate_input("Work");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(current(cx).favorite_groups[0].name, "Work");
    assert!(drawn(cx, "top-favorite-group-0"));
    side_menus::right_click(cx, "top-favorite-0");
    side_menus::pick(cx, &t!("sidebar.ungroup"));
    settle(cx);
    assert!(current(cx).favorite_groups.is_empty());
    assert!(drawn(cx, "top-favorite-0"));
}
