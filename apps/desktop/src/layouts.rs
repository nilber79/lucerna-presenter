//! The operator's own stage layouts: designs kept as files in the library,
//! beside the layouts that come with Lucerna.

use std::path::PathBuf;

use gpui::{App, Global};
use lucerna_core::{CHORDS_LAYOUT, CUSTOM, Layout, Slide, Template};
use lucerna_storage::{StorageError, templates};

use crate::folders;

/// The operator's layouts, as last read.
#[derive(Default)]
pub(crate) struct Custom {
    all: Vec<Template>,
    /// Layouts as the outputs still show them, although they were changed
    /// since.
    kept: Vec<Template>,
    /// Whether the one with chords is among them.
    chords: bool,
}

impl Global for Custom {}

fn folder() -> PathBuf {
    folders::library().join("Layouts")
}

/// Older versions called the folder "Stage layouts".
fn move_old_folder() {
    let old = folders::library().join("Stage layouts");
    let new = folder();
    if !old.is_dir() {
        return;
    }
    if !new.exists() {
        if let Err(error) = std::fs::rename(&old, &new) {
            eprintln!("Could not rename the folder of the layouts: {error}");
        }
        return;
    }
    // Both are there: what the new one doesn't have goes over.
    for file in std::fs::read_dir(&old).into_iter().flatten().flatten() {
        let to = new.join(file.file_name());
        if !to.exists() {
            let _ = std::fs::rename(file.path(), to);
        }
    }
    // Only goes when nothing is left in it.
    let _ = std::fs::remove_dir(&old);
}

/// Reads the operator's layouts from their folder.
pub fn load(cx: &mut App) {
    move_old_folder();
    let all = templates::list(&folder());
    cx.default_global::<Custom>().all = all;
}

/// The operator's own layouts.
pub fn custom(cx: &App) -> &[Template] {
    cx.try_global::<Custom>().map_or(&[], |c| &c.all)
}

/// The layout that comes with Lucerna under this name.
fn builtin(name: &str) -> Option<Layout> {
    let mut all = lucerna_core::builtin_layouts().into_iter();
    all.find(|l| l.name == name)
}

/// The id of the layout with this name. One of Lucerna's keeps its id when
/// the operator changes it, so everything that uses it follows.
pub fn id_of(name: &str) -> String {
    builtin(name).map_or_else(|| format!("{CUSTOM}{name}"), |l| l.id)
}

fn made(design: &Template) -> Layout {
    let original = builtin(&design.name);
    // Its first change: the outputs still show it exactly as it was.
    if let Some(original) = original.as_ref().filter(|l| l.to_design() == design.slide) {
        return original.clone();
    }
    let mut layout = Layout::custom(&design.name, &design.slide);
    if let Some(original) = original {
        layout.id = original.id;
        layout.purpose = original.purpose;
    }
    layout
}

/// Whether this is one of the layouts that come with Lucerna.
pub fn is_builtin(name: &str) -> bool {
    builtin(name).is_some()
}

/// Whether this is one of Lucerna's layouts, changed by the operator.
pub fn changed(name: &str, cx: &App) -> bool {
    let Some(original) = builtin(name).map(|l| l.to_design()) else {
        return false;
    };
    let mut own = custom(cx).iter();
    own.any(|t| t.name == name && t.slide != original)
}

/// The design of the layout with this name.
pub fn design(name: &str, cx: &App) -> Option<Template> {
    let own = custom(cx).iter().find(|t| t.name == name).cloned();
    own.or_else(|| {
        Some(Template {
            name: name.to_string(),
            slide: builtin(name)?.to_design(),
        })
    })
}

fn kept(cx: &App) -> &[Template] {
    cx.try_global::<Custom>().map_or(&[], |c| &c.kept)
}

/// The ids of the layouts that outputs show as they were before their
/// last changes.
pub fn waiting(cx: &App) -> Vec<String> {
    kept(cx).iter().map(|t| id_of(&t.name)).collect()
}

/// Lets the outputs show the latest version of the layouts that `which`
/// picks by id.
pub fn show_latest(which: impl Fn(&str) -> bool, cx: &mut App) {
    if kept(cx).iter().any(|t| which(&id_of(&t.name))) {
        cx.default_global::<Custom>()
            .kept
            .retain(|t| !which(&id_of(&t.name)));
    }
}

/// Renames a layout; what the outputs show of it stays.
pub fn rename(from: &str, to: &str, cx: &mut App) -> Result<(), StorageError> {
    let Some(mut layout) = design(from, cx) else {
        return Ok(());
    };
    // One of Lucerna's that wasn't changed yet has no file.
    if !custom(cx).iter().any(|t| t.name == from) {
        templates::save(&folder(), &layout)?;
    }
    layout.name = to.to_string();
    templates::rename(&folder(), from, &layout)?;
    for kept in &mut cx.default_global::<Custom>().kept {
        if kept.name == from {
            kept.name = to.to_string();
        }
    }
    load(cx);
    Ok(())
}

/// Offers the layout with chords, or doesn't.
pub fn show_chords(on: bool, cx: &mut App) {
    if cx.default_global::<Custom>().chords != on {
        cx.default_global::<Custom>().chords = on;
    }
}

/// Every layout: Lucerna's, as the operator changed them, then the
/// operator's.
pub fn all(cx: &App) -> Vec<Layout> {
    let own = custom(cx);
    let chords = cx.try_global::<Custom>().is_some_and(|c| c.chords);
    let mut all: Vec<Layout> = lucerna_core::builtin_layouts()
        .into_iter()
        .filter(|l| l.id != CHORDS_LAYOUT || chords)
        .map(|l| own.iter().find(|t| t.name == l.name).map_or(l, made))
        .collect();
    let others = own.iter().filter(|t| builtin(&t.name).is_none());
    all.extend(others.map(made));
    all
}

/// Every layout as the outputs show it.
pub fn all_shown(cx: &App) -> Vec<Layout> {
    all(cx).into_iter().map(|l| find(&l.id, cx)).collect()
}

/// The id a layout has now, when `id` is one from before it was renamed.
pub fn current_id(id: &str, renamed: &[(String, String)], cx: &App) -> String {
    let mut id = id.to_string();
    // As many times as there are names, so a circle ends.
    for _ in renamed {
        if all(cx).iter().any(|l| l.id == id) {
            break;
        }
        match renamed.iter().find(|(from, _)| *from == id) {
            Some((_, to)) => id = to.clone(),
            None => break,
        }
    }
    id
}

/// The layout with this id, as the outputs show it; the slides layout if it
/// is gone.
pub fn find(id: &str, cx: &App) -> Layout {
    kept(cx)
        .iter()
        .chain(custom(cx))
        .find(|t| id_of(&t.name) == id)
        .map_or_else(|| lucerna_core::layout(id), made)
}

/// Saves a layout under its name. Outputs show it as it was until
/// [`show_latest`].
pub fn save(layout: &Template, cx: &mut App) -> Result<(), StorageError> {
    let old = design(&layout.name, cx);
    templates::save(&folder(), layout)?;
    let kept = &mut cx.default_global::<Custom>().kept;
    if let Some(old) = old
        && !kept.iter().any(|t| t.name == old.name)
        // Guides never show.
        && (Slide { guides: Vec::new(), ..old.slide.clone() })
            != (Slide { guides: Vec::new(), ..layout.slide.clone() })
    {
        kept.push(old);
    }
    kept.retain(|t| t != layout);
    load(cx);
    Ok(())
}

/// Deletes a layout. Outputs that used it show the slides, or the original
/// if it is one of Lucerna's.
pub fn remove(name: &str, cx: &mut App) -> Result<(), StorageError> {
    templates::remove(&folder(), name)?;
    cx.default_global::<Custom>()
        .kept
        .retain(|t| t.name != name);
    load(cx);
    Ok(())
}

/// `name`, or with a number after it if a layout has it already.
pub fn free_name(name: &str, cx: &App) -> String {
    free_name_for("", name, cx)
}

/// The same for the layout that is called `own` now, which may keep its
/// name but for the capitals.
pub fn free_name_for(own: &str, name: &str, cx: &App) -> String {
    let all = all(cx);
    let others = all.iter().map(|l| &l.name).filter(|n| *n != own);
    crate::design_pages::free(name, |n| {
        others.clone().any(|other| other.eq_ignore_ascii_case(n))
    })
}
