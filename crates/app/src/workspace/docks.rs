//! Per-window floating groups. Folder tabs retain the same Explorer entities while docked.
use super::{DraggedTab, Tab, TooltipBelowExt as _, Workspace, sidebar::SidebarAction};
use crate::assets::Icon;
use crate::explorer::{Added, DropPlace, Explorer, ExplorerEvent, TakesDrops as _};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, Focusable, MouseButton, MouseDownEvent, Pixels,
    Point, SharedString, Window, div, prelude::*, px, svg,
};
use rust_i18n::t;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::Instant,
};

mod board;
mod commands;
mod desktop;
mod view;
use desktop::DesktopPlace;
pub(crate) use desktop::is_host;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Layout {
    panels: Vec<Panel>,
    pub(super) closed: Vec<Board>,
    hidden: bool,
    next: u64,
}
impl Layout {
    pub(crate) fn is_empty(&self) -> bool {
        self.panels.is_empty() && self.closed.is_empty()
    }
    fn alloc(&mut self) -> u64 {
        self.next += 1;
        self.next
    }
    fn panel(&self, id: u64) -> Option<&Panel> {
        self.panels.iter().find(|d| d.id == id)
    }
    pub(super) fn checked(&self, action: &Action) -> bool {
        match *action {
            Action::Form(id, form) => self
                .panel(id)
                .is_some_and(|d| d.edge.is_none() && d.form == form),
            Action::Edge(id, edge) => self.panel(id).is_some_and(|d| d.edge == Some(edge)),
            Action::Overlay(id, mode) => self.panel(id).is_some_and(|d| d.overlay == mode),
            Action::Tools(id, edge) => self.panel(id).is_some_and(|d| d.tools == edge),
            _ => false,
        }
    }
    fn get(&mut self, id: u64) -> Option<&mut Panel> {
        self.panels.iter_mut().find(|d| d.id == id)
    }
    fn add(&mut self, board: Board) -> u64 {
        let id = self.alloc();
        let offset = (self.panels.len() % 6) as f32 * 26.;
        let title = if board.name.is_empty() {
            format!("{} {}", t!("dock.title"), id)
        } else {
            board.name.clone()
        };
        self.panels.push(Panel {
            id,
            name: title,
            x: 260. + offset,
            y: 126. + offset,
            w: 560.,
            h: 368.,
            form: Form::Pill,
            edge: None,
            desktop: None,
            open: true,
            shown: true,
            pinned: false,
            overlay: true,
            tabs: vec![Page::Board(board)],
            active: 0,
            split: None,
            tools: None,
        });
        self.hidden = false;
        id
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Edge {
    Left,
    Right,
    Bottom,
    Top,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Form {
    Float,
    Bar,
    Vertical,
    Pill,
    VerticalPill,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Panel {
    id: u64,
    name: String,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    form: Form,
    edge: Option<Edge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    desktop: Option<DesktopPlace>,
    open: bool,
    shown: bool,
    pinned: bool,
    overlay: bool,
    tabs: Vec<Page>,
    active: usize,
    split: Option<usize>,
    tools: Option<Edge>,
}
impl Panel {
    fn activate(&mut self, n: usize) {
        if n >= self.tabs.len() {
            return;
        }
        if self.split == Some(n) {
            self.split = Some(self.active);
        }
        self.active = n;
        self.open = true;
        self.shown = true;
    }
    fn take(&mut self, n: usize) -> Option<Page> {
        if n >= self.tabs.len() {
            return None;
        }
        let p = self.tabs.remove(n);
        if self.active > n {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
        self.split = self
            .split
            .filter(|&i| i != n)
            .map(|i| if i > n { i - 1 } else { i })
            .filter(|&i| i != self.active);
        Some(p)
    }
    fn add(&mut self, page: Page) {
        self.tabs.push(page);
        self.activate(self.tabs.len() - 1);
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Page {
    Board(Board),
    Folder { key: u64, paths: Vec<PathBuf> },
    Source(Source),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Source {
    Preview,
    Shelf,
    Favorites,
    Papers,
    Paper(u64),
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Board {
    pub(super) name: String,
    pins: Vec<Pin>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Pin {
    x: usize,
    y: usize,
    files: Vec<(PathBuf, bool)>,
}

#[derive(Default)]
pub(super) struct Docks {
    pub(super) layout: Layout,
    live: HashMap<u64, Tab>,
    previews: HashMap<(u64, usize), crate::explorer::DockPreview>,
    manager: bool,
    focus: Option<u64>,
    edit: Option<Edit>,
    motion: Option<Motion>,
    moved: bool,
    groups: HashMap<(u64, usize), usize>,
    hosts: HashSet<u64>,
}
struct Edit {
    id: u64,
    rename: bool,
    input: Entity<TextInput>,
    cursor: usize,
    _events: gpui::Subscription,
}
struct Motion {
    id: u64,
    outside: bool,
    start: Point<Pixels>,
    rect: [f32; 4],
    mode: DragMode,
    snap: Option<Edge>,
}
#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    Move,
    Resize,
    Tools,
}
#[derive(Clone, Default, PartialEq)]
pub(super) struct DockRow {
    pub(super) id: u64,
    pub(super) name: String,
    pub(super) open: bool,
    pub(super) visible: bool,
    pub(super) tabs: Vec<String>,
    pub(super) active: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Manager,
    New,
    Desktop,
    Toggle,
    Restore(usize),
    Open(u64),
    Hide(u64),
    Delete(u64),
    Rename(u64),
    Search(u64),
    Collapse(u64),
    Pin(u64),
    Detach(u64),
    Form(u64, Form),
    Edge(u64, Edge),
    Overlay(u64, bool),
    Tools(u64, Option<Edge>),
    Board(u64),
    Folder(u64),
    Collect(u64),
    Source(u64, Source),
    Select(u64, usize),
    Back(u64, usize),
    Close(u64, usize),
    Split(u64, usize),
    Remove(u64, usize, usize, Option<usize>),
    Ungroup(u64, usize, usize),
}
#[derive(Clone)]
pub(super) struct DockTab(pub(super) u64, pub(super) usize, pub(super) String);
#[derive(Clone)]
pub(super) struct Section(pub(super) Source, pub(super) String);
#[derive(Clone)]
struct BoardDrag(u64, usize, usize, String);
fn drag_caption(text: String) -> impl IntoElement {
    div()
        .px(theme::s_12())
        .py(theme::s_6())
        .bg(theme::overlay())
        .text_color(theme::text())
        .rounded(theme::r_8())
        .shadow(theme::elev_2())
        .child(text)
}
impl Render for DockTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        drag_caption(self.2.clone())
    }
}
impl Render for Section {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        drag_caption(self.1.clone())
    }
}
impl Render for BoardDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        drag_caption(self.3.clone())
    }
}
fn file_label(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}
impl Page {
    fn name(&self, cx: &App) -> String {
        match self {
            Self::Board(b) if !b.name.is_empty() => b.name.clone(),
            Self::Board(_) => t!("dock.board").into_owned(),
            Self::Folder { paths, .. } => paths
                .first()
                .map_or_else(|| t!("dock.folder").into_owned(), |p| file_label(p)),
            Self::Source(Source::Shelf) => t!("shelf.title").into_owned(),
            Self::Source(Source::Preview) => t!("layout.preview").into_owned(),
            Self::Source(Source::Favorites) => t!("sidebar.favorites").into_owned(),
            Self::Source(Source::Papers) => t!("paper.title").into_owned(),
            Self::Source(Source::Paper(id)) => crate::papers::PaperStore::global_ref(cx)
                .and_then(|s| s.library.get(*id))
                .map_or_else(|| t!("paper.title").into_owned(), |f| f.name.clone()),
        }
    }
}
impl Workspace {
    pub(super) fn dock_rows(&self, cx: &App) -> Vec<DockRow> {
        self.docks
            .layout
            .panels
            .iter()
            .map(|d| DockRow {
                id: d.id,
                name: d.name.clone(),
                open: d.open,
                visible: d.open && d.shown && !self.docks.layout.hidden,
                tabs: d.tabs.iter().map(|p| p.name(cx)).collect(),
                active: d.active,
            })
            .collect()
    }
    pub(super) fn restore_docks(
        &mut self,
        layout: &Layout,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut restored = layout.clone();
        let mut ids = HashSet::new();
        restored.panels.retain(|d| d.id != 0 && ids.insert(d.id));
        for d in &mut restored.panels {
            d.tabs.retain(|p| match p {
                Page::Folder { key, paths } => !paths.is_empty() && ids.insert(*key),
                _ => true,
            });
            if d.tabs.is_empty() {
                d.tabs.push(Page::Board(Board::default()));
            }
            d.active = d.active.min(d.tabs.len() - 1);
            d.split = d.split.filter(|&ix| ix < d.tabs.len() && ix != d.active);
        }
        restored.next = ids.into_iter().max().unwrap_or(0).max(restored.next);
        self.docks = Docks {
            layout: restored,
            hosts: std::mem::take(&mut self.docks.hosts),
            ..Default::default()
        };
        self.wake_docks(w, cx);
        cx.notify();
    }
    fn wake_docks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.docks.layout.hidden {
            return;
        }
        let searching = self.docks.edit.as_ref().filter(|e| !e.rename).map(|e| e.id);
        let tasks: Vec<_> = self
            .docks
            .layout
            .panels
            .iter()
            .filter(|d| d.open && d.shown)
            .flat_map(|d| {
                d.tabs.iter().enumerate().filter(move |(n, _)| {
                    *n == d.active || Some(*n) == d.split || searching == Some(d.id)
                })
            })
            .filter_map(|(_, page)| match page {
                Page::Folder { key, paths } if !self.docks.live.contains_key(key) => {
                    Some((*key, paths.clone()))
                }
                _ => None,
            })
            .collect();
        for (key, paths) in tasks {
            if let Some(first) = paths.first() {
                let mut tab = Tab::new(self.make_pane(first.clone(), None, Instant::now(), w, cx));
                if let Some(second) = paths.get(1) {
                    tab.panes
                        .push(self.make_pane(second.clone(), None, Instant::now(), w, cx));
                }
                self.docks.live.insert(key, tab);
            }
        }
    }
    pub(super) fn dock_event(
        &mut self,
        source: &Entity<Explorer>,
        event: &ExplorerEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((key, side)) = self.docks.live.iter().find_map(|(key, tab)| {
            tab.panes
                .iter()
                .position(|p| p.view == *source)
                .map(|n| (*key, n))
        }) else {
            return;
        };
        let Some((id, ix)) = self.docks.layout.panels.iter().find_map(|d| {
            d.tabs
                .iter()
                .position(|p| matches!(p,Page::Folder{key:k,..} if *k==key))
                .map(|i| (d.id, i))
        }) else {
            return;
        };
        match event {
            ExplorerEvent::Navigated { path, .. } => {
                if let Some(Page::Folder { paths, .. }) =
                    self.docks.layout.get(id).and_then(|d| d.tabs.get_mut(ix))
                    && let Some(p) = paths.get_mut(side)
                {
                    p.clone_from(path);
                }
            }
            ExplorerEvent::Activated => {
                self.docks.focus = Some(id);
                if let Some(tab) = self.docks.live.get_mut(&key) {
                    tab.active_pane = side;
                }
                if let Some(d) = self.docks.layout.get(id)
                    && d.split == Some(ix)
                {
                    self.docks.focus = Some(id);
                }
            }
            ExplorerEvent::OpenInNewTab { path, activate } => {
                self.dock_folder(id, path.clone(), *activate, w, cx)
            }
            ExplorerEvent::OpenInSplit { path } => {
                self.dock_folder(id, path.clone(), true, w, cx);
                if let Some(d) = self.docks.layout.get(id) {
                    d.split = Some(ix);
                }
            }
            ExplorerEvent::OpenPaperFolder { id } => self.open_paper(*id, w, cx),
            ExplorerEvent::FolderMenu { path, position } => {
                self.show_folder_menu(path, *position, w, cx)
            }
            ExplorerEvent::NetLogin(path) => self.remote_login(path, source, w, cx),
            _ => return,
        }
        cx.notify();
    }
}
