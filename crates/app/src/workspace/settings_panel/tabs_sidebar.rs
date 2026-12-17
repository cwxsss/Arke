//! Settings › Tabs and windows › Tabs, and Sidebar and Home: where the tabs go and what opening
//! and closing them does, and how the sidebar behaves. Which of its sections show, and in what
//! order, is arranged in the sidebar itself (`layout.rs`, R-10). The Recycle Bin among the
//! favorites is also changed from the sidebar's own menus (#308); this is a second place for the
//! same setting. Home follows the sidebar: it hides the favorites and the network when the
//! sidebar does (#539, #584).

use std::borrow::Cow;

use gpui::{AnyElement, Context};
use rust_i18n::t;

use super::rows::{card, choice, choice_with, needs, set, sub_row, switch, text_button};
use super::{Page, SettingsPanel};
use crate::assets::Icon;
use crate::settings::{HomePart, LastTabAction, NewTabAction, SidebarSection, TabLayout};

/// Side or top.
pub(super) fn tab_layout_options() -> [(TabLayout, Cow<'static, str>); 2] {
    [
        (TabLayout::Vertical, t!("settings.tabs_side")),
        (TabLayout::Horizontal, t!("settings.tabs_top")),
    ]
}

pub(super) fn tab_layout(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::TabsSide,
        t!("settings.tabs"),
        None,
        choice(
            "tabs",
            &tab_layout_options(),
            p.s.tab_layout,
            |st, v| st.tab_layout = v,
            p.ui,
        ),
    )
}

pub(super) fn one_tab_per_folder(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::TabOpen,
        t!("settings.one_tab_per_folder"),
        None,
        switch("one-tab-per-folder", p.s.one_tab_per_folder, |st| {
            st.one_tab_per_folder = !st.one_tab_per_folder;
        }),
    )
}

pub(super) fn double_click_close_tab(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Close,
        t!("settings.double_click_close_tab"),
        None,
        switch("double-click-close-tab", p.s.double_click_close_tab, |st| {
            st.double_click_close_tab = !st.double_click_close_tab;
        }),
    )
}

pub(super) fn right_click_close_tab(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Close,
        t!("settings.right_click_close_tab"),
        None,
        switch("right-click-close-tab", p.s.right_click_close_tab, |st| {
            st.right_click_close_tab = !st.right_click_close_tab;
        }),
    )
}

/// What Ctrl+T does (#90).
pub(super) fn new_tab_options() -> [(NewTabAction, Cow<'static, str>); 4] {
    [
        (NewTabAction::GoToFolder, t!("settings.new_tab_box")),
        (NewTabAction::Home, t!("settings.new_tab_home")),
        (NewTabAction::CurrentFolder, t!("settings.new_tab_here")),
        (NewTabAction::CustomFolder, t!("settings.choose_folder")),
    ]
}

fn choose_folder(
    cx: &mut gpui::App,
    apply: fn(&mut crate::settings::Settings, std::path::PathBuf),
) {
    let prompt = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: None,
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(mut paths))) = prompt.await
            && let Some(path) = paths.pop()
        {
            cx.update(|cx| set(cx, |s| apply(s, path)));
        }
    })
    .detach();
}

pub(super) fn home_destination(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::KfHome,
        t!("settings.home_button"),
        Some(p.s.home_button_folder.as_ref().map_or_else(
            || t!("home.title"),
            |path| Cow::Owned(path.display().to_string()),
        )),
        text_button(
            "home-button-folder",
            t!("settings.choose_folder"),
            |_, _, cx| {
                choose_folder(cx, |s, path| s.home_button_folder = Some(path));
            },
        ),
    )
}

pub(super) fn new_tab(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::TabNew,
        t!("settings.new_tab"),
        p.s.new_tab_folder
            .as_ref()
            .filter(|_| p.s.new_tab == NewTabAction::CustomFolder)
            .map(|path| Cow::Owned(path.display().to_string())),
        choice_with(
            "new-tab",
            &new_tab_options(),
            p.s.new_tab,
            |value, cx| {
                if value == NewTabAction::CustomFolder {
                    choose_folder(cx, |s, path| {
                        s.new_tab = NewTabAction::CustomFolder;
                        s.new_tab_folder = Some(path);
                    });
                } else {
                    set(cx, |s| {
                        s.new_tab = value;
                        s.new_tab_folder = None;
                    });
                }
            },
            None,
            p.ui,
        ),
    )
}

/// What closing the last tab does (#253, #255). `home`: there is a Home.
fn opens_home(home: bool, name: Cow<'static, str>) -> Cow<'static, str> {
    if home {
        name
    } else {
        t!("settings.start_home")
    }
}

pub(super) fn last_tab_options(home: bool) -> [(LastTabAction, Cow<'static, str>); 2] {
    [
        (LastTabAction::CloseWindow, t!("settings.last_tab_close")),
        (
            LastTabAction::Home,
            opens_home(home, t!("settings.last_tab_home")),
        ),
    ]
}

pub(super) fn last_tab(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Close,
        t!("settings.last_tab"),
        None,
        choice(
            "last-tab",
            &last_tab_options(p.s.home_on()),
            p.s.last_tab,
            |st, v| st.last_tab = v,
            p.ui,
        ),
    )
}

/// Also on the right-click menu of the collapsed sidebar; off by default.
pub(super) fn sidebar_peek(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Sidebar,
        t!("settings.sidebar_peek"),
        None,
        switch("sidebar-peek", p.s.sidebar_peek, |st| {
            st.sidebar_peek = !st.sidebar_peek;
        }),
    )
}

pub(super) fn sidebar_follow(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Subfolders,
        t!("settings.sidebar_follow"),
        None,
        switch("sidebar-follow", p.s.sidebar_follow, |st| {
            st.sidebar_follow = !st.sidebar_follow;
        }),
    )
}

/// Home itself, on or off: the same as hiding it from the sidebar's menu. Under it on the card, a
/// switch for each part it shows (#1551). The recent files (#710 #1021) are one of them; Windows'
/// own "show recently used files" still turns that list off for every program.
pub(super) fn home_shown(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::KfHome,
        t!("home.title"),
        None,
        switch("home-shown", p.s.home_on(), |st| {
            let on = st.home_on();
            st.set_hidden(SidebarSection::Home, on);
        }),
    )
}

/// One part's switch under [`home_shown`]: dimmed while Home is off, which switching the last part
/// off does too. Switching on a part the sidebar hides shows it there again
/// (`Settings::set_home_shows`).
fn home_part(
    part: HomePart,
    id: &'static str,
    title: Cow<'static, str>,
    p: &Page<'_>,
) -> AnyElement {
    let row = sub_row(
        title,
        switch(id, p.s.home_shows(part), move |st| {
            let shown = st.home_shows(part);
            st.set_home_shows(part, !shown);
        }),
    );
    needs(p.s.home_on(), row)
}

pub(super) fn home_favorites(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    home_part(
        HomePart::Favorites,
        "home-favorites",
        t!("sidebar.favorites"),
        p,
    )
}

pub(super) fn home_drives(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    home_part(HomePart::Drives, "home-drives", t!("home.drives"), p)
}

pub(super) fn home_network(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    home_part(HomePart::Network, "home-network", t!("home.network"), p)
}

/// The id is the one the row had as a card of its own: it is the same stored setting.
pub(super) fn home_recent_files(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    home_part(HomePart::Recent, "home-recent-files", t!("home.recent"), p)
}

/// The Recycle Bin at the end of the favorites; its page's pin button and the sidebar's menus
/// change it too (#308).
pub(super) fn recycle_pinned(p: &Page<'_>, _: &mut Context<SettingsPanel>) -> AnyElement {
    card(
        Icon::Trash,
        t!("settings.recycle_pinned"),
        None,
        switch("recycle-pinned", p.s.recycle_pinned, |st| {
            st.recycle_pinned = !st.recycle_pinned;
        }),
    )
}
