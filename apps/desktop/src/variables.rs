//! Variables: named values slides show wherever their words say
//! `{name}`. The live engine holds them; every change is also saved in the
//! settings, so they are there after a restart.

use gpui::{App, Entity};
use lucerna_core::Command;
use lucerna_storage::settings::VariableSetting;

use crate::{live::Live, settings::AppSettings};

/// Puts the saved variables into the live engine, at startup.
pub fn load(live: &Entity<Live>, settings: &Entity<AppSettings>, cx: &mut App) {
    let saved = settings.read(cx).get().variables.clone();
    live.update(cx, |l, cx| {
        for v in saved {
            l.apply(Command::SetVariable(v.name, v.value), cx);
        }
    });
}

/// Sets a variable and saves it.
pub fn set(
    live: &Entity<Live>,
    settings: &Entity<AppSettings>,
    name: &str,
    value: &str,
    cx: &mut App,
) {
    live.update(cx, |l, cx| {
        l.apply(Command::SetVariable(name.into(), value.into()), cx)
    });
    save(live, settings, cx);
}

/// Removes a variable and saves.
pub fn remove(live: &Entity<Live>, settings: &Entity<AppSettings>, name: &str, cx: &mut App) {
    live.update(cx, |l, cx| {
        l.apply(Command::RemoveVariable(name.into()), cx)
    });
    save(live, settings, cx);
}

/// Renames a variable, keeping its value.
pub fn rename(
    live: &Entity<Live>,
    settings: &Entity<AppSettings>,
    from: &str,
    to: &str,
    cx: &mut App,
) {
    let to = to.trim();
    if to.is_empty() || to == from {
        return;
    }
    let value = live
        .read(cx)
        .snapshot()
        .variables
        .get(from)
        .cloned()
        .unwrap_or_default();
    live.update(cx, |l, cx| {
        l.apply(Command::RemoveVariable(from.into()), cx);
        l.apply(Command::SetVariable(to.into(), value), cx);
    });
    save(live, settings, cx);
}

fn save(live: &Entity<Live>, settings: &Entity<AppSettings>, cx: &mut App) {
    let list: Vec<VariableSetting> = live
        .read(cx)
        .snapshot()
        .variables
        .iter()
        .map(|(name, value)| VariableSetting {
            name: name.clone(),
            value: value.clone(),
        })
        .collect();
    settings.update(cx, |s, cx| s.update(|s| s.variables = list, cx));
}
