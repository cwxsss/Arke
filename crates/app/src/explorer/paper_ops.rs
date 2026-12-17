//! Adding real file-system paths to paper folders from an Explorer list.

use std::path::PathBuf;

use gpui::{Context, Window};
use rust_i18n::t;

use super::{AddToPaperFolder, Explorer};
use crate::papers::PaperStore;

impl Explorer {
    /// Items selected in the list or in search results which can be represented by a paper
    /// folder reference. Search results are a snapshot of the paths visible at this moment.
    fn paper_targets(&self) -> Vec<(PathBuf, bool)> {
        let targets = if self.search.mode {
            self.selected_hit_items()
        } else {
            self.menu_targets()
        };
        targets
            .into_iter()
            // Archive members and other virtual rows are not real paths. Absolute paths include
            // disconnected network locations too, so an item can be repaired later with Relocate.
            .filter(|(path, _)| {
                path.is_absolute() && !arke_core::remote::is_remote(path)
            })
            .collect()
    }

    /// Alt+A adds the selection to the last paper folder, creating one when this is the first use.
    pub(super) fn add_to_paper_folder(
        &mut self,
        _: &AddToPaperFolder,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let targets = self.paper_targets();
        if targets.is_empty() {
            return;
        }
        let store = PaperStore::global(cx);
        let (_id, name, added) = store.update(cx, |store, cx| {
            store.edit(cx, |library| {
                let id = library
                    .recent
                    .filter(|id| library.get(*id).is_some())
                    .unwrap_or_else(|| library.create(None));
                let added = library.add(id, targets);
                let name = library.get(id).map(|f| f.name.clone()).unwrap_or_default();
                (id, name, added)
            })
        });
        self.notice.text = Some(t!("paper.added_to", name = name, count = added).into_owned());
        cx.notify();
    }

    /// Adds an explicit selection to a paper folder chosen from the context menu.
    pub(super) fn add_paths_to_paper_folder(
        &mut self,
        id: u64,
        targets: Vec<(PathBuf, bool)>,
        cx: &mut Context<Self>,
    ) {
        let targets: Vec<_> = targets
            .into_iter()
            .filter(|(path, _)| path.is_absolute() && !arke_core::remote::is_remote(path))
            .collect();
        if targets.is_empty() {
            return;
        }
        let (name, added) = PaperStore::global(cx).update(cx, |store, cx| {
            store.edit(cx, |library| {
                if library.get(id).is_none() {
                    return (String::new(), 0);
                }
                let added = library.add(id, targets);
                let name = library.get(id).map(|f| f.name.clone()).unwrap_or_default();
                (name, added)
            })
        });
        self.notice.text = Some(if added == 0 {
            t!("paper.already_in", name = name).into_owned()
        } else {
            t!("paper.added_to", name = name, count = added).into_owned()
        });
        cx.notify();
    }

    /// Creates a new top-level paper folder from the current selection.
    pub(super) fn new_paper_folder_with_targets(
        &mut self,
        targets: Vec<(PathBuf, bool)>,
        cx: &mut Context<Self>,
    ) {
        let targets: Vec<_> = targets
            .into_iter()
            .filter(|(path, _)| path.is_absolute() && !arke_core::remote::is_remote(path))
            .collect();
        if targets.is_empty() {
            return;
        }
        let (_id, name, added) = PaperStore::global(cx).update(cx, |store, cx| {
            store.edit(cx, |library| {
                let id = library.create(None);
                let added = library.add(id, targets);
                let name = library.get(id).map(|f| f.name.clone()).unwrap_or_default();
                (id, name, added)
            })
        });
        self.notice.text = Some(t!("paper.added_to", name = name, count = added).into_owned());
        cx.notify();
    }

    /// Saves every current search hit as a paper folder, independent of the selection.
    pub(super) fn save_search_as_paper_folder(&mut self, cx: &mut Context<Self>) {
        let Some(results) = self.search.results.as_ref() else {
            return;
        };
        let targets: Vec<_> = results
            .hits
            .iter()
            .map(|hit| (results.root.join(&*hit.rel), hit.entry.is_dir_like()))
            .filter(|(path, _)| path.is_absolute() && !arke_core::remote::is_remote(path))
            .collect();
        if targets.is_empty() {
            return;
        }
        let id = PaperStore::global(cx).update(cx, |store, cx| {
            store.edit(cx, |library| {
                let id = library.create(None);
                library.add(id, targets);
                id
            })
        });
        self.notice.text = Some(t!("paper.created").into_owned());
        cx.emit(crate::explorer::ExplorerEvent::OpenPaperFolder { id });
        cx.notify();
    }
}
