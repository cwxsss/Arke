//! A paper folder is a tab page, never a filesystem location. The pane underneath
//! supplies the normal shell, file operations and preview, but never handles Delete or Paste.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, KeyDownEvent, MouseButton,
    MouseDownEvent, Pixels, SharedString, Subscription, Window, div, prelude::*, px, svg,
};
use rust_i18n::t;

use super::{Workspace, pages::Owner, sidebar::SidebarAction};
use crate::assets::Icon;
use crate::papers::{Library, PaperFolder, PaperStore};
use crate::text_input::{InputEvent, TextInput};
use crate::theme;

mod actions;
pub(crate) use actions::export_into;
mod view;

pub(super) struct PaperPage {
    pub(super) owner: Owner,
    pub(super) title: String,
    pub(super) focus: FocusHandle,
    id: u64,
    // A folder can be linked from multiple parents. Keep the route used to open this tab.
    ancestors: Vec<u64>,
    filter: Entity<TextInput>,
    _filter_events: Subscription,
    selected: HashSet<PathBuf>,
    anchor: Option<PathBuf>,
    current: Option<PathBuf>,
    editor: Option<Editor>,
    resize: Option<(usize, Pixels, f32, f32)>,
    preview: Option<PathBuf>,
    scroll: gpui::UniformListScrollHandle,
    message: Option<String>,
}

struct Editor {
    path: PathBuf,
    field: Field,
    input: Entity<TextInput>,
    _events: [Subscription; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Note,
    Position,
    Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PaperCommand {
    Add(bool),
    Paste,
    Copy,
    NewChild,
    Remove,
    RemoveMissing,
    Relocate,
    Recycle,
    Open,
    Reveal,
    Preview,
    Edit(Field),
    Up,
    Down,
    First,
    Last,
    SaveOrder,
    Lock,
    Grid,
    Column(&'static str),
    Export,
    Undo,
    Refresh,
    Unlink(u64),
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn edit<R>(cx: &mut App, f: impl FnOnce(&mut Library) -> R) -> R {
    PaperStore::global(cx).update(cx, |s, cx| s.edit(cx, f))
}

fn folder(id: u64, cx: &App) -> Option<&PaperFolder> {
    PaperStore::global_ref(cx)?.library.get(id)
}

fn manual(f: &PaperFolder) -> bool {
    !f.locked && f.sort == "manual" && !f.descending
}

/// Stable, independent of the stored order. Indices, including the # column, are
/// always into the manual list, even while filtered.
fn order(f: &PaperFolder, query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut indices: Vec<_> = f
        .items
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            q.is_empty()
                || file_name(&i.path).to_lowercase().contains(&q)
                || i.note.to_lowercase().contains(&q)
        })
        .map(|(ix, _)| ix)
        .collect();
    if f.sort != "manual" {
        indices.sort_by_cached_key(|&ix| {
            let i = &f.items[ix];
            match f.sort.as_str() {
                "note" => i.note.to_lowercase(),
                "location" => i
                    .path
                    .parent()
                    .unwrap_or(&i.path)
                    .to_string_lossy()
                    .to_lowercase(),
                _ => file_name(&i.path).to_lowercase(),
            }
        });
        if f.descending {
            indices.reverse();
        }
    }
    indices
}

impl PaperPage {
    fn paths(&self, cx: &App) -> Vec<PathBuf> {
        let Some(f) = folder(self.id, cx) else {
            return vec![];
        };
        order(f, self.filter.read(cx).text())
            .into_iter()
            .map(|ix| f.items[ix].path.clone())
            .collect()
    }
    fn selection(&self, cx: &App) -> Vec<PathBuf> {
        self.paths(cx)
            .into_iter()
            .filter(|p| self.selected.contains(p))
            .collect()
    }
    fn select(&mut self, path: PathBuf, ctrl: bool, shift: bool, cx: &App) {
        if !ctrl {
            self.selected.clear();
        }
        if let Some(paths) = shift.then(|| self.paths(cx))
            && let Some(a) = paths.iter().position(|p| Some(p) == self.anchor.as_ref())
            && let Some(b) = paths.iter().position(|p| p == &path)
        {
            self.selected
                .extend(paths[a.min(b)..=a.max(b)].iter().cloned());
        } else {
            if !self.selected.insert(path.clone()) {
                self.selected.remove(&path);
            }
            self.anchor = Some(path.clone());
        }
        self.current = if self.selected.contains(&path) {
            Some(path)
        } else {
            self.selected.iter().next().cloned()
        };
        self.message = None;
    }
}

impl Workspace {
    pub(super) fn shown_paper(&self) -> Option<&PaperPage> {
        self.pages.papers.iter().find(|p| self.shows(&p.owner))
    }
    fn paper_mut(&mut self) -> Option<&mut PaperPage> {
        let view = self.active_view().entity_id();
        self.pages.papers.iter_mut().find(|p| p.owner.view == view)
    }
    pub(crate) fn shown_paper_id(&self) -> Option<u64> {
        self.shown_paper().map(|p| p.id)
    }

    pub(super) fn paper_follow_navigation(&mut self, cx: &App) {
        let mut pages = std::mem::take(&mut self.pages.papers);
        pages.retain_mut(|page| {
            if !self.owner_alive(&page.owner, cx) {
                return false;
            }
            if let Some(store) = PaperStore::global_ref(cx) {
                store.library.sync_ancestors(page.id, &mut page.ancestors);
            }
            if let Some(f) = folder(page.id, cx) {
                page.title.clone_from(&f.name);
                if !page.selected.is_empty() {
                    let valid: HashSet<_> = f.items.iter().map(|i| &i.path).collect();
                    page.selected.retain(|p| valid.contains(p));
                    if page.current.as_ref().is_some_and(|p| !valid.contains(p)) {
                        page.current = None;
                        page.preview = None;
                    }
                }
            } else {
                // Keep the tab as an undo surface; never expose the underlying folder
                // to a second press of Delete.
                page.title = t!("paper.deleted").into_owned();
                page.selected.clear();
                page.current = None;
                page.preview = None;
            }
            true
        });
        self.pages.papers = pages;
    }

    fn open_paper_child(&mut self, child: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.shown_paper() {
            let mut route = page.ancestors.clone();
            route.push(page.id);
            self.open_paper_at(child, route, window, cx);
        }
    }

    pub(crate) fn open_paper(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.open_paper_at(id, Vec::new(), window, cx);
    }

    pub(in crate::workspace) fn open_paper_at(
        &mut self,
        id: u64,
        ancestors: Vec<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(title) = folder(id, cx).map(|f| f.name.clone()) else {
            return;
        };
        let existing = self
            .pages
            .papers
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.owner.clone());
        if !self.go_to_page(existing.as_ref(), window, cx) {
            self.open_page_tab(window, cx);
            let owner = self.owner_here(true, cx);
            let focus = cx.focus_handle();
            let filter = cx.new(|cx| TextInput::new(t!("paper.filter").into_owned(), cx));
            let events = cx.subscribe_in(&filter, window, move |ws, _, e: &InputEvent, w, cx| {
                if let Some(page) = ws.pages.papers.iter_mut().find(|p| p.id == id) {
                    if matches!(e, InputEvent::Changed) {
                        page.selected.clear();
                        page.current = None;
                        page.preview = None;
                        page.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                    } else {
                        if matches!(e, InputEvent::Cancel) {
                            page.filter.update(cx, |i, cx| i.set_text("", cx));
                        }
                        w.focus(&page.focus, cx);
                    }
                    cx.notify();
                }
            });
            self.pages.papers.push(PaperPage {
                id,
                ancestors,
                title,
                focus,
                owner,
                filter,
                _filter_events: events,
                current: None,
                anchor: None,
                editor: None,
                selected: HashSet::new(),
                resize: None,
                preview: None,
                scroll: gpui::UniformListScrollHandle::new(),
                message: None,
            });
        } else if let Some(page) = self.paper_mut() {
            page.ancestors = ancestors;
        }
        PaperStore::global(cx).update(cx, |s, cx| s.opened(id, cx));
        self.focus_active(window, cx);
        cx.notify();
    }

    fn paper_select(
        &mut self,
        path: PathBuf,
        ctrl: bool,
        shift: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = self.paper_mut() {
            w.focus(&page.focus, cx);
            page.select(path, ctrl, shift, cx);
            if page.preview.is_some() {
                self.preview_paper_item(false, cx);
            }
            cx.notify();
        }
    }

    fn open_source(&mut self, path: &Path, reveal: bool, w: &mut Window, cx: &mut Context<Self>) {
        if reveal && let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
            self.open_tab(parent.to_owned(), self.active + 1, true, w, cx);
            let name = Arc::from(name.to_string_lossy().as_ref());
            self.active_view().update(cx, |e, cx| {
                e.navigate_selecting(parent.to_owned(), arke_core::NavKind::New, Some(name), cx)
            });
        } else if self
            .shown_paper_id()
            .and_then(|id| folder(id, cx))
            .is_some_and(|f| f.items.iter().any(|i| i.path == path && i.is_dir))
        {
            self.open_folder_tab(path.to_owned(), self.active + 1, true, w, cx);
        } else {
            self.active_view()
                .update(cx, |e, cx| e.open_file(path.to_owned(), cx));
        }
    }

    fn preview_paper_item(&mut self, toggle: bool, cx: &mut Context<Self>) {
        let runner = self.active_view().clone();
        let fs = Arc::clone(&self.services.fs);
        let Some(page) = self.paper_mut() else { return };
        if toggle && page.preview.is_some() {
            page.preview = None;
            cx.notify();
            return;
        }
        page.preview = page.current.clone();
        let Some(path) = page.preview.clone() else {
            return;
        };
        let id = page.id;
        let check = path.clone();
        let (tx, rx) = flume::bounded(1);
        crate::explorer::spawn_thread("paper-preview", move || {
            let _ = tx.send(fs.stat(&check));
        });
        cx.spawn(async move |ws, cx| {
            let Ok(entry) = rx.recv_async().await else {
                return;
            };
            let _ = ws.update(cx, |ws, cx| {
                let Some(page) = ws
                    .pages
                    .papers
                    .iter_mut()
                    .find(|p| p.id == id && p.preview.as_ref() == Some(&path))
                else {
                    return;
                };
                match entry {
                    Ok(entry) => runner.update(cx, |e, cx| e.show_paper_preview(path, entry, cx)),
                    Err(err) => {
                        page.preview = None;
                        page.message = Some(err.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
