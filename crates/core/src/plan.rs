//! What ties a run of show to a plan made in another program, such as
//! Planning Center, and bringing the plan's changes in later.

use crate::model::Item;

/// The plan a run of show was made from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanLink {
    /// The service type it belongs to, by its id there.
    pub service: String,
    /// The plan's id there.
    pub id: String,
}

/// The entry of a plan a row was made from, as it was then.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Planned {
    /// The entry's id in the plan.
    pub id: String,
    /// The song's id there; empty for anything else.
    pub song: String,
    /// Its name in the plan.
    pub name: String,
    /// The song's parts in the order they are sung, by name.
    pub order: Vec<String>,
}

/// A run of show with a newer version of its plan.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Updated {
    /// Its rows now.
    pub items: Vec<Item>,
    /// The names of rows that are new.
    pub added: Vec<String>,
    /// The names of rows that are gone.
    pub gone: Vec<String>,
    /// The names of songs with another order, and rows with another name.
    pub changed: Vec<String>,
    /// Whether rows that stay are in another order.
    pub moved: bool,
}

impl Updated {
    /// Whether nothing is different.
    pub fn is_same(&self) -> bool {
        self.added.is_empty() && self.gone.is_empty() && self.changed.is_empty() && !self.moved
    }
}

/// Brings the rows of `plan`, fresh from the plan, into `show`. Rows that
/// are in both stay as they are in the run of show: their words and design
/// may have been worked on. Only what changed in the plan changes here:
/// names, the order, and with `sing` the order of a song's parts. Rows that
/// never came from the plan stay behind the row they follow now.
pub fn update(show: &[Item], plan: &[Item], sing: impl Fn(&mut Item, &[String])) -> Updated {
    let same = |a: &Item, b: &Item| match (&a.planned, &b.planned) {
        (Some(a), Some(b)) => a.id == b.id && a.song == b.song,
        _ => false,
    };
    let mut out = Updated::default();
    let mut stay = Vec::new();
    // Rows of the operator's own at the very top.
    let own = |after: usize| {
        show[after..]
            .iter()
            .take_while(|i| i.planned.is_none())
            .cloned()
    };
    out.items.extend(own(0));
    let mut next_id = show.iter().map(|i| i.id.0).max().unwrap_or(0);
    for new in plan {
        let Some(at) = show.iter().position(|old| same(old, new)) else {
            next_id += 1;
            let mut new = new.clone();
            new.id.0 = next_id;
            out.added.push(new.name.clone());
            out.items.push(new);
            continue;
        };
        stay.push(at);
        let mut row = show[at].clone();
        if let (Some(before), Some(now)) = (&show[at].planned, &new.planned) {
            let renamed = before.name != now.name && row.library_id.is_none();
            let sung = before.order != now.order && !now.order.is_empty();
            if renamed {
                row.name = new.name.clone();
            }
            if sung {
                sing(&mut row, &now.order);
            }
            if renamed || sung {
                out.changed.push(row.name.clone());
            }
        }
        row.planned = new.planned.clone();
        out.items.push(row);
        out.items.extend(own(at + 1));
    }
    out.moved = !stay.is_sorted();
    // What follows a row that is gone goes behind the nearest row before
    // it that stays, or to the top.
    for (at, old) in show.iter().enumerate() {
        if old.planned.is_none() || stay.contains(&at) {
            continue;
        }
        out.gone.push(old.name.clone());
        let left: Vec<Item> = own(at + 1).collect();
        let before = show[..at].iter().rev().find_map(|i| {
            let place = out.items.iter().rposition(|o| o.id == i.id);
            place.map(|p| p + 1)
        });
        let place = before.unwrap_or(0);
        out.items.splice(place..place, left);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: u64, name: &str, planned: Option<(&str, &str)>) -> Item {
        let mut item = Item::new(id, name, Vec::new());
        item.planned = planned.map(|(id, song)| Planned {
            id: id.into(),
            song: song.into(),
            name: name.into(),
            order: Vec::new(),
        });
        item
    }

    fn names(items: &[Item]) -> Vec<&str> {
        items.iter().map(|i| i.name.as_str()).collect()
    }

    #[test]
    fn a_plan_that_did_not_change_changes_nothing() {
        let show = [
            row(1, "Loop", None),
            row(2, "Welcome", Some(("a", ""))),
            row(3, "Extra", None),
            row(4, "Song", Some(("b", "7"))),
        ];
        let plan = [show[1].clone(), show[3].clone()];
        let new = update(&show, &plan, |_, _| panic!("no song changed"));
        assert!(new.is_same());
        assert_eq!(new.items, show);
    }

    #[test]
    fn changes_come_in_and_own_rows_stay_where_they_belong() {
        let show = [
            row(1, "Welcome", Some(("a", ""))),
            row(2, "Song", Some(("b", "7"))),
            row(3, "Bumper", None),
            row(4, "Offering", Some(("c", ""))),
            row(5, "Thanks", None),
            row(6, "Sermon", Some(("d", ""))),
        ];
        // The offering is gone, the song is another one, the sermon comes
        // first and has a new name.
        let plan = [
            row(1, "Message", Some(("d", ""))),
            row(2, "Welcome", Some(("a", ""))),
            row(3, "Other song", Some(("b", "8"))),
        ];
        let new = update(&show, &plan, |_, _| {});
        assert_eq!(
            names(&new.items),
            ["Message", "Welcome", "Bumper", "Thanks", "Other song"]
        );
        assert_eq!(new.added, ["Other song"]);
        assert_eq!(new.gone, ["Song", "Offering"]);
        assert_eq!(new.changed, ["Message"]);
        assert!(new.moved);
        let mut ids: Vec<u64> = new.items.iter().map(|i| i.id.0).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 5);
    }

    #[test]
    fn a_new_order_of_a_song_comes_in() {
        let show = [row(1, "Song", Some(("b", "7")))];
        let mut plan = show.clone();
        plan[0].planned.as_mut().unwrap().order = vec!["Chorus".into()];
        let new = update(&show, &plan, |item, order| item.tags = order.to_vec());
        assert_eq!(new.changed, ["Song"]);
        assert_eq!(new.items[0].tags, ["Chorus"]);
        assert!(update(&new.items, &plan, |_, _| panic!("again")).is_same());
    }
}
