//! The operator's own stage layouts: designs kept as files in the library,
//! beside the layouts that come with Lucerna.

use std::path::PathBuf;

use gpui::{App, Global};
use lucerna_core::{CUSTOM, Layout, Template};
use lucerna_storage::{StorageError, templates};

use crate::folders;

/// The operator's layouts, as last read.
#[derive(Default)]
struct Custom(Vec<Template>);

impl Global for Custom {}

fn folder() -> PathBuf {
    folders::library().join("Stage layouts")
}

/// Reads the operator's layouts from their folder.
pub fn load(cx: &mut App) {
    cx.set_global(Custom(templates::list(&folder())));
}

/// The operator's own layouts.
pub fn custom(cx: &App) -> &[Template] {
    cx.try_global::<Custom>().map_or(&[], |c| &c.0)
}

/// Every layout: Lucerna's, then the operator's.
pub fn all(cx: &App) -> Vec<Layout> {
    lucerna_core::builtin_layouts()
        .into_iter()
        .chain(custom(cx).iter().map(|t| Layout::custom(&t.name, &t.slide)))
        .collect()
}

/// The layout with this id; the slides layout if it is gone.
pub fn find(id: &str, cx: &App) -> Layout {
    id.strip_prefix(CUSTOM)
        .and_then(|name| custom(cx).iter().find(|t| t.name == name))
        .map(|t| Layout::custom(&t.name, &t.slide))
        .unwrap_or_else(|| lucerna_core::layout(id))
}

/// Keeps a layout under its name.
pub fn save(layout: &Template, cx: &mut App) -> Result<(), StorageError> {
    templates::save(&folder(), layout)?;
    load(cx);
    Ok(())
}

/// Deletes a layout. Outputs that used it show the slides.
pub fn remove(name: &str, cx: &mut App) -> Result<(), StorageError> {
    templates::remove(&folder(), name)?;
    load(cx);
    Ok(())
}

/// `name`, or with a number after it if a layout has it already.
pub fn free_name(name: &str, cx: &App) -> String {
    let taken = |n: &str| all(cx).iter().any(|l| l.name.eq_ignore_ascii_case(n));
    if !taken(name) {
        return name.to_string();
    }
    (2..)
        .map(|n| format!("{name} {n}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}
