//! The Favorites section: its heading, the tiles' grid and the list under it with the
//! Recycle Bin, the places there that take dropped files, and renaming a favorite (#259).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnimationExt, AnyElement, App, ClickEvent, Context, DragMoveEvent, Entity, FocusHandle,
    Focusable as _, MouseButton, MouseDownEvent, Pixels, SharedString, Subscription, Window, div,
    prelude::*, svg,
};
use rust_i18n::t;

use super::pin_drag::start_pin_drag;
use super::sections::{section_id, section_rule};
use super::tiles::tile_icon_size;
use super::tree::TreeIcon;
use super::{DraggedPin, FileDropTarget as _, Sidebar, SidebarAction, display_name, place_icon};
use crate::a11y::A11yExt as _;
use crate::assets::{Icon, folder_glyph};
use crate::explorer::drop_policy::{Role, Target as DropTarget};
use crate::explorer::enter::into_zip;
use crate::explorer::{Added, DropPlace, Edges, Look, TakesDrops as _};
use crate::settings::{PinSlot, SettingsStore, SidebarSection};
use crate::shell::{KnownFolder, Place, PlaceKind};
use crate::text_input::{InputEvent, TextInput};
use crate::theme::{self, UiFont as _};
use crate::workspace::pindrop::{self, PinArea, PinDrops as _};
use crate::workspace::tabdrag::PlaceRow;
use crate::workspace::{DraggedTab, Workspace};

impl Sidebar {
    /// Pinned list row: draggable, flashes when just added. A folder or tab dragged over its top or
    /// bottom edge goes in above or below it (`workspace/pindrop.rs`). `file`: the favorite is a
    /// file (#348), which takes no files dropped into it, only folders joining the favorites
    /// beside it; a zip takes them as its icon in a list does (#1490).
    fn pin_list_row(
        &self,
        ix: usize,
        path: &Path,
        (label, file): (String, bool),
        row: AnyElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let workspace = self.workspace.clone();
        let dragged = DraggedPin {
            path: path.to_path_buf(),
            label: label.into(),
            icon: if file {
                Icon::PageLine
            } else {
                folder_glyph(path)
            },
            from_tile: false,
            look: None,
        };
        let zip = file.then(|| into_zip(path)).flatten();
        let drops = if let Some(zip) = &zip {
            let zip = (zip.as_path(), Role::FavoriteZip);
            Workspace::favorite_drop_place(zip, false, ix, self.workspace.clone())
        } else if file {
            Workspace::favorites_gap_place(
                PinSlot::List(ix),
                &format!("fav-file-{ix}:{}", path.display()),
                self.workspace.clone(),
            )
        } else {
            let folder = (path, Role::Favorite);
            Workspace::favorite_drop_place(folder, false, ix, self.workspace.clone())
        };
        // Over this row, or over the "Pinned" heading (first in the list).
        let mark = match (self.pin_target.slot(), self.pin_target.mark()) {
            (Some(_), Some(m)) if m.area == PinArea::List && m.ix == ix => {
                Some(pindrop::insertion_mark(false, m.before))
            }
            (Some(PinSlot::List(0)), None) if ix == 0 => Some(pindrop::insertion_mark(false, true)),
            _ => None,
        };
        // The favorite being dragged, a list entry now: its row is the gap where it would land.
        let gap = self.favorite_drag.pin_dragging
            && cx.has_active_drag()
            && !self.favorite_drag.is_tile_now()
            && self.favorite_drag.dragged_pin() == Some(path);
        let row = div()
            .id(SharedString::from(format!("pin-row-{}", path.display())))
            .debug_selector(move || format!("pin-row-{ix}"))
            .relative()
            .rounded(theme::r_8())
            .when(gap, |d| {
                // Where it lands, drawn like the block that showed the list takes it.
                // A row's height with its border, so the rows under it don't move when it opens.
                d.debug_selector(|| "pin-row-gap".to_owned())
                    .h(theme::h_row_side())
                    .overflow_hidden()
                    .mx(theme::s_4())
                    .border_1()
                    .border_dashed()
                    .border_color(theme::signal_line())
                    .bg(theme::signal_wash())
            })
            .child(if gap {
                div().invisible().child(row).into_any_element()
            } else {
                row
            })
            .children(mark)
            .with_file_drop(drops, cx)
            .on_drag_move(
                self.on_window(move |this, e: &DragMoveEvent<DraggedTab>, _, cx| {
                    this.pin_hover(PinArea::List, ix, e, cx);
                }),
            )
            // A favorite dragged over the list (a tile taken out of the grid, or another entry)
            // takes this row's place at once, the rows making room: no insertion line.
            .on_drag_move(
                self.on_window(move |this, e: &DragMoveEvent<DraggedPin>, _, cx| {
                    this.pin_over_row(ix, e, cx);
                }),
            )
            .with_pin_drops(&self.workspace)
            .on_drag(dragged, move |dragged, grab, _, cx| {
                start_pin_drag(&workspace, dragged, grab, cx)
            })
            .on_drop(self.on_window(move |this, dragged: &DraggedPin, window, cx| {
                this.drop_pin_in_list(dragged, ix, window, cx);
            }));
        match crate::workspace::pin_flash(path) {
            // Just pinned here: background fades out from the accent color.
            Some(serial) => row
                .with_animation(
                    ("pin-flash", serial as usize),
                    gpui::Animation::new(crate::motion::FLASH),
                    |el, t| el.bg(theme::blend(theme::signal_wash(), theme::clear(), t)),
                )
                .into_any_element(),
            None => row.into_any_element(),
        }
    }

    /// While a tile is dragged: a block under the Favorites heading, where it goes into the list.
    fn list_drop_block(&self, _cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("pin-list-drop")
            .debug_selector(|| "pin-list-drop".to_owned())
            // A row's height, as the gap it turns into: not squeezed by the list.
            .flex_none()
            .h(theme::h_row_side())
            .mx(theme::s_4())
            .flex()
            .items_center()
            .justify_center()
            .rounded(theme::r_8())
            .border_1()
            .border_dashed()
            .border_color(theme::signal_line())
            .bg(theme::signal_wash())
            .text_size(theme::fs_12())
            .text_color(theme::text())
            .child(t!("sidebar.drop_to_list").into_owned())
            .on_drag_move(self.on_window(|this, e: &DragMoveEvent<DraggedPin>, _, cx| {
                this.pin_over_list(0, e, cx);
            }))
            .on_drop(self.on_window(|this, dragged: &DraggedPin, window, cx| {
                this.drop_pin_in_list(dragged, 0, window, cx);
            }))
            .into_any_element()
    }

    fn favorite_group_header(
        &self,
        name: &str,
        collapsed: bool,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let group = name.to_owned();
        let selector_group = group.clone();
        if let Some(input) = self.group_rename_box(name) {
            return div().h(theme::h_ctl()).child(input).into_any_element();
        }
        div()
            .id(SharedString::from(format!("favorite-group-{name}")))
            .debug_selector(move || format!("favorite-group-{selector_group}"))
            .px(theme::s_8())
            .py(theme::s_4())
            .mt(theme::s_4())
            .rounded(theme::r_4())
            .text_size(theme::fs_12())
            .text_color(theme::text_muted())
            .cursor_pointer()
            .child(format!("{} {name}", if collapsed { "▸" } else { "▾" }))
            .on_click(self.on_window(move |_, _: &ClickEvent, _, cx| {
                SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(|settings| settings.toggle_favorite_group(&group), cx);
                });
            }))
            .into_any_element()
    }

    /// A favorite taken from the list is dragged: the tiles show they take it.
    pub(super) fn list_invites_tiles(&self, cx: &App) -> bool {
        self.favorite_drag.pin_dragging
            && cx.has_active_drag()
            && self.favorite_drag.pin_from_list()
            && !self.favorite_drag.started_on_tile()
    }

    /// The places of the window's active pane, which the favorites are named and drawn from.
    pub(in crate::workspace) fn places<'a>(&self, cx: &'a App) -> &'a [Place] {
        self.props
            .view
            .as_ref()
            .map_or(&[][..], |view| &*view.read(cx).places)
    }

    /// Pages that render top_favorites already have the sidebar toggle in that row.
    pub(in crate::workspace) fn toggle_in_header(&self, cx: &App) -> bool {
        (!self.props.page_shown()
            || self.props.home_open
            || self.props.paper_id.is_some()
            || (self.props.settings_open && Workspace::tabs_in_title(cx)))
            && SettingsStore::try_global(cx).is_some_and(|s| s.read(cx).settings.favorites_top)
    }

    pub(in crate::workspace) fn locations(&self, cx: &App) -> Vec<(PathBuf, String, Icon)> {
        let Some(store) = SettingsStore::try_global(cx) else {
            return Vec::new();
        };
        header_entries(&store.read(cx).settings, self.places(cx), true)
    }

    pub(super) fn render_locations(
        &self,
        current: Option<&Path>,
        items: &mut Vec<AnyElement>,
        cx: &mut Context<Self>,
    ) {
        let entries = self.locations(cx);
        let collapsed = self.favorite_rename.is_none()
            && SettingsStore::global(cx)
                .read(cx)
                .settings
                .is_collapsed(SidebarSection::Favorites);
        self.tile_rows.set(0);
        self.grid_height.set(None);
        self.fav_here
            .set(!collapsed && entries.iter().any(|(p, ..)| Some(p.as_path()) == current));
        if entries.is_empty() {
            return;
        }
        items.push(
            self.section_header(SidebarSection::Favorites, collapsed, Vec::new(), cx)
                .into_any_element(),
        );
        if !collapsed {
            for (path, label, icon) in entries {
                self.render_tree(
                    &path,
                    label,
                    None,
                    TreeIcon::Place(icon),
                    0,
                    None,
                    current,
                    true,
                    items,
                    cx,
                );
            }
        }
    }

    pub(in crate::workspace) fn favorites(&self, cx: &App) -> Vec<(PathBuf, String, Icon)> {
        // Read only: the settings exist by the time the sidebar draws (memory-only in tests).
        let store = SettingsStore::try_global(cx);
        let default = crate::settings::Settings::default();
        let settings = store.as_ref().map_or(&default, |s| &s.read(cx).settings);
        tiles_of(settings, self.places(cx))
    }

    /// Pins section: the "Favorites" heading, then what it owns (#648): the draggable tiles, and
    /// the list below them: favorites whose name doesn't fit on a tile (#174), then the pinned
    /// folders. `rule`: something is drawn above the heading, so a rule sets it apart; `offset`:
    /// where its rows start in the list they are drawn in.
    #[expect(
        clippy::too_many_lines,
        reason = "the heading, the tiles and the list, each with its drops, read top to bottom"
    )]
    pub(super) fn render_pins(
        &self,
        current: Option<&Path>,
        rule: bool,
        offset: usize,
        cx: &mut Context<Self>,
    ) -> (Vec<AnyElement>, Option<usize>) {
        let renaming = self.favorite_rename.is_some();
        let settings = &SettingsStore::global(cx).read(cx).settings;
        let pinned = settings.pinned.clone();
        // Collapsed, Favorites keeps only its heading: the tiles go with the list (#648). While a
        // favorite is renamed it is drawn open, so the box shows (Rename from Home, #795).
        let collapsed = settings.is_collapsed(SidebarSection::Favorites) && !renaming;
        // Hidden (#323, #463): Favorites takes its tiles and its list with it; hiding Home only
        // removes the Home row. The Recycle Bin and the Shelf are sections of their own (#1026).
        let list_hidden = settings.is_hidden(SidebarSection::Favorites);
        let favorites = if list_hidden {
            Vec::new()
        } else {
            self.favorites(cx)
        };
        // A tile being dragged: the list shows it can go down there (a block under the tiles,
        // the heading shown for it even with nothing listed). Over the list it becomes a row, its
        // gap drawn like the block. A list entry dragged up onto the tiles shows nothing here:
        // the list only closes its gap.
        let tile_dragged = !list_hidden
            && self.favorite_drag.pin_dragging
            && cx.has_active_drag()
            && self.favorite_drag.is_tile_now()
            && self.favorite_drag.started_on_tile();
        // Nothing to head (no tile, no row, nothing dragged to the list): no heading, and no
        // placeholder text. "Add to favorites" makes it appear.
        let heading = !list_hidden && (!favorites.is_empty() || !pinned.is_empty() || tile_dragged);
        // Collapsed to its heading: the tiles and the list under it are not drawn.
        let folded = heading && collapsed;
        // The current folder is a favorite on show: its own row or tile is the selected one (#424).
        let at_favorite = !list_hidden
            && !folded
            && current.is_some_and(|here| {
                favorites.iter().any(|(p, ..)| p.as_path() == here)
                    || pinned.iter().any(|p| p.as_path() == here)
            });
        self.fav_here.set(at_favorite);
        // Slots count every favorite, tiles or rows: drops and the saved order use them.
        let tile_count = favorites.len();
        let layout = self.tile_layout(tile_count);
        let mut tiles: Vec<AnyElement> = Vec::new();
        // Folded away, the tiles aren't drawn, nor their custom icons asked for.
        if !folded {
            let custom = self.favorite_icons(
                favorites.iter().map(|(path, ..)| path.as_path()),
                tile_icon_size(layout.large()),
                cx,
            );
            for (ix, ((path, label, icon), custom)) in favorites.into_iter().zip(custom).enumerate()
            {
                let here = current == Some(path.as_path());
                let cell = tiles.len();
                let tile = self.render_tile(ix, &path, label, (icon, custom), here, layout, cx);
                tiles.push(self.tile_drag_shell(ix, cell, &path, tile, cx));
            }
        }
        let mut pinned_rows = Vec::new();
        let mut pinned_keys: Vec<PlaceRow> = Vec::new();
        let listed: &[PathBuf] = if list_hidden || folded { &[] } else { &pinned };
        // A collapsed group still contributes its heading. Keep the original index for drops.
        let settings = &SettingsStore::global(cx).read(cx).settings;
        let mut visible = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (ix, path) in listed.iter().enumerate() {
            if let Some(group) = settings
                .favorite_groups
                .iter()
                .find(|g| g.items.contains(path))
            {
                if seen.insert(&group.name) {
                    visible.push((ix, path, Some(group.name.clone()), group.collapsed));
                    if !group.collapsed {
                        visible.extend(
                            listed
                                .iter()
                                .enumerate()
                                .filter(|(i, p)| *i != ix && group.items.contains(p))
                                .map(|(i, p)| (i, p, None, false)),
                        );
                    }
                }
            } else {
                visible.push((ix, path, None, false));
            }
        }
        // Named and drawn as on a tile: a drive is "Local Disk (C:)" with its icon, not "C:\"
        // with a folder's (#371). Named first, with the places and the names borrowed rather than
        // copied on every frame: drawing the rows needs `cx` to itself.
        let looks: Vec<(String, Option<Icon>)> = {
            let settings = &SettingsStore::global(cx).read(cx).settings;
            let places = self.places(cx);
            visible
                .iter()
                .map(|(_, path, _, _)| {
                    let label = settings
                        .favorite_names
                        .get(&crate::place_names::key(path))
                        .cloned()
                        .unwrap_or_else(|| favorite_default(&settings.place_names, places, path));
                    let icon = places
                        .iter()
                        .find(|p| p.path == **path)
                        .map(|p| place_icon(p.kind));
                    (label, icon)
                })
                .collect()
        };
        let files: Vec<bool> = {
            let settings = &SettingsStore::global(cx).read(cx).settings;
            visible
                .iter()
                .map(|(_, p, _, _)| settings.is_favorite_file(p))
                .collect()
        };
        // A folder's own icon (#274) on its row too, as on its tile (#1162). Files have none.
        let customs: Vec<Option<Arc<gpui::RenderImage>>> = {
            let folders = visible
                .iter()
                .zip(&files)
                .filter(|&(_, &file)| !file)
                .map(|((_, path, _, _), _)| path.as_path());
            let mut found = self.favorite_icons(folders, theme::icon(), cx).into_iter();
            files
                .iter()
                .map(|&file| if file { None } else { found.next().flatten() })
                .collect()
        };
        for ((((ix, path, group, collapsed), (label, icon)), file), custom) in
            visible.into_iter().zip(looks).zip(files).zip(customs)
        {
            if let Some(group) = group {
                pinned_rows.push(self.favorite_group_header(&group, collapsed, cx));
                pinned_keys.push(PlaceRow::Group(group));
                if collapsed {
                    continue;
                }
            }
            let row_at = pinned_rows.len();
            if file {
                // A file (#348): a row of its own, which opens it.
                pinned_rows.push(self.render_favorite_file(path, label.clone(), cx));
            } else {
                self.render_tree(
                    path,
                    label.clone(),
                    None,
                    custom.map_or_else(|| icon.into(), TreeIcon::Custom),
                    0,
                    None,
                    current,
                    true,
                    &mut pinned_rows,
                    cx,
                );
            }
            // Shift+Alt with the arrows moves it in the list, as a drag does (#836).
            self.keys.set_pin(
                &super::tree::tree_key(true, 0, path),
                path,
                PinSlot::List(ix),
            );
            // The list row itself (not its expanded children) is draggable: reorder or drop onto tiles.
            let row = pinned_rows.remove(row_at);
            let row = self.pin_list_row(ix, path, (label, file), row, cx);
            pinned_rows.insert(row_at, row);
            pinned_keys.extend(
                (0..pinned_rows.len() - row_at).map(|n| PlaceRow::Pinned((*path).clone(), n)),
            );
        }
        let mut out = Vec::new();
        if heading {
            // Under the Home row a rule sets Favorites apart from it, as above the other sections;
            // with nothing above the heading (Home hidden, or the first in its list), no rule.
            if rule {
                out.push(section_rule(section_id(SidebarSection::Favorites).0));
            }
            out.push(
                self.section_header(SidebarSection::Favorites, collapsed, Vec::new(), cx)
                    // A folder or tab goes first in the list; with the list collapsed, or no
                    // folder pinned to show the spot above, the heading itself shows it (one
                    // mark, where it lands).
                    .when(
                        (collapsed || pinned.is_empty())
                            && self.pin_target.slot() == Some(PinSlot::List(0)),
                        |d| d.child(pindrop::insertion_mark(false, false)),
                    )
                    .on_drag_move(self.on_window(|this, e: &DragMoveEvent<DraggedTab>, _, cx| {
                        this.pin_hover_at(PinSlot::List(0), e, cx);
                    }))
                    .drop_target(Workspace::favorites_gap_place(
                        PinSlot::List(0),
                        "fav-heading", self.workspace.clone()))
                    .on_drag_move(self.on_window(|this, e: &DragMoveEvent<DraggedPin>, _, cx| {
                        this.pin_over_list(0, e, cx);
                    }))
                    .with_pin_drops(&self.workspace)
                    // Dropping on the heading puts it first in the list.
                    .on_drop(self.on_window(|this, dragged: &DraggedPin, window, cx| {
                        this.drop_pin_in_list(dragged, 0, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        // Collapsed to its heading: the tiles, the list and the Shelf under it go. The block
        // stays, under the heading, for a tile taken before it folded.
        if folded {
            // No grid to keep still or snap to; drawn again, it starts afresh.
            self.tile_rows.set(0);
            self.grid_height.set(None);
            if tile_dragged {
                out.push(self.list_drop_block(cx));
            }
            return (out, None);
        }
        // What the heading owns from here on: expanded, it drops in under it.
        let start = out.len();
        if list_hidden {
            // No grid to keep still or snap to; drawn again, it starts afresh.
            self.tile_rows.set(0);
            self.grid_height.set(None);
        } else {
            // Set before drawing the grid, which keeps the rows under it still by its index.
            self.tiles_item.set(offset + start);
            out.push(self.render_tile_grid(tiles, tile_count, layout, cx));
        }
        // Where a tile dropped into the list lands (first of the pinned folders), so the block
        // turns into its gap in place when it gets there.
        if tile_dragged {
            out.push(self.list_drop_block(cx));
        }
        // A parent for each pinned row, so a folder pinned and also shown under This PC doesn't
        // repeat an element id (the screen reader tree needs them unique). Each row stays its own
        // item of the scrolling list, so one cut off at its bottom is dimmed alone.
        out.extend(
            pinned_rows
                .into_iter()
                .zip(pinned_keys)
                .enumerate()
                .map(|(ix, (row, key))| {
                    self.favorite_drag.rows.item(
                        key,
                        div()
                            .id(("pinned", ix))
                            .flex()
                            .flex_col()
                            .child(row)
                            .into_any_element(),
                    )
                }),
        );
        (out, Some(start))
    }

    /// Physical size a favorite's custom icon, drawn `size` wide, is asked for at: by the
    /// window's scale, not the active view's, which a Home or Settings page leaves at 1 and so
    /// had the icons asked for too small and stretched (#761).
    pub(crate) fn favorite_icon_px(&self, size: Pixels) -> u32 {
        crate::media::icon_source_px(f32::from(size), self.window_scale.get())
    }

    /// The custom icons of the favorite folders at `paths` that have one (#274), drawn `size`
    /// wide: asked of the media cache each frame the tiles draw (so it keeps them), and `None` for
    /// the rest, which keep their own icon. Only on local disks, where the list asks for folder
    /// icons too. The collapsed sidebar's column (#808) and the favorites' list (#1162) ask for
    /// them too.
    pub(in crate::workspace) fn favorite_icons<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a Path>,
        size: Pixels,
        cx: &mut Context<Self>,
    ) -> Vec<Option<Arc<gpui::RenderImage>>> {
        self.folder_icons(self.workspace.entity_id(), paths, size, cx)
    }

    /// [`Self::favorite_icons`] asked for by `owner`: what it asks for in a frame replaces only
    /// what it asked for before, so the tabs (#1176) and the favorites keep each other's icons.
    pub(in crate::workspace) fn folder_icons<'a>(
        &self,
        owner: gpui::EntityId,
        paths: impl IntoIterator<Item = &'a Path>,
        size: Pixels,
        cx: &mut Context<Self>,
    ) -> Vec<Option<Arc<gpui::RenderImage>>> {
        let paths: Vec<&Path> = paths.into_iter().collect();
        let Some(view) = self.props.view.clone() else {
            return vec![None; paths.len()];
        };
        let media = view.read(cx).media.clone();
        let px = self.favorite_icon_px(size);
        let keys: Vec<Option<crate::media::MediaKey>> = media.update(cx, |m, _| {
            paths
                .iter()
                .map(|path| {
                    // Drive roots have no desktop.ini of their own to show.
                    (path.parent().is_some() && m.media_allowed(path))
                        .then(|| crate::media::MediaKey::favorite_icon(path.to_path_buf(), px))
                })
                .collect()
        });
        let wanted: Vec<crate::media::MediaKey> = keys.iter().flatten().cloned().collect();
        media.update(cx, |m, cx| m.want(owner, wanted, cx));
        let store = media.read(cx);
        keys.iter()
            .map(|key| key.as_ref().and_then(|key| store.get(key)))
            .collect()
    }

    /// The Recycle Bin, a section of its own (#1026): its row, which takes files dropped on it
    /// (recycled; Shift: deleted).
    /// `indent`: it stands under the favorites' list, so its icon lines up with theirs.
    pub(super) fn render_recycle_section(
        &self,
        indent: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id("recycle-drop")
            .debug_selector(|| "recycle-drop".to_owned())
            .relative()
            .child(self.render_recycle_row(indent, cx))
            .with_file_drop(Workspace::recycle_drop_place(&self.workspace), cx)
            .into_any_element()
    }

    /// The Recycle Bin's row. Click opens it here (Ctrl: new tab; middle click: a new tab
    /// behind). Its menu has its own commands, then the section's: hide it, move it among the
    /// sections (#1026).
    fn render_recycle_row(&self, indent: bool, cx: &mut Context<Self>) -> AnyElement {
        let open = self.props.recycle_open;
        let mut menu = vec![
            (
                t!("sidebar.open_in_new_tab").to_string().into(),
                SidebarAction::OpenRecycleInNewTab,
            ),
            // Asked first, exactly as the page's own buttons do (#679).
            (
                t!("recycle.restore_all").to_string().into(),
                SidebarAction::RestoreAllRecycled,
            ),
            (
                t!("recycle.empty_bin").to_string().into(),
                SidebarAction::EmptyRecycleBin,
            ),
        ];
        menu.extend(super::sections::section_menu(
            self,
            SidebarSection::RecycleBin,
            cx,
        ));
        let row_menu = menu.clone();
        let row = div()
            .id("open-recycle")
            .debug_selector(|| "open-recycle".to_owned())
            .a11y(gpui::Role::TreeItem, t!("recycle.title"))
            .aria_selected(open)
            // Where the layout editor finds the section (`layout/marks.rs`).
            .map(|d| {
                crate::layout::marks::mark(
                    d,
                    crate::layout::marks::Mark::Item(crate::layout::Item::RecycleBin),
                )
            })
            .h(theme::h_row_side())
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_4())
            // Standing alone, its icon is where Home's and the headings' are (the row's 8 px);
            // under the favorites' list it makes room for the tree's chevron instead (#1028).
            .pl(if indent { theme::s_4() } else { theme::s_8() })
            .pr(theme::s_8())
            .rounded(theme::r_8())
            .cursor_pointer()
            // Shown in the active tab: marked like the current folder in the tree above.
            .relative()
            .when(open, |d| d.bg(theme::selection()))
            .when(!open, |d| d.hover(|s| s.bg(theme::wash())))
            // Same width as a tree chevron, so the icon lines up with the folders above.
            .when(indent, |d| d.child(div().size(theme::s_20()).flex_none()))
            .child(
                svg()
                    .debug_selector(|| "recycle-icon".to_owned())
                    .path(Icon::Trash.path())
                    .size(theme::icon())
                    .flex_none()
                    .text_color(theme::text_muted()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .pl(theme::s_4())
                    .font_weight(theme::FW_STRONG)
                    .child(t!("recycle.title").into_owned()),
            )
            .on_click(self.on_window(move |this, e: &ClickEvent, window, cx| {
                let kind = super::super::pages::PageKind::Recycle;
                if !this.ctrl_clicked_page(kind, e.modifiers(), window, cx) {
                    this.open_recycle(false, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                self.on_window(|this, e: &MouseDownEvent, window, cx| {
                    this.open_page_in_background(super::super::pages::PageKind::Recycle, e.modifiers.control, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                self.on_window(move |this, e: &MouseDownEvent, _, cx| {
                    this.open_sidebar_menu(e.position, menu.clone(), cx);
                }),
            );
        self.nav_row(
            row,
            gpui::SharedString::from("recycle"),
            open,
            move || super::super::sidebar_keys::NavRow {
                depth: 0,
                expanded: None,
                open: std::rc::Rc::new(|this, window, cx| this.open_recycle(false, window, cx)),
                expand: None,
                menu: Some(std::rc::Rc::new(move |_, _| row_menu.clone())),
                pin: None,
                // A section of its own: Shift+Alt with the arrows moves it among the others.
                section: Some(crate::layout::Item::RecycleBin),
            },
            self.workspace.clone(),
        )
        .into_any_element()
    }

    fn group_rename_box(&self, name: &str) -> Option<Entity<TextInput>> {
        self.favorite_rename
            .as_ref()
            .filter(|r| r.group && r.default == name)
            .map(|r| r.input.clone())
    }

    /// The box to draw for `path` while it is the favorite being renamed.
    pub(crate) fn favorite_rename_box(&self, path: &Path) -> Option<Entity<TextInput>> {
        self.favorite_rename
            .as_ref()
            .filter(|r| !r.group && r.path == path)
            .map(|r| r.input.clone())
    }
}

/// What a favorite on the tiles is called without a name of its own: the place's name (a mapped
/// drive's custom one included), or the folder's.
fn favorite_default(names: &crate::place_names::Names, places: &[Place], path: &Path) -> String {
    places.iter().find(|p| p.path == path).map_or_else(
        || display_name(path),
        |p| crate::place_names::place_label(names, p),
    )
}

/// A favorite being renamed in place, and the box it is typed in.
pub(in crate::workspace) struct FavoriteRename {
    group: bool,
    path: PathBuf,
    /// Its name without one of its own; typing it (or nothing) brings it back.
    default: String,
    input: Entity<TextInput>,
    /// Started with F2 in the sidebar: the keyboard goes back there after (`rename_returns_to`).
    /// Otherwise to the folder or page shown.
    back: Option<FocusHandle>,
    _subscriptions: [Subscription; 2],
}

/// Home's favorite cards (#173) with their names and icons, in order: the same as the sidebar's
/// tiles, also while the sidebar shows them as a list.
pub(in crate::workspace) fn home_favorites(
    places: &[Place],
    cx: &mut App,
) -> Vec<(PathBuf, String, Icon)> {
    let store = SettingsStore::global(cx);
    let settings = &store.read(cx).settings;
    named(settings, places, settings.home_favorites(places))
}

/// The sidebar's tiles with their names and icons, in order.
fn tiles_of(
    settings: &crate::settings::Settings,
    places: &[Place],
) -> Vec<(PathBuf, String, Icon)> {
    named(settings, places, settings.tiles(places))
}

/// The favorites `paths` with the names and icons they show.
fn is_location(places: &[Place], path: &Path) -> bool {
    places.iter().any(|p| {
        matches!(
            p.kind,
            PlaceKind::Folder(
                KnownFolder::Desktop | KnownFolder::Documents | KnownFolder::Downloads
            )
        ) && arke_core::path::same(path, &p.path)
    })
}

fn header_entries(
    settings: &crate::settings::Settings,
    places: &[Place],
    locations: bool,
) -> Vec<(PathBuf, String, Icon)> {
    let mut paths = settings.tiles(places);
    paths.extend(settings.pinned.iter().cloned());
    // An explicitly grouped known folder belongs under its group in the top bar.
    paths.retain(|path| {
        (is_location(places, path) && settings.favorite_group_name(path).is_none()) == locations
    });
    named(settings, places, paths)
}

fn named(
    settings: &crate::settings::Settings,
    places: &[Place],
    paths: Vec<PathBuf>,
) -> Vec<(PathBuf, String, Icon)> {
    paths
        .into_iter()
        .map(|path| {
            // A name the user gave the favorite (#259) comes first.
            let label = settings
                .favorite_names
                .get(&crate::place_names::key(&path))
                .cloned()
                .unwrap_or_else(|| favorite_default(&settings.place_names, places, &path));
            let icon = match places.iter().find(|p| p.path == path) {
                Some(p) => place_icon(p.kind),
                // Neither a known folder nor a listed drive: drive roots (e.g. an unplugged USB
                // stick) get the drive icon, the rest a folder.
                None if path.parent().is_none() => Icon::Drive,
                None => folder_glyph(&path),
            };
            (path, label, icon)
        })
        .collect()
}

/// A bar drag only changes order on drop. Unlike a sidebar pin, releasing it outside the
/// bar never removes the favorite.
#[derive(Clone)]
struct BarFavorite {
    path: PathBuf,
    index: usize,
    label: SharedString,
    icon: Icon,
}

fn bar_label(label: SharedString) -> gpui::Div {
    div()
        .max_w(theme::scaled_px(168.))
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(label)
}

impl Render for BarFavorite {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .ui_font()
            .flex()
            .items_center()
            .gap(theme::s_6())
            .px(theme::s_8())
            .h(theme::h_ctl())
            .rounded(theme::r_8())
            .bg(theme::overlay())
            .shadow(theme::elev_float())
            .text_size(theme::fs_13())
            .text_color(theme::text())
            .child(crate::assets::tinted(
                self.icon,
                theme::icon(),
                theme::folder_glyph_color(self.icon).unwrap_or_else(theme::text_muted),
            ))
            .child(bar_label(self.label.clone()))
    }
}

impl Workspace {
    fn top_favorite_button(
        &self,
        ix: usize,
        (path, label, icon): (PathBuf, String, Icon),
        file: bool,
        selected: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        use crate::workspace::TooltipBelowExt as _;
        let icon = if file { Icon::PageLine } else { icon };
        let middle = path.clone();
        let menu = path.clone();
        let edit = self.sidebar.read(cx).favorite_rename_box(&path);

        // Inset the highlight without reducing the clickable area or moving the label.
        let inset = (theme::h_ctl() - theme::h_ctl_sm()) / 2.;
        let highlight = div()
            .debug_selector(move || format!("top-favorite-highlight-{ix}"))
            .absolute()
            .left_0()
            .right_0()
            .top(inset)
            .bottom(inset)
            .rounded(theme::r_8())
            .when(selected, |d| d.bg(theme::signal_tint()))
            .when(edit.is_none(), |d| {
                d.group_hover("top-favorite", |style| style.bg(theme::wash_strong()))
            });
        let item = div()
            .id(("top-favorite", ix))
            .debug_selector(move || format!("top-favorite-{ix}"))
            .group("top-favorite")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(theme::s_6())
            .px(theme::s_8())
            .h(theme::h_ctl())
            .child(highlight)
            .child(
                svg()
                    .path(icon.path())
                    .size(theme::icon())
                    .flex_none()
                    .text_color(theme::folder_glyph_color(icon).unwrap_or_else(theme::text_muted)),
            );
        if let Some(input) = edit {
            return item
                .child(div().w(theme::scaled_px(152.)).child(input))
                .into_any_element();
        }
        let label = SharedString::from(label);
        let target = path.clone();
        item.cursor_pointer()
            .when(!file, |item| {
                let drag = BarFavorite {
                    path: path.clone(),
                    index: ix,
                    label: label.clone(),
                    icon,
                };
                item.on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
            })
            .drag_over::<BarFavorite>(move |style, drag, _, _| match ix.cmp(&drag.index) {
                std::cmp::Ordering::Less => style.border_l_2().border_color(theme::signal()),
                std::cmp::Ordering::Greater => style.border_r_2().border_color(theme::signal()),
                std::cmp::Ordering::Equal => style,
            })
            .on_drop(cx.listener(move |ws, drag: &BarFavorite, _, cx| {
                ws.move_bar_favorite(drag, &target, cx);
            }))
            .tooltip_below(path.display().to_string())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let items = this.favorite_menu(&menu, cx);
                    this.open_folder_menu(e.position, items, false, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    this.open_middle_clicked(middle.clone(), e.modifiers, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                this.open_clicked(path.clone(), e.modifiers(), window, cx);
            }))
            .child(bar_label(label))
            .into_any_element()
    }

    /// Tiles and pinned rows share one strip, with the sidebar's own menus and rename field.
    pub(in crate::workspace) fn top_favorites(&self, cx: &mut Context<Self>) -> AnyElement {
        let settings = &SettingsStore::global(cx).read(cx).settings;
        let places = &self.active_view().read(cx).places;
        let entries = header_entries(settings, places, false);
        let last = entries.last().map(|(path, _, _)| path.clone());
        let current = self.sidebar.read(cx).here(cx);
        // Group at the first member's slot. Keep original slot numbers so sorting across
        // tiles and the pinned list still resolves each drop by its path.
        let mut buttons = Vec::new();
        let mut shown = std::collections::HashSet::new();
        for (ix, (path, label, icon)) in entries.iter().enumerate() {
            let favorite = |ix, path: &PathBuf, label: &String, icon: Icon| {
                self.top_favorite_button(
                    ix,
                    (path.clone(), label.clone(), icon),
                    settings.is_favorite_file(path),
                    current.as_ref() == Some(path),
                    cx,
                )
            };
            let Some(group) = settings
                .favorite_groups
                .iter()
                .find(|g| g.items.contains(path))
            else {
                buttons.push(favorite(ix, path, label, *icon));
                continue;
            };
            if !shown.insert(&group.name) {
                continue;
            }
            let name = group.name.clone();
            let target = name.clone();
            if let Some(input) = self.sidebar.read(cx).group_rename_box(&name) {
                buttons.push(
                    div()
                        .w(theme::scaled_px(152.))
                        .flex_none()
                        .child(input)
                        .into_any_element(),
                );
            } else {
                buttons.push(
                    div()
                        .id(("top-favorite-group", ix))
                        .debug_selector(move || format!("top-favorite-group-{ix}"))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(theme::s_4())
                        .h(theme::h_ctl_sm())
                        .px(theme::s_8())
                        .rounded(theme::r_8())
                        .bg(theme::wash_strong())
                        .text_color(theme::text())
                        .cursor_pointer()
                        .child(if group.collapsed { "▸" } else { "▾" })
                        .child(bar_label(name.into()))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            SettingsStore::global(cx).update(cx, |s, cx| {
                                s.update(|st| st.toggle_favorite_group(&target), cx);
                            });
                        }))
                        .into_any_element(),
                );
            }
            if !group.collapsed {
                for (slot, (item, text, glyph)) in entries.iter().enumerate() {
                    if group.items.contains(item) {
                        buttons.push(favorite(slot, item, text, *glyph));
                    }
                }
            }
        }
        let strip = div()
            .id("top-favorites")
            .debug_selector(|| "top-favorites".to_owned())
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .overflow_x_scroll()
            .h_full()
            .text_size(theme::fs_13())
            .rounded(theme::r_8())
            .drop_target(Self::top_favorites_drop_place(cx.entity().downgrade()))
            .children(buttons)
            .when_some(last, |strip, last| {
                strip.child(
                    div()
                        .id("top-favorites-end")
                        .h_full()
                        .flex_1()
                        .drag_over::<BarFavorite>(|s, _, _, _| {
                            s.border_l_2().border_color(theme::signal())
                        })
                        .on_drop(cx.listener(move |ws, drag: &BarFavorite, _, cx| {
                            ws.move_bar_favorite(drag, &last, cx);
                        })),
                )
            });
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .h(theme::compact_header_row())
            .when(
                !Self::sidebar_toggle_hidden(cx) && !theme::sidebar_gone(),
                |d| d.child(Self::sidebar_toggle(cx.entity().downgrade(), cx)),
            )
            .child(strip)
            .into_any_element()
    }

    /// Resolve the visible button back to its actual tile or list slot. Desktop, Downloads
    /// and Documents may be interleaved with the buttons but are shown in the sidebar.
    fn move_bar_favorite(&mut self, drag: &BarFavorite, target: &Path, cx: &mut Context<Self>) {
        if drag.path == target {
            return;
        }
        let settings = &SettingsStore::global(cx).read(cx).settings;
        let tiles = settings.tiles(&self.active_view().read(cx).places);
        let position = |p: &Path| {
            tiles
                .iter()
                .chain(&settings.pinned)
                .position(|item| item == p)
        };
        let (Some(from), Some(to)) = (position(&drag.path), position(target)) else {
            return;
        };
        let at = to + usize::from(from < to);
        let slot = if to < tiles.len() {
            PinSlot::Tile(at)
        } else {
            PinSlot::List(at - tiles.len())
        };
        self.pin_paths(std::slice::from_ref(&drag.path), slot, cx);
    }

    /// The whole strip, including existing buttons, adds references. A button is never a
    /// destination for a file transfer. Repeated drops leave existing favorites in place.
    fn top_favorites_drop_place(ws: gpui::WeakEntity<Self>) -> DropPlace {
        DropPlace::new(DropTarget::FavoritesGap, Self::tab_target(&ws))
            .key("top-favorites")
            .on_add(move |added, _, cx| {
                let Added::Favorites { folders, .. } = added else {
                    return;
                };
                let Some(ws) = ws.upgrade() else { return };
                pindrop::clear(cx);
                let places = Arc::clone(&ws.read(cx).active_view().read(cx).places);
                SettingsStore::global(cx).update(cx, |store, cx| {
                    store.update(
                        |settings| {
                            for path in folders {
                                settings.pin(&path, &places);
                            }
                        },
                        cx,
                    );
                });
            })
    }

    /// The favorite at `path`, item `ix` of the tiles (`tile`) or of the list, as a place that
    /// takes file drags: into its folder, or, at its thin edges, the dragged folders join the
    /// favorites beside it.
    pub(super) fn favorite_drop_place(
        (path, role): (&Path, Role),
        tile: bool,
        ix: usize,
        ws: gpui::WeakEntity<Self>,
    ) -> DropPlace {
        let (list, edges, area) = if tile {
            (pindrop::TILES, Edges::LeftRight, PinArea::Tiles)
        } else {
            (pindrop::LIST, Edges::TopBottom, PinArea::List)
        };
        let side = if tile { "tile" } else { "row" };
        DropPlace::folder(path, role, Self::tab_target(&ws))
            .edges(edges)
            .item(list, ix)
            .key(format!("fav-{side}-{ix}:{}", path.display()))
            .on_add(move |added, _, cx| {
                if let Added::Favorites { folders, at } = added {
                    let slot = pindrop::slot_at(area, ix, at);
                    let _ = ws.update(cx, |ws, cx| ws.pin_paths(&folders, slot, cx));
                }
            })
    }

    /// A place where dragged folders join the favorites at `slot` and nothing else is dropped
    /// (the Favorites heading, the "Add to favorites" slot, the tiles' gaps).
    pub(super) fn favorites_gap_place(
        slot: PinSlot,
        key: &str,
        ws: gpui::WeakEntity<Self>,
    ) -> DropPlace {
        let (list, ix) = match slot {
            PinSlot::Tile(ix) => (pindrop::TILES, ix),
            PinSlot::List(ix) => (pindrop::LIST, ix),
        };
        DropPlace::new(DropTarget::FavoritesGap, Self::tab_target(&ws))
            .key(key.to_owned())
            .item(list, ix)
            .look(Look::Not)
            .on_add(move |added, _, cx| {
                if let Added::Favorites { folders, .. } = added {
                    let _ = ws.update(cx, |ws, cx| ws.pin_paths(&folders, slot, cx));
                }
            })
    }

    /// The Recycle Bin row as a place that takes file drags: they are recycled (Shift: deleted).
    /// A section of its own since 0.13 (#1026), it no longer adds folders to the favorites.
    pub(super) fn recycle_drop_place(ws: &gpui::WeakEntity<Self>) -> DropPlace {
        DropPlace::new(DropTarget::RecycleBin, Self::tab_target(ws)).key("recycle-row")
    }

    /// Favorite tiles: the user's list, or six common folders by default.
    pub(in crate::workspace) fn favorites(
        &self,
        cx: &mut Context<Self>,
    ) -> Vec<(PathBuf, String, Icon)> {
        // The places borrowed, not copied: the sidebar asks for these on every frame.
        let store = SettingsStore::global(cx);
        tiles_of(
            &store.read(cx).settings,
            &self.active_view().read(cx).places,
        )
    }

    /// The favorites drawn as tiles, in order: the grid the tiles reorder and slide on.
    pub(in crate::workspace) fn tile_favorites(&self, cx: &mut Context<Self>) -> Vec<PathBuf> {
        self.favorites(cx)
            .into_iter()
            .map(|(path, ..)| path)
            .collect()
    }

    // --- Renaming favorites (#259) ---

    /// Starts renaming a favorite in its tile or row. The name is Arke's own and shows only for
    /// the favorite; the folder keeps its name everywhere else.
    pub(super) fn start_favorite_rename(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let places = Arc::clone(&self.active_view().read(cx).places);
        let settings = &SettingsStore::global(cx).read(cx).settings;
        // The box is drawn in the full sidebar, so it has to show: collapsed, it opens over the
        // content for the rename (Rename in Home's menu, #795).
        let peek = (!settings.favorites_top || is_location(&places, path))
            && settings.sidebar_collapsed
            && !self.sidebar.read(cx).peek.is_open();
        let on_tiles = settings.tiles(&places).iter().any(|p| p == path);
        let default = if on_tiles {
            favorite_default(&settings.place_names, &places, path)
        } else if settings.pinned.iter().any(|p| p == path) {
            display_name(path)
        } else {
            return;
        };
        let text = settings
            .favorite_name(path)
            .map_or_else(|| default.clone(), str::to_owned);
        self.edit_favorite(path, default, text, false, peek, window, cx);
    }

    pub(super) fn rename_group(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_favorite(Path::new(""), name.clone(), name, true, false, window, cx);
    }

    fn edit_favorite(
        &mut self,
        path: &Path,
        default: String,
        text: String,
        group: bool,
        peek: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = cx.new(|cx| {
            let mut input = TextInput::new("", cx);
            input.set_text(text, cx);
            input.select_all_text(cx);
            input
        });
        let focus = input.read(cx).focus_handle(cx);
        let subscriptions =
            [
                cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                    match event {
                        InputEvent::Confirm => this.commit_favorite_rename(window, cx),
                        InputEvent::Cancel => this.cancel_favorite_rename(window, cx),
                        InputEvent::Changed => {}
                    }
                }),
                // Clicking elsewhere keeps what was typed, like renaming a file.
                cx.on_blur(&focus, window, |this, window, cx| {
                    this.commit_favorite_rename(window, cx);
                }),
            ];
        self.sidebar.update(cx, |s, _| {
            s.favorite_rename = Some(FavoriteRename {
                group,
                path: path.to_path_buf(),
                default,
                input,
                back: None,
                _subscriptions: subscriptions,
            });
        });
        if peek {
            self.rename_peek(cx);
        }
        window.focus(&focus, cx);
        cx.notify();
    }

    fn commit_favorite_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.sidebar.update(cx, |s, _| s.favorite_rename.take()) else {
            return;
        };
        self.end_rename_peek(cx);
        let typed = rename.input.read(cx).committed_text();
        SettingsStore::global(cx).update(cx, |s, cx| {
            s.update(
                |st| {
                    if rename.group {
                        let name = typed.trim();
                        if !name.is_empty()
                            && !st.favorite_groups.iter().any(|g| {
                                g.name != rename.default && g.name.eq_ignore_ascii_case(name)
                            })
                            && let Some(group) = st
                                .favorite_groups
                                .iter_mut()
                                .find(|g| g.name == rename.default)
                        {
                            group.name = name.to_owned();
                        }
                    } else {
                        st.rename_favorite(&rename.path, &typed, &rename.default);
                    }
                },
                cx,
            );
        });
        self.focus_back(rename.back.as_ref(), window, cx);
        cx.notify();
    }

    fn cancel_favorite_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(rename) = self.sidebar.update(cx, |s, _| s.favorite_rename.take()) {
            self.end_rename_peek(cx);
            self.focus_back(rename.back.as_ref(), window, cx);
            cx.notify();
        }
    }

    /// The favorite being renamed gives the keyboard back to `back` once done (F2 in the sidebar).
    pub(in crate::workspace) fn rename_returns_to(&self, back: FocusHandle, cx: &mut App) {
        self.sidebar.update(cx, |s, _| {
            if let Some(rename) = s.favorite_rename.as_mut() {
                rename.back = Some(back);
            }
        });
    }

    /// After a rename: the keyboard goes back to the sidebar when F2 there started it, otherwise
    /// to the folder or page shown.
    fn focus_back(
        &mut self,
        back: Option<&FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match back {
            Some(back) => window.focus(back, cx),
            None => self.focus_active(window, cx),
        }
    }
}
