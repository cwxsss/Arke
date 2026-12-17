use super::*;

fn paper_path(cx: &mut VisualTestContext) -> PathBuf {
    cx.update(|_, cx| {
        crate::papers::PaperStore::global(cx)
            .read(cx)
            .library
            .folders
            .first()
            .and_then(|folder| folder.items.first())
            .map(|item| item.path.clone())
            .unwrap()
    })
}

#[gpui::test]
fn preview_cancel_preset_and_apply(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    let path = Path::new(r"C:\batch");
    fs.insert_dir(path, vec![file("one.txt", 1), file("two.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    apply_to_fake_fs(&fs, &shell);
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), r"C:\batch");
    wait_until(cx, &view, "load", loaded(r"C:\batch"));
    cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(850.)));
    cx.simulate_keystrokes("ctrl-a ctrl-f2");
    assert!(cx.debug_bounds("batch-rename-panel").is_some());
    cx.simulate_input("[");
    cx.simulate_keystrokes("enter");
    assert!(view.update(cx, |v, _| v.batch_rename.is_some()));
    cx.simulate_keystrokes("escape");
    assert!(shell.ops().is_empty());
    click_drawn(cx, "sel-batch-rename");
    click_drawn(cx, "batch-add-1");
    cx.simulate_input("draft-");
    cx.run_until_parked();
    view.update(cx, |v, _| {
        assert_eq!(
            v.batch_label("one.txt").unwrap().0.as_ref(),
            "draft-one.txt"
        );
        assert_eq!(selected_names(v).len(), 2);
    });
    click_drawn(cx, "batch-presets");
    cx.simulate_input("drafts");
    cx.simulate_keystrokes("enter");
    click_drawn(cx, "batch-cancel");
    assert!(shell.ops().is_empty());
    right_click(&view, cx, Some(0));
    run_command(&view, cx, MenuCommand::BatchRename);
    click_drawn(cx, "batch-presets");
    click_drawn(cx, "batch-preset-0");
    assert!(shell.ops().is_empty());
    click_drawn(cx, "batch-apply");
    wait_shell("batch rename", || !shell.ops().is_empty());
    assert_eq!(
        shell.ops(),
        [FileOp::RenameMany {
            items: vec![
                (path.join("one.txt"), "draft-one.txt".into()),
                (path.join("two.txt"), "draft-two.txt".into())
            ]
        }]
    );
    wait_until(cx, &view, "rename completed", |v| v.running.count() == 0);
    cx.simulate_keystrokes("ctrl-z");
    wait_until(cx, &view, "undo batch", |_| shell.undone.lock().len() == 1);
    assert!(matches!(&shell.undone.lock()[0],crate::shell::Undo::PutBack(items) if items.len()==2));
}

#[gpui::test]
fn undo_batch_rename_restores_paper_references(cx: &mut TestAppContext) {
    let fs = FakeFs::new();
    let path = Path::new(r"C:\batch");
    fs.insert_dir(path, vec![file("one.txt", 1), file("two.txt", 1)]);
    let shell = Arc::new(FakeShell::default());
    apply_to_fake_fs(&fs, &shell);
    let (view, cx) = setup(cx, fs, Arc::clone(&shell), r"C:\batch");
    wait_until(cx, &view, "load", loaded(r"C:\batch"));
    cx.update(|_, cx| {
        crate::papers::PaperStore::global(cx).update(cx, |store, cx| {
            let id = store.library.create(None);
            store.library.add(id, vec![(path.join("one.txt"), false)]);
            store.refresh(cx);
        });
    });
    cx.simulate_keystrokes("ctrl-a ctrl-f2");
    click_drawn(cx, "batch-add-1");
    cx.simulate_input("draft-");
    click_drawn(cx, "batch-apply");
    wait_shell("batch rename", || !shell.ops().is_empty());
    wait_until(cx, &view, "rename completed", |v| v.running.count() == 0);
    assert!(paper_path(cx).ends_with("draft-one.txt"));
    cx.simulate_keystrokes("ctrl-z");
    wait_until(cx, &view, "undo batch", |_| shell.undone.lock().len() == 1);
    wait_until_app(cx, &view, "paper path restored", |_, cx| {
        crate::papers::PaperStore::global_ref(cx)
            .is_some_and(|store| store.library.folders[0].items[0].path.ends_with("one.txt"))
    });
    assert!(paper_path(cx).ends_with("one.txt"));
    cx.simulate_keystrokes("ctrl-y");
    wait_shell("redo batch rename", || shell.ops().len() == 2);
    wait_until(cx, &view, "redo completed", |v| v.running.count() == 0);
    assert!(paper_path(cx).ends_with("draft-one.txt"));
}
