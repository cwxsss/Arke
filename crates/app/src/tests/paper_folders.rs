use super::*;
use crate::papers::{Library, PaperStore};

fn library(cx: &mut VisualTestContext) -> Library {
    cx.update(|_, cx| PaperStore::global(cx).read(cx).library.clone())
}

#[gpui::test]
fn paper_references_follow_a_folder_move_undo_and_redo(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\work", vec![dir("docs")]);
    fs.insert_dir(r"C:\dest", vec![]);
    let shell = Arc::new(FakeShell::default());
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), r"C:\work");
    wait_until(cx, &view, "load", loaded(r"C:\work"));
    let old = PathBuf::from(r"C:\work\docs\report.txt");
    let new = PathBuf::from(r"C:\dest\docs\report.txt");
    cx.update(|_, cx| {
        PaperStore::global(cx).update(cx, |store, _| {
            let id = store.library.create(None);
            store.library.add(id, vec![(old.clone(), false)]);
        });
    });
    view.update(cx, |v, cx| {
        v.run_op(
            FileOp::Move {
                sources: vec![PathBuf::from(r"C:\work\docs")],
                dest: PathBuf::from(r"C:\dest"),
            },
            crate::explorer::ops::OpFollowUp::default(),
            cx,
        );
    });
    wait_until(cx, &view, "move", |v| v.running.count() == 0);
    assert_eq!(library(cx).folders[0].items[0].path, new);
    cx.simulate_keystrokes("ctrl-z");
    wait_until(cx, &view, "undo move", |v| v.running.count() == 0);
    assert_eq!(library(cx).folders[0].items[0].path, old);
    cx.simulate_keystrokes("ctrl-y");
    wait_until(cx, &view, "redo move", |v| v.running.count() == 0);
    assert_eq!(library(cx).folders[0].items[0].path, new);
}

#[gpui::test]
fn paper_keeps_three_rows_and_uses_virtual_parents(cx: &mut TestAppContext) {
    use crate::settings::{NavPlace, SettingsStore, TabLayout, TabStripPlace};
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\papers", vec![]);
    fs.insert_dir(r"C:\pin", vec![]);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\papers");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\papers"));
    cx.simulate_resize(gpui::size(gpui::px(1120.), gpui::px(800.)));
    cx.update(|_, cx| {
        SettingsStore::global(cx).update(cx, |s, cx| {
            s.update(
                |s| {
                    s.tab_layout = TabLayout::Horizontal;
                    s.tab_strip_place = TabStripPlace::TitleBar;
                    s.favorites_top = true;
                    s.favorites = Some(vec![PathBuf::from(r"C:\pin")]);
                    crate::layout::put_nav_at(s, NavPlace::PaneBar);
                },
                cx,
            )
        });
    });
    cx.run_until_parked();
    let normal = cx.debug_bounds("top-navigation").unwrap();
    let commands = cx.debug_bounds("top-commands").unwrap();
    click_drawn(cx, "new-paper-folder");
    assert_eq!(cx.debug_bounds("top-navigation"), Some(normal));
    assert_eq!(cx.debug_bounds("top-commands"), Some(commands));
    assert!(cx.debug_bounds("title-row").unwrap().bottom() <= normal.top());
    assert!(normal.bottom() <= commands.top());
    assert!(cx.debug_bounds("sidebar-toggle").unwrap().bottom() <= commands.bottom());
    assert!(commands.bottom() <= cx.debug_bounds("sidebar-column").unwrap().top());
    assert!(commands.bottom() <= cx.debug_bounds("paper-items").unwrap().top());
    assert!(
        cx.debug_bounds("paper-path").unwrap().right()
            <= cx.debug_bounds("paper-filter").unwrap().left()
    );
    assert!(
        cx.debug_bounds("top-favorite-0").unwrap().right()
            <= cx.debug_bounds("paper-add").unwrap().left()
    );
    assert!(cx.debug_bounds("new-folder").is_none());
    click_drawn(cx, "paper-child");
    assert_eq!(ws.update(cx, |ws, _| ws.shown_paper_id()), Some(2));
    click_drawn(cx, "paper-crumb-1");
    assert_eq!(ws.update(cx, |ws, _| ws.shown_paper_id()), Some(1));
    click_drawn(cx, "paper-sub-2");
    click_drawn(cx, "up");
    assert_eq!(ws.update(cx, |ws, _| ws.shown_paper_id()), Some(1));
    click_drawn(cx, "top-favorite-0");
    assert_eq!(ws.update(cx, |ws, _| ws.shown_paper_id()), None);
    let target = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &target, "favorite from paper", loaded(r"C:\pin"));
}

#[gpui::test]
fn paper_reloads_order_notes_and_multiple_links(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("papers.json");
    cx.update(|cx| {
        let store = PaperStore::init(Some(path.clone()), cx);
        store.update(cx, |s, cx| {
            s.edit(cx, |lib| {
                let a = lib.create(None);
                let b = lib.create(None);
                assert_ne!(lib.get(a).unwrap().name, lib.get(b).unwrap().name);
                assert!(lib.place(b, None, Some(a), None, true));
                lib.add(b, vec![(dir.path().join("sample.txt"), false)]);
                let f = lib.get_mut(b).unwrap();
                f.items[0].note = "draft".into();
                f.locked = true;
                f.grid = true;
                f.widths = vec![48., 200., 230., 150.];
            })
        });
        let saved = store.read(cx).library.clone();
        PaperStore::flush(cx);
        let loaded = PaperStore::init(Some(path), cx);
        assert_eq!(loaded.read(cx).library, saved);
        assert!(saved.path_list(1).contains("sample.txt\tdraft"));
    });
}

#[gpui::test]
fn paper_search_snapshot_opens_all_current_hits(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(
        r"C:\work",
        vec![file("one.txt", 1), dir("sub"), file("skip.md", 1)],
    );
    fs.insert_dir(r"C:\work\sub", vec![file("two.txt", 2)]);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\work");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\work"));
    cx.dispatch_action(FocusSearch);
    cx.simulate_input("txt");
    wait_until(cx, &view, "results", |v| final_hits(v).len() == 2);
    click_drawn(cx, "status-row-save-paper");
    assert_eq!(ws.update(cx, |ws, _| ws.shown_paper_id()), Some(1));
    let lib = library(cx);
    let items = &lib.folders[0].items;
    assert_eq!(items.len(), 2);
    assert!(
        items
            .iter()
            .any(|i| i.path == Path::new(r"C:\work\sub\two.txt"))
    );
}

#[gpui::test]
fn paper_menu_and_cut_paste_only_add_references(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\work", vec![file("a.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::clone(&shell), r"C:\work");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\work"));
    right_click(&view, cx, Some(0));
    assert!(
        menu_labels(&view, cx)
            .unwrap()
            .iter()
            .any(|m| m.contains("Paper Folder"))
    );
    run_command(&view, cx, MenuCommand::NewPaperFolder);
    assert_eq!(library(cx).folders[0].items.len(), 1);
    let cut = ClipboardFiles {
        paths: vec![PathBuf::from(r"D:\other\file.txt")],
        cut: true,
    };
    *shell.clipboard.lock() = Some((cut.clone(), 1));
    click_drawn(cx, "paper-folder-1");
    cx.simulate_keystrokes("ctrl-v");
    wait_screen(cx, "paste references", |cx| {
        library(cx).folders[0].items.len() == 2
    });
    assert_eq!(shell.clipboard(), Some(cut));
    assert!(shell.ops().is_empty());
}

#[gpui::test]
fn paper_external_drag_flattens_shared_children_and_only_offers_copies(cx: &mut TestAppContext) {
    use crate::explorer::{PendingDragOut, drop_policy::Allowed};
    cx.update(|cx| {
        PaperStore::global(cx).update(cx, |s, cx| {
            s.edit(cx, |lib| {
                let root = lib.create(None);
                let child = lib.create(Some(root));
                let shared = lib.create(Some(child));
                assert!(lib.place(shared, Some(child), Some(root), None, true));
                lib.add(root, vec![(PathBuf::from(r"C:\a.txt"), false)]);
                lib.add(
                    child,
                    vec![
                        (PathBuf::from(r"C:\a.txt"), false),
                        (PathBuf::from(r"C:\b.txt"), false),
                    ],
                );
                lib.add(shared, vec![(PathBuf::from(r"C:\c.txt"), false)]);
            })
        });
        PendingDragOut::prepare_paper(1, cx);
        let transfer = cx.global::<PendingDragOut>();
        assert_eq!(
            transfer.paths,
            [r"C:\a.txt", r"C:\b.txt", r"C:\c.txt"].map(PathBuf::from)
        );
        assert_eq!(
            transfer.offers(gpui::Modifiers {
                shift: true,
                ..Default::default()
            }),
            Some(Allowed::COPY)
        );
    });
}

#[gpui::test]
fn paper_drag_within_list_inserts_before_target(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(
        r"C:\work",
        vec![file("a.txt", 1), file("b.txt", 1), file("c.txt", 1)],
    );
    let shell = Arc::new(FakeShell::default());
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::clone(&shell), r"C:\work");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\work"));
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(960.)));
    cx.simulate_keystrokes("ctrl-a alt-a");
    click_drawn(cx, "paper-folder-1");
    let start = cx.debug_bounds("paper-cell-2-1").unwrap().center();
    let end = cx.debug_bounds("paper-cell-0-1").unwrap().center();
    let mods = gpui::Modifiers::none();
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, mods);
    for pos in [start + gpui::point(gpui::px(25.), gpui::px(2.)), end] {
        cx.simulate_mouse_move(pos, Some(gpui::MouseButton::Left), mods);
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, mods);
    cx.run_until_parked();
    assert!(library(cx).folders[0].items[0].path.ends_with("c.txt"));
    assert!(shell.ops().is_empty());
}

#[gpui::test]
fn paper_drop_on_heading_adds_reference(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\work", vec![file("a.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::clone(&shell), r"C:\work");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\work"));
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(960.)));
    cx.run_until_parked();
    let (list, h) = view.update(cx, |v, _| (v.list_bounds_for_test(), v.row_height()));
    let start = gpui::point(list.left() + gpui::px(60.), list.top() + h * 0.5);
    let end = cx.debug_bounds("paper-folders-row").unwrap().center();
    let mods = gpui::Modifiers::none();
    cx.simulate_mouse_down(start, gpui::MouseButton::Left, mods);
    for pos in [start + gpui::point(gpui::px(25.), gpui::px(2.)), end] {
        cx.simulate_mouse_move(pos, Some(gpui::MouseButton::Left), mods);
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, mods);
    cx.run_until_parked();
    assert_eq!(
        library(cx).folders[0].items[0].path,
        Path::new(r"C:\work\a.txt")
    );
    assert!(shell.ops().is_empty());
}

#[gpui::test]
fn paper_sidebar_selection_notes_order_and_safe_delete(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\papers", vec![file("a.txt", 1), file("b.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    let (ws, cx) = setup_workspace_with(cx, fs, Arc::clone(&shell), r"C:\papers");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\papers"));
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(960.)));
    cx.simulate_keystrokes("ctrl-a alt-a alt-a");
    cx.run_until_parked();
    let lib = library(cx);
    assert_eq!(lib.folders.len(), 1);
    assert_eq!(lib.folders[0].items.len(), 2);
    click_drawn(cx, "paper-folder-1");
    assert_eq!(ws.update(cx, |ws, _| ws.shown_paper_id()), Some(1));
    click_drawn(cx, "paper-cell-0-1");
    cx.simulate_keystrokes("shift-f2 h i enter o k escape");
    cx.run_until_parked();
    let lib = library(cx);
    assert_eq!(lib.folders[0].items[0].note, "hi");
    assert_eq!(lib.folders[0].items[1].note, "");
    cx.simulate_keystrokes("alt-home");
    assert!(library(cx).folders[0].items[0].path.ends_with("b.txt"));
    cx.simulate_keystrokes("delete");
    assert_eq!(library(cx).folders[0].items.len(), 1);
    cx.simulate_keystrokes("ctrl-z");
    assert_eq!(library(cx).folders[0].items.len(), 2);
    assert!(shell.ops.lock().is_empty());
}

#[test]
fn paper_export_keeps_sources_and_handles_collisions_and_children() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for dir in ["a", "b"] {
        std::fs::create_dir(root.join(dir)).unwrap();
        std::fs::write(root.join(dir).join("memo.txt"), dir).unwrap();
    }
    let mut lib = Library::default();
    let id = lib.create(None);
    lib.rename(id, "Bundle".into());
    lib.add(
        id,
        vec![
            (root.join("a/memo.txt"), false),
            (root.join("b/memo.txt"), false),
        ],
    );
    let child = lib.create(Some(id));
    lib.rename(child, "Part".into());
    lib.add(child, vec![(root.join("a"), true)]);
    let dest = lib.export(id, root).unwrap();
    for (file, value) in [
        ("memo.txt", "a"),
        ("memo (2).txt", "b"),
        ("Part/a/memo.txt", "a"),
    ] {
        assert_eq!(std::fs::read_to_string(dest.join(file)).unwrap(), value);
    }
    assert_ne!(lib.export(id, root).unwrap(), dest);
    assert!(lib.export(child, &root.join("a")).is_err());
    assert!(lib.export(id, &root.join("a")).is_err());
    assert_eq!(std::fs::read_dir(root.join("a")).unwrap().count(), 1);
    lib.delete(id);
    assert_eq!(
        std::fs::read_to_string(root.join("a/memo.txt")).unwrap(),
        "a"
    );
    assert_eq!(lib.roots, vec![child]);
}

#[gpui::test]
fn paper_filter_preview_and_location_use_the_original_file(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\papers", vec![file("a.txt", 5), file("b.txt", 5)]);
    fs.set_content(Path::new(r"C:\papers\b.txt"), b"hello".to_vec());
    let (ws, cx) = setup_workspace(cx, fs, r"C:\papers");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\papers"));
    cx.simulate_resize(gpui::size(gpui::px(1360.), gpui::px(900.)));
    cx.simulate_keystrokes("ctrl-a alt-a");
    click_drawn(cx, "paper-folder-1");
    click_drawn(cx, "paper-cell-0-1");
    cx.simulate_keystrokes("shift-f2 a tab b o o k shift-tab escape");
    assert_eq!(library(cx).folders[0].items[1].note, "book");
    cx.simulate_keystrokes("ctrl-f b o o k enter");
    cx.run_until_parked();
    assert!(cx.debug_bounds("paper-item-0").is_none());
    click_drawn(cx, "paper-cell-1-1");
    cx.simulate_keystrokes("space");
    let paper = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until_app(cx, &paper, "paper preview", |v, cx| {
        v.preview
            .read(cx)
            .shown()
            .is_some_and(|p| p.entry.name.as_ref() == "b.txt")
    });
    cx.simulate_keystrokes("space");
    click_drawn(cx, "paper-cell-1-2");
    let source = ws.update(cx, |ws, _| ws.active_view().clone());
    assert_ne!(paper.entity_id(), source.entity_id());
    wait_until(cx, &source, "source selection", |v| {
        selected_names(v) == ["b.txt"]
    });
}

#[gpui::test]
fn paper_lock_sort_and_view_are_per_folder(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    fs.insert_dir(r"C:\papers", vec![file("a.txt", 1), file("b.txt", 1)]);
    let (ws, cx) = setup_workspace(cx, fs, r"C:\papers");
    let view = ws.update(cx, |ws, _| ws.active_view().clone());
    wait_until(cx, &view, "load", loaded(r"C:\papers"));
    cx.simulate_resize(gpui::size(gpui::px(1360.), gpui::px(900.)));
    cx.simulate_keystrokes("ctrl-a alt-a");
    click_drawn(cx, "paper-folder-1");
    click_drawn(cx, "paper-order");
    assert!(library(cx).folders[0].locked);
    click_drawn(cx, "paper-cell-0-1");
    cx.simulate_keystrokes("alt-end");
    assert!(library(cx).folders[0].items[0].path.ends_with("a.txt"));
    click_drawn(cx, "paper-order");
    cx.simulate_keystrokes("alt-end");
    click_drawn(cx, "paper-col-1");
    let lib = library(cx);
    assert_eq!(lib.folders[0].sort, "name");
    assert!(lib.folders[0].items[0].path.ends_with("b.txt"));
    click_drawn(cx, "paper-view");
    click_drawn(cx, "new-paper-folder");
    click_drawn(cx, "paper-folder-1");
    let lib = library(cx);
    assert_eq!(lib.recent, Some(1));
    assert!(lib.folders[0].grid);
    assert!(!lib.folders[1].grid);
}
