//! Templates saved one per file (`.luctemplate`) in the library's
//! Templates folder, named after the template.

use std::path::{Path, PathBuf};

use lucerna_core::Template;
use serde::{Deserialize, Serialize};

use crate::{
    StorageError,
    format::TemplateData,
    migrate::{self, CURRENT_VERSION},
    paths, write,
};

/// The extension of template files, without the dot.
pub const EXTENSION: &str = "luctemplate";

/// A whole `.luctemplate` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateFile {
    /// Format version; see [`CURRENT_VERSION`].
    pub schema_version: u64,
    /// The template.
    pub template: TemplateData,
}

/// The file for a template's name, without characters file systems refuse.
pub fn file_for(folder: &Path, name: &str) -> PathBuf {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches('.').trim();
    let stem = if cleaned.is_empty() {
        "Untitled"
    } else {
        cleaned
    };
    folder.join(format!("{stem}.{EXTENSION}"))
}

/// Saves `template` in `folder` (replacing one of the same name) and
/// returns its file.
pub fn save(folder: &Path, template: &Template) -> Result<PathBuf, StorageError> {
    std::fs::create_dir_all(folder).map_err(|e| StorageError::io(e, folder))?;
    let path = file_for(folder, &template.name);
    let file = TemplateFile {
        schema_version: CURRENT_VERSION,
        template: TemplateData::from_core(template, &|media| paths::to_stored(media, folder)),
    };
    let json = serde_json::to_vec_pretty(&file).map_err(StorageError::encode)?;
    write::replace(&path, &json)?;
    Ok(path)
}

/// Opens one template file.
pub fn open(path: &Path) -> Result<Template, StorageError> {
    let bytes = std::fs::read(path).map_err(|e| StorageError::io(e, path))?;
    let base = path.parent().unwrap_or(Path::new(""));
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(StorageError::corrupt)?;
    let value = migrate::to_current(value, &[])?;
    let file: TemplateFile = serde_json::from_value(value).map_err(StorageError::corrupt)?;
    Ok(file
        .template
        .into_core(&|stored| paths::from_stored(stored, base)))
}

/// Every template in `folder` that opens, by name.
pub fn list(folder: &Path) -> Vec<Template> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out: Vec<Template> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == EXTENSION))
        .filter_map(|p| open(&p).ok())
        .collect();
    out.sort_by_key(|t| t.name.to_lowercase());
    out
}

/// Saves `template` under its new name and takes away the file of the name
/// it had, `from`. Names that differ only in capitals, or in characters a
/// file can't have, share one file on some systems, which must stay.
pub fn rename(folder: &Path, from: &str, template: &Template) -> Result<PathBuf, StorageError> {
    let (old, new) = (file_for(folder, from), file_for(folder, &template.name));
    let same = |p: &Path| p.to_string_lossy().to_lowercase();
    if same(&old) == same(&new) {
        if old != new && old.exists() {
            std::fs::rename(&old, &new).map_err(|e| StorageError::io(e, &old))?;
        }
        return save(folder, template);
    }
    let saved = save(folder, template)?;
    remove(folder, from)?;
    Ok(saved)
}

/// Deletes the template file for `name`, if there is one.
pub fn remove(folder: &Path, name: &str) -> Result<(), StorageError> {
    let path = file_for(folder, name);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(StorageError::io(e, &path)),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucerna_core::{Slide, Slot};

    #[test]
    fn renaming_keeps_the_design_whatever_the_new_name_is() {
        let folder = std::env::temp_dir().join(format!("lucerna-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let mut template = Template::from_slide("lobby", &Slide::text(1, "Words"));
        save(&folder, &template).unwrap();
        for to in ["Lobby", "Lobby?", "Lobby*", "Foyer"] {
            let from = std::mem::replace(&mut template.name, to.to_string());
            rename(&folder, &from, &template).unwrap();
            assert_eq!(list(&folder), vec![template.clone()], "{from} to {to}");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn templates_save_list_and_open() {
        let folder = std::env::temp_dir().join(format!("lucerna-templates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let mut slide = Slide::text(1, "Words here");
        slide.elements[0].slot = Some(Slot::Placeholder("Words".into()));
        let template = Template::from_slide("Sunday: blue", &slide);
        let path = save(&folder, &template).unwrap();
        assert!(path.ends_with("Sunday_ blue.luctemplate"));
        let all = list(&folder);
        assert_eq!(all, vec![template.clone()]);
        remove(&folder, "Sunday: blue").unwrap();
        assert!(list(&folder).is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
