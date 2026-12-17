//! Links into the shared paper library. Different links can open the same list.
use super::{Sidebar, SidebarAction, row};
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::explorer::{Added, DropPlace, TakesDrops as _};
use crate::papers::{Library, PaperStore};
use crate::settings::{SettingsStore, SidebarSection};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;
use crate::workspace::Workspace;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, Focusable, MouseButton, MouseDownEvent, Window,
    div, prelude::*, svg,
};
use rust_i18n::t;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workspace) enum Link {
    Open(u64, Vec<u64>),
    Child(u64, Vec<u64>),
    Rename(u64, Option<u64>),
    Export(u64),
    Paths(u64),
    Unlink(Option<u64>, u64),
    Delete(u64),
    Undo,
}

pub(super) struct Rename {
    id: u64,
    parent: Option<u64>,
    input: Entity<TextInput>,
    _events: [gpui::Subscription; 2],
}

#[derive(Clone)]
pub(crate) struct DraggedPaper {
    pub(crate) id: u64,
    pub(in crate::workspace) parent: Option<u64>,
    pub(in crate::workspace) name: String,
}

impl Render for DraggedPaper {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(theme::s_12())
            .py(theme::s_6())
            .bg(theme::paper())
            .rounded(theme::r_8())
            .shadow(theme::elev_2())
            .text_color(theme::text())
            .child(self.name.clone())
    }
}

impl DraggedPaper {
    pub(in crate::workspace) fn start(&self, cx: &mut App) -> Entity<Self> {
        crate::explorer::PendingDragOut::prepare_paper(self.id, cx);
        cx.new(|_| self.clone())
    }
}

fn add(id: Option<u64>, items: Vec<(std::path::PathBuf, bool)>, cx: &mut App) {
    if items.is_empty() {
        return;
    }
    let store = PaperStore::global(cx);
    store.update(cx, |s, cx| {
        s.edit(cx, |lib| {
            let id = id.unwrap_or_else(|| lib.create(None));
            lib.add(id, items);
        });
        s.refresh(cx);
    });
    if id.is_none() {
        expand(cx);
    }
}

fn expand(cx: &mut App) {
    SettingsStore::global(cx).update(cx, |store, cx| {
        store.update(
            |s| {
                if s.is_collapsed(SidebarSection::PaperFolders) {
                    s.toggle_collapsed(SidebarSection::PaperFolders);
                }
            },
            cx,
        )
    });
}

fn place(d: &DraggedPaper, parent: Option<u64>, before: Option<u64>, w: &Window, cx: &mut App) {
    cx.stop_propagation();
    PaperStore::global(cx).update(cx, |s, cx| {
        s.edit(cx, |lib| {
            lib.place(d.id, d.parent, parent, before, w.modifiers().control)
        })
    });
}

impl Sidebar {
    fn drop_files(
        &self,
        d: gpui::Stateful<gpui::Div>,
        id: Option<u64>,
    ) -> gpui::Stateful<gpui::Div> {
        d.drop_target(
            DropPlace::paper(Workspace::tab_target(&self.workspace), id).on_add(
                move |added, _, cx| {
                    if let Added::Shelf(items) = added {
                        add(id, items, cx);
                    }
                },
            ),
        )
    }
    pub(super) fn render_paper_folders(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let collapsed = SettingsStore::global(cx)
            .read(cx)
            .settings
            .is_collapsed(SidebarSection::PaperFolders);
        let create =
            crate::components::IconButton::new("new-paper-folder", Icon::Plus, t!("paper.new"))
                .size(crate::components::IconButtonSize::Small)
                .into_div()
                .debug_selector(|| "new-paper-folder".into())
                .on_click(self.on_window(|ws, _: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    expand(cx);
                    let id = PaperStore::global(cx)
                        .update(cx, |s, cx| s.edit(cx, |lib| lib.create(None)));
                    ws.open_paper(id, w, cx);
                }));
        let heading = self.section_header(
            SidebarSection::PaperFolders,
            collapsed,
            vec![create.into_any_element()],
            cx,
        );
        let mut rows = vec![
            self.drop_files(heading, None)
                .drag_over::<DraggedPaper>(|s, _, _, _| s.bg(theme::signal_wash()))
                .on_drop(|d: &DraggedPaper, w, cx| place(d, None, None, w, cx))
                .into_any_element(),
        ];
        if collapsed || crate::layout::marks::on() {
            return rows;
        }
        let store = PaperStore::global(cx);
        let library = &store.read(cx).library;
        for &id in &library.roots {
            self.paper_row(library, id, &mut Vec::new(), &mut rows, cx);
        }
        // The heading accepts drops even when empty. Never shift the tabs during a drag.
        rows
    }

    fn paper_row(
        &self,
        lib: &Library,
        id: u64,
        ancestors: &mut Vec<u64>,
        rows: &mut Vec<AnyElement>,
        cx: &Context<Self>,
    ) {
        let Some(f) = lib.get(id) else { return };
        let parent = ancestors.last().copied();
        let depth = ancestors.len();
        let folded = self.folded_papers.contains(&id);
        let ix = rows.len();
        let mut d = div()
            .id(("paper-folder", ix))
            .debug_selector(move || format!("paper-folder-{id}"))
            .a11y_button(f.name.clone())
            .flex()
            .flex_none()
            .relative()
            .h(theme::h_row_side())
            .items_center()
            .gap(theme::s_6())
            .pl(theme::s_8() + theme::s_12() * depth.min(8) as f32)
            .pr(theme::s_8())
            .rounded(theme::r_8())
            .cursor_pointer()
            .hover(|d| d.bg(theme::wash_strong()))
            .when(self.props.paper_id == Some(id), |d| {
                d.bg(theme::signal_wash())
            })
            .child(
                div()
                    .id(("fold-paper", ix))
                    .size(theme::icon_sm())
                    .flex_none()
                    .when(!f.children.is_empty(), |d| {
                        d.child(
                            svg()
                                .path(Icon::ChevronRight.path())
                                .size(theme::icon_sm())
                                .text_color(theme::text_muted())
                                .when(!folded, |s| {
                                    s.with_transformation(gpui::Transformation::rotate(
                                        gpui::percentage(0.25),
                                    ))
                                }),
                        )
                        .on_click(cx.listener(
                            move |s, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                if !s.folded_papers.insert(id) {
                                    s.folded_papers.remove(&id);
                                }
                                cx.notify();
                            },
                        ))
                    }),
            )
            .child(
                svg()
                    .path(Icon::Folder.path())
                    .size(theme::icon_sm())
                    .flex_none()
                    .text_color(theme::signal()),
            );
        if let Some(rename) = self
            .paper_rename
            .as_ref()
            .filter(|r| r.id == id && r.parent == parent)
        {
            d = d.child(
                div()
                    .min_w_0()
                    .flex_1()
                    .bg(theme::surface())
                    .child(rename.input.clone()),
            );
        } else {
            let route = ancestors.clone();
            let menu_route = route.clone();
            d = d
                .child(div().flex_1().min_w_0().truncate().child(f.name.clone()))
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_subtle())
                        .child(f.items.len().to_string()),
                )
                .on_click(self.on_window(move |ws, _: &ClickEvent, w, cx| {
                    ws.open_paper_at(id, route.clone(), w, cx)
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    self.on_window(move |ws, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let mut commands = vec![
                            (t!("paper.open"), Link::Open(id, menu_route.clone())),
                            (t!("paper.child"), Link::Child(id, menu_route.clone())),
                            (t!("paper.rename"), Link::Rename(id, parent)),
                            (t!("paper.paths"), Link::Paths(id)),
                            (t!("paper.export"), Link::Export(id)),
                            (t!("paper.undo"), Link::Undo),
                        ];
                        if parent.is_some()
                            || PaperStore::global_ref(cx).is_some_and(|s| {
                                s.library.folders.iter().any(|p| p.children.contains(&id))
                            })
                        {
                            commands.push((t!("paper.unlink"), Link::Unlink(parent, id)));
                        }
                        commands.push((t!("paper.delete"), Link::Delete(id)));
                        ws.open_sidebar_menu(
                            e.position,
                            commands
                                .into_iter()
                                .map(|(title, c)| row(title, SidebarAction::PaperLink(c)))
                                .collect(),
                            cx,
                        );
                    }),
                )
                .on_drag(
                    DraggedPaper {
                        id,
                        parent,
                        name: f.name.clone(),
                    },
                    |d, _, _, cx| d.start(cx),
                );
        }
        let siblings = parent
            .and_then(|p| lib.get(p))
            .map_or(&lib.roots, |f| &f.children);
        let next = siblings
            .iter()
            .position(|&n| n == id)
            .and_then(|n| siblings.get(n + 1))
            .copied();
        let mut d = self
            .drop_files(d, Some(id))
            .drag_over::<DraggedPaper>(|s, _, _, _| s.bg(theme::signal_wash()))
            .on_drop(move |drag: &DraggedPaper, w, cx| place(drag, Some(id), None, w, cx));
        for (top, before) in [(true, Some(id)), (false, next)] {
            d = d.child(
                div()
                    .id((if top { "paper-before" } else { "paper-after" }, ix))
                    .absolute()
                    .left_0()
                    .right_0()
                    .h(theme::s_6())
                    .when(top, |d| d.top_0())
                    .when(!top, |d| d.bottom_0())
                    .drag_over::<DraggedPaper>(move |s, _, _, _| {
                        if top { s.border_t_2() } else { s.border_b_2() }
                            .border_color(theme::signal())
                    })
                    .on_drop(move |drag: &DraggedPaper, w, cx| place(drag, parent, before, w, cx)),
            );
        }
        rows.push(d.into_any_element());
        if !folded {
            for &child in &f.children {
                ancestors.push(id);
                self.paper_row(lib, child, ancestors, rows, cx);
                ancestors.pop();
            }
        }
    }

    fn finish_paper_name(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(r) = self.paper_rename.take() else {
            return;
        };
        let value = r.input.read(cx).committed_text();
        if save && !value.trim().is_empty() {
            PaperStore::global(cx).update(cx, |s, cx| {
                s.edit(cx, |lib| lib.rename(r.id, value.trim().to_owned()))
            });
        }
        cx.notify();
    }
}

impl Workspace {
    pub(in crate::workspace) fn run_paper_link(
        &mut self,
        link: Link,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let store = PaperStore::global(cx);
        match link {
            Link::Open(id, route) => self.open_paper_at(id, route, w, cx),
            Link::Child(id, mut route) => {
                let child = store.update(cx, |s, cx| s.edit(cx, |lib| lib.create(Some(id))));
                self.sidebar.update(cx, |s, cx| {
                    s.folded_papers.remove(&id);
                    cx.notify();
                });
                route.push(id);
                self.open_paper_at(child, route, w, cx);
            }
            Link::Export(id) => self.export_paper(id, w, cx),
            Link::Undo => store.update(cx, PaperStore::undo),
            Link::Paths(id) => {
                let text = store.read(cx).library.path_list(id);
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            }
            Link::Unlink(parent, id) => {
                store.update(cx, |s, cx| s.edit(cx, |lib| lib.unlink(parent, id)))
            }
            Link::Rename(id, parent) => {
                let Some(name) = store.read(cx).library.get(id).map(|f| f.name.clone()) else {
                    return;
                };
                self.sidebar.update(cx, |s, cx| {
                    let input = cx.new(|cx| {
                        let mut i = TextInput::new("", cx);
                        i.set_text(name, cx);
                        i.select_all_text(cx);
                        i
                    });
                    let focus = input.read(cx).focus_handle(cx);
                    let events = [
                        cx.subscribe_in(&input, w, |s, _, e: &InputEvent, _, cx| {
                            if !matches!(e, InputEvent::Changed) {
                                s.finish_paper_name(matches!(e, InputEvent::Confirm), cx);
                            }
                        }),
                        cx.on_blur(&focus, w, |s, _, cx| s.finish_paper_name(true, cx)),
                    ];
                    s.paper_rename = Some(Rename {
                        id,
                        parent,
                        input,
                        _events: events,
                    });
                    w.focus(&focus, cx);
                    cx.notify();
                });
            }
            Link::Delete(id) => {
                let Some(name) = store.read(cx).library.get(id).map(|f| f.name.clone()) else {
                    return;
                };
                let detail = t!("paper.delete_detail", name = name).into_owned();
                let answer = w.prompt(
                    gpui::PromptLevel::Warning,
                    &t!("paper.delete"),
                    Some(&detail),
                    &[
                        gpui::PromptButton::cancel(t!("paper.cancel").into_owned()),
                        gpui::PromptButton::new(t!("paper.delete").into_owned()),
                    ],
                    cx,
                );
                cx.spawn(async move |_, cx| {
                    if answer.await == Ok(1) {
                        store.update(cx, |s, cx| s.edit(cx, |lib| lib.delete(id)));
                    }
                })
                .detach();
            }
        }
    }
}
