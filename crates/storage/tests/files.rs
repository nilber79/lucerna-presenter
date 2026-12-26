//! Saving, opening and recovering real files in a temporary folder.

use std::fs;

use lucerna_core::{Item, MediaRef, Presentation, Slide, Song, SongPart, Step};
use lucerna_storage::{StorageError, missing_media, open, recovery, save};

fn sample(dir: &std::path::Path) -> Presentation {
    let beside = dir.join("media").join("intro.mp4");
    Presentation::new(
        7,
        "Sunday Service",
        vec![
            Item::new(
                1,
                "Welcome",
                vec![
                    Slide::text(1, "Welcome\nto church").with_stage_notes("Smile"),
                    Slide::text(2, "")
                        .with_background(MediaRef::looping(beside.to_string_lossy().into_owned())),
                ],
            ),
            Item::new(
                2,
                "Lyrics page",
                vec![Slide::text(1, "").with_background(MediaRef {
                    looping: false,
                    trim_db: -6,
                    ..MediaRef::once("https://example.com/lyrics")
                })],
            ),
        ],
    )
}

#[test]
fn save_and_open_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Sunday Service.lucerna");
    let presentation = sample(dir.path());
    save(&path, &presentation).unwrap();
    assert_eq!(open(&path).unwrap(), presentation);

    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"schema_version\": 3"));
    assert!(text.contains("\"path\": \"media/intro.mp4\""), "{text}");
    assert!(text.contains("\"trim_db\": -6"), "{text}");
    assert!(!dir.path().join(".Sunday Service.lucerna.saving").exists());
}

#[test]
fn songs_round_trip_with_their_arrangement() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Songs.lucerna");
    let mut song = Song::new(vec![
        SongPart::new("Verse 1", "one\ntwo\nthree"),
        SongPart::new("Chorus", "sing\nloud"),
    ])
    .with_arrangement(vec![0, 1, 1])
    .with_background(MediaRef::looping("https://example.com/loop").with_trim(-3));
    song.set_lines_per_slide(3);
    let presentation = Presentation::new(1, "Songs", vec![Item::song(1, "A song", song)]);
    save(&path, &presentation).unwrap();
    let opened = open(&path).unwrap();
    assert_eq!(opened, presentation);
    assert_eq!(opened.items[0].slides.len(), 3);
    assert_eq!(opened.items[0].slide_label(2), "Chorus");
}

#[test]
fn moving_the_folder_keeps_media_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.lucerna");
    save(&path, &sample(dir.path())).unwrap();

    let moved = tempfile::tempdir().unwrap();
    let new_path = moved.path().join("a.lucerna");
    fs::copy(&path, &new_path).unwrap();
    let opened = open(&new_path).unwrap();
    let background = opened.items[0].slides[1].background.as_ref().unwrap();
    assert_eq!(
        background.path,
        moved
            .path()
            .join("media")
            .join("intro.mp4")
            .to_string_lossy()
    );
}

#[test]
fn a_crash_during_save_leaves_the_old_file_intact() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.lucerna");
    let first = sample(dir.path());
    save(&path, &first).unwrap();

    // A crash after writing part of the temporary file and before the
    // rename: the leftover is ignored and the saved file still opens.
    fs::write(dir.path().join(".a.lucerna.saving"), b"{\"schema_ver").unwrap();
    assert_eq!(open(&path).unwrap(), first);

    // The next save replaces the leftover and the file.
    let mut second = first.clone();
    second.name = "Evening".into();
    save(&path, &second).unwrap();
    assert_eq!(open(&path).unwrap().name, "Evening");
    assert!(!dir.path().join(".a.lucerna.saving").exists());
}

#[test]
fn a_failed_save_keeps_the_old_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.lucerna");
    save(&path, &sample(dir.path())).unwrap();
    let before = fs::read(&path).unwrap();
    // The temporary file can't be created where a folder of that name is.
    fs::create_dir(dir.path().join(".a.lucerna.saving")).unwrap();
    assert!(matches!(
        save(&path, &Presentation::new(1, "x", vec![])),
        Err(StorageError::Io { .. })
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn corrupt_and_future_files_are_refused_clearly() {
    let dir = tempfile::tempdir().unwrap();
    let corrupt = dir.path().join("bad.lucerna");
    fs::write(&corrupt, b"this is not json").unwrap();
    let error = open(&corrupt).unwrap_err();
    assert!(matches!(error, StorageError::Corrupt(_)));
    assert!(
        error
            .to_string()
            .contains("not a readable Lucerna presentation")
    );

    let wrong_shape = dir.path().join("shape.lucerna");
    fs::write(
        &wrong_shape,
        br#"{"schema_version": 1, "presentation": {"name": 5}}"#,
    )
    .unwrap();
    assert!(matches!(open(&wrong_shape), Err(StorageError::Corrupt(_))));

    let future = dir.path().join("future.lucerna");
    fs::write(&future, br#"{"schema_version": 99, "presentation": {}}"#).unwrap();
    let error = open(&future).unwrap_err();
    assert!(matches!(error, StorageError::TooNew { found: 99, .. }));
    assert!(error.to_string().contains("newer Lucerna Presenter"));
}

#[test]
fn version_1_fixture_still_opens() {
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("v1.lucerna");
    let opened = open(&fixture).unwrap();
    assert_eq!(opened.name, "Fixture service");
    assert_eq!(opened.items.len(), 1);
    assert_eq!(opened.items[0].slides[0].stage_notes, "Stage only");
}

#[test]
fn missing_media_is_listed_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut presentation = sample(dir.path());
    let again = presentation.items[0].slides[1].clone();
    presentation.items[1].slides.push(again);
    let missing = missing_media(&presentation);
    assert_eq!(missing.len(), 1);
    assert!(missing[0].ends_with("intro.mp4"));
}

#[test]
fn recovery_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("recovery");
    let presentation = sample(dir.path());
    let original = dir.path().join("Sunday Service.lucerna");

    let file = recovery::autosave(&folder, &presentation, Some(&original)).unwrap();
    fs::write(folder.join("junk.recovery"), b"nope").unwrap();

    let (found, broken) = recovery::list(&folder);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].presentation, presentation);
    assert_eq!(found[0].original.as_deref(), Some(original.as_path()));
    assert_eq!(broken.len(), 1);

    recovery::discard(&file).unwrap();
    recovery::discard(&file).unwrap();
    assert!(recovery::list(&folder).0.is_empty());
}

#[test]
fn library_presentations_save_list_rename_and_open() {
    use lucerna_core::{Song, SongPart};
    use lucerna_storage::library;

    let dir = tempfile::tempdir().unwrap();
    let mut song = lucerna_core::Item::song(
        1,
        "Amazing Grace",
        Song::new(vec![SongPart::new("Verse 1", "Amazing grace\nhow sweet")]),
    );
    song.library_id = Some("abc".into());
    song.tags = vec!["Hymn".into()];
    let path = library::save(dir.path(), &song).unwrap();
    assert!(path.ends_with("Amazing Grace.lucpres"));

    // Another presentation with the same name gets a numbered file.
    let mut other = lucerna_core::Item::new(2, "Amazing Grace", vec![]);
    other.library_id = Some("def".into());
    let other_path = library::save(dir.path(), &other).unwrap();
    assert!(other_path.ends_with("Amazing Grace (2).lucpres"));

    // Renaming moves the file; the link stays.
    song.name = "Amazing Grace (Chris Tomlin)".into();
    let renamed = library::save(dir.path(), &song).unwrap();
    assert!(!path.exists() || path == other_path);
    let entries = library::list(dir.path());
    assert_eq!(entries.len(), 2);
    let entry = entries.iter().find(|e| e.library_id == "abc").unwrap();
    assert_eq!(entry.path, renamed);
    assert_eq!(entry.kind, "Song");
    assert_eq!(entry.first_line, "Amazing grace");
    assert!(entry.matches("grace hymn"));
    assert!(!entry.matches("christmas"));

    let opened = library::find(dir.path(), "abc").unwrap();
    assert_eq!(opened, song);
}

#[test]
fn many_presentations_come_in_at_once_and_only_once() {
    use lucerna_core::{Item, Song, SongPart};
    use lucerna_storage::library;
    let folder = tempfile::tempdir().expect("a temporary folder");
    let song = |id: &str, name: &str, words: &str| {
        let mut item = Item::song(1, name, Song::new(vec![SongPart::new("Verse 1", words)]));
        item.library_id = Some(id.into());
        item
    };
    let songs = [
        song("a", "First Light", "One bright\nmorning"),
        song("b", "First Light", "Other words"),
        song("c", "first light", "one  bright\nMorning"),
    ];
    let (added, before) = library::add_new(folder.path(), &songs).expect("they are saved");
    assert_eq!((added.len(), before), (2, 1));
    let (added, before) = library::add_new(folder.path(), &songs).expect("nothing new");
    assert_eq!((added.len(), before), (0, 3));
    let list = library::list(folder.path());
    assert_eq!(list.len(), 2);
    let ranks = |query: &str| {
        list.iter()
            .filter_map(|e| e.rank(query))
            .collect::<Vec<_>>()
    };
    assert_eq!(ranks("light first"), [0, 0]);
    assert_eq!(ranks("bright morning"), [2]);
    assert_eq!(ranks("light other"), [3]);
}

#[test]
fn what_a_slide_does_when_it_comes_on_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("steps.lucerna");
    let mut presentation = sample(dir.path());
    presentation.items[0].slides[0].cue.steps = vec![
        Step::ClearAll,
        Step::SetLayout(2, "custom:Announcements".into()),
        Step::PlaySound(dir.path().join("bell.mp3").to_string_lossy().into_owned()),
    ];
    save(&path, &presentation).unwrap();
    assert_eq!(open(&path).unwrap(), presentation);

    // Up to 0.2.7 a slide ran one action.
    let old = fs::read_to_string(&path).unwrap();
    let mut file: serde_json::Value = serde_json::from_str(&old).unwrap();
    file["presentation"]["items"][0]["slides"][0]["cue"] = serde_json::json!({ "action": 4 });
    fs::write(&path, file.to_string()).unwrap();
    assert_eq!(
        open(&path).unwrap().items[0].slides[0].cue.steps,
        [Step::RunAction(4)]
    );
}
