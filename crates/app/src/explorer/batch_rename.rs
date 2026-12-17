//! Batch rename keeps the selection live until Apply. Only Apply dispatches a file operation.
use super::{Explorer, batch_rules::*, ops::OpFollowUp};
use crate::{
    components::{Button, ButtonVariant},
    settings::SettingsStore,
    shell::FileOp,
    text_input::{InputEvent, TextInput},
    theme,
};
use gpui::Focusable;
use gpui::{AnyElement, ClickEvent, Context, Entity, Subscription, Window, div, prelude::*};
use rust_i18n::t;
use std::{collections::HashSet, path::PathBuf, sync::Arc};
mod controls;
use controls::*;

pub(crate) struct Panel {
    dir: PathBuf,
    // Only the rendered label changes. Selection, dragging and file operations keep the real name.
    labels: std::collections::HashMap<String, (gpui::SharedString, bool)>,
    rules: Vec<RuleEntry>,
    active: Option<usize>,
    fields: Vec<Field>,
    preset: Entity<TextInput>,
    show_presets: bool,
    resize: Option<(gpui::Pixels, u16, u16)>,
    _events: Subscription,
}
#[derive(Clone)]
struct DragRule(gpui::EntityId, usize, String);
impl gpui::Render for DragRule {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(theme::overlay())
            .shadow(theme::elev_2())
            .p(theme::s_8())
            .rounded(theme::r_8())
            .child(self.2.clone())
    }
}
struct Field {
    input: Entity<TextInput>,
    label: String,
    valid: bool,
    _events: Subscription,
}
impl Panel {
    fn valid(&self) -> bool {
        self.fields.iter().all(|f| f.valid)
    }
    fn select(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Context<Explorer>) {
        self.active = index;
        self.fields.clear();
        let Some(rule) = index.and_then(|i| self.rules.get(i)) else {
            return;
        };
        for (i, (label, value, set)) in fields(&rule.rule).into_iter().enumerate() {
            let input = cx.new(|cx| {
                let mut field = TextInput::new(label.clone(), cx).key_stop();
                field.set_text(value, cx);
                field
            });
            let events = cx.subscribe_in(&input, w, move |this, e, event, w, cx| match event {
                InputEvent::Confirm => this.apply_batch_rename(w, cx),
                InputEvent::Cancel => this.close_batch_rename(w, cx),
                InputEvent::Changed => {
                    if let Some(p) = &mut this.batch_rename
                        && let Some(ix) = p.active
                    {
                        p.fields[i].valid = set(&mut p.rules[ix].rule, e.read(cx).committed_text());
                        cx.notify();
                    }
                }
            });
            self.fields.push(Field {
                input,
                label,
                valid: true,
                _events: events,
            });
        }
        if let Some(first) = self.fields.first() {
            w.focus(&first.input.focus_handle(cx), cx);
        }
    }
}
fn change_prefs(cx: &mut Context<Explorer>, change: impl FnOnce(&mut BatchPrefs)) {
    SettingsStore::global(cx).update(cx, |store, cx| {
        store.update(|s| change(&mut s.batch_rename), cx)
    });
    cx.notify();
}
fn control(
    id: impl Into<String>,
    label: impl Into<gpui::SharedString>,
    cx: &mut Context<Explorer>,
    action: impl Fn(&mut Explorer, &mut Window, &mut Context<Explorer>) + 'static,
) -> Button {
    Button::new(id.into(), label)
        .variant(ButtonVariant::Subtle)
        .on_click(cx.listener(move |e, _: &ClickEvent, w, cx| {
            if e.batch_rename.is_some() {
                action(e, w, cx);
                cx.notify();
            }
        }))
}
impl Explorer {
    pub(crate) fn batch_label(&self, name: &str) -> Option<&(gpui::SharedString, bool)> {
        self.batch_rename.as_ref()?.labels.get(name)
    }
    fn batch_report(&self, dir: &std::path::Path, rules: &[RuleEntry]) -> PreviewReport {
        let Some(view) = self.view() else {
            return PreviewReport::default();
        };
        let mut names: HashSet<_> = self.selection.names().cloned().collect();
        if names.is_empty()
            && let Some(e) = self.cursor.and_then(|i| view.get(i))
        {
            names.insert(e.name.clone());
        }
        let mut inputs: Vec<_> = view
            .iter()
            .filter(|e| names.contains(&e.name))
            .map(|entry| BatchInput {
                path: dir.join(&*entry.name),
                is_dir: entry.is_dir_like(),
                modified: entry.modified,
                created: entry.created,
                occupied: vec![],
            })
            .collect();
        if let Some(first) = inputs.first_mut()
            && let Some(model) = &self.model
        {
            first.occupied = model
                .entries
                .iter()
                .filter(|e| !names.contains(&e.name))
                .map(|e| e.name.to_string())
                .collect();
        }
        preview_local(&inputs, rules, &|time| {
            self.services.shell.local_parts(time)
        })
    }
    pub(crate) fn open_batch_rename(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.search.mode
            || self.batch_rename.is_some()
            || self.current_path().is_some_and(arke_core::site::off_disk)
        {
            return;
        }
        let Some(dir) = self.current_path().map(PathBuf::from) else {
            return;
        };
        if self.batch_report(&dir, &[]).items.is_empty() {
            return;
        }
        let preset =
            cx.new(|cx| TextInput::new(t!("batch.preset_name").into_owned(), cx).key_stop());
        let events = cx.subscribe_in(&preset, w, |this, _, event, w, cx| match event {
            InputEvent::Confirm => this.save_batch_preset(cx),
            InputEvent::Cancel => this.close_batch_rename(w, cx),
            InputEvent::Changed => cx.notify(),
        });
        let mut panel = Panel {
            dir,
            labels: Default::default(),
            rules: vec![RuleEntry::enabled(default_rules().remove(0))],
            active: None,
            fields: vec![],
            preset,
            show_presets: false,
            resize: None,
            _events: events,
        };
        panel.select(Some(0), w, cx);
        self.batch_rename = Some(panel);
        cx.notify();
    }
    fn save_batch_preset(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.batch_rename else { return };
        let name = p.preset.read(cx).committed_text().trim().to_owned();
        if name.is_empty() || p.rules.is_empty() || !p.valid() {
            return;
        }
        let rules = p.rules.clone();
        change_prefs(cx, |prefs| {
            if let Some(saved) = prefs.presets.iter_mut().find(|(n, _)| n == &name) {
                saved.1 = rules;
            } else if prefs.presets.len() < 32 {
                prefs.presets.push((name, rules));
            }
        });
    }
    fn apply_batch_rename(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = &self.batch_rename else { return };
        if !p.valid() || self.search.mode || self.current_path() != Some(p.dir.as_path()) {
            return;
        }
        let report = self.batch_report(&p.dir, &p.rules);
        if !report.can_apply() {
            return;
        }
        let items = report.rename_items();
        let select = items
            .iter()
            .map(|(_, name)| Arc::<str>::from(name.as_str()))
            .collect();
        let follow = OpFollowUp::rename_many(Some(p.dir.clone()), select);
        self.close_batch_rename(w, cx);
        self.run_op(FileOp::RenameMany { items }, follow, cx);
    }
    pub(super) fn close_batch_rename(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.batch_rename = None;
        self.list_focus.focus(w, cx);
        cx.notify();
    }
    pub(super) fn render_batch_rename(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(bool, AnyElement)> {
        let panel = self.batch_rename.as_ref()?;
        if self.search.mode || self.current_path() != Some(panel.dir.as_path()) {
            self.batch_rename = None;
            return None;
        }
        let report = self.batch_report(&panel.dir, &panel.rules);
        let panel = self.batch_rename.as_mut()?;
        panel.labels.clear();
        for item in &report.items {
            if item.status == PreviewStatus::Unchanged {
                continue;
            }
            if let Some(old) = item.old_path.file_name().and_then(|n| n.to_str()) {
                let error = item.status != PreviewStatus::Ready;
                let name = if item.new_name.is_empty() {
                    t!("batch.invalid").into_owned()
                } else {
                    item.new_name.clone()
                };
                panel.labels.insert(old.into(), (name.into(), error));
            }
        }
        let prefs = SettingsStore::global(cx)
            .read(cx)
            .settings
            .batch_rename
            .clone();
        let right = self.measured.pane_width
            >= theme::scaled_px(match prefs.position {
                PanelPosition::Right => 700.,
                PanelPosition::Auto => 860.,
                PanelPosition::Bottom => f32::INFINITY,
            });
        let width = if let Some((_, _, current)) = panel.resize {
            current
        } else if prefs.width == 0 {
            364
        } else {
            prefs.width.clamp(300, 560)
        };
        let position = match prefs.position {
            PanelPosition::Auto => t!("batch.auto"),
            PanelPosition::Right => t!("batch.right"),
            PanelPosition::Bottom => t!("batch.bottom"),
        };
        let heading = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_4())
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .child(t!("batch.title").into_owned()),
            )
            .child(control("batch-position", position, cx, |_, _, cx| {
                change_prefs(cx, |p| {
                    p.position = match p.position {
                        PanelPosition::Auto => PanelPosition::Bottom,
                        PanelPosition::Bottom => PanelPosition::Right,
                        PanelPosition::Right => PanelPosition::Auto,
                    }
                })
            }))
            .when(right, |d| {
                d.child(control("batch-narrow", "−", cx, move |_, _, cx| {
                    change_prefs(cx, |p| p.width = (width - 32).max(300))
                }))
                .child(control("batch-wide", "+", cx, move |_, _, cx| {
                    change_prefs(cx, |p| p.width = (width + 32).min(560))
                }))
            })
            .child(control(
                "batch-presets",
                t!("batch.presets"),
                cx,
                |e, w, cx| {
                    let p = e.batch_rename.as_mut().unwrap();
                    p.show_presets = !p.show_presets;
                    if p.show_presets {
                        w.focus(&p.preset.focus_handle(cx), cx);
                    }
                },
            ));
        let mut editor = div()
            .id("batch-editor")
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_y_scroll();
        if panel.show_presets {
            let name = panel.preset.read(cx).committed_text();
            let full =
                prefs.presets.len() >= 32 && !prefs.presets.iter().any(|(n, _)| n == name.trim());
            editor = editor.child(
                div()
                    .flex()
                    .items_center()
                    .child(div().min_w_0().flex_1().child(panel.preset.clone()))
                    .child(
                        control(
                            "batch-preset-save",
                            t!("batch.preset_save"),
                            cx,
                            |e, _, cx| e.save_batch_preset(cx),
                        )
                        .disabled(
                            full || name.trim().is_empty()
                                || !panel.valid()
                                || panel.rules.is_empty(),
                        ),
                    ),
            );
            for (ix, (name, rules)) in prefs.presets.into_iter().enumerate() {
                let title = name.clone();
                editor = editor.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(control(
                            format!("batch-preset-{ix}"),
                            title,
                            cx,
                            move |e, w, cx| {
                                let p = e.batch_rename.as_mut().unwrap();
                                p.rules = rules.clone();
                                p.show_presets = false;
                                p.select((!p.rules.is_empty()).then_some(0), w, cx);
                            },
                        ))
                        .child(control(
                            format!("batch-delete-preset-{ix}"),
                            "×",
                            cx,
                            move |_, _, cx| {
                                change_prefs(cx, |p| p.presets.retain(|(n, _)| n != &name))
                            },
                        )),
                );
            }
        }
        let mut add = div().flex().flex_wrap().gap(theme::s_2());
        for (i, rule) in default_rules().into_iter().enumerate() {
            add = add.child(
                control(
                    format!("batch-add-{i}"),
                    title(&rule),
                    cx,
                    move |e, w, cx| {
                        let p = e.batch_rename.as_mut().unwrap();
                        p.rules.push(RuleEntry::enabled(rule.clone()));
                        p.select(Some(p.rules.len() - 1), w, cx);
                    },
                )
                .disabled(!panel.valid()),
            );
        }
        editor = editor.child(add);
        for (i, entry) in panel.rules.iter().enumerate() {
            let active = panel.active == Some(i);
            let mut row = div()
                .mt(theme::s_4())
                .border_t_1()
                .border_color(theme::line())
                .pt(theme::s_4());
            let owner = cx.entity_id();
            let mut head = div()
                .id(("batch-head", i))
                .when(right && panel.valid(), |d| {
                    d.cursor(gpui::CursorStyle::OpenHand)
                        .on_drag(DragRule(owner, i, title(&entry.rule)), |r, _, _, cx| {
                            cx.new(|_| r.clone())
                        })
                        .drag_over::<DragRule>(|s, _, _, _| s.bg(theme::signal_wash()))
                        .on_drop(cx.listener(move |e, r: &DragRule, w, cx| {
                            if r.0 != owner || i == r.1 {
                                return;
                            }
                            if let Some(p) = &mut e.batch_rename
                                && i < p.rules.len()
                                && r.1 < p.rules.len()
                            {
                                let entry = p.rules.remove(r.1);
                                p.rules.insert(i, entry);
                                p.select(Some(i), w, cx);
                                cx.notify();
                            }
                        }))
                })
                .flex()
                .items_center()
                .child(control(
                    format!("batch-enable-{i}"),
                    if entry.enabled { "✓" } else { "○" },
                    cx,
                    move |e, _, _| {
                        let r = &mut e.batch_rename.as_mut().unwrap().rules[i];
                        r.enabled = !r.enabled;
                    },
                ))
                .child(
                    control(
                        format!("batch-edit-{i}"),
                        format!(
                            "{}  {}",
                            i + 1,
                            title(&entry.rule).trim_start_matches('+').trim()
                        ),
                        cx,
                        move |e, w, cx| {
                            e.batch_rename
                                .as_mut()
                                .unwrap()
                                .select((!active).then_some(i), w, cx);
                        },
                    )
                    .disabled(!panel.valid()),
                )
                .child(div().flex_1());
            for (delta, label) in [
                (-1, if right { "↑" } else { "←" }),
                (1, if right { "↓" } else { "→" }),
            ] {
                head = head.child(
                    control(
                        format!("batch-move-{i}-{delta}"),
                        label,
                        cx,
                        move |e, w, cx| {
                            let p = e.batch_rename.as_mut().unwrap();
                            if let Some(j) = i.checked_add_signed(delta)
                                && j < p.rules.len()
                            {
                                p.rules.swap(i, j);
                                p.select(Some(j), w, cx);
                            }
                        },
                    )
                    .disabled(
                        !panel.valid()
                            || i.checked_add_signed(delta)
                                .is_none_or(|j| j >= panel.rules.len()),
                    ),
                );
            }
            row = row.child(
                head.child(
                    control(format!("batch-remove-{i}"), "×", cx, move |e, w, cx| {
                        let p = e.batch_rename.as_mut().unwrap();
                        p.rules.remove(i);
                        p.select(p.rules.len().checked_sub(1).map(|n| n.min(i)), w, cx);
                    })
                    .disabled(!panel.valid() && !active),
                ),
            );
            if active {
                let mut options = div().flex().flex_wrap().gap(theme::s_4());
                for (k, (label, cycle)) in switches(&entry.rule).into_iter().enumerate() {
                    options = options.child(
                        control(format!("batch-option-{k}"), label, cx, move |e, _, _| {
                            cycle(&mut e.batch_rename.as_mut().unwrap().rules[i].rule);
                        })
                        .variant(ButtonVariant::Standard),
                    );
                }
                row = row.child(options);
                for (j, f) in panel.fields.iter().enumerate() {
                    row = row.child(
                        div()
                            .flex()
                            .mt(theme::s_4())
                            .items_center()
                            .gap(theme::s_4())
                            .child(
                                div()
                                    .w(theme::scaled_px(96.))
                                    .text_color(if f.valid {
                                        theme::text_muted()
                                    } else {
                                        theme::danger()
                                    })
                                    .child(f.label.clone()),
                            )
                            .child(
                                div()
                                    .debug_selector(move || format!("batch-field-{j}"))
                                    .flex_1()
                                    .min_w_0()
                                    .child(f.input.clone()),
                            ),
                    );
                }
            }
            editor = editor.child(row);
        }
        let mut preview = div()
            .id("batch-preview")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden();
        if let Some(error) = &report.rule_error {
            preview = preview.child(div().text_color(theme::danger()).child(error.clone()));
        }
        let valid = panel.valid() && report.can_apply();
        let count = format!("{} / {}", report.changed, report.items.len());
        let warnings = format!(
            "{} {} · {} {}",
            t!("batch.conflict"),
            report.conflicts,
            t!("batch.invalid"),
            report.invalid
        );
        let has_errors = report.conflicts + report.invalid > 0;
        let items = report.items;
        preview = preview.child(
            gpui::uniform_list("batch-rows", items.len(), move |range, _, _| {
                range
                    .map(|i| {
                        let item = &items[i];
                        let (color, status) = match item.status {
                            PreviewStatus::Ready => (theme::text(), t!("batch.ready")),
                            PreviewStatus::Invalid(_) => (theme::danger(), t!("batch.invalid")),
                            PreviewStatus::Conflict => (theme::danger(), t!("batch.conflict")),
                            PreviewStatus::Unchanged => {
                                (theme::text_muted(), t!("batch.unchanged"))
                            }
                        };
                        let old = item
                            .old_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        div()
                            .h(theme::scaled_px(46.))
                            .overflow_hidden()
                            .py(theme::s_4())
                            .border_b_1()
                            .border_color(theme::line())
                            .child(div().truncate().text_color(theme::text_muted()).child(old))
                            .child(
                                div()
                                    .truncate()
                                    .text_color(color)
                                    .child(format!("→ {}  ·  {status}", item.new_name)),
                            )
                    })
                    .collect::<Vec<_>>()
            })
            .flex_1()
            .min_h_0(),
        );
        let content = div()
            .flex()
            .flex_1()
            .min_h_0()
            .gap(theme::s_8())
            .when(right, |d| d.flex_col())
            .child(editor)
            .child(preview);
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_4())
            .child(div().flex_1().child(count))
            .child(control(
                "batch-cancel",
                t!("batch.cancel"),
                cx,
                |e, w, cx| e.close_batch_rename(w, cx),
            ))
            .child(
                control("batch-apply", t!("batch.apply"), cx, |e, w, cx| {
                    e.apply_batch_rename(w, cx)
                })
                .variant(ButtonVariant::Primary)
                .disabled(!valid),
            );
        let body = div()
            .id("batch-rename-panel")
            .debug_selector(|| "batch-rename-panel".into())
            .flex()
            .flex_none()
            .flex_col()
            .overflow_hidden()
            .when(right, |d| {
                d.w(theme::scaled_px(f32::from(width)).min(self.measured.pane_width * 0.52))
                    .border_l_1()
            })
            .when(!right, |d| d.h(gpui::relative(0.48)).border_t_1())
            .border_color(theme::line())
            .bg(theme::paper())
            .text_size(theme::fs_12())
            .gap(theme::s_8())
            .p(theme::s_8())
            .child(heading)
            .child(content)
            .when(has_errors, |d| {
                d.child(div().text_color(theme::danger()).child(warnings))
            })
            .child(footer)
            .relative()
            .when(right, |d| {
                d.child(
                    crate::splitter::Splitter::new("batch-resize", gpui::CursorStyle::ResizeColumn)
                        .dragging(panel.resize.is_some())
                        .on_start(cx.listener(move |e, event: &gpui::MouseDownEvent, _, _| {
                            if let Some(p) = &mut e.batch_rename {
                                p.resize = Some((event.position.x, width, width));
                            }
                        }))
                        .on_drag(cx.listener(|e, event: &gpui::MouseMoveEvent, _, cx| {
                            if let Some((start, initial, current)) =
                                e.batch_rename.as_mut().and_then(|p| p.resize.as_mut())
                            {
                                let delta = f32::from(*start - event.position.x)
                                    / f32::from(theme::scaled_px(1.));
                                *current =
                                    (f32::from(*initial) + delta).round().clamp(300., 560.) as u16;
                                cx.notify();
                            }
                        }))
                        .on_double_click(cx.listener(|_, _: &gpui::MouseDownEvent, _, cx| {
                            change_prefs(cx, |p| p.width = 0)
                        }))
                        .on_end(cx.listener(|e, _: &crate::splitter::DragEnd, _, cx| {
                            if let Some((_, _, current)) =
                                e.batch_rename.as_mut().and_then(|p| p.resize.take())
                            {
                                change_prefs(cx, |p| p.width = current);
                            }
                        }))
                        .render(
                            div().absolute().left_0().top_0().bottom_0().w(theme::s_8()),
                            div().absolute().left_0().top_0().bottom_0().w(gpui::px(2.)),
                        ),
                )
            });
        Some((right, body.into_any_element()))
    }
}
