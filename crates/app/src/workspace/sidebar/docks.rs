use super::Sidebar;
use crate::assets::Icon;
use crate::settings::{SettingsStore, SidebarSection};
use crate::theme;
use crate::workspace::{
    DraggedTab,
    docks::{Action, DockTab, Section},
};
use gpui::{AnyElement, ClickEvent, Context, MouseButton, MouseDownEvent, div, prelude::*, svg};
use rust_i18n::t;
impl Sidebar {
    pub(super) fn render_dock_section(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let collapsed = SettingsStore::global(cx)
            .read(cx)
            .settings
            .is_collapsed(SidebarSection::Docks);
        let buttons = [
            (
                "docks-manager",
                Icon::More,
                t!("dock.manager"),
                Action::Manager,
            ),
            ("docks-new", Icon::Plus, t!("dock.new"), Action::New),
        ]
        .into_iter()
        .map(|(id, icon, tip, cmd)| {
            crate::components::IconButton::new(id, icon, tip)
                .size(crate::components::IconButtonSize::Small)
                .into_div()
                .debug_selector(move || id.into())
                .on_click(self.on_window(move |ws, _: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    ws.dock_action(cmd.clone(), w, cx);
                }))
                .into_any_element()
        })
        .collect();
        let header = self.section_header(SidebarSection::Docks, collapsed, buttons, cx);
        let mut rows = vec![header.into_any_element()];
        if collapsed || crate::layout::marks::on() {
            return rows;
        }
        for dock in &self.props.docks {
            let id = dock.id;
            let visible = dock.visible;
            let mut row = div()
                .id(("dock-link", id))
                .debug_selector(move || format!("dock-link-{id}"))
                .h(theme::h_row_side())
                .flex()
                .flex_none()
                .items_center()
                .gap(theme::s_6())
                .pl(theme::s_16())
                .pr(theme::s_8())
                .rounded(theme::r_8())
                .cursor_pointer()
                .hover(|s| s.bg(theme::wash_strong()))
                .when(visible, |d| d.bg(theme::signal_wash()))
                .child(
                    svg()
                        .path(Icon::Window.path())
                        .size(theme::icon_sm())
                        .text_color(if dock.open {
                            theme::signal()
                        } else {
                            theme::text_subtle()
                        }),
                )
                .child(div().flex_1().min_w_0().truncate().child(dock.name.clone()))
                .child(
                    div()
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(dock.tabs.len().to_string()),
                )
                .on_click(
                    self.on_window(move |ws, _, w, cx| ws.dock_action(Action::Open(id), w, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    self.on_window(move |ws, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        ws.dock_menu(id, e.position, cx);
                    }),
                );
            row = row
                .drag_over::<DraggedTab>(|s, _, _, _| s.bg(theme::signal_wash()))
                .on_drop(self.on_window(move |ws, t: &DraggedTab, w, cx| {
                    ws.drop_on_dock(id, t, false, w, cx)
                }))
                .on_drop(self.on_window(move |ws, t: &DockTab, w, cx| {
                    ws.dock_tab_move(t.0, t.1, id, None, false, w, cx)
                }))
                .on_drop(self.on_window(move |ws, s: &Section, w, cx| {
                    ws.dock_action(Action::Source(id, s.0), w, cx)
                }));
            rows.push(row.into_any_element());
            if visible && dock.tabs.len() > 1 {
                for (n, title) in dock.tabs.iter().enumerate() {
                    rows.push(
                        div()
                            .id(gpui::ElementId::Name(
                                format!("dock-tab-link-{id}-{n}").into(),
                            ))
                            .h(theme::h_row_tight())
                            .flex()
                            .items_center()
                            .pl(theme::s_20() * 2.)
                            .pr(theme::s_8())
                            .text_color(if dock.active == n {
                                theme::signal()
                            } else {
                                theme::text_muted()
                            })
                            .text_size(theme::fs_12())
                            .cursor_pointer()
                            .rounded(theme::r_8())
                            .hover(|d| d.bg(theme::wash()))
                            .child(div().min_w_0().truncate().child(title.clone()))
                            .on_drag(DockTab(id, n, title.clone()), |d, _, _, cx| {
                                cx.new(|_| d.clone())
                            })
                            .on_drop(self.on_window(move |ws, t: &DockTab, w, cx| {
                                ws.dock_tab_move(t.0, t.1, id, Some(n), false, w, cx)
                            }))
                            .on_click(self.on_window(move |ws, _, w, cx| {
                                ws.dock_action(Action::Select(id, n), w, cx)
                            }))
                            .into_any_element(),
                    );
                }
            }
        }
        self.drop_in(SidebarSection::Docks, &mut rows, 1);
        rows
    }
}
