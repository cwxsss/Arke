use super::*;
use crate::explorer::drop_policy::Target;
use crate::folder_views::folder_key;
use crate::shell::{KnownFolder, PlaceKind};

impl Board {
    pub(super) fn add(&mut self, items: Vec<(PathBuf, bool)>, at: Option<(usize, usize)>) {
        let mut seen: HashSet<_> = self
            .pins
            .iter()
            .flat_map(|p| &p.files)
            .map(|(p, _)| folder_key(p))
            .collect();
        let mut spots: HashSet<_> = self.pins.iter().map(|p| (p.x, p.y)).collect();
        let mut slot = 0;
        let mut at = at;
        for (path, dir) in items {
            if !path.is_absolute()
                || arke_core::remote::is_remote(&path)
                || !seen.insert(folder_key(&path))
            {
                continue;
            }
            let (x, y) = at.take().filter(|s| !spots.contains(s)).unwrap_or_else(|| {
                while spots.contains(&(slot % 5, slot / 5)) {
                    slot += 1;
                }
                (slot % 5, slot / 5)
            });
            spots.insert((x, y));
            self.pins.push(Pin {
                x,
                y,
                files: vec![(path, dir)],
            });
        }
    }
    fn place(&mut self, index: usize, x: usize, y: usize) {
        if index >= self.pins.len() {
            return;
        }
        if let Some(other) = self.pins.iter().position(|p| p.x == x && p.y == y) {
            if index == other {
                return;
            }
            let files = std::mem::take(&mut self.pins[index].files);
            self.pins[other].files.extend(files);
            self.pins.remove(index);
        } else {
            self.pins[index].x = x;
            self.pins[index].y = y;
        }
    }
}
#[derive(Clone)]
pub(super) struct Hit {
    pub(super) index: usize,
    pub(super) label: String,
    pub(super) target: Option<(PathBuf, bool)>,
    paper: Option<u64>,
}
impl Workspace {
    pub(super) fn dock_board(&mut self, id: u64, n: usize) -> Option<&mut Board> {
        match self.docks.layout.get(id)?.tabs.get_mut(n)? {
            Page::Board(b) => Some(b),
            _ => None,
        }
    }
    pub(super) fn desktop_board(&mut self, id: u64, cx: &mut Context<Self>) {
        let dir = self
            .active_view()
            .read(cx)
            .places
            .iter()
            .find(|p| p.kind == PlaceKind::Folder(KnownFolder::Desktop))
            .map_or_else(|| super::super::home().join("Desktop"), |p| p.path.clone());
        let fs = self.services.fs.clone();
        let (tx, rx) = flume::bounded(1);
        crate::explorer::spawn_thread("dock-desktop", move || {
            let Ok(entries) = fs.read_dir(&dir) else {
                return;
            };
            let items = entries
                .flatten()
                .filter(|e| !e.name.eq_ignore_ascii_case("desktop.ini"))
                .map(|e| (dir.join(e.name.as_ref()), e.is_dir_like()))
                .collect::<Vec<_>>();
            let _ = tx.send(items);
        });
        cx.spawn(async move |ws, cx| {
            if let Ok(items) = rx.recv_async().await {
                let _ = ws.update(cx, |ws, cx| {
                    if let Some(b) = ws.dock_board(id, 0) {
                        b.add(items, None);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
    fn dock_paths(&self, n: usize, source: Source, cx: &App) -> Vec<Hit> {
        let path = |p: &Path, dir: bool| Hit {
            index: n,
            label: file_label(p),
            target: Some((p.to_owned(), dir)),
            paper: None,
        };
        match source {
            Source::Preview => vec![],
            Source::Shelf => crate::shelf::ShelfStore::global_ref(cx)
                .map(|s| {
                    s.shelf()
                        .items()
                        .iter()
                        .map(|i| path(&i.path, i.is_dir))
                        .collect()
                })
                .unwrap_or_default(),
            Source::Favorites => self
                .sidebar
                .read(cx)
                .favorites(cx)
                .into_iter()
                .map(|(p, label, _)| Hit {
                    label,
                    ..path(&p, true)
                })
                .collect(),
            Source::Papers => crate::papers::PaperStore::global_ref(cx)
                .map(|s| {
                    s.library
                        .folders
                        .iter()
                        .map(|f| Hit {
                            index: n,
                            label: f.name.clone(),
                            target: None,
                            paper: Some(f.id),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            Source::Paper(id) => crate::papers::PaperStore::global_ref(cx)
                .and_then(|s| s.library.get(id))
                .map(|f| f.items.iter().map(|i| path(&i.path, i.is_dir)).collect())
                .unwrap_or_default(),
        }
    }
    pub(super) fn dock_results(&self, id: u64, query: &str, cx: &App) -> Vec<Hit> {
        let mut hits = Vec::new();
        let q = query.trim().to_lowercase();
        let Some(d) = self.docks.layout.panel(id) else {
            return hits;
        };
        for (index, p) in d.tabs.iter().enumerate() {
            let name = p.name(cx);
            if name.to_lowercase().contains(&q) {
                hits.push(Hit {
                    index,
                    label: name,
                    target: None,
                    paper: None,
                });
            }
            if q.is_empty() {
                continue;
            }
            match p {
                Page::Board(b) => {
                    for (path, dir) in b.pins.iter().flat_map(|p| p.files.iter()) {
                        let label = file_label(path);
                        if label.to_lowercase().contains(&q) {
                            hits.push(Hit {
                                index,
                                label,
                                target: Some((path.clone(), *dir)),
                                paper: None,
                            });
                        }
                    }
                }
                Page::Source(source) => hits.extend(
                    self.dock_paths(index, *source, cx)
                        .into_iter()
                        .filter(|h| h.label.to_lowercase().contains(&q)),
                ),
                Page::Folder { key, .. } => {
                    if let Some(tab) = self.docks.live.get(key) {
                        for pane in &tab.panes {
                            if let Some(model) = &pane.view.read(cx).model {
                                hits.extend(
                                    model
                                        .entries
                                        .iter()
                                        .filter(|e| e.name.to_lowercase().contains(&q))
                                        .take(200)
                                        .map(|e| Hit {
                                            index,
                                            label: e.name.to_string(),
                                            target: Some((
                                                model.path.join(e.name.as_ref()),
                                                e.is_dir_like(),
                                            )),
                                            paper: None,
                                        }),
                                );
                            }
                        }
                    }
                }
            }
        }
        hits
    }
    pub(super) fn dock_hit(&mut self, id: u64, hit: Hit, w: &mut Window, cx: &mut Context<Self>) {
        self.docks.edit = None;
        if let Some(d) = self.docks.layout.get(id) {
            d.activate(hit.index);
        }
        if let Some(paper) = hit.paper {
            self.dock_action(Action::Source(id, Source::Paper(paper)), w, cx);
        } else if let Some((path, dir)) = hit.target {
            if dir {
                self.dock_folder(id, path, true, w, cx);
            } else {
                self.active_view().update(cx, |e, cx| e.open_file(path, cx));
            }
        } else {
            self.wake_docks(w, cx);
        }
        cx.notify();
    }
    pub(super) fn render_hits(
        &self,
        id: u64,
        hits: Vec<Hit>,
        cursor: Option<usize>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let mut list = div()
            .id(("dock-results", id))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(theme::s_6());
        if hits.is_empty() {
            list = list.child(
                div()
                    .p(theme::s_12())
                    .text_color(theme::text_muted())
                    .child(t!("dock.no_results").into_owned()),
            );
        }
        let offset = cursor.map_or(0, |n| n.saturating_sub(4));
        for (i, hit) in hits.into_iter().enumerate().skip(offset) {
            let icon = match hit.target {
                Some((_, false)) => Icon::ViewList,
                Some((_, true)) => Icon::Folder,
                None => Icon::Window,
            };
            let tip = hit
                .target
                .as_ref()
                .map_or_else(|| hit.label.clone(), |(p, _)| p.display().to_string());
            list = list.child(
                div()
                    .id(("dock-result", i))
                    .debug_selector(move || format!("dock-hit-{i}"))
                    .flex()
                    .items_center()
                    .h(theme::h_row_side())
                    .px(theme::s_8())
                    .gap(theme::s_8())
                    .cursor_pointer()
                    .rounded(theme::r_8())
                    .hover(|s| s.bg(theme::wash_strong()))
                    .when(cursor == Some(i), |d| d.bg(theme::signal_wash()))
                    .tooltip_below(tip)
                    .child(
                        svg()
                            .path(icon.path())
                            .size(theme::icon_sm())
                            .text_color(theme::signal()),
                    )
                    .child(div().min_w_0().truncate().child(hit.label.clone()))
                    .on_click(cx.listener(move |ws, _, w, cx| ws.dock_hit(id, hit.clone(), w, cx))),
            );
        }
        list.into_any_element()
    }
    pub(super) fn render_source(
        &self,
        id: u64,
        n: usize,
        source: Source,
        cx: &Context<Self>,
    ) -> AnyElement {
        self.render_hits(id, self.dock_paths(n, source, cx), None, cx)
    }
    pub(super) fn render_board(
        &self,
        id: u64,
        n: usize,
        b: &Board,
        cx: &Context<Self>,
    ) -> AnyElement {
        let active = self.docks.groups.get(&(id, n)).copied();
        if let Some(ix) = active
            && let Some(group) = b.pins.get(ix).filter(|p| p.files.len() > 1)
        {
            let mut group_view = div()
                .id(("dock-group", n))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(theme::s_8())
                .child(
                    div()
                        .id("back")
                        .flex()
                        .items_center()
                        .h(theme::h_row_side())
                        .gap(theme::s_6())
                        .cursor_pointer()
                        .text_color(theme::signal())
                        .child(svg().path(Icon::ArrowLeft.path()).size(theme::icon_sm()))
                        .child(t!("dock.board").into_owned())
                        .on_click(cx.listener(move |ws, _, _, cx| {
                            ws.docks.groups.remove(&(id, n));
                            cx.notify();
                        })),
                );
            for (m, (path, dir)) in group.files.iter().enumerate() {
                let item = (path.clone(), *dir);
                group_view = group_view.child(
                    div()
                        .id(("member", m))
                        .flex()
                        .items_center()
                        .h(theme::h_row_side())
                        .px(theme::s_8())
                        .cursor_pointer()
                        .hover(|d| d.bg(theme::wash()))
                        .child(div().truncate().child(file_label(path)))
                        .on_click(cx.listener(move |ws, _, w, cx| {
                            ws.dock_hit(
                                id,
                                Hit {
                                    index: n,
                                    label: String::new(),
                                    target: Some(item.clone()),
                                    paper: None,
                                },
                                w,
                                cx,
                            )
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                ws.open_sidebar_menu(
                                    e.position,
                                    vec![(
                                        t!("dock.remove").into(),
                                        SidebarAction::Dock(Action::Remove(id, n, ix, Some(m))),
                                    )],
                                    cx,
                                );
                            }),
                        ),
                );
            }
            return group_view.into_any_element();
        }
        let weak = cx.entity().downgrade();
        let drop = DropPlace::new(Target::Pinboard, Workspace::tab_target(&weak))
            .key(format!("dock-board-{id}-{n}"))
            .on_add(move |added, _, cx| {
                if let Added::Shelf(items) = added {
                    let _ = weak.update(cx, |ws, cx| {
                        if let Some(b) = ws.dock_board(id, n) {
                            b.add(items, None);
                            cx.notify();
                        }
                    });
                }
            });
        let mut grid = div()
            .id(("dock-board", n))
            .debug_selector(move || format!("dock-board-{id}-{n}"))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll()
            .rounded(theme::r_8())
            .drop_target(drop);
        if b.pins.is_empty() {
            grid = grid.child(
                div()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .p(theme::s_12())
                    .child(t!("dock.empty_board").into_owned()),
            );
        }
        let coords: HashMap<_, _> = b
            .pins
            .iter()
            .enumerate()
            .map(|(i, p)| ((p.x, p.y), i))
            .collect();
        let rows = b
            .pins
            .iter()
            .map(|p| p.y)
            .max()
            .unwrap_or(0)
            .saturating_add(2)
            .clamp(4, 2000);
        for y in 0..rows {
            let mut row = div()
                .flex()
                .w_full()
                .h(theme::scaled_px(76.))
                .gap(theme::s_4());
            for x in 0..5 {
                let mut cell = div()
                    .id(("dock-slot", y * 5 + x))
                    .debug_selector(move || format!("dock-slot-{id}-{n}-{x}-{y}"))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .items_center()
                    .gap(theme::s_4())
                    .rounded(theme::r_8())
                    .drag_over::<BoardDrag>(|s, _, _, _| s.bg(theme::signal_wash()))
                    .on_drop(cx.listener(move |ws, drag: &BoardDrag, _, cx| {
                        cx.stop_propagation();
                        if drag.0 == id && drag.1 == n {
                            if let Some(board) = ws.dock_board(id, n) {
                                board.place(drag.2, x, y);
                            }
                        } else if let Some(pin) = ws
                            .dock_board(drag.0, drag.1)
                            .and_then(|b| b.pins.get(drag.2).cloned())
                            && let Some(board) = ws.dock_board(id, n)
                        {
                            board.add(pin.files, Some((x, y)));
                        }
                        cx.notify();
                    }));
                if let Some(&ix) = coords.get(&(x, y))
                    && let Some((path, dir)) = b.pins[ix].files.first()
                {
                    let count = b.pins[ix].files.len();
                    let item = (path.clone(), *dir);
                    let label = if count == 1 {
                        file_label(path)
                    } else {
                        format!("{} ({count})", t!("dock.group"))
                    };
                    let icon = if count > 1 {
                        svg()
                            .path(Icon::ViewGrid.path())
                            .text_color(theme::signal())
                            .size(theme::s_32())
                            .into_any_element()
                    } else if *dir {
                        crate::explorer::kind_icon(
                            arke_core::filetype::FileKind::Folder,
                            theme::s_32(),
                        )
                        .into_any_element()
                    } else {
                        crate::explorer::path_icon(path, theme::s_32()).into_any_element()
                    };
                    cell = cell
                        .cursor_pointer()
                        .hover(|d| d.bg(theme::wash_strong()))
                        .tooltip_below(path.display().to_string())
                        .child(icon)
                        .child(
                            div()
                                .max_w_full()
                                .truncate()
                                .text_size(theme::fs_12())
                                .child(label.clone()),
                        )
                        .on_drag(BoardDrag(id, n, ix, label), |d, _, _, cx| {
                            cx.new(|_| d.clone())
                        })
                        .on_click(cx.listener(move |ws, _, w, cx| {
                            if count > 1 {
                                ws.docks.groups.insert((id, n), ix);
                                cx.notify();
                            } else {
                                ws.dock_hit(
                                    id,
                                    Hit {
                                        index: n,
                                        label: String::new(),
                                        target: Some(item.clone()),
                                        paper: None,
                                    },
                                    w,
                                    cx,
                                );
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                let mut menu = vec![(
                                    t!("dock.remove").into(),
                                    SidebarAction::Dock(Action::Remove(id, n, ix, None)),
                                )];
                                if count > 1 {
                                    menu.insert(
                                        0,
                                        (
                                            t!("dock.ungroup").into(),
                                            SidebarAction::Dock(Action::Ungroup(id, n, ix)),
                                        ),
                                    );
                                }
                                ws.open_sidebar_menu(e.position, menu, cx);
                            }),
                        );
                }
                row = row.child(cell);
            }
            grid = grid.child(row);
        }
        grid.into_any_element()
    }
}
