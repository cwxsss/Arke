use super::*;
use crate::shell::{ClipboardFiles, FileOp};
use PaperCommand::*;

fn refresh(cx: &mut App) {
    PaperStore::global(cx).update(cx, PaperStore::refresh);
}

fn choose(
    files: bool,
    multiple: bool,
    cx: &mut App,
    apply: impl FnOnce(Vec<PathBuf>, &mut App) + 'static,
) {
    let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
        files,
        directories: !files,
        multiple,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = prompt.await
            && !paths.is_empty()
        {
            cx.update(|cx| apply(paths, cx));
        }
    })
    .detach();
}

pub(crate) fn export_into(id: u64, dest: PathBuf, cx: &mut App) {
    let library = PaperStore::global(cx).read(cx).library.clone();
    let job = cx
        .background_executor()
        .spawn(async move { library.export(id, &dest) });
    cx.spawn(async move |cx| {
        let result = job.await;
        cx.update(|cx| {
            let message = match result {
                Ok(path) => t!("paper.exported", path = path.display()).into_owned(),
                Err(err) => t!("paper.failed", error = err).into_owned(),
            };
            for handle in cx.windows() {
                if let Some(ws) = handle.downcast::<Workspace>() {
                    let _ = ws.update(cx, |ws, w, cx| {
                        if !w.is_window_active() {
                            return;
                        }
                        if let Some(p) = ws.paper_mut() {
                            p.message = Some(message.clone());
                        } else {
                            ws.active_view().update(cx, |e, cx| {
                                e.notice.text = Some(message.clone());
                                cx.notify();
                            });
                        }
                        cx.notify();
                    });
                }
            }
        });
    })
    .detach();
}

impl Workspace {
    pub(crate) fn export_paper(&mut self, id: u64, _: &mut Window, cx: &mut Context<Self>) {
        choose(false, false, cx, move |mut paths, cx| {
            if let Some(dest) = paths.pop() {
                export_into(id, dest, cx)
            }
        });
    }

    fn paper_clipboard(&self, id: u64, copy: Option<Vec<PathBuf>>, cx: &mut Context<Self>) {
        let shell = Arc::clone(&self.services.shell);
        let (tx, rx) = flume::bounded(1);
        let work = move || {
            let _com = crate::platform::sys::clipboard_thread();
            if let Some(paths) = copy {
                shell.set_clipboard_files(&ClipboardFiles { paths, cut: false })?;
                return Ok(None);
            }
            let paths = shell
                .clipboard_files()?
                .map(|(files, _)| files.paths)
                .unwrap_or_default();
            // Reading a cut never executes a move, or clears the system clipboard.
            Ok::<_, crate::shell::ShellError>(Some(
                paths
                    .into_iter()
                    .filter(|p| p.is_absolute() && !arke_core::remote::is_remote(p))
                    .map(|p| {
                        let dir = p.is_dir();
                        (p, dir)
                    })
                    .collect::<Vec<_>>(),
            ))
        };
        crate::explorer::spawn_thread("paper-clipboard", move || {
            let _ = tx.send(work());
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = rx.recv_async().await else {
                return;
            };
            let _ = this.update(cx, |ws, cx| {
                let message = match result {
                    Ok(Some(items)) => {
                        let n = edit(cx, |lib| lib.add(id, items));
                        refresh(cx);
                        t!("paper.added_count", count = n).into_owned()
                    }
                    Ok(None) => t!("paper.copied").into_owned(),
                    Err(e) => e.to_string(),
                };
                if let Some(page) = ws.pages.papers.iter_mut().find(|p| p.id == id) {
                    page.message = Some(message);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn recycle_originals(&mut self, paths: Vec<PathBuf>, w: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        if paths
            .iter()
            .any(|p| !self.services.shell.has_recycle_bin(p) || arke_core::remote::is_remote(p))
        {
            if let Some(page) = self.paper_mut() {
                page.message = Some(t!("paper.no_bin").into_owned());
            }
            cx.notify();
            return;
        }
        let runner = self.active_view().clone();
        let detail = t!(
            "paper.recycle_detail",
            count = paths.len(),
            path = paths[0].display()
        )
        .into_owned();
        let ask = w.prompt(
            gpui::PromptLevel::Warning,
            &t!("paper.recycle"),
            Some(&detail),
            &[
                gpui::PromptButton::cancel(t!("paper.cancel").into_owned()),
                gpui::PromptButton::new(t!("paper.recycle").into_owned()),
            ],
            cx,
        );
        cx.spawn(async move |_, cx| {
            if ask.await == Ok(1) {
                runner.update(cx, |e, cx| {
                    e.run_op(
                        FileOp::Delete {
                            paths,
                            recycle: true,
                        },
                        Default::default(),
                        cx,
                    )
                });
            }
        })
        .detach();
    }

    pub(crate) fn run_paper_command(
        &mut self,
        command: &PaperCommand,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if *command == Undo {
            PaperStore::global(cx).update(cx, PaperStore::undo);
            refresh(cx);
            return;
        }
        let Some(page) = self.shown_paper() else {
            return;
        };
        let id = page.id;
        let Some(f) = folder(id, cx) else { return };
        let selected = page.selection(cx);
        let current = page.current.clone().filter(|p| selected.contains(p));
        let item = current
            .as_ref()
            .and_then(|path| f.items.iter().find(|i| &i.path == path));
        match *command {
            Add(dir) => choose(!dir, true, cx, move |paths, cx| {
                edit(cx, |lib| {
                    lib.add(id, paths.into_iter().map(|p| (p, dir)).collect())
                });
                refresh(cx);
            }),
            NewChild => {
                let child = edit(cx, |lib| lib.create(Some(id)));
                self.open_paper_child(child, w, cx);
            }
            Unlink(child) => edit(cx, |lib| lib.unlink(Some(id), child)),
            Export => self.export_paper(id, w, cx),
            Remove => {
                edit(cx, |lib| lib.remove(id, &selected));
            }
            RemoveMissing => edit(cx, |lib| {
                if let Some(f) = lib.get_mut(id) {
                    f.items.retain(|i| !i.missing || i.offline);
                }
            }),
            Relocate => {
                if let Some(i) = item {
                    let old = i.path.clone();
                    choose(!i.is_dir, false, cx, move |mut paths, cx| {
                        if let Some(new) = paths.pop() {
                            edit(cx, |lib| lib.relocate(id, &old, new));
                            refresh(cx);
                        }
                    });
                }
            }
            Refresh => refresh(cx),
            Recycle => self.recycle_originals(selected, w, cx),
            Paste => self.paper_clipboard(id, None, cx),
            Copy => {
                if !selected.is_empty() {
                    self.paper_clipboard(id, Some(selected), cx)
                }
            }
            Edit(field) => {
                if let Some(path) = current {
                    self.begin_paper_edit(path, field, w, cx);
                }
            }
            Open | Reveal => {
                if let Some(path) = current {
                    self.open_source(&path, *command == Reveal, w, cx);
                }
            }
            Preview => self.preview_paper_item(true, cx),
            Up | Down | First | Last => {
                if manual(f) && !selected.is_empty() {
                    let first = f
                        .items
                        .iter()
                        .position(|i| i.path == selected[0])
                        .unwrap_or_default();
                    let at = match command {
                        Up => first.saturating_sub(1),
                        Down => first + 1,
                        First => 0,
                        _ => f.items.len(),
                    };
                    edit(cx, |lib| lib.move_to(id, &selected, at));
                    self.scroll_paper_selection(cx);
                }
            }
            SaveOrder | Lock | Grid | Column(_) => edit(cx, |lib| {
                let Some(f) = lib.get_mut(id) else { return };
                match command {
                    SaveOrder => {
                        let indices = order(f, "");
                        f.items = indices.into_iter().map(|ix| f.items[ix].clone()).collect();
                        f.sort = "manual".into();
                        f.descending = false;
                    }
                    Lock => {
                        f.locked = if f.sort == "manual" { !f.locked } else { false };
                        f.sort = "manual".into();
                        f.descending = false;
                    }
                    Grid => f.grid = !f.grid,
                    Column(key) => {
                        if f.columns.iter().any(|c| c == key) {
                            f.columns.retain(|c| c != key);
                        } else {
                            f.columns.push((*key).into());
                        }
                    }
                    _ => {}
                }
            }),
            Undo => {}
        }
        cx.notify();
    }

    fn scroll_paper_selection(&self, cx: &App) {
        if let Some(page) = self.shown_paper()
            && let Some(ix) = page
                .paths(cx)
                .iter()
                .position(|p| Some(p) == page.current.as_ref())
        {
            let per_row = if folder(page.id, cx).is_some_and(|f| f.grid) {
                3
            } else {
                1
            };
            page.scroll
                .scroll_to_item(ix / per_row, gpui::ScrollStrategy::Nearest);
        }
    }

    pub(super) fn paper_key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.shown_paper() else {
            return;
        };
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        if !page.focus.is_focused(w) {
            return;
        }
        let movable = folder(page.id, cx).is_some_and(manual) && !page.selected.is_empty();
        let cmd = match (m.control, m.alt, m.shift, key) {
            (true, false, false, "z") => Undo,
            (true, false, false, "v") => Paste,
            (true, false, false, "c") => Copy,
            (true, false, false, "a") => {
                let paths = page.paths(cx);
                if let Some(p) = self.paper_mut() {
                    p.current = paths.first().cloned();
                    p.selected = paths.into_iter().collect();
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            (true, false, false, "f") => {
                w.focus(&page.filter.read(cx).focus_handle(cx), cx);
                cx.stop_propagation();
                return;
            }
            (false, true, false, "up") if movable => Up,
            (false, true, false, "down") if movable => Down,
            (false, true, false, "home") if movable => First,
            (false, true, false, "end") if movable => Last,
            (false, true, false, "up" | "left") => {
                if let Some((&parent, ancestors)) = page.ancestors.split_last() {
                    self.open_paper_at(parent, ancestors.to_vec(), w, cx);
                } else if let Some(ix) = self.pages.papers.iter().position(|p| self.shows(&p.owner))
                {
                    let owner = self.pages.papers.remove(ix).owner;
                    self.dismiss_page(&owner, w, cx);
                }
                cx.stop_propagation();
                return;
            }
            (false, false, false, "delete") => Remove,
            (false, false, true, "f2") => Edit(Field::Note),
            (false, false, false, "f2") => Edit(Field::Name),
            (false, false, false, "enter") => Open,
            (false, false, false, "space") => Preview,
            (false, false, false, "f5") => Refresh,
            (false, false, false, "escape") => {
                if let Some(p) = self.paper_mut() {
                    if p.preview.take().is_none() {
                        p.selected.clear();
                        p.current = None;
                    }
                }
                cx.stop_propagation();
                cx.notify();
                return;
            }
            (false, false, _, "up" | "down" | "home" | "end" | "left" | "right") => {
                let paths = page.paths(cx);
                let ix = paths.iter().position(|p| Some(p) == page.current.as_ref());
                let step = if folder(page.id, cx).is_some_and(|f| f.grid) {
                    3
                } else {
                    1
                };
                let last = paths.len().saturating_sub(1);
                let target = match key {
                    "home" => 0,
                    "end" => last,
                    "up" => ix.unwrap_or(0).saturating_sub(step),
                    "left" => ix.unwrap_or(0).saturating_sub(1),
                    "right" => ix.map_or(0, |n| n + 1),
                    _ => ix.map_or(0, |n| n + step),
                };
                if let Some(path) = paths.get(target.min(last)) {
                    self.paper_select(path.clone(), false, m.shift, w, cx);
                    self.scroll_paper_selection(cx);
                }
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        self.run_paper_command(&cmd, w, cx);
    }

    pub(super) fn begin_paper_edit(
        &mut self,
        path: PathBuf,
        field: Field,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.shown_paper() else {
            return;
        };
        let id = page.id;
        let Some(f) = folder(id, cx) else { return };
        let Some(ix) = f.items.iter().position(|i| i.path == path) else {
            return;
        };
        let value = match field {
            Field::Note if !f.grid && f.columns.iter().any(|c| c == "note") => {
                f.items[ix].note.clone()
            }
            Field::Position if manual(f) && !f.grid => (ix + 1).to_string(),
            Field::Name => file_name(&path),
            _ => return,
        };
        let input = cx.new(|cx| {
            let mut input = TextInput::new("", cx);
            input.set_text(value, cx);
            input.select_all_text(cx);
            input
        });
        let focus = input.read(cx).focus_handle(cx);
        let events = [
            cx.subscribe_in(&input, w, move |ws, _, e: &InputEvent, w, cx| match e {
                InputEvent::Confirm => ws.finish_paper_edit(id, true, 1, w, cx),
                InputEvent::Cancel => ws.finish_paper_edit(id, false, 0, w, cx),
                InputEvent::Changed => {}
            }),
            cx.on_blur(&focus, w, move |ws, w, cx| {
                ws.finish_paper_edit(id, true, 0, w, cx)
            }),
        ];
        if let Some(p) = self.paper_mut() {
            p.editor = Some(Editor {
                path,
                field,
                input,
                _events: events,
            });
        }
        w.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn finish_paper_edit(
        &mut self,
        id: u64,
        save: bool,
        step: isize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.pages.papers.iter_mut().find(|p| p.id == id) else {
            return;
        };
        let Some(editor) = page.editor.take() else {
            return;
        };
        let path = editor.path;
        let value = editor.input.read(cx).committed_text();
        if editor.input.read(cx).focus_handle(cx).is_focused(w) {
            w.focus(&page.focus, cx);
        }
        cx.notify();
        if !save {
            return;
        }
        match editor.field {
            Field::Note => {
                let paths = page.paths(cx);
                let next = paths
                    .iter()
                    .position(|p| p == &path)
                    .and_then(|n| n.checked_add_signed(step))
                    .and_then(|ix| paths.get(ix))
                    .cloned();
                edit(cx, |lib| {
                    if let Some(i) = lib
                        .get_mut(id)
                        .and_then(|f| f.items.iter_mut().find(|i| i.path == path))
                    {
                        i.note = value;
                    }
                });
                if step != 0
                    && self.shown_paper_id() == Some(id)
                    && let Some(next) = next
                    && self
                        .shown_paper()
                        .is_some_and(|p| p.paths(cx).contains(&next))
                {
                    self.paper_select(next.clone(), false, false, w, cx);
                    self.scroll_paper_selection(cx);
                    self.begin_paper_edit(next, Field::Note, w, cx);
                }
            }
            Field::Position => {
                if let Ok(n) = value.trim().parse::<usize>()
                    && n > 0
                    && folder(id, cx).is_some_and(manual)
                {
                    edit(cx, |lib| lib.move_to(id, &[path], n - 1));
                    self.scroll_paper_selection(cx);
                }
            }
            Field::Name => {
                if value == file_name(&path) {
                    return;
                }
                if arke_core::path::validate_file_name(&value).is_err() {
                    page.message = Some(t!("paper.invalid").into_owned());
                    return;
                }
                let owner = page.owner.view;
                if let Some(p) = self
                    .tabs
                    .iter()
                    .flat_map(|t| &t.panes)
                    .find(|p| p.view.entity_id() == owner)
                {
                    p.view.update(cx, |e, cx| {
                        e.run_op(
                            FileOp::Rename {
                                path,
                                new_name: value,
                            },
                            Default::default(),
                            cx,
                        )
                    });
                }
            }
        }
    }
}
