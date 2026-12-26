//! Verify the context menu editor and the menus it creates.

use super::menu_customize::{
    change, highlight, labels_at, menu_order_page, refresh, row_of, wait_level, wait_more_options,
};
use super::*;
use crate::settings::Settings;
use crate::shell::ShellMenuEntry;

/// The layout as built with a group `Tools` of `rows` in the place of the first of them.
fn with_group(rows: &[&str]) -> Vec<String> {
    let mut layout: Vec<String> = Vec::new();
    for token in crate::menu_layout::DEFAULT {
        if rows.first() == Some(&token) {
            layout.push("group:1:Tools".into());
            layout.extend(rows.iter().map(ToString::to_string));
            layout.push("/group".into());
        } else if token == "-" || !rows.contains(&token) {
            layout.push(token.to_owned());
        }
    }
    layout
}

/// What is in the group `key` in the stored layout, lines as "-".
fn inside(s: &Settings, key: &str) -> Vec<String> {
    let begins = format!("{key}:");
    s.menu_layout
        .iter()
        .skip_while(|t| !t.starts_with(&begins))
        .skip(1)
        .take_while(|t| *t != "/group")
        .cloned()
        .collect()
}

#[gpui::test]
fn add_group_and_toggle_its_custom_command(cx: &mut TestAppContext) {
    let cx = menu_order_page(cx);
    change(cx, |s| {
        s.commands.push(crate::custom_commands::CustomCommand {
            id: "1".into(),
            name: "Weigh it".into(),
            run: r"C:\Tools\weigh.exe {file}".into(),
            ..Default::default()
        })
    });
    refresh(cx);
    screen::click(cx, &t!("menuorder.add_group"));
    refresh(cx);
    assert!(
        settings(cx)
            .menu_layout
            .iter()
            .any(|entry| entry.starts_with("group:1:"))
    );
    let toggle = |cx: &mut VisualTestContext| {
        let pos = super::menu_customize::drawn(cx, "menu-editor-group-command-group:1-1").center();
        cx.simulate_click(pos, gpui::Modifiers::none());
        refresh(cx);
    };
    toggle(cx);
    assert_eq!(inside(&settings(cx), "group:1"), ["cmd:1"]);
    toggle(cx);
    assert!(inside(&settings(cx), "group:1").is_empty());
}
#[gpui::test]
fn rename_a_group_and_cancel_an_edit(cx: &mut TestAppContext) {
    let cx = menu_order_page(cx);
    change(cx, |s| s.menu_layout = with_group(&["shelf"]));
    refresh(cx);
    let click = |cx: &mut VisualTestContext, selector: &str| {
        let pos = super::menu_customize::drawn(cx, selector).center();
        cx.simulate_click(pos, gpui::Modifiers::none());
        refresh(cx);
    };
    click(cx, "menu-editor-group-rename-group:1");
    cx.simulate_input("Docs");
    click(cx, "menu-editor-group-save-group:1");
    assert!(
        settings(cx)
            .menu_layout
            .iter()
            .any(|entry| entry == "group:1:Docs")
    );
    click(cx, "menu-editor-group-rename-group:1");
    cx.simulate_input("Discard");
    cx.simulate_keystrokes("escape");
    refresh(cx);
    assert!(
        settings(cx)
            .menu_layout
            .iter()
            .any(|entry| entry == "group:1:Docs")
    );
}

#[gpui::test]
fn drag_a_row_into_a_group_and_ungroup_it(cx: &mut TestAppContext) {
    let cx = menu_order_page(cx);
    screen::click(cx, &t!("menuorder.add_group"));
    refresh(cx);
    let from = super::menu_customize::drawn(cx, "menu-editor entry shelf");
    let to = super::menu_customize::drawn(cx, "group-drop-group:1");
    super::menu_customize::drag(cx, from, to);
    assert_eq!(inside(&settings(cx), "group:1"), ["shelf"]);
    screen::click(cx, &t!("menuorder.group_apart"));
    refresh(cx);
    assert!(
        !settings(cx)
            .menu_layout
            .iter()
            .any(|entry| entry.starts_with("group:1:"))
    );
}

/// The menus show a group as a submenu with the rows the menu has of it, the arrows and Enter
/// working in it; one with none isn't there, nor one turned off.
#[gpui::test]
fn the_menus_show_a_group_as_a_submenu(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\g", vec![dir("docs"), file("a.txt", 1)]);
    let fake = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&fake), r"C:\g");
    wait_until(cx, &view, "load", loaded(r"C:\g"));
    let copy_path = t!("menu.copy_path").into_owned();
    let shelf = t!("menu.add_to_shelf").into_owned();
    change(cx, |s| {
        s.menu_layout = with_group(&["shelf", "-", "view", "-", "copy_path"]);
    });
    right_click(&view, cx, Some(1));
    let labels = menu_labels(&view, cx).unwrap();
    assert!(labels.contains(&"Tools ›".to_owned()), "{labels:?}");
    assert!(!labels.contains(&copy_path), "{labels:?}");
    highlight(cx, "Tools");
    cx.simulate_keystrokes("right");
    assert_eq!(
        labels_at(&view, cx, 1),
        [shelf, "—".to_owned(), copy_path.clone()]
    );
    cx.simulate_keystrokes("down enter");
    assert!(view.update(cx, |v, _| v.context_menu.open.is_none()));
    wait_shell("copy path", || fake.clipboard_text.lock().is_some());

    // Turned off, and with only what this menu hasn't.
    change(cx, |s| s.menu_hidden = vec!["group:1".into()]);
    right_click(&view, cx, Some(1));
    let labels = menu_labels(&view, cx).unwrap();
    assert!(!labels.contains(&"Tools ›".to_owned()), "{labels:?}");
    assert!(!labels.contains(&copy_path), "{labels:?}");
    cx.simulate_keystrokes("escape");
    change(cx, |s| {
        s.menu_hidden.clear();
        s.menu_layout = with_group(&["view"]);
    });
    right_click(&view, cx, Some(1));
    let labels = menu_labels(&view, cx).unwrap();
    assert!(!labels.contains(&"Tools ›".to_owned()), "{labels:?}");
}

/// Pinned commands of other programs go into a group too, there from the start or once they are
/// read: a group with only such a command is in the menu while the command is. A submenu among
/// them fills as it opens, the keyboard in it, and its rows run.
#[gpui::test]
fn pinned_commands_are_in_a_group(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\g", vec![file("a.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    *shell.lazy_submenus.lock() = vec![(
        "Give access to".into(),
        vec![ShellMenuEntry::Item {
            access: None,
            id: 30,
            verb: None,
            label: "Remove access".into(),
            enabled: true,
            checked: false,
            default: false,
            icon: None,
        }],
    )];
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), r"C:\g");
    wait_until(cx, &view, "load", loaded(r"C:\g"));
    change(cx, |s| {
        s.menu_pinned = vec!["Send to".into(), "Give access to".into()];
        let mut layout = with_group(&["shelf"]);
        let end = layout.iter().position(|t| t == "/group").unwrap();
        layout.insert(end, "pin:Send to".into());
        let more = layout.iter().position(|t| t == "more_options").unwrap();
        let only = ["group:2:Only", "pin:Give access to", "/group"].map(str::to_owned);
        layout.splice(more..more, only);
        s.menu_layout = layout;
    });
    right_click(&view, cx, Some(0));
    wait_more_options(&view, cx);
    let labels = menu_labels(&view, cx).unwrap();
    assert!(!labels.contains(&"Send to ›".to_owned()), "{labels:?}");
    let more = row_of(&view, cx, &format!("{} ›", t!("menu.more_options")));
    assert_eq!(labels[more - 1], "Only ›", "{labels:?}");
    highlight(cx, "Tools");
    cx.simulate_keystrokes("right");
    assert_eq!(
        labels_at(&view, cx, 1),
        [t!("menu.add_to_shelf").into_owned(), "Send to ›".to_owned()]
    );
    cx.simulate_keystrokes("left");

    highlight(cx, "Only");
    cx.simulate_keystrokes("right");
    assert_eq!(labels_at(&view, cx, 1), ["Give access to ›"]);
    cx.simulate_keystrokes("right");
    wait_level(&view, cx, 2, &["Remove access"]);
    let session = view
        .update(cx, |v, _| {
            v.context_menu.open.as_ref().unwrap().shell_state().1
        })
        .unwrap();
    cx.simulate_keystrokes("enter");
    wait_shell("ran the command in the group", || {
        !shell.shell_invoked.lock().is_empty()
    });
    assert_eq!(*shell.shell_invoked.lock(), [(session, 30)]);

    // Unpinned while the menu is open: the group with nothing left goes.
    right_click(&view, cx, Some(0));
    wait_more_options(&view, cx);
    view.update(cx, |v, cx| v.toggle_shell_pin("Give access to", cx));
    let labels = menu_labels(&view, cx).unwrap();
    assert!(!labels.contains(&"Only ›".to_owned()), "{labels:?}");
    assert!(labels.contains(&"Tools ›".to_owned()), "{labels:?}");
    view.update(cx, |v, cx| v.toggle_shell_pin("Send to", cx));
    highlight(cx, "Tools");
    cx.simulate_keystrokes("right");
    assert_eq!(
        labels_at(&view, cx, 1),
        [t!("menu.add_to_shelf").into_owned()]
    );
}
