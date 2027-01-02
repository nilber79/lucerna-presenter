//! Combines the changes several computers made to one library.
//!
//! Each computer keeps everything and works alone. What it changes becomes a
//! [`Change`]: who, when, and the few values that are different. Computers
//! hand each other the changes the other one doesn't have, in any order, at
//! any time and as often as they like. Once two have the same changes, they
//! have the same library.
//!
//! A library is made of things: runs of show, songs, slides, boxes, timers.
//! Each has an identity that no other ever gets, a few fields, and lists of
//! things in it; see [`Thing`]. Because a slide is known by its identity and
//! not by its number, two people can change, add and move slides of one run
//! of show and both keep their work.
//!
//! - Different fields: both changes are kept.
//! - The same field changed in two places at once: the newer value shows,
//!   and the other is kept as a [`Conflict`] until someone picks one.
//! - Deleted in one place while something in it was changed in another: it
//!   stays, and is a [`Conflict`] too. Work is never lost to a delete.
//!
//! This crate knows nothing of files, networks or Lucerna's own types.

#![cfg_attr(not(test), warn(clippy::unwrap_used, clippy::expect_used))]

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

mod place;

/// Where a thing is: the thing it is in and the name of the list. Never
/// changes.
const IN: &str = "@in";
/// Its place in that list.
const AT: &str = "@at";
/// Whether it was deleted.
const GONE: &str = "@gone";

/// How many changes of each computer are known: all up to that number.
pub type Seen = BTreeMap<String, u64>;

/// Which change: the computer that made it, and its number there, from 1.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Id(pub String, pub u64);

/// One new value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edit {
    /// The thing it belongs to.
    pub thing: String,
    /// The field.
    pub field: String,
    /// What is in it now. Nothing there is `null`.
    pub value: Value,
}

/// What someone changed in one go.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Change {
    /// Which change it is.
    pub id: Id,
    /// Later than everything its computer knew of, and near the time of day
    /// in milliseconds. It decides which of two values is newer.
    pub time: u64,
    /// The time of day on that computer, in milliseconds since 1970.
    pub when: u64,
    /// Who made it, as people read it.
    pub who: String,
    /// What its maker had before them: the changes this one comes after.
    pub after: Seen,
    /// The new values.
    pub edits: Vec<Edit>,
}

impl Change {
    /// Whether its maker knew `other`.
    fn knew(&self, other: &Id) -> bool {
        let known = self.after.get(&other.0).copied().unwrap_or(0);
        known >= other.1 || (self.id.0 == other.0 && self.id.1 >= other.1)
    }
}

/// A thing with all that is in it, as the program sees it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Thing {
    /// Its identity. Empty for a new one; it gets one when it is recorded.
    pub id: String,
    /// Its fields. Names never start with "@".
    pub fields: BTreeMap<String, Value>,
    /// Its lists, by name, in order.
    pub lists: BTreeMap<String, Vec<Thing>>,
}

impl Thing {
    /// Calls `f` on this and everything in it.
    fn each<'a>(&'a self, f: &mut impl FnMut(&'a Thing)) {
        f(self);
        for thing in self.lists.values().flatten() {
            thing.each(f);
        }
    }
}

/// A value, with who gave it.
#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    /// The value.
    pub value: Value,
    /// The change it came with.
    pub id: Id,
    /// Who made that change.
    pub who: String,
    /// When, in milliseconds since 1970.
    pub when: u64,
}

/// Something a person has to decide.
#[derive(Debug, Clone, PartialEq)]
pub enum Conflict {
    /// A field was changed in several places at once.
    Values {
        /// The thing.
        thing: String,
        /// The field.
        field: String,
        /// What it was changed to. The first one shows now.
        versions: Vec<Version>,
    },
    /// It was deleted in one place while it was changed in another, and it
    /// stays for now.
    Deleted {
        /// The thing.
        thing: String,
        /// Who deleted it, and when.
        by: Version,
    },
}

#[derive(Debug, Clone, PartialEq)]
struct Held {
    time: u64,
    id: Id,
    value: Value,
}

/// A computer's copy of everything.
#[derive(Debug, Clone, Default)]
pub struct Copy {
    computer: String,
    /// Every change, in the order it came in.
    changes: Vec<Change>,
    places: BTreeMap<Id, usize>,
    seen: Seen,
    time: u64,
    /// What each field holds: one value, or several when computers that
    /// didn't know of each other gave it one.
    things: BTreeMap<String, BTreeMap<String, Vec<Held>>>,
    inside: BTreeMap<String, BTreeSet<String>>,
    /// Changes that came before one they build on.
    early: BTreeMap<Id, Change>,
}

impl Copy {
    /// An empty copy for the computer with this identity, which no other
    /// computer may have: at least four letters or digits, without a colon.
    pub fn new(computer: impl Into<String>) -> Self {
        Copy {
            computer: computer.into(),
            ..Copy::default()
        }
    }

    /// The identity of this computer.
    pub fn computer(&self) -> &str {
        &self.computer
    }

    /// The changes known here.
    pub fn seen(&self) -> &Seen {
        &self.seen
    }

    /// Every change, oldest first as they came in.
    pub fn history(&self) -> &[Change] {
        &self.changes
    }

    /// The change with that id.
    pub fn change(&self, id: &Id) -> Option<&Change> {
        self.changes.get(*self.places.get(id)?)
    }

    /// The changes someone who knows `theirs` doesn't have, in an order that
    /// can be taken in as it is.
    pub fn missing(&self, theirs: &Seen) -> Vec<Change> {
        self.changes
            .iter()
            .filter(|c| theirs.get(&c.id.0).copied().unwrap_or(0) < c.id.1)
            .cloned()
            .collect()
    }

    /// Takes in changes from another computer, in any order. Ones that are
    /// here already do nothing; one that builds on a change that isn't here
    /// yet waits for it. Gives the ones that now count.
    pub fn take(&mut self, changes: impl IntoIterator<Item = Change>) -> Vec<Id> {
        for change in changes {
            if self.seen.get(&change.id.0).copied().unwrap_or(0) < change.id.1 {
                self.early.insert(change.id.clone(), change);
            }
        }
        let mut new = Vec::new();
        loop {
            let ready = self.early.values().find(|c| self.can_follow(c));
            let Some(id) = ready.map(|c| c.id.clone()) else {
                return new;
            };
            if let Some(change) = self.early.remove(&id) {
                self.add(change);
                new.push(id);
            }
        }
    }

    /// How many changes wait for one that hasn't come yet.
    pub fn waiting(&self) -> usize {
        self.early.len()
    }

    fn can_follow(&self, change: &Change) -> bool {
        let has = |computer: &str| self.seen.get(computer).copied().unwrap_or(0);
        has(&change.id.0) + 1 == change.id.1
            && change
                .after
                .iter()
                .all(|(computer, n)| *computer == change.id.0 || has(computer) >= *n)
    }

    fn add(&mut self, change: Change) {
        for edit in &change.edits {
            let fields = self.things.entry(edit.thing.clone()).or_default();
            let held = fields.entry(edit.field.clone()).or_default();
            held.retain(|h| !change.knew(&h.id));
            held.push(Held {
                time: change.time,
                id: change.id.clone(),
                value: edit.value.clone(),
            });
            // The newest is first.
            held.sort_by(|a, b| (b.time, &b.id).cmp(&(a.time, &a.id)));
            if edit.field == IN
                && let Some(outer) = edit.value[0].as_str()
            {
                let inside = self.inside.entry(outer.to_string()).or_default();
                inside.insert(edit.thing.clone());
            }
        }
        self.time = self.time.max(change.time);
        self.seen.insert(change.id.0.clone(), change.id.1);
        self.places.insert(change.id.clone(), self.changes.len());
        self.changes.push(change);
    }

    fn value(&self, thing: &str, field: &str) -> Option<&Value> {
        Some(&self.things.get(thing)?.get(field)?.first()?.value)
    }

    /// The deletes of a thing, unless someone brought it back.
    fn deletes(&self, thing: &str) -> Vec<&Change> {
        let held = self.things.get(thing).and_then(|t| t.get(GONE));
        let held = held.map(Vec::as_slice).unwrap_or_default();
        if held.iter().any(|h| h.value != Value::Bool(true)) {
            return Vec::new();
        }
        held.iter().filter_map(|h| self.change(&h.id)).collect()
    }

    /// Whether something in `thing` was changed by someone who didn't know
    /// of any of its `deletes`, and they not of that.
    fn worked_on(&self, thing: &str, deletes: &[&Change]) -> bool {
        let fields = self.things.get(thing).into_iter().flatten();
        let mut own = fields
            .filter(|(field, _)| *field != GONE && *field != AT)
            .flat_map(|(_, held)| held);
        own.any(|h| !deletes.iter().any(|d| d.knew(&h.id)))
            || self
                .inside
                .get(thing)
                .into_iter()
                .flatten()
                .any(|t| !self.is_gone(t) && self.worked_on(t, deletes))
    }

    fn is_gone(&self, thing: &str) -> bool {
        let deletes = self.deletes(thing);
        !deletes.is_empty() && !self.worked_on(thing, &deletes)
    }

    /// The things that are in no other, such as each run of show.
    pub fn top(&self) -> Vec<String> {
        self.things
            .keys()
            .filter(|t| self.value(t, IN).is_none() && !self.is_gone(t))
            .cloned()
            .collect()
    }

    /// The thing with this identity and all that is in it, unless it isn't
    /// there or was deleted.
    pub fn get(&self, thing: &str) -> Option<Thing> {
        if !self.things.contains_key(thing) || self.is_gone(thing) {
            return None;
        }
        let fields = self.things.get(thing)?;
        let fields = fields
            .iter()
            .filter(|(field, _)| !field.starts_with('@'))
            .filter_map(|(field, held)| Some((field.clone(), held.first()?.value.clone())))
            .filter(|(_, value)| !value.is_null())
            .collect();
        let mut lists: BTreeMap<String, Vec<(&str, Thing)>> = BTreeMap::new();
        for inner in self.inside.get(thing).into_iter().flatten() {
            if let Some(list) = self.value(inner, IN).and_then(|v| v[1].as_str())
                && let Some(inner) = self.get(inner)
            {
                let at = self.value(&inner.id, AT).and_then(Value::as_str);
                let list = lists.entry(list.to_string()).or_default();
                list.push((at.unwrap_or_default(), inner));
            }
        }
        let sorted = |mut list: Vec<(&str, Thing)>| {
            list.sort_by(|a, b| (a.0, &a.1.id).cmp(&(b.0, &b.1.id)));
            list.into_iter().map(|(_, thing)| thing).collect()
        };
        Some(Thing {
            id: thing.to_string(),
            fields,
            lists: lists.into_iter().map(|(n, l)| (n, sorted(l))).collect(),
        })
    }

    /// Records what changed from `old` to `new`, two states of one thing
    /// that is in no other. `None` is not there yet, or deleted.
    ///
    /// `after` is what was known when the program got `old`. It can be less
    /// than is known by now: what came in since then is combined with this.
    ///
    /// Things in `new` without an identity are new ones and get one. Gives
    /// the change, unless nothing is different.
    pub fn record(
        &mut self,
        who: &str,
        when: u64,
        after: &Seen,
        old: Option<&Thing>,
        new: Option<&mut Thing>,
    ) -> Option<Id> {
        let number = self.seen.get(&self.computer).copied().unwrap_or(0) + 1;
        let mut recorder = Recorder {
            copy: self,
            number,
            fresh: 0,
            edits: Vec::new(),
        };
        match (old, new) {
            (old, Some(new)) => recorder.thing(old, new, None),
            (Some(old), None) => recorder.set(&old.id, GONE, true.into()),
            (None, None) => {}
        }
        let edits = recorder.edits;
        self.write(who, when, after, edits)
    }

    fn write(&mut self, who: &str, when: u64, after: &Seen, edits: Vec<Edit>) -> Option<Id> {
        if edits.is_empty() {
            return None;
        }
        let number = self.seen.get(&self.computer).copied().unwrap_or(0) + 1;
        let id = Id(self.computer.clone(), number);
        let mut after = after.clone();
        after.remove(&self.computer);
        self.add(Change {
            id: id.clone(),
            time: when.max(self.time + 1),
            when,
            who: who.to_string(),
            after,
            edits,
        });
        Some(id)
    }

    /// What people have to decide, in the thing with this identity and all
    /// that is in it.
    pub fn conflicts(&self, thing: &str) -> Vec<Conflict> {
        let mut out = Vec::new();
        let Some(found) = self.get(thing) else {
            return out;
        };
        found.each(&mut |thing| {
            if let Some(by) = self.deletes(&thing.id).first() {
                out.push(Conflict::Deleted {
                    thing: thing.id.clone(),
                    by: Version {
                        value: true.into(),
                        id: by.id.clone(),
                        who: by.who.clone(),
                        when: by.when,
                    },
                });
            }
            for (field, held) in self.things.get(&thing.id).into_iter().flatten() {
                let differ = held.iter().any(|h| h.value != held[0].value);
                if !field.starts_with('@') && differ {
                    out.push(Conflict::Values {
                        thing: thing.id.clone(),
                        field: field.clone(),
                        versions: held.iter().filter_map(|h| self.version(h)).collect(),
                    });
                }
            }
        });
        out
    }

    fn version(&self, held: &Held) -> Option<Version> {
        let change = self.change(&held.id)?;
        Some(Version {
            value: held.value.clone(),
            id: held.id.clone(),
            who: change.who.clone(),
            when: change.when,
        })
    }

    /// Settles a field that was changed in several places: it holds `value`
    /// from now on.
    pub fn settle(
        &mut self,
        who: &str,
        when: u64,
        thing: &str,
        field: &str,
        value: Value,
    ) -> Option<Id> {
        let edit = edit(thing, field, value);
        self.write(who, when, &self.seen.clone(), vec![edit])
    }

    /// Settles a thing that was deleted in one place and changed in another.
    pub fn settle_deleted(&mut self, who: &str, when: u64, thing: &str, keep: bool) -> Option<Id> {
        self.settle(who, when, thing, GONE, Value::Bool(!keep))
    }

    /// Takes back one change, whoever made it, as far as nobody has changed
    /// the same again since. Gives the change that does it.
    pub fn undo(&mut self, who: &str, when: u64, id: &Id) -> Option<Id> {
        let change = self.change(id)?;
        let new: BTreeSet<&str> = change
            .edits
            .iter()
            .map(|e| e.thing.as_str())
            .filter(|t| self.first_change(t).is_some_and(|c| c.id == *id))
            .collect();
        let mut edits = Vec::new();
        for thing in &new {
            // What was added goes as a whole, unless someone worked on it.
            if !self.is_gone(thing) && !self.worked_on(thing, &[change]) {
                edits.push(edit(thing, GONE, true.into()));
            }
        }
        for done in &change.edits {
            if new.contains(done.thing.as_str()) {
                continue;
            }
            let held = self.things.get(&done.thing)?.get(&done.field)?;
            if held.first().is_none_or(|h| h.id != *id) {
                continue;
            }
            let value = self.before(change, &done.thing, &done.field);
            let value = match done.field.as_str() {
                GONE => value.unwrap_or(Value::Bool(false)),
                _ => value.unwrap_or_default(),
            };
            if value != done.value {
                edits.push(edit(&done.thing, &done.field, value));
            }
        }
        self.write(who, when, &self.seen.clone(), edits)
    }

    /// The change a thing came with.
    fn first_change(&self, thing: &str) -> Option<&Change> {
        // Its identity says so, except for one in no other that the program
        // named itself.
        let mut parts = thing.split(':');
        if let (Some(computer), Some(number), Some(_)) = (parts.next(), parts.next(), parts.next())
            && let Ok(number) = number.parse()
        {
            return self.change(&Id(computer.to_string(), number));
        }
        let has = |c: &&Change| c.edits.iter().any(|e| e.thing == thing);
        self.changes.iter().find(has)
    }

    /// What a field held for the maker of `change`, before it.
    fn before(&self, change: &Change, thing: &str, field: &str) -> Option<Value> {
        let known: Vec<(&Change, &Value)> = self
            .changes
            .iter()
            .filter(|c| c.id != change.id && change.knew(&c.id))
            .flat_map(|c| c.edits.iter().map(move |e| (c, e)))
            .filter(|(_, e)| e.thing == thing && e.field == field)
            .map(|(c, e)| (c, &e.value))
            .collect();
        let newest = known
            .iter()
            .filter(|(c, _)| !known.iter().any(|(o, _)| o.id != c.id && o.knew(&c.id)))
            .max_by(|(a, _), (b, _)| (a.time, &a.id).cmp(&(b.time, &b.id)));
        newest.map(|(_, value)| (*value).clone())
    }

    /// Everything as it was for someone who knew only `seen`. To go back to
    /// it, record the difference between now and what this gives.
    pub fn back_at(&self, seen: &Seen) -> Copy {
        let mut copy = Copy::new(self.computer.clone());
        let known = |c: &&Change| seen.get(&c.id.0).copied().unwrap_or(0) >= c.id.1;
        copy.take(self.changes.iter().filter(known).cloned());
        copy
    }

    /// A fingerprint of everything that shows, and of what is left to
    /// decide. Two copies with the same one have the same content.
    pub fn fingerprint(&self) -> String {
        let mut hash = Sha256::new();
        for top in self.top() {
            let text = serde_json::to_string(&self.get(&top)).unwrap_or_default();
            hash.update(text.as_bytes());
            for conflict in self.conflicts(&top) {
                hash.update(format!("{conflict:?}").as_bytes());
            }
        }
        hash.finalize()[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

fn edit(thing: &str, field: &str, value: Value) -> Edit {
    Edit {
        thing: thing.to_string(),
        field: field.to_string(),
        value,
    }
}

/// Finds what is different between two states of a thing.
struct Recorder<'a> {
    copy: &'a Copy,
    number: u64,
    fresh: usize,
    edits: Vec<Edit>,
}

impl Recorder<'_> {
    fn set(&mut self, thing: &str, field: &str, value: Value) {
        self.edits.push(edit(thing, field, value));
    }

    /// `place` is the thing it is in, the list, and the place there, for one
    /// that is new in the list.
    fn thing(
        &mut self,
        old: Option<&Thing>,
        new: &mut Thing,
        place: Option<(&str, &str, &String)>,
    ) {
        if new.id.is_empty() {
            self.fresh += 1;
            new.id = format!("{}:{}:{}", self.copy.computer, self.number, self.fresh);
        }
        // One that comes back, as from an undo, is compared with what it
        // was.
        let known = self.copy.things.get(&new.id);
        if let Some((outer, list, at)) = place {
            if known.is_none() {
                self.set(&new.id, IN, Value::from(vec![outer, list]));
            }
            self.set(&new.id, AT, at.as_str().into());
        }
        let mut before = old.cloned();
        if let (None, Some(known)) = (old, known) {
            let of = |(field, held): (&String, &Vec<Held>)| {
                Some((field.clone(), held.first()?.value.clone()))
            };
            before = Some(Thing {
                id: new.id.clone(),
                fields: known
                    .iter()
                    .filter(|(f, _)| !f.starts_with('@'))
                    .filter_map(of)
                    .filter(|(_, v)| !v.is_null())
                    .collect(),
                lists: BTreeMap::new(),
            });
            self.set(&new.id, GONE, false.into());
            // What else was in it when it went stays away.
            let here: BTreeSet<String> =
                new.lists.values().flatten().map(|t| t.id.clone()).collect();
            for inner in self.copy.inside.get(&new.id).into_iter().flatten() {
                if !here.contains(inner) && !self.copy.is_gone(inner) {
                    self.set(inner, GONE, true.into());
                }
            }
        }
        let nothing = Thing::default();
        let is_new = before.is_none();
        let before = before.as_ref().unwrap_or(&nothing);
        for (field, value) in &new.fields {
            if before.fields.get(field) != Some(value) {
                self.set(&new.id, field, value.clone());
            }
        }
        for field in before.fields.keys() {
            if !new.fields.contains_key(field) {
                self.set(&new.id, field, Value::Null);
            }
        }
        // An empty new one leaves a trace too.
        if is_new && new.fields.is_empty() && place.is_none() {
            self.set(&new.id, GONE, false.into());
        }
        let id = new.id.clone();
        for (name, list) in &before.lists {
            let now = new.lists.get(name).map(Vec::as_slice).unwrap_or_default();
            for gone in list.iter().filter(|o| !now.iter().any(|n| n.id == o.id)) {
                self.set(&gone.id, GONE, true.into());
            }
        }
        for (name, list) in &mut new.lists {
            let old = before
                .lists
                .get(name)
                .map(Vec::as_slice)
                .unwrap_or_default();
            self.list(&id, name, old, list);
        }
    }

    fn list(&mut self, outer: &str, name: &str, old: &[Thing], new: &mut [Thing]) {
        let was: BTreeMap<&str, usize> = old
            .iter()
            .enumerate()
            .map(|(n, thing)| (thing.id.as_str(), n))
            .collect();
        let places: Vec<Option<usize>> = new
            .iter()
            .map(|thing| was.get(thing.id.as_str()).copied())
            .collect();
        let stays = in_order(&places);
        let copy = self.copy;
        let now = |thing: &Thing| copy.value(&thing.id, AT).and_then(Value::as_str);
        // The place of the next one that stays, for each.
        let mut next: Vec<Option<String>> = vec![None; new.len()];
        let mut after = None;
        for n in (0..new.len()).rev() {
            next[n] = after.clone();
            if stays[n] {
                after = now(&new[n]).map(str::to_string);
            }
        }
        let mut last: Option<String> = None;
        for (n, thing) in new.iter_mut().enumerate() {
            let before = places[n].map(|p| &old[p]);
            if stays[n] {
                last = now(thing).map(str::to_string).or(last);
                self.thing(before, thing, None);
                continue;
            }
            let at = place::between(last.as_deref(), next[n].as_deref(), &copy.computer);
            if before.is_some() {
                self.set(&thing.id, AT, at.as_str().into());
                self.thing(before, thing, None);
            } else {
                self.thing(None, thing, Some((outer, name, &at)));
            }
            last = Some(at);
        }
    }
}

/// The most entries that are already in order, so that as few as possible
/// have to move. `None` is a new one.
fn in_order(places: &[Option<usize>]) -> Vec<bool> {
    // For each length, the entry that ends such a run with the lowest place.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = vec![None; places.len()];
    for (n, place) in places.iter().enumerate() {
        if place.is_none() {
            continue;
        }
        let length = ends.partition_point(|e| places[*e] < *place);
        before[n] = length.checked_sub(1).map(|l| ends[l]);
        if length == ends.len() {
            ends.push(n);
        } else {
            ends[length] = n;
        }
    }
    let mut out = vec![false; places.len()];
    let mut at = ends.last().copied();
    while let Some(n) = at {
        out[n] = true;
        at = before[n];
    }
    out
}

#[cfg(test)]
mod tests;
