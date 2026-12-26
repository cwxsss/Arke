//! Persistence and small mutations for sidebar favorite groups.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Settings;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct FavoriteGroup {
    pub(crate) name: String,
    pub(crate) collapsed: bool,
    pub(crate) items: Vec<PathBuf>,
}

impl Settings {
    /// Removes stale and duplicate paths while preserving the order in `pinned`.
    pub(crate) fn tidy_favorite_groups(&mut self) {
        let pinned: HashSet<&Path> = self.pinned.iter().map(PathBuf::as_path).collect();
        let mut seen = HashSet::new();
        for group in &mut self.favorite_groups {
            group
                .items
                .retain(|path| pinned.contains(path.as_path()) && seen.insert(path.clone()));
        }
        self.favorite_groups.retain(|group| !group.items.is_empty());
        for group in &mut self.favorite_groups {
            group.items.sort_by_key(|path| {
                self.pinned
                    .iter()
                    .position(|pinned| pinned == path)
                    .unwrap_or(usize::MAX)
            });
        }
    }

    pub(crate) fn favorite_group_name(&self, path: &Path) -> Option<&str> {
        self.favorite_groups
            .iter()
            .find(|group| group.items.iter().any(|item| item == path))
            .map(|group| group.name.as_str())
    }

    #[cfg(test)]
    pub(crate) fn add_favorite_group(&mut self, path: &Path) -> Option<String> {
        self.add_favorite_group_with_name("Group", path, &[])
    }

    /// Creates a named group and moves a tile or list favorite into it.
    pub(crate) fn add_favorite_group_with_name(
        &mut self,
        requested: &str,
        path: &Path,
        places: &[crate::shell::Place],
    ) -> Option<String> {
        if !self.pinned.iter().any(|item| item == path) {
            let mut tiles = self.tiles(places);
            let Some(at) = tiles.iter().position(|item| item == path) else {
                return None;
            };
            tiles.remove(at);
            self.favorites = Some(tiles);
            self.pinned.push(path.to_path_buf());
        }
        self.move_favorite_to_group(path, None);
        let base = if requested.trim().is_empty() {
            "Group"
        } else {
            requested
        };
        let mut name = base.trim().to_owned();
        let mut number = 2;
        while self
            .favorite_groups
            .iter()
            .any(|group| group.name.eq_ignore_ascii_case(&name))
        {
            name = format!("{base} {number}");
            number += 1;
        }
        self.favorite_groups.push(FavoriteGroup {
            name: name.clone(),
            collapsed: false,
            items: vec![path.to_path_buf()],
        });
        Some(name)
    }

    pub(crate) fn move_favorite_to_group(&mut self, path: &Path, group: Option<&str>) {
        self.favorite_groups
            .iter_mut()
            .for_each(|group| group.items.retain(|item| item != path));
        if let Some(name) = group
            && let Some(target) = self
                .favorite_groups
                .iter_mut()
                .find(|candidate| candidate.name == name)
        {
            target.items.push(path.to_path_buf());
        }
        self.tidy_favorite_groups();
    }

    pub(crate) fn move_favorite_to_group_with_places(
        &mut self,
        path: &Path,
        group: Option<&str>,
        places: &[crate::shell::Place],
    ) {
        if !self.pinned.iter().any(|item| item == path) {
            let mut tiles = self.tiles(places);
            if let Some(at) = tiles.iter().position(|item| item == path) {
                tiles.remove(at);
                self.favorites = Some(tiles);
                self.pinned.push(path.to_path_buf());
            }
        }
        self.move_favorite_to_group(path, group);
    }

    pub(crate) fn remove_favorite_group(&mut self, name: &str) {
        self.favorite_groups.retain(|group| group.name != name);
        self.tidy_favorite_groups();
    }

    pub(crate) fn toggle_favorite_group(&mut self, name: &str) {
        if let Some(group) = self
            .favorite_groups
            .iter_mut()
            .find(|group| group.name == name)
        {
            group.collapsed = !group.collapsed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_favorite_can_change_groups_and_be_unfolded_after_restart() {
        let a = PathBuf::from(r"C:\a");
        let b = PathBuf::from(r"C:\b");
        let mut st = Settings {
            favorites: Some(vec![a.clone()]),
            pinned: vec![b.clone()],
            ..Settings::default()
        };
        let old = st.add_favorite_group_with_name("组", &a, &[]).unwrap();
        assert_eq!(st.tiles(&[]), Vec::<PathBuf>::new());
        let new = st.add_favorite_group_with_name("组", &b, &[]).unwrap();
        assert_ne!(old, new);
        st.move_favorite_to_group(&a, Some(&new));
        assert_eq!(st.favorite_groups.len(), 1);
        st.toggle_favorite_group(&new);
        let mut st = super::super::decode(&serde_json::to_vec(&st).unwrap()).unwrap();
        assert!(st.favorite_groups[0].collapsed);
        assert_eq!(st.favorite_groups[0].items, [b.clone(), a.clone()]);
        st.toggle_favorite_group(&new);
        assert!(!st.favorite_groups[0].collapsed);
        st.remove_favorite_group(&new);
        assert!(st.favorite_groups.is_empty());
        assert_eq!(st.pinned, [b, a]);
    }
}
