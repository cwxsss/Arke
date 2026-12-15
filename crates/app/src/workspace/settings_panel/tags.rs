//! Editable tag definitions. Keep the editors keyed by ID so removing a row never
//! retargets an outstanding edit to the next tag.
use super::rows::{card, set, text_button};
use super::{PAGES, Page, SettingsPanel, registry::PageId};
use crate::assets::Icon;
use crate::settings::{Accent, SettingsStore, TagDefinition, rename_tag, set_tag_color};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, Focusable as _, Subscription, Window, div, prelude::*,
};
use rust_i18n::t;

pub(super) struct TagFields {
    name: Entity<TextInput>,
    color: Entity<TextInput>,
    _subscriptions: Vec<Subscription>,
}

impl TagFields {
    pub(super) fn new(
        tag: &TagDefinition,
        window: &mut Window,
        cx: &mut Context<SettingsPanel>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        let mut field = |initial: String, color: bool| {
            let input = cx.new(|cx| {
                let mut text = TextInput::new(
                    if color {
                        "#RRGGBB".to_owned()
                    } else {
                        t!("settings.tags_name_placeholder").into_owned()
                    },
                    cx,
                )
                .key_stop();
                text.set_text(initial, cx);
                text
            });
            let id = tag.id.clone();
            subscriptions.push(cx.subscribe_in(
                &input,
                window,
                move |this, input, event, window, cx| {
                    let text = input.read(cx).committed_text().trim().to_owned();
                    if matches!(event, InputEvent::Changed | InputEvent::Confirm) {
                        if color {
                            if let Some(rgb) = Accent::parse_hex(&text) {
                                set(cx, |s| set_tag_color(&mut s.tag_definitions, &id, rgb));
                            }
                        } else if !text.is_empty() {
                            set(cx, |s| rename_tag(&mut s.tag_definitions, &id, text));
                        }
                    }
                    if matches!(event, InputEvent::Confirm | InputEvent::Cancel) {
                        window.focus(&this.focus, cx);
                    }
                },
            ));
            subscriptions.push(
                cx.on_blur(&input.focus_handle(cx), window, |this, window, cx| {
                    this.sync_tag_inputs(window, cx);
                }),
            );
            input
        };
        Self {
            name: field(tag.name.clone(), false),
            color: field(Accent::hex(tag.color), true),
            _subscriptions: subscriptions,
        }
    }
}

impl SettingsPanel {
    pub(super) fn sync_tag_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tags = SettingsStore::global(cx)
            .read(cx)
            .settings
            .tag_definitions
            .clone();
        self.tag_inputs
            .retain(|id, _| tags.iter().any(|t| &t.id == id));
        for tag in tags {
            let fields = self
                .tag_inputs
                .entry(tag.id.clone())
                .or_insert_with(|| TagFields::new(&tag, window, cx));
            for (input, value) in [
                (&fields.name, tag.name),
                (&fields.color, Accent::hex(tag.color)),
            ] {
                if !input.focus_handle(cx).is_focused(window) && input.read(cx).text() != value {
                    input.update(cx, |input, cx| input.set_text(value, cx));
                }
            }
        }
    }
}

impl crate::workspace::Workspace {
    pub(in crate::workspace) fn manage_tags(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(&super::OpenSettings, window, cx);
        if let Some(page) = &self.pages.settings
            && let Some(ix) = PAGES.iter().position(|p| p.id == PageId::SidebarHome)
        {
            page.panel.update(cx, |panel, cx| {
                panel.show_category(ix, cx);
                panel
                    .scroll
                    .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
                cx.notify();
            });
        }
    }
}

pub(super) fn manager(p: &Page<'_>, cx: &mut Context<SettingsPanel>) -> AnyElement {
    let rows =
        p.s.tag_definitions
            .iter()
            .enumerate()
            .filter_map(|(ix, tag)| {
                let fields = p.panel.tag_inputs.get(&tag.id)?;
                let id = tag.id.clone();
                let field = |input: &Entity<TextInput>| {
                    crate::components::field_frame(input.focus_handle(cx).is_focused(p.window))
                        .child(input.clone())
                };
                let delete = crate::components::Button::new(
                    format!("tag-delete-{ix}"),
                    t!("settings.tags_delete").into_owned(),
                )
                .in_row()
                .key_stop()
                .on_click(move |_: &ClickEvent, _, cx| {
                    set(cx, |s| {
                        crate::settings::remove_tag(&mut s.tag_definitions, &mut s.path_tags, &id);
                    })
                });
                Some(
                    div()
                        .id(("tag-editor", ix))
                        .flex()
                        .items_center()
                        .gap(theme::s_8())
                        .px(theme::s_16())
                        .py(theme::s_6())
                        .child(
                            div()
                                .size(theme::s_16())
                                .flex_none()
                                .rounded(theme::R_FULL)
                                .bg(theme::tag_color(tag.color))
                                .border_1()
                                .border_color(theme::line()),
                        )
                        .child(
                            field(&fields.name)
                                .flex_1()
                                .min_w_0()
                                .debug_selector(move || format!("tag-name-{ix}")),
                        )
                        .child(
                            field(&fields.color)
                                .w(theme::scaled_px(108.))
                                .debug_selector(move || format!("tag-color-{ix}")),
                        )
                        .child(delete),
                )
            });
    let add = text_button("tag-add", t!("settings.tags_add"), |_, _, cx| {
        set(cx, |s| {
            let Some(id) = (1..)
                .map(|n| format!("custom-{n}"))
                .find(|id| !s.tag_definitions.iter().any(|t| &t.id == id))
            else {
                return;
            };
            let palette = TagDefinition::builtin();
            s.tag_definitions.push(TagDefinition {
                id,
                name: t!("settings.tags_new").into_owned(),
                color: palette[s.tag_definitions.len() % palette.len()].color,
            });
        });
    });
    div()
        .flex()
        .flex_col()
        .pb(theme::s_8())
        .child(card(
            Icon::Rename,
            t!("settings.tags"),
            Some(t!("settings.tags_desc")),
            add,
        ))
        .children(rows)
        .into_any_element()
}
