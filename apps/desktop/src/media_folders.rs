//! The folders of the media library with everything inside them: which
//! files and which folders each one has. Reading many folders takes a
//! while, so that happens beside the show.

use std::{
    collections::{HashMap, hash_map::Entry},
    ffi::OsStr,
    path::{Path, PathBuf},
};

/// How deep folders in folders are followed, and how many are read.
const DEEP: usize = 12;
const MANY: usize = 20_000;

/// What is directly in a folder, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Inside {
    pub files: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
}

/// Folders and what is in them.
pub(crate) type Tree = HashMap<PathBuf, Inside>;

/// The videos, pictures and sounds directly in `folder`, and its folders.
pub(crate) fn look_in(folder: &Path) -> Inside {
    let mut inside = Inside::default();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        // A link to a folder isn't followed: it can lead back to where it
        // is.
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            if !is_hidden(&entry.file_name()) {
                inside.folders.push(entry.path());
            }
        } else if crate::media_library::is_media(&entry.path()) {
            inside.files.push(entry.path());
        }
    }
    let by_name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_lowercase());
    inside.files.sort_by_key(by_name);
    inside.folders.sort_by_key(by_name);
    inside
}

/// Folders a system or a program keeps for itself.
fn is_hidden(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name.starts_with(['.', '$']) || name == "System Volume Information"
}

/// Everything in `folders` and in the folders inside them.
pub(crate) fn look_through(folders: &[PathBuf]) -> Tree {
    let mut tree = Tree::new();
    // The ones nearest the top first, in case there are too many.
    let mut next = folders.to_vec();
    for _ in 0..=DEEP {
        let mut deeper = Vec::new();
        for folder in next {
            if tree.len() >= MANY {
                return tree;
            }
            if let Entry::Vacant(new) = tree.entry(folder) {
                let inside = look_in(new.key());
                deeper.extend(inside.folders.iter().cloned());
                new.insert(inside);
            }
        }
        next = deeper;
    }
    tree
}

/// `folder` and the folders inside it as far as `tree` knows them, each
/// before what is in it.
pub(crate) fn with_below(tree: &Tree, folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![folder.to_path_buf()];
    while let Some(folder) = open.pop() {
        if let Some(inside) = tree.get(&folder) {
            open.extend(inside.folders.iter().rev().cloned());
        }
        found.push(folder);
    }
    found
}

/// The files in `folders` and below them, each once, even when a folder is
/// in the library together with one inside it.
pub(crate) fn files_below(tree: &Tree, folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    folders
        .iter()
        .flat_map(|f| with_below(tree, f))
        .filter(|f| seen.insert(f.clone()))
        .filter_map(|f| tree.get(&f))
        .flat_map(|inside| inside.files.iter().cloned())
        .collect()
}

/// The chosen folder, or the nearest one above it that is still there. None
/// if nothing of it is in `folders` any more.
pub(crate) fn still_there(tree: &Tree, folders: &[PathBuf], chosen: &Path) -> Option<PathBuf> {
    let mut at = chosen;
    loop {
        if folders.iter().any(|f| f == at) {
            return Some(at.to_path_buf());
        }
        let above = at.parent()?;
        if folders.iter().any(|f| at.starts_with(f))
            && tree
                .get(above)
                .is_some_and(|i| i.folders.iter().any(|f| f == at))
        {
            return Some(at.to_path_buf());
        }
        at = above;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some_folders() -> (tempfile::TempDir, PathBuf) {
        let place = tempfile::tempdir().unwrap();
        let root = place.path().join("Media");
        for folder in ["Winter/Snow", "Loops", ".cache", "$RECYCLE.BIN"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in [
            "b.mp4",
            "A.png",
            "notes.txt",
            "Winter/tree.jpg",
            "Winter/Snow/flakes.mov",
            ".cache/hidden.png",
        ] {
            std::fs::write(root.join(file), b"").unwrap();
        }
        (place, root)
    }

    #[test]
    fn folders_inside_are_found() {
        let (_place, root) = some_folders();
        let tree = look_through(std::slice::from_ref(&root));
        let top = &tree[&root];
        assert_eq!(top.files, [root.join("A.png"), root.join("b.mp4")]);
        assert_eq!(top.folders, [root.join("Loops"), root.join("Winter")]);
        assert_eq!(
            with_below(&tree, &root),
            [
                root.clone(),
                root.join("Loops"),
                root.join("Winter"),
                root.join("Winter/Snow"),
            ]
        );
        // Both the folder and one inside it are in the library.
        let files = files_below(&tree, &[root.join("Winter"), root.clone()]);
        assert_eq!(files.len(), 4);
        assert!(files.contains(&root.join("Winter/Snow/flakes.mov")));
    }

    #[test]
    fn a_folder_that_went_away_leaves_the_one_above_chosen() {
        let (_place, root) = some_folders();
        let folders = [root.clone()];
        let snow = root.join("Winter/Snow");
        let tree = look_through(&folders);
        assert_eq!(still_there(&tree, &folders, &snow), Some(snow.clone()));
        std::fs::remove_dir_all(&snow).unwrap();
        let tree = look_through(&folders);
        assert_eq!(
            still_there(&tree, &folders, &snow),
            Some(root.join("Winter"))
        );
        assert_eq!(still_there(&tree, &[], &snow), None);
    }
}
