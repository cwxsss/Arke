use super::PaperCommand::*;
use super::*;
use crate::explorer::{Added, DragPreview, DraggedFiles, DropPlace, ShelfDrag, TakesDrops as _};
use crate::splitter::{DragEnd, Splitter};
use crate::workspace::TooltipBelowExt as _;
use gpui::{ClickEvent, MouseMoveEvent, uniform_list};
use std::ops::Range;

const COLS: [&str; 4] = ["manual", "name", "location", "note"];
const WIDTH: [f32; 4] = [58., 232., 252., 180.];

fn column_name(key: &str) -> String {
    match key {
        "name" => t!("paper.name").into_owned(),
        "location" => t!("paper.location").into_owned(),
        "note" => t!("paper.note").into_owned(),
        _ => "#".into(),
    }
}

fn label(cmd: PaperCommand) -> String {
    match cmd {
        Add(false) => t!("paper.add_files"),
        Add(true) => t!("paper.add_dirs"),
        NewChild => t!("paper.child"),
        Paste => t!("paper.paste"),
        Copy => t!("paper.copy"),
        Open => t!("paper.open"),
        Preview => t!("paper.preview"),
        Reveal => t!("paper.reveal"),
        Recycle => t!("paper.recycle"),
        Edit(Field::Name) => t!("paper.rename_original"),
        Edit(Field::Note) => t!("paper.edit_note"),
        Edit(Field::Position) => t!("paper.position"),
        Remove => t!("paper.remove"),
        RemoveMissing => t!("paper.remove_missing"),
        Relocate => t!("paper.relocate"),
        First => t!("paper.first"),
        Last => t!("paper.last"),
        Up => t!("paper.up"),
        Down => t!("paper.down"),
        SaveOrder => t!("paper.save_order"),
        Lock => t!("paper.lock"),
        Grid => t!("paper.grid"),
        Column(key) => return column_name(key),
        Export => t!("paper.export"),
        Undo => t!("paper.undo"),
        Refresh => t!("paper.refresh"),
        Unlink(_) => t!("paper.unlink"),
    }
    .into_owned()
}

fn menu(commands: impl IntoIterator<Item = PaperCommand>) -> Vec<(SharedString, SidebarAction)> {
    commands
        .into_iter()
        .map(|c| (label(c).into(), SidebarAction::PaperItem(c)))
        .collect()
}

fn width(page: &PaperPage, f: &PaperFolder, n: usize) -> f32 {
    if let Some((col, _, _, now)) = page.resize
        && col == n
    {
        return now;
    }
    f.widths
        .get(n)
        .copied()
        .unwrap_or(WIDTH[n])
        .clamp(44., 1200.)
}

fn cell(page: &PaperPage, f: &PaperFolder, n: usize) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .h_full()
        .overflow_hidden()
        .w(theme::scaled_px(width(page, f, n)))
        .px(theme::s_8())
        .when(n == 0, |d| d.flex_none().justify_center())
        .when(n != 0 && f.widths.get(n).is_none(), |d| d.flex_grow(1.))
}

fn visible(f: &PaperFolder, n: usize) -> bool {
    n < 2 || f.columns.iter().any(|c| c == COLS[n])
}

impl Workspace {
    fn paper_button(
        &self,
        key: &'static str,
        icon: Icon,
        cmd: PaperCommand,
        tip: String,
        active: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        crate::components::IconButton::new(key, icon, tip.clone())
            .into_div()
            .debug_selector(move || key.into())
            .tooltip_below(tip)
            .when(active, |d| {
                d.bg(theme::signal_wash()).text_color(theme::signal())
            })
            .on_click(
                cx.listener(move |this, _: &ClickEvent, w, cx| this.run_paper_command(&cmd, w, cx)),
            )
            .into_any_element()
    }

    fn paper_header(&self, page: &PaperPage, f: &PaperFolder, cx: &Context<Self>) -> AnyElement {
        let id = page.id;
        let mut header = div()
            .id("paper-header")
            .flex()
            .flex_none()
            .items_center()
            .h(theme::h_ctl_sm())
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .border_b_1()
            .border_color(theme::line());
        for (n, key) in COLS.into_iter().enumerate().filter(|(n, _)| visible(f, *n)) {
            let start = width(page, f, n);
            let handle = Splitter::new(("paper-resize", n), gpui::CursorStyle::ResizeColumn)
                .dragging(page.resize.is_some_and(|r| r.0 == n))
                .on_start(cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                    if let Some(p) = ws.paper_mut() {
                        p.resize = Some((n, e.position.x, start, start));
                        cx.notify();
                    }
                }))
                .on_drag(cx.listener(move |ws, e: &MouseMoveEvent, _, cx| {
                    if let Some(p) = ws.paper_mut()
                        && let Some((col, x, initial, now)) = &mut p.resize
                        && *col == n
                    {
                        *now = (*initial
                            + f32::from(e.position.x - *x) / f32::from(theme::scaled_px(1.)))
                        .clamp(44., 1200.);
                        cx.notify();
                    }
                }))
                .on_end(cx.listener(move |ws, _: &DragEnd, _, cx| {
                    if let Some((col, _, _, v)) = ws.paper_mut().and_then(|p| p.resize.take()) {
                        edit(cx, |lib| {
                            if let Some(f) = lib.get_mut(id) {
                                if f.widths.len() != 4 {
                                    f.widths = WIDTH.to_vec();
                                }
                                f.widths[col] = v;
                            }
                        });
                        cx.notify();
                    }
                }))
                .on_double_click(cx.listener(move |_, _: &MouseDownEvent, _, cx| {
                    edit(cx, |lib| {
                        if let Some(f) = lib.get_mut(id) {
                            f.widths.clear();
                        }
                    });
                }))
                .render(
                    div()
                        .absolute()
                        .right_0()
                        .w(theme::s_8())
                        .h_full()
                        .flex()
                        .justify_center()
                        .items_center(),
                    div().w(px(1.)).h(theme::s_12()).bg(theme::line_strong()),
                );
            let mut title = column_name(key);
            if f.sort == key && n != 0 {
                title.push_str(if f.descending { " ↓" } else { " ↑" });
            }
            header = header.child(
                cell(page, f, n)
                    .relative()
                    .id(("paper-col", n))
                    .cursor_pointer()
                    .debug_selector(move || format!("paper-col-{n}"))
                    .hover(|d| d.bg(theme::wash()))
                    .child(title)
                    .child(handle)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        edit(cx, |lib| {
                            if let Some(f) = lib.get_mut(id) {
                                f.descending = n != 0 && f.sort == key && !f.descending;
                                f.sort = key.into();
                            }
                        });
                    })),
            );
        }
        header
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let mut rows = menu([Column("location"), Column("note")]);
                    if let Some(f) = folder(id, cx) {
                        for ((label, _), key) in rows.iter_mut().zip(["location", "note"]) {
                            if f.columns.iter().any(|c| c == key) {
                                *label = format!("✓  {label}").into();
                            }
                        }
                    }
                    ws.open_sidebar_menu(e.position, rows, cx);
                }),
            )
            .into_any_element()
    }

    fn paper_row(
        &self,
        page: &PaperPage,
        f: &PaperFolder,
        ix: usize,
        selected_paths: Option<&Arc<Vec<PathBuf>>>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let i = &f.items[ix];
        let id = page.id;
        let path = i.path.clone();
        let selected = page.selected.contains(&path);
        let editor = page.editor.as_ref().filter(|ed| ed.path == path);
        let missing = i.missing || i.offline;
        let name = file_name(&path);
        let state = if i.offline {
            Some(t!("paper.offline"))
        } else if i.missing {
            Some(t!("paper.missing"))
        } else {
            None
        };
        let icon = if f.grid {
            theme::scaled_px(42.)
        } else {
            theme::icon()
        };
        let icon = if i.is_dir {
            crate::explorer::kind_icon(arke_core::filetype::FileKind::Folder, icon)
        } else {
            crate::explorer::path_icon(&path, icon)
        };
        let mut row = div()
            .id(("paper-item", ix))
            .debug_selector(move || format!("paper-item-{ix}"))
            .flex()
            .min_w_0()
            .items_center()
            .rounded(theme::r_8())
            .cursor_pointer()
            .when(!selected, |d| d.hover(|s| s.bg(theme::wash())))
            .when(selected, |d| d.bg(theme::signal_wash()))
            .when(missing, |d| d.text_color(theme::text_muted()))
            .tooltip_below(format!("{}\n{}", path.display(), i.note).trim().to_owned());
        let name_box = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(theme::s_6())
            .when(f.grid, |d| d.flex_col().justify_center().w_full())
            .child(icon)
            .child(div().min_w_0().truncate().child(name))
            .when_some(state, |d, s| {
                d.child(
                    div()
                        .text_size(theme::fs_11())
                        .text_color(theme::danger())
                        .child(s.into_owned()),
                )
            });
        if f.grid {
            row = row
                .flex_1()
                .justify_center()
                .h(theme::scaled_px(108.))
                .px(theme::s_8())
                .child(if let Some(ed) = editor {
                    ed.input.clone().into_any_element()
                } else {
                    name_box.into_any_element()
                });
        } else {
            row = row.w_full().h(theme::h_row_side());
            let mut name_box = Some(name_box);
            for n in (0..4).filter(|&n| visible(f, n)) {
                let mut content = cell(page, f, n)
                    .id(("paper-cell", n))
                    .debug_selector(move || format!("paper-cell-{ix}-{n}"));
                let field = match n {
                    0 => Field::Position,
                    1 => Field::Name,
                    _ => Field::Note,
                };
                if let Some(ed) = editor.filter(|ed| n != 2 && ed.field == field) {
                    content = content
                        .bg(theme::surface())
                        .border_1()
                        .border_color(theme::signal_line())
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(ed.input.clone());
                } else if n == 1 {
                    content = content.children(name_box.take());
                } else if n == 2 {
                    let target = path.clone();
                    content = content
                        .text_color(theme::text_muted())
                        .hover(|s| s.text_color(theme::signal()))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(path.parent().map_or_default(|p| p.display().to_string())),
                        )
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(move |ws, _: &ClickEvent, w, cx| {
                            cx.stop_propagation();
                            ws.open_source(&target, true, w, cx);
                        }));
                } else {
                    let target = path.clone();
                    let value = if n == 0 {
                        (ix + 1).to_string()
                    } else {
                        i.note.clone()
                    };
                    content = content
                        .text_color(theme::text_muted())
                        .child(div().truncate().child(value))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |ws, e: &MouseDownEvent, w, cx| {
                                if e.click_count == 2 {
                                    cx.stop_propagation();
                                    ws.begin_paper_edit(target.clone(), field, w, cx);
                                }
                            }),
                        );
                }
                row = row.child(content);
            }
        }
        let click = path.clone();
        let context = path.clone();
        let grid = f.grid;
        let movable = manual(f);
        let show_note = visible(f, 3) && !grid;
        let sorted = f.sort != "manual";
        row = row
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ws, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    if e.click_count == 2 {
                        ws.open_source(&click, false, w, cx);
                    } else if !selected || e.modifiers.control || e.modifiers.shift {
                        ws.paper_select(
                            click.clone(),
                            e.modifiers.control,
                            e.modifiers.shift,
                            w,
                            cx,
                        );
                    } else if let Some(p) = ws.shown_paper() {
                        w.focus(&p.focus, cx);
                    }
                }),
            )
            .on_click(cx.listener(move |ws, e: &ClickEvent, w, cx| {
                if selected
                    && !e.modifiers().control
                    && !e.modifiers().shift
                    && e.click_count() == 1
                    && ws.shown_paper().is_some_and(|p| p.selected.len() > 1)
                {
                    ws.paper_select(path.clone(), false, false, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |ws, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    if !selected {
                        ws.paper_select(context.clone(), false, false, w, cx);
                    } else if let Some(p) = ws.paper_mut() {
                        p.current = Some(context.clone());
                    }
                    let mut commands = vec![Open, Preview, Reveal, Copy];
                    if show_note {
                        commands.push(Edit(Field::Note));
                    }
                    if movable {
                        commands.extend([Up, Down, First, Last]);
                        if !grid {
                            commands.push(Edit(Field::Position));
                        }
                    }
                    if sorted {
                        commands.push(SaveOrder);
                    }
                    if missing {
                        commands.push(Relocate);
                    } else {
                        commands.push(Edit(Field::Name));
                    }
                    commands.push(Remove);
                    if !missing {
                        commands.push(Recycle);
                    }
                    ws.open_sidebar_menu(e.position, menu(commands), cx);
                }),
            );
        if editor.is_none() {
            let paths = selected_paths
                .filter(|_| selected)
                .cloned()
                .unwrap_or_else(|| Arc::new(vec![i.path.clone()]));
            let drag = DraggedFiles::from_paper(
                self.active_view().downgrade(),
                id,
                ShelfDrag {
                    paths,
                    kind: if i.is_dir {
                        arke_core::filetype::FileKind::Folder
                    } else {
                        arke_core::filetype::FileKind::Other
                    },
                },
            );
            row = row.on_drag(drag, |d, grab, _, cx| {
                let preview = DragPreview::start(d, grab, cx);
                cx.new(|_| preview)
            });
        }
        row.paper_insertion(id, Some(ix), movable)
            .into_any_element()
    }

    fn paper_list(
        &self,
        page: &PaperPage,
        f: &PaperFolder,
        indices: Vec<usize>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = page.id;
        let cols = if f.grid { 3 } else { 1 };
        let selected_paths = (page.selected.len() > 1).then(|| {
            Arc::new(
                indices
                    .iter()
                    .map(|&ix| &f.items[ix].path)
                    .filter(|p| page.selected.contains(*p))
                    .cloned()
                    .collect::<Vec<_>>(),
            )
        });
        uniform_list(
            ("paper-list", id),
            indices.len().div_ceil(cols),
            cx.processor(move |ws, range: Range<usize>, _, cx| {
                let Some(page) = ws.shown_paper() else {
                    return Vec::new();
                };
                let Some(f) = folder(id, cx) else {
                    return Vec::new();
                };
                range
                    .map(|n| {
                        let mut line = div().flex().w_full().min_w_0();
                        for slot in n * cols..(n + 1) * cols {
                            if let Some(&ix) = indices.get(slot).filter(|&&i| i < f.items.len()) {
                                line = line.child(ws.paper_row(
                                    page,
                                    f,
                                    ix,
                                    selected_paths.as_ref(),
                                    cx,
                                ));
                            } else {
                                line = line.child(div().flex_1());
                            }
                        }
                        line.into_any_element()
                    })
                    .collect::<Vec<AnyElement>>()
            }),
        )
        .track_scroll(&page.scroll)
        .flex_1()
        .min_h_0()
        .into_any_element()
    }

    fn paper_path(&self, page: &PaperPage, cx: &Context<Self>) -> AnyElement {
        let (fill, line) = crate::components::search_field(false, false);
        let mut parents = div().flex().min_w_0().overflow_hidden().items_center();
        for (index, &id) in page.ancestors.iter().enumerate() {
            let Some(parent) = folder(id, cx) else {
                continue;
            };
            let route = page.ancestors[..index].to_vec();
            parents = parents
                .child(
                    div()
                        .id(("paper-crumb", id))
                        .debug_selector(move || format!("paper-crumb-{id}"))
                        .min_w_0()
                        .truncate()
                        .px(theme::s_6())
                        .py(theme::s_2())
                        .rounded(theme::r_4())
                        .cursor_pointer()
                        .text_color(theme::text_muted())
                        .hover(|s| s.bg(theme::wash_strong()).text_color(theme::text()))
                        .child(parent.name.clone())
                        .on_click(cx.listener(move |ws, _, w, cx| {
                            ws.open_paper_at(id, route.clone(), w, cx);
                        })),
                )
                .child(
                    svg()
                        .path(Icon::ChevronRight.path())
                        .size(theme::icon_sm())
                        .text_color(theme::text_muted()),
                );
        }
        div()
            .id("paper-path")
            .debug_selector(|| "paper-path".into())
            .flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .items_center()
            .h(theme::h_ctl())
            .px(theme::s_8())
            .rounded(theme::r_8())
            .border_1()
            .bg(fill)
            .border_color(line)
            .child(
                svg()
                    .path(Icon::Folder.path())
                    .size(theme::icon())
                    .flex_none()
                    .text_color(theme::text_muted()),
            )
            .child(parents)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .px(theme::s_6())
                    .text_size(theme::fs_15())
                    .font_weight(theme::FW_STRONG)
                    .id("paper-current")
                    .tooltip_below(page.title.clone())
                    .child(page.title.clone()),
            )
            .into_any_element()
    }

    fn paper_navigation(&self, page: &PaperPage, cx: &mut Context<Self>) -> AnyElement {
        let up = crate::explorer::ghost_button(
            "up",
            Icon::ArrowUp,
            !page.ancestors.is_empty(),
            t!("nav.up"),
            cx.listener(|ws, _, w, cx| {
                if let Some((&id, route)) = ws.shown_paper().and_then(|p| p.ancestors.split_last())
                {
                    ws.open_paper_at(id, route.to_vec(), w, cx);
                }
            }),
        );
        self.page_navigation(up, cx)
    }

    /// Use the same two rows as a folder tab, without sending any operation to its hidden pane.
    fn paper_top_rows(
        &self,
        page: &PaperPage,
        favorites: bool,
        wide: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        use crate::explorer::Explorer;
        let room = w.viewport_size().width
            - if wide {
                Pixels::ZERO
            } else {
                theme::sidebar_width()
            };
        let width = (room / 6.).clamp(theme::h_ctl() * 4., theme::scaled_px(400.) * (2. / 3.));
        let mut first = Explorer::header_row()
            .debug_selector(|| "top-navigation".into())
            .child(self.paper_navigation(page, cx))
            .child(self.paper_path(page, cx));
        let mut commands = Explorer::header_row()
            .debug_selector(|| "top-commands".into())
            .when(favorites, |d| d.child(self.top_favorites(cx)));
        if let Some(f) = folder(page.id, cx) {
            let focused = page.filter.read(cx).focus_handle(cx).is_focused(w);
            let (fill, line) =
                crate::components::search_field(focused, !page.filter.read(cx).text().is_empty());
            first = first.child(
                div()
                    .debug_selector(|| "paper-filter".into())
                    .flex()
                    .items_center()
                    .gap(theme::s_6())
                    .w(width)
                    .min_w_0()
                    .h(theme::h_ctl())
                    .px(theme::s_8())
                    .bg(fill)
                    .border_1()
                    .border_color(line)
                    .rounded(theme::r_8())
                    .child(
                        svg()
                            .path(Icon::Search.path())
                            .size(theme::icon_sm())
                            .text_color(theme::text_muted()),
                    )
                    .child(div().flex_1().min_w_0().child(page.filter.clone())),
            );
            let mut toolbar = div()
                .id("paper-tools")
                .flex()
                .min_w_0()
                .items_center()
                .gap(theme::s_4())
                .overflow_x_scroll()
                .max_w(if favorites {
                    (room - theme::h_ctl() * 5.).max(theme::h_ctl() * 2.)
                } else {
                    room
                });
            for (key, icon, cmd) in [
                ("paper-add", Icon::Plus, Add(false)),
                ("paper-add-dir", Icon::Folder, Add(true)),
                ("paper-child", Icon::FolderPlus, NewChild),
                ("paper-paste", Icon::Paste, Paste),
                (
                    "paper-order",
                    if manual(f) { Icon::Sort } else { Icon::Lock },
                    Lock,
                ),
                (
                    "paper-view",
                    if f.grid {
                        Icon::ViewList
                    } else {
                        Icon::ViewGrid
                    },
                    Grid,
                ),
                ("paper-preview", Icon::Preview, Preview),
                ("paper-undo", Icon::Restore, Undo),
                ("paper-export", Icon::External, Export),
            ] {
                let tip = match cmd {
                    Lock if !manual(f) => t!("paper.unlock").into_owned(),
                    Grid if f.grid => t!("paper.list").into_owned(),
                    _ => label(cmd),
                };
                toolbar = toolbar.child(self.paper_button(
                    key,
                    icon,
                    cmd,
                    tip,
                    (cmd == Preview && page.preview.is_some()) || (cmd == Lock && f.locked),
                    cx,
                ));
            }

            commands = commands
                .when(favorites, |d| {
                    d.child(
                        div()
                            .w(px(1.))
                            .h(theme::s_16())
                            .mx(theme::s_4())
                            .flex_none()
                            .bg(theme::line()),
                    )
                })
                .child(toolbar);
        }
        div()
            .id("paper-top")
            .flex()
            .flex_col()
            .flex_none()
            .child(first)
            .child(commands)
            .into_any_element()
    }

    fn paper_content(&self, page: &PaperPage, f: &PaperFolder, cx: &Context<Self>) -> AnyElement {
        let id = page.id;
        let q = page.filter.read(cx).text().to_lowercase();
        let indices = order(f, &q);
        let count = indices.len();
        let places = f
            .items
            .iter()
            .filter_map(|i| i.path.parent())
            .collect::<HashSet<_>>()
            .len();
        let missing = f.items.iter().filter(|i| i.missing || i.offline).count();
        let status = t!(
            "paper.summary",
            count = count,
            total = f.items.len(),
            locations = places,
            missing = missing,
            selected = page.selected.len()
        )
        .into_owned();
        let mut rows = div()
            .id("paper-items")
            .paper_insertion(id, None, manual(f))
            .debug_selector(|| "paper-items".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(theme::s_8())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|ws, _, w, cx| {
                    if let Some(p) = ws.paper_mut() {
                        w.focus(&p.focus, cx);
                        p.current = None;
                        p.selected.clear();
                        p.preview = None;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let mut commands = vec![
                        NewChild,
                        Add(false),
                        Add(true),
                        Paste,
                        Refresh,
                        Undo,
                        Export,
                    ];
                    if let Some(f) = folder(id, cx) {
                        if f.sort != "manual" {
                            commands.push(SaveOrder);
                        }
                        if f.items.iter().any(|i| i.missing && !i.offline) {
                            commands.push(RemoveMissing);
                        }
                    }
                    ws.open_sidebar_menu(e.position, menu(commands), cx);
                }),
            );
        if !f.grid {
            rows = rows.child(self.paper_header(page, f, cx));
        }
        for &child in &f.children {
            let Some(sub) = folder(child, cx).filter(|s| s.name.to_lowercase().contains(&q)) else {
                continue;
            };
            rows = rows.child(
                div()
                    .id(("paper-sub", child))
                    .debug_selector(move || format!("paper-sub-{child}"))
                    .h(theme::h_row_side())
                    .px(theme::s_12())
                    .flex()
                    .items_center()
                    .gap(theme::s_8())
                    .cursor_pointer()
                    .rounded(theme::r_8())
                    .hover(|d| d.bg(theme::wash()))
                    .child(
                        svg()
                            .path(Icon::Folder.path())
                            .size(theme::icon())
                            .text_color(theme::signal()),
                    )
                    .child(sub.name.clone())
                    .child(
                        div()
                            .text_color(theme::text_muted())
                            .child(sub.items.len().to_string()),
                    )
                    .on_click(cx.listener(move |ws, _, w, cx| ws.open_paper_child(child, w, cx)))
                    .on_drag(
                        crate::workspace::DraggedPaper {
                            id: child,
                            parent: Some(page.id),
                            name: sub.name.clone(),
                        },
                        |d, _, _, cx| d.start(cx),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            ws.open_sidebar_menu(e.position, menu([Unlink(child)]), cx);
                        }),
                    ),
            );
        }
        if count == 0 {
            rows = rows.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(theme::s_12())
                    .text_color(theme::text_muted())
                    .child(
                        svg()
                            .path(Icon::FolderPlus.path())
                            .size(theme::scaled_px(36.))
                            .text_color(theme::text_subtle()),
                    )
                    .child(if q.is_empty() {
                        t!("paper.empty").into_owned()
                    } else {
                        t!("paper.no_match").into_owned()
                    }),
            );
        } else {
            rows = rows.child(self.paper_list(page, f, indices, cx));
        }
        let preview = page
            .preview
            .as_ref()
            .map(|_| self.active_view().read(cx).preview.clone());
        let summary = page.message.clone().unwrap_or(status);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(rows)
                    .children(preview),
            )
            .child(
                div()
                    .id("paper-status")
                    .flex_none()
                    .truncate()
                    .text_size(theme::fs_12())
                    .text_color(theme::text_muted())
                    .px(theme::s_16())
                    .py(theme::s_8())
                    .tooltip_below(summary.clone())
                    .child(summary),
            )
            .into_any_element()
    }

    pub(in crate::workspace) fn render_paper_page(
        &self,
        w: &Window,
        cx: &mut Context<Self>,
        header: &mut Option<AnyElement>,
    ) -> Option<AnyElement> {
        let page = self.shown_paper()?;
        let id = page.id;
        let favorites = self.active_view().read(cx).display.bar.favorites_top;
        let wide = favorites && Self::tabs_in_title(cx);
        let mut rows = Some(self.paper_top_rows(page, favorites, wide, w, cx));
        if wide {
            *header = rows.take();
        }
        let top = (!Self::tabs_in_title(cx)).then(|| {
            let middle = Self::page_title_middle(
                page.title.clone(),
                Icon::Folder,
                None,
                ["paper-drag", "paper-drag-end"],
                &cx.entity().downgrade(),
                w,
                cx,
            );
            div()
                .h(theme::h_bar())
                .flex_none()
                .flex()
                .items_center()
                .gap(theme::s_2())
                .pr(theme::s_8())
                .children(Self::page_lead(cx))
                .children(middle)
                .children(Self::page_caption(w, cx))
        });
        let content = if let Some(f) = folder(id, cx) {
            self.paper_content(page, f, cx)
        } else {
            div()
                .flex()
                .items_center()
                .justify_center()
                .flex_1()
                .gap(theme::s_12())
                .child(t!("paper.deleted").into_owned())
                .child(self.paper_button(
                    "paper-recover",
                    Icon::Restore,
                    Undo,
                    label(Undo),
                    false,
                    cx,
                ))
                .into_any_element()
        };
        Some(
            div()
                .id(("paper-page", id))
                .debug_selector(|| "paper-page".into())
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .children(top)
                .children(self.tab_strip_under_bar(w, cx))
                .children(rows)
                .child(
                    div()
                        .id("paper-surface")
                        .track_focus(&page.focus)
                        .key_context("PaperPage")
                        .on_key_down(cx.listener(Self::paper_key))
                        .capture_key_down(cx.listener(move |ws, e: &KeyDownEvent, w, cx| {
                            if let Some(ed) = ws.shown_paper().and_then(|p| p.editor.as_ref())
                                && ed.input.read(cx).focus_handle(cx).is_focused(w)
                                && (e.keystroke.key == "tab"
                                    || e.keystroke.key == "enter" && e.keystroke.modifiers.shift)
                            {
                                cx.stop_propagation();
                                ws.finish_paper_edit(
                                    id,
                                    true,
                                    if e.keystroke.modifiers.shift { -1 } else { 1 },
                                    w,
                                    cx,
                                );
                            }
                        }))
                        .drop_target(
                            DropPlace::paper(Self::tab_target(&cx.entity().downgrade()), Some(id))
                                .on_add(move |added, _, cx| {
                                    if let Added::Shelf(items) = added {
                                        edit(cx, |lib| lib.add(id, items));
                                        PaperStore::global(cx).update(cx, PaperStore::refresh);
                                    }
                                }),
                        )
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .mr(theme::paper_gap())
                        .mb(theme::paper_gap())
                        .rounded(theme::r_paper())
                        .bg(theme::paper())
                        .shadow(theme::elev_2())
                        .overflow_hidden()
                        .child(content),
                )
                .into_any_element(),
        )
    }
}
