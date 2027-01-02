use serde_json::json;

use super::*;

/// A run of show with slides, each with boxes.
fn slide(text: &str) -> Thing {
    let mut one = Thing::default();
    one.fields.insert("text".into(), text.into());
    one
}

fn show(texts: &[&str]) -> Thing {
    let mut show = Thing {
        id: "show".into(),
        ..Thing::default()
    };
    show.fields.insert("name".into(), "Sunday".into());
    let slides = texts.iter().map(|t| slide(t)).collect();
    show.lists.insert("slides".into(), slides);
    show
}

fn texts(copy: &Copy) -> Vec<String> {
    let show = copy.get("show").unwrap_or_default();
    let slides = show.lists.get("slides").cloned().unwrap_or_default();
    let text = |s: &Thing| s.fields["text"].as_str().unwrap().to_string();
    slides.iter().map(text).collect()
}

/// Changes the run of show on one computer as its program would.
fn work(copy: &mut Copy, when: u64, f: impl FnOnce(&mut Thing)) -> Option<Id> {
    let old = copy.get("show");
    let mut new = old.clone().unwrap();
    f(&mut new);
    let (who, after) = (copy.computer().to_string(), copy.seen().clone());
    copy.record(&who, when, &after, old.as_ref(), Some(&mut new))
}

fn slides(show: &mut Thing) -> &mut Vec<Thing> {
    show.lists.get_mut("slides").unwrap()
}

fn meet(a: &mut Copy, b: &mut Copy) {
    let (to_a, to_b) = (b.missing(a.seen()), a.missing(b.seen()));
    a.take(to_a);
    b.take(to_b);
    assert_eq!(a.seen(), b.seen());
    assert_eq!(a.fingerprint(), b.fingerprint());
}

/// Two computers with the same run of show.
fn two(start: &[&str]) -> (Copy, Copy) {
    let (mut a, mut b) = (Copy::new("Booth"), Copy::new("Home1"));
    let none = Seen::new();
    a.record("Anna", 1, &none, None, Some(&mut show(start)));
    meet(&mut a, &mut b);
    (a, b)
}

#[test]
fn different_slides_and_different_fields_both_stay() {
    let (mut a, mut b) = two(&["one", "two", "three"]);
    work(&mut a, 10, |s| {
        slides(s)[0].fields.insert("text".into(), "ONE".into());
        slides(s).insert(1, slide("new by a"));
    });
    work(&mut b, 11, |s| {
        slides(s)[1].fields.insert("text".into(), "TWO".into());
        slides(s)[0].fields.insert("color".into(), "red".into());
        s.fields.insert("name".into(), "Easter".into());
        slides(s).push(slide("new by b"));
    });
    meet(&mut a, &mut b);
    assert_eq!(texts(&a), ["ONE", "new by a", "TWO", "three", "new by b"]);
    let show = a.get("show").unwrap();
    assert_eq!(show.fields["name"], "Easter");
    assert_eq!(show.lists["slides"][0].fields["color"], "red");
    assert!(a.conflicts("show").is_empty());
}

#[test]
fn the_same_words_changed_twice_are_both_kept() {
    let (mut a, mut b) = two(&["one"]);
    work(&mut a, 10, |s| {
        slides(s)[0].fields.insert("text".into(), "from a".into());
    });
    work(&mut b, 12, |s| {
        slides(s)[0].fields.insert("text".into(), "from b".into());
    });
    meet(&mut a, &mut b);
    assert_eq!(texts(&a), ["from b"]);
    let conflicts = a.conflicts("show");
    let [
        Conflict::Values {
            thing,
            field,
            versions,
        },
    ] = &conflicts[..]
    else {
        panic!("{conflicts:?}");
    };
    let values: Vec<_> = versions.iter().map(|v| (&v.value, &*v.who)).collect();
    assert_eq!(
        values,
        [(&json!("from b"), "Home1"), (&json!("from a"), "Booth")]
    );
    // Someone picks the other one, and everybody has it.
    a.settle("Anna", 20, thing, field, versions[1].value.clone());
    meet(&mut a, &mut b);
    assert_eq!(texts(&b), ["from a"]);
    assert!(b.conflicts("show").is_empty());
}

#[test]
fn the_same_change_twice_is_no_conflict() {
    let (mut a, mut b) = two(&["one"]);
    for copy in [&mut a, &mut b] {
        work(copy, 10, |s| {
            slides(s)[0].fields.insert("text".into(), "same".into());
        });
    }
    meet(&mut a, &mut b);
    assert!(a.conflicts("show").is_empty());
}

#[test]
fn work_is_never_lost_to_a_delete() {
    let (mut a, mut b) = two(&["one", "two", "three"]);
    work(&mut a, 30, |s| {
        slides(s).remove(0);
        slides(s).remove(0);
    });
    work(&mut b, 12, |s| {
        slides(s)[0].fields.insert("text".into(), "better".into());
    });
    meet(&mut a, &mut b);
    assert_eq!(texts(&a), ["better", "three"]);
    let conflicts = a.conflicts("show");
    let [Conflict::Deleted { thing, by }] = &conflicts[..] else {
        panic!("{conflicts:?}");
    };
    assert_eq!(by.who, "Booth");
    let (mut c, mut d) = (a.clone(), b.clone());
    a.settle_deleted("Anna", 40, thing, true);
    meet(&mut a, &mut b);
    assert_eq!(texts(&b), ["better", "three"]);
    assert!(b.conflicts("show").is_empty());
    // Or it goes after all.
    c.settle_deleted("Anna", 40, thing, false);
    meet(&mut c, &mut d);
    assert_eq!(texts(&d), ["three"]);
    assert!(d.conflicts("show").is_empty());
}

#[test]
fn a_deleted_run_of_show_stays_when_a_slide_was_added() {
    let (mut a, mut b) = two(&["one"]);
    let (old, after) = (a.get("show"), a.seen().clone());
    a.record("Anna", 10, &after, old.as_ref(), None);
    assert!(a.top().is_empty());
    work(&mut b, 9, |s| slides(s).push(slide("two")));
    meet(&mut a, &mut b);
    assert_eq!(texts(&a), ["one", "two"]);
    assert!(matches!(
        a.conflicts("show")[..],
        [Conflict::Deleted { .. }]
    ));
}

#[test]
fn moving_takes_the_changes_along() {
    let (mut a, mut b) = two(&["one", "two", "three", "four"]);
    work(&mut a, 10, |s| {
        let moved = slides(s).remove(3);
        slides(s).insert(0, moved);
    });
    assert_eq!(a.history().last().unwrap().edits.len(), 1);
    work(&mut b, 11, |s| {
        slides(s)[3].fields.insert("text".into(), "FOUR".into());
        slides(s).swap(0, 1);
    });
    meet(&mut a, &mut b);
    assert_eq!(texts(&a), ["FOUR", "two", "one", "three"]);
}

#[test]
fn slides_added_in_one_place_by_two_stay_together() {
    let (mut a, mut b) = two(&["first", "last"]);
    for (copy, name) in [(&mut a, "a"), (&mut b, "b")] {
        for n in 1..=3 {
            work(copy, 10 + n, |s| {
                slides(s).insert(n as usize, slide(&format!("{name}{n}")));
            });
        }
    }
    meet(&mut a, &mut b);
    assert_eq!(
        texts(&a),
        ["first", "a1", "a2", "a3", "b1", "b2", "b3", "last"]
    );
}

#[test]
fn what_came_in_while_someone_edits_is_combined() {
    let (mut a, mut b) = two(&["one", "two"]);
    // The program on a has the run of show open.
    let (open, seen) = (a.get("show").unwrap(), a.seen().clone());
    work(&mut b, 5, |s| {
        slides(s)[0].fields.insert("text".into(), "b".into());
        slides(s)[1].fields.insert("text".into(), "TWO".into());
        slides(s).push(slide("three"));
    });
    meet(&mut a, &mut b);
    let mut new = open.clone();
    slides(&mut new)[0].fields.insert("text".into(), "a".into());
    a.record("Anna", 20, &seen, Some(&open), Some(&mut new));
    meet(&mut a, &mut b);
    assert_eq!(texts(&b), ["a", "TWO", "three"]);
    assert_eq!(b.conflicts("show").len(), 1);
}

#[test]
fn undo_takes_back_one_change_and_leaves_later_ones() {
    let (mut a, _) = two(&["one", "two", "three"]);
    let first = work(&mut a, 10, |s| {
        slides(s)[0].fields.insert("text".into(), "ONE".into());
        slides(s)[1].fields.insert("text".into(), "TWO".into());
        slides(s).remove(2);
        slides(s).push(slide("four"));
    })
    .unwrap();
    work(&mut a, 11, |s| {
        slides(s)[1].fields.insert("text".into(), "later".into());
    });
    let undo = a.undo("Anna", 12, &first).unwrap();
    assert_eq!(texts(&a), ["one", "later", "three"]);
    // And the undo can be undone.
    a.undo("Anna", 13, &undo);
    assert_eq!(texts(&a), ["ONE", "later", "four"]);
    // What was added and then worked on stays.
    let added = work(&mut a, 14, |s| slides(s).push(slide("five"))).unwrap();
    work(&mut a, 15, |s| {
        slides(s)[3].fields.insert("text".into(), "5".into());
    });
    assert_eq!(a.undo("Anna", 16, &added), None);
}

#[test]
fn a_deleted_run_of_show_comes_back_whole() {
    let (mut a, mut b) = two(&["one", "two"]);
    let (old, after) = (a.get("show"), a.seen().clone());
    let gone = a.record("Anna", 10, &after, old.as_ref(), None).unwrap();
    meet(&mut a, &mut b);
    assert!(b.get("show").is_none());
    b.undo("Ben", 11, &gone);
    meet(&mut a, &mut b);
    assert_eq!(texts(&a), ["one", "two"]);
    assert!(a.conflicts("show").is_empty());
}

#[test]
fn going_back_to_an_earlier_day() {
    let (mut a, _) = two(&["one", "two", "three"]);
    let then = a.seen().clone();
    work(&mut a, 10, |s| {
        slides(s).remove(0);
        slides(s).swap(0, 1);
        slides(s)[0].fields.insert("text".into(), "3".into());
        slides(s).push(slide("four"));
    });
    let mut old = a.back_at(&then).get("show").unwrap();
    let (now, after) = (a.get("show"), a.seen().clone());
    a.record("Anna", 20, &after, now.as_ref(), Some(&mut old));
    assert_eq!(texts(&a), ["one", "two", "three"]);
}

/// The same numbers every time.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % sides.max(1)
    }
}

/// One random change, such as an operator makes, to a list of things.
fn meddle(list: &mut Vec<Thing>, dice: &mut Dice, word: &mut u32, deep: bool) {
    *word += 1;
    let at = dice.roll(list.len());
    match dice.roll(if list.is_empty() { 1 } else { 9 }) {
        0 | 1 => {
            let mut new = slide(&format!("w{word}"));
            if deep {
                new.lists.insert(
                    "boxes".into(),
                    vec![slide(&format!("x{word}")), slide(&format!("y{word}"))],
                );
            }
            list.insert(dice.roll(list.len() + 1), new);
        }
        2 => {
            list.remove(at);
        }
        3 => {
            let moved = list.remove(at);
            list.insert(dice.roll(list.len() + 1), moved);
        }
        4 => {
            list[at].fields.remove("color");
        }
        5 => {
            let color = json!(format!("c{}", dice.roll(3)));
            list[at].fields.insert("color".into(), color);
        }
        6 | 7 if deep => {
            let boxes = list[at].lists.entry("boxes".into()).or_default();
            meddle(boxes, dice, word, false);
        }
        _ => {
            let text = json!(format!("w{word}"));
            list[at].fields.insert("text".into(), text);
        }
    }
}

/// What a computer's program has open: what was known then, and the state.
type Open = (Seen, Vec<Thing>);

fn open(copy: &Copy) -> Open {
    let all = copy.top().iter().filter_map(|t| copy.get(t)).collect();
    (copy.seen().clone(), all)
}

/// Every value a change gave is still there, or someone who knew it changed
/// it, or it went with a delete by someone who knew it.
fn nothing_lost(copy: &Copy) {
    for change in copy.history() {
        for done in change.edits.iter().filter(|e| !e.field.starts_with('@')) {
            let held = &copy.things[&done.thing][&done.field];
            let replaced = copy.history().iter().any(|c| {
                let same = |e: &Edit| e.thing == done.thing && e.field == done.field;
                c.id != change.id && c.knew(&change.id) && c.edits.iter().any(same)
            });
            assert!(replaced || held.iter().any(|h| h.id == change.id));
            // Whatever it is in that is gone was deleted by one who knew.
            let mut at = Some(done.thing.as_str());
            while let Some(thing) = at {
                if !replaced && copy.is_gone(thing) {
                    let deletes = copy.deletes(thing);
                    assert!(
                        deletes.iter().any(|d| d.knew(&change.id)) || {
                            // Or a box in it went on its own before.
                            let mut inner = done.thing.as_str();
                            let mut gone = false;
                            while inner != thing {
                                gone |= copy.is_gone(inner);
                                inner = copy.value(inner, IN).unwrap()[0].as_str().unwrap();
                            }
                            gone
                        }
                    );
                }
                at = copy.value(thing, IN).and_then(|v| v[0].as_str());
            }
        }
    }
}

fn play(seed: u64, computers: usize, rounds: usize) {
    let mut dice = Dice(seed * 7919 + 1);
    let mut word = 0;
    let mut copies: Vec<Copy> = (0..computers)
        .map(|n| Copy::new(format!("{n}abc{n}")))
        .collect();
    let mut opened: Vec<Open> = copies.iter().map(open).collect();
    for round in 0..rounds {
        let n = dice.roll(computers);
        // Clocks are wrong by minutes, each its own way.
        let when = (round * 1000 + n * 90_000) as u64;
        let copy = &mut copies[n];
        match dice.roll(12) {
            // Someone works, perhaps on something opened a while ago.
            0..=6 => {
                let (seen, all) = &mut opened[n];
                let at = dice.roll(all.len());
                if all.is_empty() || (all.len() < 4 && dice.roll(12) == 0) {
                    let mut new = show(&["a", "b"]);
                    new.id = if dice.roll(2) == 0 {
                        String::new()
                    } else {
                        format!("show {n} {round}")
                    };
                    copy.record("x", when, seen, None, Some(&mut new));
                    all.push(new);
                } else if dice.roll(25) == 0 {
                    let old = all.remove(at);
                    copy.record("x", when, seen, Some(&old), None);
                } else {
                    let old = all[at].clone();
                    for _ in 0..1 + dice.roll(4) {
                        let slides = all[at].lists.entry("slides".into()).or_default();
                        meddle(slides, &mut dice, &mut word, true);
                    }
                    copy.record("x", when, seen, Some(&old), Some(&mut all[at]));
                }
            }
            // Some of the changes of another arrive, mixed up, some twice.
            7 | 8 => {
                let from = dice.roll(computers);
                let mut some = copies[from].missing(&Seen::new());
                for i in (1..some.len()).rev() {
                    some.swap(i, dice.roll(i + 1));
                }
                let most = dice.roll(some.len() + 1);
                some.truncate(most);
                some.extend(some.clone().into_iter().take(3));
                copies[n].take(some);
            }
            // All of them arrive.
            9 => {
                let from = dice.roll(computers);
                let some = copies[from].missing(copies[n].seen());
                copies[n].take(some);
                assert_eq!(copies[from].missing(copies[n].seen()), []);
            }
            10 => {
                let known = copy.history().len();
                if known > 0 {
                    let id = copy.history()[known - 1 - dice.roll(known.min(5))]
                        .id
                        .clone();
                    copy.undo("x", when, &id);
                    opened[n] = open(copy);
                }
            }
            // The program gets what is new.
            _ => opened[n] = open(copy),
        }
    }
    // Everybody meets.
    for _ in 0..2 {
        for n in 0..computers {
            let (from, to) = (n, (n + 1) % computers);
            let some = copies[from].missing(copies[to].seen());
            copies[to].take(some);
        }
    }
    let first = copies[0].clone();
    nothing_lost(&first);
    for copy in &copies {
        assert_eq!(copy.waiting(), 0);
        assert_eq!(copy.seen(), first.seen(), "seed {seed}");
        let content = |c: &Copy| c.top().iter().map(|t| c.get(t)).collect::<Vec<_>>();
        assert_eq!(content(copy), content(&first), "seed {seed}");
        assert_eq!(copy.fingerprint(), first.fingerprint(), "seed {seed}");
    }
    // Recording what is there already changes nothing.
    let mut again = first.clone();
    for top in first.top() {
        let old = first.get(&top);
        let seen = first.seen().clone();
        let same = again.record("x", 0, &seen, old.as_ref(), old.clone().as_mut());
        assert_eq!(same, None);
    }
}

#[test]
fn computers_that_meet_by_chance_end_up_the_same() {
    for seed in 1..=400 {
        play(seed, 2 + (seed % 4) as usize, 60);
    }
}

#[test]
fn a_long_time_of_work_ends_up_the_same() {
    play(9001, 5, 700);
}

/// What the program sees right after recording is what it had.
#[test]
fn recording_gives_back_what_was_recorded() {
    for seed in 1..=150 {
        let mut dice = Dice(seed * 104_729);
        let (mut copy, mut word) = (Copy::new("Booth"), 0);
        let mut now = show(&["a", "b", "c"]);
        copy.record("x", 1, &Seen::new(), None, Some(&mut now));
        for when in 0..40 {
            let old = copy.get("show").unwrap();
            let mut new = old.clone();
            for _ in 0..1 + dice.roll(6) {
                let slides = new.lists.entry("slides".into()).or_default();
                meddle(slides, &mut dice, &mut word, true);
            }
            let seen = copy.seen().clone();
            copy.record("x", when, &seen, Some(&old), Some(&mut new));
            // An empty list and none are the same.
            let tidy = |mut show: Thing| {
                show.lists.retain(|_, l| !l.is_empty());
                for slide in show.lists.values_mut().flatten() {
                    slide.lists.retain(|_, l| !l.is_empty());
                }
                show
            };
            assert_eq!(tidy(copy.get("show").unwrap()), tidy(new), "seed {seed}");
        }
    }
}

#[test]
#[ignore = "only to measure"]
fn a_big_library() {
    let mut copy = Copy::new("Booth");
    let start = std::time::Instant::now();
    for n in 0..2000 {
        let mut song = show(&["a line of words that is about as long"; 12]);
        song.id = format!("song{n}");
        for s in slides(&mut song) {
            s.lists.insert("boxes".into(), vec![slide("words"); 3]);
        }
        copy.record("x", n, &Seen::new(), None, Some(&mut song));
    }
    println!("record {:?}", start.elapsed());
    let text = serde_json::to_string(copy.history()).unwrap();
    println!("{} MB", text.len() / 1_000_000);
    let start = std::time::Instant::now();
    let mut other = Copy::new("Home1");
    other.take(copy.missing(&Seen::new()));
    println!("take {:?}", start.elapsed());
    let start = std::time::Instant::now();
    other.fingerprint();
    println!("fingerprint {:?}", start.elapsed());
}
