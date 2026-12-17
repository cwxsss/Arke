//! Paper folders.  A paper folder is a persisted list of references to files and folders.
//!
//! The library deliberately stores paths, never file contents.  This keeps the feature cheap,
//! makes one file usable from several paper folders, and means removing an entry cannot remove
//! the original file.

use crate::folder_views::folder_key as key;
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui::{App, AppContext, Context, Entity, Global};
use serde::{Deserialize, Serialize};

const FILE_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PaperItem {
    pub(crate) path: PathBuf,
    #[serde(default)]
    pub(crate) is_dir: bool,
    #[serde(default)]
    pub(crate) note: String,
    #[serde(skip)]
    pub(crate) missing: bool,
    #[serde(skip)]
    pub(crate) offline: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct PaperFolder {
    pub(crate) id: u64,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) children: Vec<u64>,
    #[serde(default)]
    pub(crate) items: Vec<PaperItem>,
    #[serde(default)]
    pub(crate) locked: bool,
    #[serde(default)]
    pub(crate) sort: String,
    #[serde(default)]
    pub(crate) descending: bool,
    #[serde(default)]
    pub(crate) columns: Vec<String>,
    #[serde(default)]
    pub(crate) widths: Vec<f32>,
    #[serde(default)]
    pub(crate) grid: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Library {
    #[serde(default)]
    pub(crate) folders: Vec<PaperFolder>,
    #[serde(default)]
    pub(crate) roots: Vec<u64>,
    #[serde(default)]
    pub(crate) recent: Option<u64>,
    #[serde(skip)]
    next_id: u64,
}

impl Library {
    fn repair_ids(&mut self) {
        let mut seen = HashSet::new();
        let mut next = 1;
        for folder in &mut self.folders {
            if folder.id == 0 || !seen.insert(folder.id) {
                while seen.contains(&next) {
                    next += 1;
                }
                folder.id = next;
                seen.insert(next);
            }
            next = next.max(folder.id.saturating_add(1));
        }
        self.next_id = next;
        let valid: HashSet<u64> = self.folders.iter().map(|f| f.id).collect();
        self.roots.retain(|id| valid.contains(id));
        let mut root_seen = HashSet::new();
        self.roots.retain(|id| root_seen.insert(*id));
        for f in &mut self.folders {
            f.children.retain(|id| valid.contains(id) && *id != f.id);
        }
        // Remove duplicate edges and malformed cycles while preserving valid multi-parent links.
        for f in &mut self.folders {
            let mut seen = HashSet::new();
            f.children.retain(|id| seen.insert(*id));
        }
        fn clean(
            lib: &mut Library,
            node: u64,
            visiting: &mut HashSet<u64>,
            done: &mut HashSet<u64>,
        ) {
            if !visiting.insert(node) {
                return;
            }
            let children = lib
                .get(node)
                .map(|f| f.children.clone())
                .unwrap_or_default();
            for child in children {
                if visiting.contains(&child) {
                    if let Some(f) = lib.get_mut(node) {
                        f.children.retain(|x| *x != child);
                    }
                } else if !done.contains(&child) {
                    clean(lib, child, visiting, done);
                }
            }
            visiting.remove(&node);
            done.insert(node);
        }
        let ids: Vec<u64> = self.folders.iter().map(|f| f.id).collect();
        let mut visiting = HashSet::new();
        let mut done = HashSet::new();
        for id in ids {
            clean(self, id, &mut visiting, &mut done);
        }
        let referenced: HashSet<u64> = self
            .folders
            .iter()
            .flat_map(|f| f.children.iter().copied())
            .collect();
        // A Ctrl-drag keeps the top-level link even when there are also parents.
        for id in valid {
            if !referenced.contains(&id) && !self.roots.contains(&id) {
                self.roots.push(id);
            }
        }
    }

    pub(crate) fn get(&self, id: u64) -> Option<&PaperFolder> {
        self.folders.iter().find(|f| f.id == id)
    }
    pub(crate) fn get_mut(&mut self, id: u64) -> Option<&mut PaperFolder> {
        self.folders.iter_mut().find(|f| f.id == id)
    }

    pub(crate) fn create(&mut self, parent: Option<u64>) -> u64 {
        self.next_id = self.next_id.max(1);
        let id = self.next_id;
        self.next_id += 1;
        let name = arke_core::path::unique_name(&rust_i18n::t!("paper.new"), |candidate| {
            self.folders
                .iter()
                .any(|f| f.name.to_lowercase() == candidate)
        });
        self.folders.push(PaperFolder {
            id,
            name,
            children: vec![],
            items: vec![],
            locked: false,
            sort: "manual".into(),
            descending: false,
            columns: vec!["name".into(), "location".into(), "note".into()],
            widths: vec![],
            grid: false,
        });
        if let Some(p) = parent.and_then(|p| self.get_mut(p)) {
            p.children.push(id);
        } else {
            self.roots.push(id);
        }
        self.recent = Some(id);
        id
    }

    pub(crate) fn rename(&mut self, id: u64, name: String) {
        if let Some(f) = self.get_mut(id) {
            f.name = name;
        }
    }

    pub(crate) fn add(&mut self, id: u64, paths: Vec<(PathBuf, bool)>) -> usize {
        let Some(folder) = self.get_mut(id) else {
            return 0;
        };
        let mut seen: HashSet<String> = folder.items.iter().map(|i| key(&i.path)).collect();
        let mut n = 0;
        for (path, is_dir) in paths {
            if path.is_absolute() && !arke_core::remote::is_remote(&path) && seen.insert(key(&path))
            {
                folder.items.push(PaperItem {
                    path,
                    is_dir,
                    note: String::new(),
                    missing: false,
                    offline: false,
                });
                n += 1;
            }
        }
        self.recent = Some(id);
        n
    }

    pub(crate) fn remove(&mut self, id: u64, paths: &[PathBuf]) -> usize {
        let Some(folder) = self.get_mut(id) else {
            return 0;
        };
        let set: HashSet<String> = paths.iter().map(|p| key(p)).collect();
        let before = folder.items.len();
        folder.items.retain(|i| !set.contains(&key(&i.path)));
        before - folder.items.len()
    }

    pub(crate) fn move_to(&mut self, id: u64, paths: &[PathBuf], index: usize) {
        let Some(folder) = self.get_mut(id) else {
            return;
        };
        let set: HashSet<String> = paths.iter().map(|p| key(p)).collect();
        let mut moving = Vec::new();
        folder.items.retain(|i| {
            if set.contains(&key(&i.path)) {
                moving.push(i.clone());
                false
            } else {
                true
            }
        });
        let at = index.min(folder.items.len());
        folder.items.splice(at..at, moving);
    }

    pub(crate) fn relocate(&mut self, id: u64, old: &Path, new: PathBuf) {
        let Some(folder) = self.get_mut(id) else {
            return;
        };
        let Some(ix) = folder.items.iter().position(|i| key(&i.path) == key(old)) else {
            return;
        };
        if folder
            .items
            .iter()
            .enumerate()
            .any(|(j, i)| j != ix && key(&i.path) == key(&new))
        {
            // An existing destination may have its own note. Keep both references intact.
            return;
        }
        if let Some(i) = folder.items.get_mut(ix) {
            i.path = new;
            i.missing = false;
            i.offline = false;
        }
    }

    fn follow_changes(&mut self, changes: &[(&Path, &Path)]) -> bool {
        let mut changed = false;
        for folder in &mut self.folders {
            let mut touched = false;
            for item in &mut folder.items {
                if let Some(path) = changes
                    .iter()
                    .find_map(|(from, to)| crate::explorer::rebased_path(&item.path, from, to))
                {
                    item.path = path;
                    item.missing = false;
                    item.offline = false;
                    touched = true;
                }
            }
            if touched {
                let mut seen = HashSet::new();
                folder.items.retain(|i| seen.insert(key(&i.path)));
                changed = true;
            }
        }
        changed
    }

    /// An external application receives the actual paths in manual order, once each.
    pub(crate) fn drag_paths(&self, id: u64) -> Vec<PathBuf> {
        let mut folders = HashSet::new();
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        let mut stack = vec![id];
        while let Some(next) = stack.pop() {
            if !folders.insert(next) {
                continue;
            }
            let Some(f) = self.get(next) else { continue };
            for item in &f.items {
                if !item.missing && !item.offline && seen.insert(key(&item.path)) {
                    paths.push(item.path.clone());
                }
            }
            stack.extend(f.children.iter().rev().copied());
        }
        paths
    }

    pub(crate) fn path_list(&self, id: u64) -> String {
        let mut out = String::new();
        fn append(lib: &Library, id: u64, depth: usize, out: &mut String, seen: &mut HashSet<u64>) {
            if !seen.insert(id) {
                return;
            }
            let Some(f) = lib.get(id) else {
                return;
            };
            for i in &f.items {
                out.push_str(&"  ".repeat(depth));
                out.push_str(&i.path.to_string_lossy());
                out.push('\t');
                out.push_str(&i.note);
                out.push('\n');
            }
            for &child in &f.children {
                append(lib, child, depth + 1, out, seen);
            }
        }
        append(self, id, 0, &mut out, &mut HashSet::new());
        out
    }

    fn contains_descendant(&self, root: u64, wanted: u64) -> bool {
        let Some(f) = self.get(root) else {
            return false;
        };
        f.children
            .iter()
            .any(|&c| c == wanted || self.contains_descendant(c, wanted))
    }

    /// Move a folder link. `copy` keeps the original link in place. A destination of None means
    /// the top-level paper-folder section. `before` inserts before that child, otherwise append.
    pub(crate) fn place(
        &mut self,
        id: u64,
        from: Option<u64>,
        to: Option<u64>,
        before: Option<u64>,
        copy: bool,
    ) -> bool {
        if self.get(id).is_none()
            || before == Some(id)
            || id == to.unwrap_or(0)
            || to.map(|p| self.contains_descendant(id, p)).unwrap_or(false)
        {
            return false;
        }
        if let Some(parent) = to {
            if self.get(parent).is_none() {
                return false;
            }
        }
        if !copy {
            self.detach(from, id);
        }
        let list = match to {
            Some(p) => self.get_mut(p).map(|f| &mut f.children),
            None => Some(&mut self.roots),
        };
        let Some(list) = list else { return false };
        if list.contains(&id) {
            return !copy;
        }
        if let Some(b) = before.and_then(|b| list.iter().position(|x| *x == b)) {
            list.insert(b, id);
        } else if !list.contains(&id) {
            list.push(id);
        }
        true
    }

    pub(crate) fn unlink(&mut self, parent: Option<u64>, id: u64) {
        self.detach(parent, id);
        if self.parent_of(id).is_none() && !self.roots.contains(&id) {
            self.roots.push(id);
        }
    }

    fn detach(&mut self, parent: Option<u64>, id: u64) {
        let list = match parent {
            Some(p) => self.get_mut(p).map(|f| &mut f.children),
            None => Some(&mut self.roots),
        };
        if let Some(list) = list {
            list.retain(|x| *x != id);
        }
    }

    fn parent_of(&self, id: u64) -> Option<u64> {
        self.folders
            .iter()
            .find(|f| f.children.contains(&id))
            .map(|f| f.id)
    }

    /// Prefer the clicked link. Rebuild only when a link on that path was moved or removed.
    pub(crate) fn sync_ancestors(&self, id: u64, route: &mut Vec<u64>) {
        let mut node = id;
        if route.iter().rev().all(|&parent| {
            let linked = self.get(parent).is_some_and(|p| p.children.contains(&node));
            node = parent;
            linked
        }) && self.roots.contains(&node)
        {
            return;
        }
        route.clear();
        node = id;
        while !self.roots.contains(&node) {
            let Some(parent) = self.parent_of(node) else {
                break;
            };
            if parent == id || route.contains(&parent) {
                break;
            }
            route.push(parent);
            node = parent;
        }
        route.reverse();
    }

    pub(crate) fn delete(&mut self, id: u64) {
        if self.get(id).is_none() {
            return;
        }
        self.roots.retain(|x| *x != id);
        for f in &mut self.folders {
            f.children.retain(|x| *x != id);
        }
        let children = self.get(id).map(|f| f.children.clone()).unwrap_or_default();
        self.folders.retain(|f| f.id != id);
        for child in children {
            if self.parent_of(child).is_none() && !self.roots.contains(&child) {
                self.roots.push(child);
            }
        }
        if self.recent == Some(id) {
            self.recent = None;
        }
    }

    /// Exports a paper folder and all nested paper folders below a newly-created directory.
    /// Names are sanitized and collisions receive a numeric suffix. Missing entries, symlinks,
    /// and attempts to export into one of the source directories are reported to the caller.
    pub(crate) fn export(&self, id: u64, target: &Path) -> std::io::Result<PathBuf> {
        let folder = self.get(id).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "paper folder not found")
        })?;
        // Validate child sources before creating anything in the selected destination.
        let target_canon = std::fs::canonicalize(target)?;
        let mut pending = vec![id];
        let mut checked = HashSet::new();
        while let Some(next) = pending.pop() {
            if !checked.insert(next) {
                continue;
            }
            let f = self.get(next).ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "paper folder missing")
            })?;
            pending.extend(f.children.iter().copied());
            for item in &f.items {
                export_metadata(&item.path, &target_canon)?;
            }
        }
        let root_name = safe_name(&folder.name);
        let root = unique_path(target, &root_name);
        std::fs::create_dir(&root)?;
        let mut visiting = HashSet::new();
        self.export_folder(id, &root, &target_canon, &mut visiting)?;
        Ok(root)
    }

    fn export_folder(
        &self,
        id: u64,
        out: &Path,
        target: &Path,
        visiting: &mut HashSet<u64>,
    ) -> std::io::Result<()> {
        if !visiting.insert(id) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "paper folder cycle",
            ));
        }
        let folder = self.get(id).ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "paper folder missing")
        })?;
        let mut names = HashSet::new();
        for item in &folder.items {
            let meta = export_metadata(&item.path, target)?;
            let base = safe_name(
                item.path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("item"),
            );
            let name = unique_name(&mut names, &base);
            let dest = out.join(&name);
            if meta.is_dir() {
                copy_tree(&item.path, &dest)?;
            } else {
                std::fs::copy(&item.path, &dest)?;
            }
        }
        for &child in &folder.children {
            let child_folder = self.get(child).ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::NotFound, "paper child missing")
            })?;
            let base = safe_name(&child_folder.name);
            let name = unique_name(&mut names, &base);
            let child_out = out.join(name);
            std::fs::create_dir(&child_out)?;
            self.export_folder(child, &child_out, target, visiting)?;
        }
        visiting.remove(&id);
        Ok(())
    }
}

fn export_metadata(path: &Path, target: &Path) -> std::io::Result<std::fs::Metadata> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    if is_link(&meta) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("symlink is not exportable: {}", path.display()),
        ));
    }
    if meta.is_dir() && arke_core::path::is_within(target, &std::fs::canonicalize(path)?) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "cannot export into a source directory",
        ));
    }
    Ok(meta)
}

fn safe_name(name: &str) -> String {
    let filtered: String = name
        .chars()
        .map(|c| {
            if r#"<>:"/\|?*"#.contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = filtered.trim_matches(['.', ' ']);
    if arke_core::path::validate_file_name(trimmed).is_err() {
        "Paper Folder".into()
    } else {
        trimmed.to_string()
    }
}
fn unique_path(parent: &Path, base: &str) -> PathBuf {
    let mut p = parent.join(base);
    let mut n = 2;
    while p.exists() {
        p = parent.join(format!("{base} ({n})"));
        n += 1;
    }
    p
}
fn unique_name(names: &mut HashSet<String>, base: &str) -> String {
    if names.insert(base.to_lowercase()) {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let candidate = if let Some((stem, ext)) = base.rsplit_once('.') {
            format!("{stem} ({n}).{ext}")
        } else {
            format!("{base} ({n})")
        };
        if names.insert(candidate.to_lowercase()) {
            return candidate;
        }
        n += 1;
    }
}
fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        // Includes directory junctions, which can lead right back into the output.
        if meta.file_attributes() & 0x400 != 0 && meta.is_dir() {
            return true;
        }
    }
    meta.file_type().is_symlink()
}
fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let meta = std::fs::symlink_metadata(entry.path())?;
        if is_link(&meta) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "symlink is not exportable",
            ));
        }
        let dest = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_tree(&entry.path(), &dest)?;
        } else {
            std::fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    version: u32,
    library: Library,
}

pub(crate) struct PaperStore {
    pub(crate) library: Library,
    path: Option<PathBuf>,
    undo: Vec<Library>,
    check_generation: u64,
    writer: Option<flume::Sender<Library>>,
    stopped: Option<flume::Receiver<()>>,
}
struct GlobalPapers(Entity<PaperStore>);
impl Global for GlobalPapers {}

impl PaperStore {
    pub(crate) fn init(path: Option<PathBuf>, cx: &mut App) -> Entity<Self> {
        let loaded = path.as_deref().map(|p| {
            let bytes = std::fs::read(p)?;
            let stored: Stored = serde_json::from_slice(&bytes)?;
            if stored.version != FILE_VERSION {
                return Err(std::io::Error::other("unsupported paper folder version"));
            }
            Ok(stored.library)
        });
        let (mut library, path) = match loaded {
            Some(Ok(lib)) => (lib, path),
            Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => {
                log::error!("Could not load paper folders, preserving the original: {e}");
                (Library::default(), None)
            }
            _ => (Library::default(), path),
        };
        library.repair_ids();
        let store = cx.new(|_| Self {
            library,
            path,
            undo: Vec::new(),
            check_generation: 0,
            stopped: None,
            writer: None,
        });
        cx.set_global(GlobalPapers(store.clone()));
        store
    }
    pub(crate) fn global(cx: &mut App) -> Entity<Self> {
        cx.try_global::<GlobalPapers>()
            .map(|g| g.0.clone())
            .unwrap_or_else(|| Self::init(None, cx))
    }
    pub(crate) fn default_path() -> Option<PathBuf> {
        crate::paths::roaming_file("papers.json")
    }
    pub(crate) fn global_ref(cx: &App) -> Option<&Self> {
        cx.try_global::<GlobalPapers>().map(|g| g.0.read(cx))
    }

    pub(crate) fn edit<R>(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Library) -> R,
    ) -> R {
        let before = self.library.clone();
        let result = f(&mut self.library);
        if self.library != before {
            if self.undo.len() >= 32 {
                self.undo.remove(0);
            }
            self.undo.push(before);
            self.save();
            cx.notify();
        }
        result
    }
    pub(crate) fn undo(&mut self, cx: &mut Context<Self>) {
        if let Some(previous) = self.undo.pop() {
            let next = self.library.next_id;
            self.library = previous;
            self.library.next_id = self.library.next_id.max(next);
            self.save();
            cx.notify();
        }
    }
    pub(crate) fn opened(&mut self, id: u64, cx: &mut Context<Self>) {
        // Opening a list changes Alt+A's destination without adding a step to Undo.
        if self.library.recent != Some(id) {
            self.library.recent = Some(id);
            self.save();
        }
        self.refresh(cx);
    }
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        let paths: HashSet<_> = self
            .library
            .folders
            .iter()
            .flat_map(|f| f.items.iter().map(|i| i.path.clone()))
            .collect();
        self.check_generation += 1;
        if paths.is_empty() {
            return;
        }
        let generation = self.check_generation;
        let job = cx.background_executor().spawn(async move {
            paths
                .into_iter()
                .map(|p| {
                    let result = std::fs::metadata(&p).map(|m| m.is_dir()).map_err(|e| {
                        // A missing drive/share, or a permissions error, is not a missing file.
                        let root = p.ancestors().last();
                        e.kind() != std::io::ErrorKind::NotFound || root.is_none_or(|r| !r.is_dir())
                    });
                    (p, result)
                })
                .collect::<HashMap<_, _>>()
        });
        cx.spawn(async move |weak, cx| {
            let states = job.await;
            let _ = weak.update(cx, |store, cx| {
                if generation != store.check_generation {
                    return;
                }
                for i in store.library.folders.iter_mut().flat_map(|f| &mut f.items) {
                    match states.get(&i.path) {
                        Some(Ok(dir)) => {
                            i.is_dir = *dir;
                            i.missing = false;
                            i.offline = false;
                        }
                        Some(Err(offline)) => {
                            i.missing = !*offline;
                            i.offline = *offline;
                        }
                        None => {}
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn follow_changes(&mut self, changes: &[(&Path, &Path)], cx: &mut Context<Self>) {
        if changes.is_empty() {
            return;
        }
        for snapshot in &mut self.undo {
            snapshot.follow_changes(changes);
        }
        if self.library.follow_changes(changes) {
            self.save();
            cx.notify();
        }
    }

    fn save(&mut self) {
        let Some(path) = self.path.clone() else {
            return;
        };
        if self.writer.is_none() {
            let (tx, rx) = flume::unbounded::<Library>();
            let (stopped, wait) = flume::bounded(1);
            crate::explorer::spawn_thread("paper-save", move || {
                while let Ok(mut library) = rx.recv() {
                    while let Ok(newer) = rx.try_recv() {
                        library = newer;
                    }
                    let file = Stored {
                        version: FILE_VERSION,
                        library,
                    };
                    let write = || -> std::io::Result<()> {
                        let bytes = serde_json::to_vec_pretty(&file)?;
                        if let Some(parent) = path.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        arke_core::fs::replace_file(&path, &path.with_extension("json.tmp"), bytes)
                    };
                    if let Err(e) = write() {
                        log::error!("Could not save paper folders: {e}");
                    }
                }
                let _ = stopped.send(());
            });
            self.writer = Some(tx);
            self.stopped = Some(wait);
        }
        if let Some(writer) = &self.writer {
            let _ = writer.send(self.library.clone());
        }
    }

    pub(crate) fn flush(cx: &mut App) {
        if let Some(g) = cx.try_global::<GlobalPapers>() {
            g.0.clone().update(cx, |s, _| {
                s.writer.take();
                if let Some(wait) = s.stopped.take() {
                    let _ = wait.recv_timeout(std::time::Duration::from_secs(2));
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deduplicates_and_orders() {
        let mut l = Library::default();
        let id = l.create(None);
        assert_eq!(
            l.add(
                id,
                vec![
                    (PathBuf::from(r"C:\a"), false),
                    (PathBuf::from(r"c:\A"), false)
                ]
            ),
            1
        );
        l.move_to(id, &[PathBuf::from(r"C:\a")], 0);
        assert_eq!(l.get(id).unwrap().items.len(), 1);
    }
    #[test]
    fn cannot_cycle() {
        let mut l = Library::default();
        let a = l.create(None);
        let b = l.create(Some(a));
        assert!(!l.place(a, Some(0), Some(b), None, false));
    }
    #[test]
    fn deleting_parent_keeps_shared_child_and_re_roots_orphan() {
        let mut l = Library::default();
        let a = l.create(None);
        let b = l.create(None);
        let child = l.create(Some(a));
        assert!(l.place(child, None, Some(b), None, true));
        l.delete(a);
        assert!(l.get(child).is_some());
        assert!(l.get(b).unwrap().children.contains(&child));
    }
    #[test]
    fn rename_follows_file_below_directory() {
        let mut l = Library::default();
        let id = l.create(None);
        l.add(id, vec![(PathBuf::from(r"C:\old\child.txt"), false)]);
        l.follow_changes(&[(Path::new(r"C:\old"), Path::new(r"C:\new"))]);
        assert_eq!(
            l.get(id).unwrap().items[0].path,
            PathBuf::from(r"C:\new\child.txt")
        );
    }
}
