//! User-defined coloured labels for files and folders.
//!
//! The assignments are stored by absolute path so they can be shown without touching the file
//! system while a folder is being drawn. A small, stable built-in palette gives a useful starting
//! point and can be renamed or recoloured by the settings UI.

use std::path::{Path, PathBuf};

use rust_i18n::t;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TagDefinition {
    pub(crate) id: String,
    pub(crate) name: String,
    /// RGB colour, stored as six hexadecimal digits without an alpha channel.
    pub(crate) color: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PathTags {
    pub(crate) path: PathBuf,
    pub(crate) tags: Vec<String>,
}

impl TagDefinition {
    pub(crate) fn builtin() -> Vec<Self> {
        [
            ("red", "sidebar.tag_red", 0xc25e62),
            ("orange", "sidebar.tag_orange", 0xc07d44),
            ("yellow", "sidebar.tag_yellow", 0xad9440),
            ("green", "sidebar.tag_green", 0x4f8f60),
            ("blue", "sidebar.tag_blue", 0x5079b5),
            ("purple", "sidebar.tag_purple", 0x7c69a8),
            ("gray", "sidebar.tag_gray", 0x75788a),
        ]
        .into_iter()
        .map(|(id, name, color)| Self {
            id: id.into(),
            name: t!(name).into_owned(),
            color,
        })
        .collect()
    }
}

pub(crate) fn paths_with_tag<'a>(
    assignments: &'a [PathTags],
    tag: &str,
) -> impl Iterator<Item = &'a PathBuf> {
    assignments.iter().filter_map(move |assignment| {
        assignment
            .tags
            .iter()
            .any(|id| id == tag)
            .then_some(&assignment.path)
    })
}

pub(crate) fn tags_for<'a>(
    definitions: &'a [TagDefinition],
    assignments: &'a [PathTags],
    path: &Path,
) -> Vec<&'a TagDefinition> {
    let Some(ids) = assignments.iter().find(|a| a.path == path).map(|a| &a.tags) else {
        return Vec::new();
    };
    ids.iter()
        .filter_map(|id| definitions.iter().find(|tag| tag.id == *id))
        .collect()
}

/// Adds a label to `path`, preserving the user's order and avoiding duplicate assignments.
pub(crate) fn add_to_path(assignments: &mut Vec<PathTags>, path: &Path, tag: &str) {
    if let Some(assignment) = assignments.iter_mut().find(|a| a.path == path) {
        if !assignment.tags.iter().any(|id| id == tag) {
            assignment.tags.push(tag.to_owned());
        }
    } else {
        assignments.push(PathTags {
            path: path.to_path_buf(),
            tags: vec![tag.to_owned()],
        });
    }
}

/// Removes one label and drops an empty path assignment so settings stay compact.
pub(crate) fn remove_from_path(assignments: &mut Vec<PathTags>, path: &Path, tag: &str) {
    if let Some(assignment) = assignments.iter_mut().find(|a| a.path == path) {
        assignment.tags.retain(|id| id != tag);
    }
    assignments.retain(|assignment| !assignment.tags.is_empty());
}

pub(crate) fn rename_tag(definitions: &mut [TagDefinition], id: &str, name: String) {
    if let Some(tag) = definitions.iter_mut().find(|tag| tag.id == id) {
        let name = name.trim();
        if !name.is_empty() {
            tag.name = name.to_owned();
        }
    }
}

pub(crate) fn set_tag_color(definitions: &mut [TagDefinition], id: &str, color: u32) {
    if let Some(tag) = definitions.iter_mut().find(|tag| tag.id == id) {
        tag.color = color & 0x00ff_ffff;
    }
}

pub(crate) fn remove_tag(
    definitions: &mut Vec<TagDefinition>,
    assignments: &mut Vec<PathTags>,
    id: &str,
) {
    definitions.retain(|tag| tag.id != id);
    assignments
        .iter_mut()
        .for_each(|assignment| assignment.tags.retain(|tag| tag != id));
    assignments.retain(|assignment| !assignment.tags.is_empty());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_palette_is_stable_and_paths_round_trip() {
        let definitions = TagDefinition::builtin();
        assert_eq!(definitions.len(), 7);
        assert_eq!(definitions[0].id, "red");
        let assignments = vec![PathTags {
            path: PathBuf::from(r"C:\report.docx"),
            tags: vec!["red".into(), "blue".into()],
        }];
        let found = tags_for(&definitions, &assignments, Path::new(r"C:\report.docx"));
        assert_eq!(
            found.iter().map(|tag| tag.id.as_str()).collect::<Vec<_>>(),
            ["red", "blue"]
        );
        assert_eq!(paths_with_tag(&assignments, "blue").count(), 1);
        let json = serde_json::to_string(&assignments).unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<PathTags>>(&json).unwrap(),
            assignments
        );
    }

    #[test]
    fn path_assignment_is_idempotent_and_removes_empty_rows() {
        let path = Path::new(r"C:\notes");
        let mut assignments = Vec::new();
        add_to_path(&mut assignments, path, "green");
        add_to_path(&mut assignments, path, "green");
        add_to_path(&mut assignments, path, "red");
        assert_eq!(assignments[0].tags, ["green", "red"]);
        remove_from_path(&mut assignments, path, "green");
        assert_eq!(assignments[0].tags, ["red"]);
        remove_from_path(&mut assignments, path, "red");
        assert!(assignments.is_empty());
    }
}
