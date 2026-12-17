use super::*;
use crate::workspace::DraggedPaper;
use gpui::{DispatchPhase, MouseMoveEvent, MouseUpEvent};

fn menu(rows: impl IntoIterator<Item = (String, Action)>) -> Vec<(SharedString, SidebarAction)> {
    rows.into_iter()
        .map(|(text, a)| (text.into(), SidebarAction::Dock(a)))
        .collect()
}
pub(super) fn unit() -> f32 {
    f32::from(theme::scaled_px(1.))
}
fn viewport(w: &Window) -> (f32, f32) {
    (
        f32::from(w.viewport_size().width) / unit(),
        f32::from(w.viewport_size().height) / unit(),
    )
}
fn bounds(d: &Panel, w: &Window, offset: f32) -> [f32; 4] {
    let (vw, vh) = viewport(w);
    if d.desktop.is_some() {
        return [0., 0., vw, vh];
    }
    let (width, height) = panel_size(d);
    let width = width.min((vw - 10.).max(1.));
    let height = height.min((vh - 56.).max(1.));
    let (x, y) = match d.edge {
        Some(Edge::Left) => (0., if d.shown { d.y } else { 60. + offset }),
        Some(Edge::Right) => (vw - width, if d.shown { d.y } else { 60. + offset }),
        Some(Edge::Bottom) => (if d.shown { d.x } else { 64. + offset }, vh - height),
        Some(Edge::Top) | None => (d.x, d.y),
    };
    [
        x.clamp(0., (vw - width).max(0.)),
        y.clamp(42., (vh - height).max(42.)),
        width,
        height,
    ]
}

pub(super) fn panel_size(d: &Panel) -> (f32, f32) {
    let vertical = matches!(d.form, Form::Vertical | Form::VerticalPill);
    let long = matches!(d.form, Form::Bar | Form::Vertical);
    let len = if long { 216. } else { 116. };
    if d.shown {
        (d.w.max(328.), d.h.max(206.))
    } else {
        match d.edge {
            Some(Edge::Left | Edge::Right) => (32., 114.),
            Some(Edge::Bottom | Edge::Top) => (120., 32.),
            None if vertical => (34., len),
            _ => (len, 34.),
        }
    }
}
fn button(
    key: &'static str,
    icon: Icon,
    tip: String,
    action: Action,
    cx: &Context<Workspace>,
) -> AnyElement {
    crate::components::IconButton::new(key, icon, tip)
        .size(crate::components::IconButtonSize::Small)
        .into_div()
        .debug_selector(move || key.into())
        .on_click(cx.listener(move |ws, _, w, cx| {
            cx.stop_propagation();
            ws.dock_action(action.clone(), w, cx);
        }))
        .into_any_element()
}
fn add_menu(id: u64) -> Vec<(String, Action)> {
    vec![
        (t!("dock.new_board").into_owned(), Action::Board(id)),
        (t!("dock.folder").into_owned(), Action::Folder(id)),
        (
            t!("dock.preview").into_owned(),
            Action::Source(id, Source::Preview),
        ),
        (t!("dock.collect").into_owned(), Action::Collect(id)),
        (
            t!("shelf.title").into_owned(),
            Action::Source(id, Source::Shelf),
        ),
        (
            t!("sidebar.favorites").into_owned(),
            Action::Source(id, Source::Favorites),
        ),
        (
            t!("paper.title").into_owned(),
            Action::Source(id, Source::Papers),
        ),
    ]
}
impl Workspace {
    pub(in crate::workspace) fn dock_menu(
        &mut self,
        id: u64,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(d) = self.docks.layout.panel(id) else {
            return;
        };
        let mut rows = vec![
            (t!("dock.rename").into_owned(), Action::Rename(id)),
            (t!("dock.new_board").into_owned(), Action::Board(id)),
            (t!("dock.collect").into_owned(), Action::Collect(id)),
            (
                if d.desktop.is_some() {
                    t!("dock.to_window")
                } else {
                    t!("dock.to_screen")
                }
                .into_owned(),
                Action::Detach(id),
            ),
            (t!("dock.float").into_owned(), Action::Form(id, Form::Float)),
            (t!("dock.bar").into_owned(), Action::Form(id, Form::Bar)),
            (
                t!("dock.vertical").into_owned(),
                Action::Form(id, Form::Vertical),
            ),
            (t!("dock.pill").into_owned(), Action::Form(id, Form::Pill)),
            (
                t!("dock.vpill").into_owned(),
                Action::Form(id, Form::VerticalPill),
            ),
            (t!("dock.left").into_owned(), Action::Edge(id, Edge::Left)),
            (t!("dock.right").into_owned(), Action::Edge(id, Edge::Right)),
            (
                t!("dock.bottom").into_owned(),
                Action::Edge(id, Edge::Bottom),
            ),
        ];
        if d.desktop.is_some() {
            rows.push((t!("dock.top").into_owned(), Action::Edge(id, Edge::Top)));
        } else if d.edge.is_some() {
            rows.push((t!("dock.overlay").into_owned(), Action::Overlay(id, true)));
            rows.push((t!("dock.reserve").into_owned(), Action::Overlay(id, false)));
        }
        rows.extend([
            (
                t!("dock.tool_left").into_owned(),
                Action::Tools(id, Some(Edge::Left)),
            ),
            (
                t!("dock.tool_right").into_owned(),
                Action::Tools(id, Some(Edge::Right)),
            ),
            (
                t!("dock.tool_bottom").into_owned(),
                Action::Tools(id, Some(Edge::Bottom)),
            ),
        ]);
        if d.tools.is_some() {
            rows.push((t!("dock.no_tools").into_owned(), Action::Tools(id, None)));
        }
        if d.open {
            rows.push((t!("dock.close").into_owned(), Action::Hide(id)));
        }
        rows.push((t!("dock.delete").into_owned(), Action::Delete(id)));
        self.open_sidebar_menu(pos, menu(rows), cx);
    }
    pub(in crate::workspace) fn drop_on_dock(
        &mut self,
        id: u64,
        t: &DraggedTab,
        split: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let ix = self.tab_drag.tab.take().unwrap_or(t.ix);
        self.dock_attach(id, ix, split, w, cx);
    }
    fn dock_strip(&self, d: &Panel, cx: &Context<Self>) -> AnyElement {
        let id = d.id;
        let mut strip = div()
            .id(("dock-strip", id))
            .debug_selector(move || format!("dock-strip-{id}"))
            .flex()
            .items_center()
            .h(theme::h_row_side())
            .flex_none()
            .gap(theme::s_4())
            .px(theme::s_6())
            .bg(theme::wash())
            .border_b_1()
            .border_color(theme::line())
            .drag_over::<DraggedTab>(|s, _, _, _| s.bg(theme::signal_wash()))
            .on_drop(
                cx.listener(move |ws, t: &DraggedTab, w, cx| ws.drop_on_dock(id, t, false, w, cx)),
            )
            .on_drop(cx.listener(move |ws, t: &DockTab, w, cx| {
                ws.dock_tab_move(t.0, t.1, id, None, false, w, cx)
            }))
            .on_drop(cx.listener(move |ws, s: &Section, w, cx| {
                ws.dock_action(Action::Source(id, s.0), w, cx)
            }))
            .on_drop(cx.listener(move |ws, p: &DraggedPaper, w, cx| {
                ws.dock_action(Action::Source(id, Source::Paper(p.id)), w, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    ws.open_sidebar_menu(e.position, menu(add_menu(id)), cx);
                }),
            );
        let mut tabs = div()
            .id("dock-tabs")
            .flex()
            .items_center()
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap(theme::s_4());
        for (n, page) in d.tabs.iter().enumerate() {
            let name = page.name(cx);
            let folder = matches!(page, Page::Folder { .. });
            let split = d.split.is_some();
            let count = d.tabs.len();
            let current = n == d.active || d.split == Some(n);
            let icon = match page {
                Page::Board(_) => Icon::ViewGrid,
                Page::Folder { .. } => Icon::Folder,
                Page::Source(_) => Icon::TabsSide,
            };
            tabs = tabs.child(
                div()
                    .id(("dock-tab", n))
                    .debug_selector(move || format!("dock-tab-{id}-{n}"))
                    .flex()
                    .items_center()
                    .gap(theme::s_4())
                    .flex_none()
                    .h(theme::h_row_tight())
                    .max_w(theme::scaled_px(150.))
                    .rounded(theme::r_8())
                    .px(theme::s_8())
                    .cursor_pointer()
                    .text_size(theme::fs_12())
                    .when(current, |s| {
                        s.bg(theme::signal_wash()).text_color(theme::signal())
                    })
                    .hover(|s| s.bg(theme::wash_strong()))
                    .child(svg().path(icon.path()).size(theme::icon_sm()).flex_none())
                    .child(div().min_w_0().truncate().child(name.clone()))
                    .tooltip_below(name.clone())
                    .on_drag(DockTab(id, n, name), |t, _, _, cx| cx.new(|_| t.clone()))
                    .drag_over::<DockTab>(|s, _, _, _| s.border_l_2().border_color(theme::signal()))
                    .on_drop(cx.listener(move |ws, t: &DockTab, w, cx| {
                        cx.stop_propagation();
                        ws.dock_tab_move(t.0, t.1, id, Some(n), false, w, cx);
                    }))
                    .on_click(
                        cx.listener(move |ws, _, w, cx| {
                            ws.dock_action(Action::Select(id, n), w, cx)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let mut rows = Vec::new();
                            if folder {
                                rows.push((t!("dock.back").into_owned(), Action::Back(id, n)));
                            }
                            if count > 1 {
                                rows.push((
                                    if split {
                                        t!("dock.unsplit")
                                    } else {
                                        t!("dock.split")
                                    }
                                    .into_owned(),
                                    Action::Split(id, n),
                                ));
                            }
                            rows.push((t!("dock.close_tab").into_owned(), Action::Close(id, n)));
                            ws.open_sidebar_menu(e.position, menu(rows), cx);
                        }),
                    ),
            );
        }
        strip = strip.child(tabs).child(
            div()
                .id("dock-add-tab")
                .debug_selector(|| "dock-add-tab".into())
                .flex()
                .items_center()
                .justify_center()
                .size(theme::s_20() + theme::s_4())
                .cursor_pointer()
                .rounded(theme::r_8())
                .hover(|d| d.bg(theme::wash_strong()))
                .child(svg().path(Icon::Plus.path()).size(theme::icon_sm()))
                .on_click(cx.listener(move |ws, e: &ClickEvent, _, cx| {
                    ws.open_sidebar_menu(e.position(), menu(add_menu(id)), cx)
                })),
        );
        strip.into_any_element()
    }
    fn dock_page(&self, d: &Panel, n: usize, cx: &Context<Self>) -> AnyElement {
        let page = match d.tabs.get(n) {
            Some(Page::Board(board)) => self.render_board(d.id, n, board, cx),
            Some(Page::Source(Source::Preview)) => div()
                .debug_selector(|| "dock-preview".into())
                .size_full()
                .children(
                    self.docks
                        .previews
                        .get(&(d.id, n))
                        .map(crate::explorer::DockPreview::view),
                )
                .into_any_element(),
            Some(Page::Source(s)) => self.render_source(d.id, n, *s, cx),
            Some(Page::Folder { key, .. }) => {
                let mut line = div().flex().flex_1().min_h_0().min_w_0().overflow_hidden();
                if let Some(tab) = self.docks.live.get(key) {
                    for p in &tab.panes {
                        line = line.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .overflow_hidden()
                                .child(p.view.clone()),
                        );
                    }
                }
                line.into_any_element()
            }
            None => div().into_any_element(),
        };
        div()
            .id(("dock-page", n))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(page)
            .into_any_element()
    }
    fn dock_body(&self, d: &Panel, cx: &Context<Self>) -> AnyElement {
        let id = d.id;
        let mut body = div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .child(self.dock_page(d, d.active, cx));
        if let Some(n) = d.split {
            body = body
                .child(div().w(px(1.)).bg(theme::line()))
                .child(self.dock_page(d, n, cx));
        }
        if self.tab_drag.tab.is_some() || cx.has_active_drag() {
            body = body.child(
                div()
                    .id("dock-split-zone")
                    .absolute()
                    .right_0()
                    .top_0()
                    .bottom_0()
                    .w(theme::s_32())
                    .drag_over::<DraggedTab>(|s, _, _, _| {
                        s.bg(theme::signal_wash())
                            .border_l_2()
                            .border_color(theme::signal())
                    })
                    .drag_over::<DockTab>(|s, _, _, _| {
                        s.bg(theme::signal_wash())
                            .border_l_2()
                            .border_color(theme::signal())
                    })
                    .on_drop(cx.listener(move |ws, t: &DraggedTab, w, cx| {
                        ws.drop_on_dock(id, t, true, w, cx)
                    }))
                    .on_drop(cx.listener(move |ws, t: &DockTab, w, cx| {
                        ws.dock_tab_move(t.0, t.1, id, None, true, w, cx)
                    })),
            );
        }
        let Some(edge) = d.tools else {
            return body.into_any_element();
        };
        let tools = div()
            .flex()
            .when(edge != Edge::Bottom, |s| s.flex_col())
            .p(theme::s_4())
            .gap(theme::s_4())
            .bg(theme::wash())
            .child(
                div()
                    .id("quick-grip")
                    .debug_selector(|| "quick-grip".into())
                    .size(theme::s_20())
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor(gpui::CursorStyle::OpenHand)
                    .child(
                        svg()
                            .path(Icon::Grip.path())
                            .size(theme::icon_sm())
                            .text_color(theme::text_muted()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |ws, e: &MouseDownEvent, w, cx| {
                            ws.begin_dock_drag(id, e.position, DragMode::Tools, w, cx);
                        }),
                    ),
            )
            .child(button(
                "quick-folder",
                Icon::Folder,
                t!("dock.folder").into_owned(),
                Action::Folder(id),
                cx,
            ))
            .child(button(
                "quick-board",
                Icon::ViewGrid,
                t!("dock.new_board").into_owned(),
                Action::Board(id),
                cx,
            ))
            .child(button(
                "quick-preview",
                Icon::Preview,
                t!("dock.preview").into_owned(),
                Action::Source(id, Source::Preview),
                cx,
            ))
            .child(button(
                "quick-shelf",
                Icon::Shelf,
                t!("shelf.title").into_owned(),
                Action::Source(id, Source::Shelf),
                cx,
            ))
            .child(button(
                "quick-find",
                Icon::Search,
                t!("dock.search").into_owned(),
                Action::Search(id),
                cx,
            ));
        let line = div()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .when(edge == Edge::Bottom, |s| s.flex_col());
        if edge == Edge::Left {
            line.child(tools).child(body)
        } else {
            line.child(body).child(tools)
        }
        .into_any_element()
    }
    pub(super) fn dock_panel(
        &self,
        d: &Panel,
        offset: f32,
        w: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = d.id;
        let [x, y, width, height] = bounds(d, w, offset);
        let mut panel = div()
            .id(("dock", id))
            .debug_selector(move || format!("dock-{id}"))
            .absolute()
            .left(theme::scaled_px(x))
            .top(theme::scaled_px(y))
            .w(theme::scaled_px(width))
            .h(theme::scaled_px(height))
            .occlude()
            .flex()
            .flex_col()
            .bg(theme::overlay())
            .text_color(theme::text())
            .text_size(theme::fs_13())
            .border_1()
            .border_color(if self.docks.focus == Some(id) {
                theme::signal_line()
            } else {
                theme::line_strong()
            })
            .shadow(theme::elev_float())
            .rounded(theme::r_8())
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |ws, _, _, cx| {
                    if ws.docks.focus != Some(id) {
                        ws.raise_dock(id);
                        cx.notify();
                    }
                }),
            );
        if !d.shown {
            let vertical = height > width;
            let text = if vertical {
                d.name
                    .chars()
                    .take(6)
                    .map(|c| c.to_string())
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                d.name.clone()
            };
            return panel
                .when(
                    matches!(d.form, Form::Pill | Form::VerticalPill) && d.edge.is_none(),
                    |s| s.rounded(theme::R_FULL),
                )
                .when(!vertical, |s| s.flex_row())
                .items_center()
                .justify_center()
                .px(theme::s_6())
                .cursor_pointer()
                .gap(theme::s_4())
                .child(
                    svg()
                        .path(Icon::Window.path())
                        .size(theme::icon_sm())
                        .text_color(theme::signal()),
                )
                .child(
                    div()
                        .min_w_0()
                        .when(!vertical, |s| s.truncate())
                        .text_size(theme::fs_12())
                        .child(text),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |ws, e: &MouseDownEvent, w, cx| {
                        ws.begin_dock_drag(id, e.position, DragMode::Move, w, cx);
                    }),
                )
                .on_click(cx.listener(move |ws, e: &ClickEvent, w, cx| {
                    if e.is_keyboard() || !ws.docks.moved {
                        ws.dock_action(Action::Open(id), w, cx);
                    }
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        ws.dock_menu(id, e.position, cx);
                    }),
                )
                .on_drop(cx.listener(move |ws, t: &DraggedTab, w, cx| {
                    ws.drop_on_dock(id, t, false, w, cx)
                }))
                .into_any_element();
        }
        let edit = self.docks.edit.as_ref().filter(|e| e.id == id);
        let title = if let Some(e) = edit {
            div()
                .flex_1()
                .min_w_0()
                .bg(theme::wash())
                .rounded(theme::r_8())
                .px(theme::s_8())
                .child(e.input.clone())
                .into_any_element()
        } else {
            div()
                .id("dock-title")
                .debug_selector(move || format!("dock-title-{id}"))
                .flex()
                .items_center()
                .h_full()
                .flex_1()
                .min_w_0()
                .gap(theme::s_6())
                .cursor(gpui::CursorStyle::OpenHand)
                .child(
                    svg()
                        .path(Icon::Grip.path())
                        .size(theme::icon_sm())
                        .text_color(theme::text_subtle()),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(d.name.clone()),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |ws, e: &MouseDownEvent, w, cx| {
                        if e.click_count == 2 {
                            ws.dock_action(Action::Collapse(id), w, cx);
                        } else {
                            ws.begin_dock_drag(id, e.position, DragMode::Move, w, cx);
                        }
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        ws.dock_menu(id, e.position, cx);
                    }),
                )
                .into_any_element()
        };
        let mut bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_2())
            .px(theme::s_6())
            .h(theme::h_row_side() + theme::s_6())
            .child(title);
        if d.edge.is_some() {
            bar = bar.child(
                div()
                    .when(d.pinned, |s| {
                        s.bg(theme::signal_wash()).rounded(theme::r_8())
                    })
                    .child(button(
                        "dock-pin",
                        Icon::Pin,
                        if d.pinned {
                            t!("dock.unpin")
                        } else {
                            t!("dock.pin")
                        }
                        .into_owned(),
                        Action::Pin(id),
                        cx,
                    )),
            );
        }
        bar = bar
            .child(button(
                "dock-search",
                Icon::Search,
                t!("dock.search").into_owned(),
                Action::Search(id),
                cx,
            ))
            .child(
                crate::components::IconButton::new(
                    "dock-more",
                    Icon::More,
                    t!("dock.more").into_owned(),
                )
                .size(crate::components::IconButtonSize::Small)
                .icon_color(theme::text())
                .into_div()
                .debug_selector(|| "dock-more".into())
                .tooltip_below(t!("dock.more").into_owned())
                .on_click(
                    cx.listener(move |ws, e: &ClickEvent, _, cx| {
                        ws.dock_menu(id, e.position(), cx)
                    }),
                ),
            )
            .child(button(
                "dock-collapse",
                Icon::ArrowUp,
                t!("dock.collapse").into_owned(),
                Action::Collapse(id),
                cx,
            ))
            .child(button(
                "dock-hide",
                Icon::Close,
                t!("dock.close").into_owned(),
                Action::Hide(id),
                cx,
            ));
        panel = panel.child(bar);
        if let Some(edit) = edit.filter(|e| !e.rename) {
            let hits = self.dock_results(id, edit.input.read(cx).text(), cx);
            panel = panel.child(self.render_hits(id, hits, Some(edit.cursor), cx));
        } else {
            panel = panel
                .child(self.dock_strip(d, cx))
                .child(self.dock_body(d, cx));
        }
        panel
            .child(
                div()
                    .id("dock-resize")
                    .debug_selector(move || format!("dock-resize-{id}"))
                    .absolute()
                    .right_0()
                    .bottom_0()
                    .size(theme::s_16())
                    .cursor(gpui::CursorStyle::ResizeUpLeftDownRight)
                    .child(
                        svg()
                            .path(Icon::Grip.path())
                            .size(theme::icon_sm())
                            .text_color(theme::text_subtle()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |ws, e: &MouseDownEvent, w, cx| {
                            ws.begin_dock_drag(id, e.position, DragMode::Resize, w, cx)
                        }),
                    ),
            )
            .into_any_element()
    }
    fn begin_dock_drag(
        &mut self,
        id: u64,
        start: Point<Pixels>,
        mode: DragMode,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        self.raise_dock(id);
        self.docks.moved = false;
        if let Some(d) = self.docks.layout.panel(id) {
            self.docks.motion = Some(Motion {
                id,
                outside: d.desktop.is_some(),
                start,
                rect: bounds(d, w, 0.),
                mode,
                snap: None,
            });
            cx.notify();
        }
    }
    fn dock_move(&mut self, e: &MouseMoveEvent, w: &Window, cx: &mut Context<Self>) {
        let Some(m) = &mut self.docks.motion else {
            return;
        };
        if e.pressed_button != Some(MouseButton::Left) {
            self.docks.motion = None;
            cx.notify();
            return;
        }
        let Some(d) = self.docks.layout.get(m.id) else {
            return;
        };
        let (vw, vh) = viewport(w);
        let [x, y, width, height] = m.rect;
        let dx = f32::from(e.position.x - m.start.x) / unit();
        let dy = f32::from(e.position.y - m.start.y) / unit();
        if !self.docks.moved && dx.abs().max(dy.abs()) < 3. {
            return;
        }
        self.docks.moved = true;
        if m.mode == DragMode::Tools {
            let left = f32::from(e.position.x) / unit() - x;
            let right = width - left;
            let bottom = y + height - f32::from(e.position.y) / unit();
            d.tools = Some(if bottom < left.min(right) {
                Edge::Bottom
            } else if left < right {
                Edge::Left
            } else {
                Edge::Right
            });
        } else if m.mode == DragMode::Resize {
            let (mw, mh) = d.desktop.and_then(|p| p.available(cx)).unwrap_or((vw, vh));
            d.w = (width + dx).clamp(328., mw.max(328.));
            d.h = (height + dy).clamp(206., mh.max(206.));
        } else if m.outside
            || !gpui::Bounds::new(Point::default(), w.viewport_size()).contains(&e.position)
            || (w.is_maximized()
                && (e.position.x <= px(2.)
                    || e.position.y <= px(2.)
                    || e.position.x >= w.viewport_size().width - px(2.)
                    || e.position.y >= w.viewport_size().height - px(2.)))
        {
            if let Some((place, edge)) = DesktopPlace::drag(w, e.position, m, cx) {
                d.desktop = Some(place);
                d.edge = None;
                d.pinned = false;
                m.snap = edge;
            }
        } else {
            d.desktop = None;
            d.edge = None;
            d.pinned = false;
            d.x = (x + dx).clamp(0., (vw - width).max(0.));
            d.y = (y + dy).clamp(42., (vh - height).max(42.));
            m.snap = if x + dx < 14. {
                Some(Edge::Left)
            } else if x + dx + width > vw - 14. {
                Some(Edge::Right)
            } else if y + dy + height > vh - 14. {
                Some(Edge::Bottom)
            } else {
                None
            };
        }
        cx.notify();
    }
    pub(super) fn dock_watch(
        &self,
        w: &Window,
        host: Option<u64>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let weak = cx.entity().downgrade();
        let rects = self
            .docks
            .layout
            .panels
            .iter()
            .filter(|d| d.open && d.shown && d.desktop.map(|_| d.id) == host)
            .map(|d| (d.id, bounds(d, w, 0.)))
            .collect::<Vec<_>>();
        gpui::canvas(
            |_, _, _| (),
            move |_, _, w, _| {
                let mover = weak.clone();
                w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                    if phase == DispatchPhase::Capture
                        && mover.upgrade().is_some_and(|ws| {
                            ws.read(cx)
                                .docks
                                .motion
                                .as_ref()
                                .is_some_and(|m| m.outside.then_some(m.id) == host)
                        })
                    {
                        let _ = mover.update(cx, |ws, cx| ws.dock_move(e, w, cx));
                    }
                });
                let up = weak.clone();
                w.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && e.button == MouseButton::Left {
                        let _ = up.update(cx, |ws, cx| {
                            if ws
                                .docks
                                .motion
                                .as_ref()
                                .is_some_and(|m| m.outside.then_some(m.id) == host)
                                && let Some(m) = ws.docks.motion.take()
                            {
                                if let Some(edge) = m.snap
                                    && let Some(d) = ws.docks.layout.get(m.id)
                                {
                                    d.edge = Some(edge);
                                    d.shown = false;
                                    d.overlay = true;
                                }
                                cx.notify();
                            }
                        });
                    }
                });
                w.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let x = f32::from(e.position.x) / unit();
                    let y = f32::from(e.position.y) / unit();
                    let over = rects
                        .iter()
                        .rev()
                        .find(|(_, r)| {
                            x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]
                        })
                        .map(|(id, _)| *id);
                    let _ = weak.update(cx, |ws, cx| {
                        if ws.menu.is_some() {
                            return;
                        }
                        if ws.docks.focus != over {
                            ws.docks.focus = over;
                            cx.notify();
                        }
                        for d in &mut ws.docks.layout.panels {
                            if d.open
                                && d.desktop.map(|_| d.id) == host
                                && d.shown
                                && d.edge.is_some()
                                && !d.pinned
                                && over != Some(d.id)
                            {
                                d.shown = false;
                                cx.notify();
                            }
                        }
                    });
                });
            },
        )
        .absolute()
        .size_0()
        .into_any_element()
    }
    pub(in crate::workspace) fn dock_insets(&self) -> [Pixels; 3] {
        let mut sizes = [px(0.); 3];
        if !self.docks.layout.hidden && self.edit.is_none() {
            for d in self.docks.layout.panels.iter().filter(|d| {
                d.open && !d.overlay && d.desktop.is_none() && d.edge != Some(Edge::Top)
            }) {
                if let Some(edge) = d.edge {
                    sizes[edge as usize] = theme::s_32();
                }
            }
        }
        sizes
    }
    pub(in crate::workspace) fn render_docks(
        &mut self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut out = Vec::new();
        self.sync_desktop_docks(cx);
        let mut previous = std::mem::take(&mut self.docks.previews);
        if self.edit.is_some() {
            return out;
        }
        if !self.docks.layout.hidden {
            let main = self.active_view().clone();
            for d in self
                .docks
                .layout
                .panels
                .iter()
                .filter(|p| p.open && p.shown)
            {
                for n in std::iter::once(d.active).chain(d.split) {
                    if !matches!(d.tabs.get(n), Some(Page::Source(Source::Preview))) {
                        continue;
                    }
                    let source = std::iter::once(d.active)
                        .chain(d.split)
                        .find_map(|i| match d.tabs.get(i) {
                            Some(Page::Folder { key, .. }) => {
                                self.docks.live.get(key).map(Tab::view)
                            }
                            _ => None,
                        })
                        .unwrap_or(&main);
                    let tools = if matches!(d.tools, Some(Edge::Left | Edge::Right)) {
                        40.
                    } else {
                        0.
                    };
                    let width = (if d.desktop.is_some() {
                        d.w
                    } else {
                        bounds(d, w, 0.)[2]
                    } - tools
                        - 4.)
                        / if d.split.is_some() { 2. } else { 1. };
                    let key = (d.id, n);
                    let mut slot = previous.remove(&key);
                    crate::explorer::DockPreview::bind(
                        &mut slot,
                        source,
                        theme::scaled_px(width.max(1.)),
                        cx,
                    );
                    if let Some(preview) = slot {
                        self.docks.previews.insert(key, preview);
                    }
                }
            }
            let mut offsets = [0.; 4];
            for d in self
                .docks
                .layout
                .panels
                .iter()
                .filter(|p| p.open && p.desktop.is_none())
            {
                let mut offset = 0.;
                if let Some(edge) = d.edge
                    && !d.shown
                {
                    offset = offsets[edge as usize];
                    offsets[edge as usize] += 122.;
                }
                out.push(self.dock_panel(d, offset, w, cx));
            }
            if !out.is_empty() || self.docks.motion.as_ref().is_some_and(|m| !m.outside) {
                out.push(self.dock_watch(w, None, cx));
            }
            if let Some(edge) = self
                .docks
                .motion
                .as_ref()
                .filter(|m| {
                    self.docks
                        .layout
                        .panel(m.id)
                        .is_some_and(|p| p.desktop.is_none())
                })
                .and_then(|m| m.snap)
            {
                let glow = div().absolute().bg(theme::signal());
                out.push(
                    match edge {
                        Edge::Left => glow.left_0().top(theme::h_bar()).bottom_0().w(theme::s_4()),
                        Edge::Right => glow
                            .right_0()
                            .top(theme::h_bar())
                            .bottom_0()
                            .w(theme::s_4()),
                        Edge::Bottom => glow.left_0().right_0().bottom_0().h(theme::s_4()),
                        Edge::Top => glow.left_0().right_0().top_0().h(theme::s_4()),
                    }
                    .into_any_element(),
                );
            }
        }
        if self.docks.manager {
            let mut dialog = div()
                .id("dock-manager")
                .debug_selector(|| "dock-manager".into())
                .absolute()
                .left(theme::s_16())
                .top(theme::h_bar() + theme::s_12())
                .w(theme::scaled_px(310.))
                .max_h(w.viewport_size().height - theme::h_bar() - theme::s_32())
                .occlude()
                .overflow_y_scroll()
                .rounded(theme::r_8())
                .border_1()
                .border_color(theme::line())
                .bg(theme::overlay())
                .shadow(theme::elev_float())
                .p(theme::s_12())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(t!("dock.manager").into_owned())
                        .child(button(
                            "dock-manager-close",
                            Icon::Close,
                            t!("dock.close").into_owned(),
                            Action::Manager,
                            cx,
                        )),
                );
            let mut rows = vec![
                (t!("dock.new").into_owned(), Action::New),
                (t!("dock.desktop").into_owned(), Action::Desktop),
                (t!("dock.toggle").into_owned(), Action::Toggle),
            ];
            rows.extend(
                self.docks
                    .layout
                    .panels
                    .iter()
                    .map(|d| (d.name.clone(), Action::Open(d.id))),
            );
            for (i, (label, cmd)) in rows
                .into_iter()
                .chain(self.docks.layout.closed.iter().enumerate().map(|(i, b)| {
                    (
                        format!("{} · {}", t!("dock.closed"), b.name),
                        Action::Restore(i),
                    )
                }))
                .enumerate()
            {
                let id = if let Action::Open(id) = cmd {
                    Some(id)
                } else {
                    None
                };
                dialog = dialog.child(
                    div()
                        .id(("dock-option", i))
                        .debug_selector(move || format!("dock-option-{i}"))
                        .flex()
                        .items_center()
                        .h(theme::h_row_side())
                        .px(theme::s_8())
                        .rounded(theme::r_8())
                        .hover(|s| s.bg(theme::wash()))
                        .cursor_pointer()
                        .child(div().truncate().child(label))
                        .on_click(
                            cx.listener(move |ws, _, w, cx| ws.dock_action(cmd.clone(), w, cx)),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |ws, e: &MouseDownEvent, _, cx| {
                                if let Some(id) = id {
                                    ws.dock_menu(id, e.position, cx);
                                }
                            }),
                        ),
                );
            }
            out.push(
                div()
                    .id("dock-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|ws, _, _, cx| {
                            ws.docks.manager = false;
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            );
            out.push(dialog.into_any_element());
        }
        out
    }
}
