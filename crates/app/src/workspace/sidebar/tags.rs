//! Tag groups list assigned paths from every folder, without scanning the disk.
use gpui::{AnyElement, ClickEvent, Context, div, prelude::*, svg};
use rust_i18n::t;

use super::{Sidebar, display_name};
use crate::a11y::A11yExt as _;
use crate::assets::Icon;
use crate::settings::{SettingsStore, paths_with_tag};
use crate::theme;
use crate::workspace::TooltipBelowExt as _;

impl Sidebar {
    pub(super) fn render_tag_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let s = &SettingsStore::global(cx).read(cx).settings;
        let chevron = svg()
            .path(Icon::ChevronRight.path())
            .size(theme::icon_sm())
            .text_color(theme::text_muted())
            .when(!self.tags_collapsed, |d| {
                d.with_transformation(gpui::Transformation::rotate(gpui::percentage(0.25)))
            });
        let title = t!("sidebar.tags");
        let mut rows = vec![
            div()
                .flex()
                .items_center()
                .mt(theme::s_8())
                .child(
                    div()
                        .id("tags-heading")
                        .debug_selector(|| "tags-heading".to_string())
                        .a11y_button(title.clone())
                        .cursor_pointer()
                        .flex()
                        .flex_1()
                        .items_center()
                        .gap(theme::s_8())
                        .px(theme::s_8())
                        .h(theme::h_row_side())
                        .rounded(theme::r_8())
                        .hover(|d| d.bg(theme::wash()))
                        .font_weight(theme::FW_STRONG)
                        .child(chevron)
                        .child(title)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.tags_collapsed = !this.tags_collapsed;
                            cx.notify();
                        })),
                )
                .child(
                    crate::components::IconButton::new(
                        "manage-tags",
                        Icon::Plus,
                        t!("settings.tags_add"),
                    )
                    .size(crate::components::IconButtonSize::Small)
                    .into_div()
                    .tooltip_below(t!("settings.tags").into_owned())
                    .on_click(
                        self.on_window(|ws, _: &ClickEvent, window, cx| ws.manage_tags(window, cx)),
                    ),
                )
                .into_any_element(),
        ];
        if self.tags_collapsed {
            return rows;
        }
        for (ix, tag) in s.tag_definitions.iter().enumerate() {
            let id = tag.id.clone();
            let expanded = self.expanded_tag.as_ref() == Some(&id);
            let paths = paths_with_tag(&s.path_tags, &id).collect::<Vec<_>>();
            rows.push(
                div()
                    .id(("tag-row", ix))
                    .debug_selector(move || format!("tag-row-{ix}"))
                    .a11y_button(tag.name.clone())
                    .flex()
                    .flex_none()
                    .h(theme::h_ctl_sm())
                    .items_center()
                    .gap(theme::s_8())
                    .pl(theme::s_16() + theme::s_8())
                    .pr(theme::s_8())
                    .rounded(theme::r_8())
                    .cursor_pointer()
                    .hover(|d| d.bg(theme::wash_strong()))
                    .when(expanded, |d| d.bg(theme::signal_wash()))
                    .child(
                        div()
                            .flex_none()
                            .size(theme::s_12())
                            .rounded(theme::R_FULL)
                            .bg(theme::tag_color(tag.color)),
                    )
                    .child(div().flex_1().truncate().child(tag.name.clone()))
                    .when(!paths.is_empty(), |d| {
                        d.child(
                            div()
                                .text_color(theme::text_muted())
                                .text_size(theme::fs_12())
                                .child(paths.len().to_string()),
                        )
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.expanded_tag = (!expanded).then(|| id.clone());
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            if !expanded {
                continue;
            }
            if paths.is_empty() {
                rows.push(
                    div()
                        .pl(theme::s_20() * 2.)
                        .text_size(theme::fs_12())
                        .text_color(theme::text_muted())
                        .child(t!("sidebar.tag_empty"))
                        .into_any_element(),
                );
            }
            for (n, path) in paths.into_iter().enumerate() {
                let label = display_name(path);
                let target = path.clone();
                rows.push(
                    div()
                        .id(("tag-match", n))
                        .debug_selector(move || format!("tag-match-{n}"))
                        .a11y_button(label.clone())
                        .flex()
                        .flex_none()
                        .items_center()
                        .h(theme::h_ctl_sm())
                        .pl(theme::s_20() * 2.)
                        .pr(theme::s_8())
                        .text_size(theme::fs_12())
                        .rounded(theme::r_8())
                        .cursor_pointer()
                        .hover(|d| d.bg(theme::wash()))
                        .tooltip_below(path.display().to_string())
                        .child(div().flex_1().truncate().child(label))
                        .on_click(self.on_window(move |ws, _: &ClickEvent, window, cx| {
                            ws.drop_shown_page();
                            ws.run_home_event(
                                &crate::home::HomeEvent::Reveal(target.clone()),
                                window,
                                cx,
                            );
                        }))
                        .into_any_element(),
                );
            }
        }
        rows
    }
}
