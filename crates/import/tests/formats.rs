//! One small file per program, written the way that program writes it.

use std::path::{Path, PathBuf};

use base64::Engine;
use lucerna_core::Item;
use lucerna_import::read;

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().expect("a temporary folder")
}

fn write(folder: &Path, name: &str, contents: impl AsRef<[u8]>) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, contents).expect("the file is written");
    path
}

fn one(name: &str, contents: impl AsRef<[u8]>) -> Item {
    let folder = folder();
    let path = write(folder.path(), name, contents);
    let mut read = read(&[path]);
    assert_eq!(read.skipped, vec![], "{name}");
    assert_eq!(read.items.len(), 1, "{name}");
    read.items.remove(0)
}

/// The parts as "Name: words" with "/" for a new line, "//" a new slide.
fn parts(item: &Item) -> Vec<String> {
    let song = item.song.as_ref().expect("a song");
    song.parts
        .iter()
        .map(|p| format!("{}: {}", p.name, p.text.replace('\n', "/")))
        .collect()
}

fn order(item: &Item) -> Vec<usize> {
    item.song.as_ref().expect("a song").arrangement.clone()
}

/// The song's parts with their chords.
fn charts(item: &Item) -> Vec<String> {
    let parts = item.song.as_ref().unwrap().parts.iter();
    parts.map(|p| p.chart().replace('\n', "/")).collect()
}

#[test]
fn openlyrics() {
    let song = one(
        "a.xml",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<song xmlns="http://openlyrics.info/namespace/2009/song" version="0.8">
  <properties>
    <titles><title>First Light</title></titles>
    <copyright>public domain</copyright>
    <verseOrder>v1 c v2 c</verseOrder>
    <ccliNo>123</ccliNo>
    <authors><author>A. One</author><author>B. Two</author></authors>
    <themes><theme>Morning</theme></themes>
  </properties>
  <lyrics>
    <verse name="v1"><lines>One <chord name="G"/>line<br/>two lines</lines><lines>Next slide</lines></verse>
    <verse name="c"><lines>Sing<br/>
      again</lines></verse>
    <verse name="v2"><lines>Three</lines></verse>
  </lyrics>
</song>"#,
    );
    assert_eq!(song.name, "First Light");
    assert_eq!(
        parts(&song),
        [
            "Verse 1: One line/two lines//Next slide",
            "Chorus: Sing/again",
            "Verse 2: Three"
        ]
    );
    assert_eq!(order(&song), [0, 1, 2, 1]);
    assert_eq!(charts(&song)[0], "One [G]line/two lines//Next slide");
    let details = &song.song.as_ref().unwrap().details;
    assert_eq!(details.author, "A. One, B. Two");
    assert_eq!(details.ccli, "123");
    assert_eq!(song.tags, ["Morning"]);
}

#[test]
fn opensong() {
    let song = one(
        "First Light",
        "<?xml version=\"1.0\"?>\n<song><title>First Light</title><author>A</author>\
         <presentation>V1 C V2 C</presentation><lyrics>[V]\n.G    C\n1One __line\n2Three\n\
         .G\n1two lines\n2four\n\n[C]\n Sing || again\n</lyrics></song>",
    );
    assert_eq!(
        parts(&song),
        [
            "Verse 1: One line/two lines",
            "Verse 2: Three/four",
            "Chorus: Sing//again"
        ]
    );
    assert_eq!(order(&song), [0, 2, 1, 2]);
    assert_eq!(
        charts(&song)[..2],
        ["[G]One [C]line/[G]two lines", "[G]Three[C]/[G]four"]
    );
}

#[test]
fn quelea_inside_its_pack() {
    use std::io::Write;
    let folder = folder();
    let path = folder.path().join("pack.qsp");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    zip.start_file("one.xml", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(
        b"<song><title>First Light</title><author>A</author><sequence>V1 C V1</sequence><lyrics>\
          <section title=\"Verse 1\"><lyrics>G  Am7 D/F#\nOne line\n\nMore</lyrics></section>\
          <section title=\"Chorus\"><lyrics>Sing</lyrics></section></lyrics></song>",
    )
    .unwrap();
    zip.finish().unwrap();
    let read = read(&[path]);
    assert_eq!(
        parts(&read.items[0]),
        ["Verse 1: One line//More", "Chorus: Sing"]
    );
    assert_eq!(charts(&read.items[0])[0], "[G]One[Am7] lin[D/F#]e//More");
    assert_eq!(order(&read.items[0]), [0, 1, 0]);
}

#[test]
fn chordpro() {
    let song = one(
        "a.cho",
        "{title: First Light}\n{artist: A}\n# a remark\n{sov}\n[G]One li[C]ne\nTwo\n\nThree\n{eov}\n\
         \n{soc}\nSing\n{eoc}\n\n{comment: Verse 2}\nFour\n\n{chorus}\n",
    );
    assert_eq!(song.name, "First Light");
    assert_eq!(
        parts(&song),
        [
            "Verse: One line/Two//Three",
            "Chorus: Sing",
            "Verse 2: Four"
        ]
    );
    assert_eq!(order(&song), [0, 1, 2, 1]);
    assert_eq!(charts(&song)[0], "[G]One li[C]ne/Two//Three");
}

#[test]
fn songbeamer_in_its_old_encoding() {
    let song = one(
        "a.sng",
        b"#LangCount=1\r\n#Title=Fr\xfches Licht\r\n#Author=A\r\n#VerseOrder=Strophe 1,Refrain,Strophe 1\r\n\
          ---\r\nStrophe 1\r\nEins\r\nZwei\r\n--\r\nDrei\r\n---\r\nRefrain\r\nSing\r\n",
    );
    assert_eq!(song.name, "Fr\u{fc}hes Licht");
    assert_eq!(
        parts(&song),
        ["Strophe 1: Eins/Zwei//Drei", "Refrain: Sing"]
    );
    assert_eq!(order(&song), [0, 1, 0]);
}

#[test]
fn videopsalm() {
    let folder = folder();
    let path = write(
        folder.path(),
        "Book.json",
        "\u{feff}{Abbreviation:\"B\",Songs:[{ID:1,Text:\"First Light\",Author:\"A\",CCLI:\"77\",Verses:[\
         {Tag:1,ID:1,Text:\"One [G]line\nTwo\"},{ID:2,Text:\"Three\"}]},{Text:\"Second\",\
         Style:{Body:{Font:{Size:20.5}}},Verses:[{ID:1,Text:\"Words\"}]}],Text:\"Book\"}",
    );
    let read = read(&[path]);
    assert_eq!(read.items.len(), 2);
    assert_eq!(
        parts(&read.items[0]),
        ["Verse 1: One line/Two", "Verse 2: Three"]
    );
    assert_eq!(read.items[1].name, "Second");
    assert_ne!(read.items[0].id, read.items[1].id);
}

#[test]
fn mediashout_xml() {
    let song = one(
        "a.xml",
        "<MediaShout5_Document><Cues><CCueLyric><Title>x</Title><SongTitle>First Light</SongTitle>\
         <Author>A</Author><CCLI>5</CCLI><Content><Element><Number>1</Number><Text>One\nTwo</Text></Element>\
         <Element><Number>2</Number><Text>Chorus\nSing</Text></Element></Content></CCueLyric></Cues>\
         </MediaShout5_Document>",
    );
    assert_eq!(parts(&song), ["Verse: One/Two", "Chorus: Sing"]);
}

#[test]
fn propresenter_six() {
    let b64 = |t: &str| base64::engine::general_purpose::STANDARD.encode(t);
    let slide = |words: &str| {
        format!(
            "<RVDisplaySlide enabled=\"true\" notes=\"\"><array rvXMLIvarName=\"displayElements\"><RVTextElement>\
             <NSString rvXMLIvarName=\"PlainText\">{}</NSString><NSString rvXMLIvarName=\"RTFData\">{}</NSString>\
             </RVTextElement></array></RVDisplaySlide>",
            b64("ignored"),
            b64(&format!(
                "{{\\rtf1\\ansi\\ansicpg1252{{\\fonttbl\\f0 Arial;}}\\f0 {words}}}"
            )),
        )
    };
    let song = one(
        "a.pro6",
        format!(
            "<RVPresentationDocument CCLISongTitle=\"First Light\" CCLIAuthor=\"A\" CCLISongNumber=\"9\" \
             CCLICopyrightYear=\"1999\" CCLIPublisher=\"P\" selectedArrangementID=\"X\">\
             <array rvXMLIvarName=\"groups\">\
             <RVSlideGrouping name=\"Verse 1\" uuid=\"g1\"><array rvXMLIvarName=\"slides\">{}{}</array></RVSlideGrouping>\
             <RVSlideGrouping name=\"Chorus\" uuid=\"g2\"><array rvXMLIvarName=\"slides\">{}</array></RVSlideGrouping>\
             </array><array rvXMLIvarName=\"arrangements\"><RVSongArrangement name=\"Short\" uuid=\"X\">\
             <array rvXMLIvarName=\"groupIDs\"><NSString>g2</NSString><NSString>g1</NSString><NSString>g2</NSString></array>\
             </RVSongArrangement></array></RVPresentationDocument>",
            slide("One\\par Two"),
            slide("It\\'92s \\u233?t\\'e9"),
            slide("Sing"),
        ),
    );
    assert_eq!(
        parts(&song),
        [
            "Verse 1: One/Two//It\u{2019}s \u{e9}t\u{e9}",
            "Chorus: Sing"
        ]
    );
    assert_eq!(order(&song), [1, 0, 1]);
    let read = song.song.as_ref().unwrap();
    assert_eq!(read.arrangements[0].name, "Short");
    assert_eq!(read.details.copyright, "\u{a9} 1999 P");
}

/// One length-prefixed field of a protocol-buffers message.
fn field(number: u8, inside: &[u8]) -> Vec<u8> {
    let varint = |mut n: usize| {
        let mut out = Vec::new();
        while n > 127 {
            out.push((n & 127) as u8 | 128);
            n >>= 7;
        }
        out.push(n as u8);
        out
    };
    let mut out = varint(usize::from(number) << 3 | 2);
    out.extend(varint(inside.len()));
    out.extend(inside);
    out
}

#[test]
fn propresenter_seven() {
    let id = |id: &str| field(1, id.as_bytes());
    let cue = |name: &str, words: &str| {
        let rtf = format!("{{\\rtf1\\ansi {words}}}");
        let graphic = field(13, &field(5, rtf.as_bytes()));
        let slide = field(1, &field(1, &field(1, &graphic)));
        let action = field(23, &field(2, &slide));
        field(13, &[field(1, &id(name)), field(10, &action)].concat())
    };
    let group = |name: &str, group: &str, cues: &[&str]| {
        let about = [field(1, &id(group)), field(2, name.as_bytes())].concat();
        let mut inside = field(1, &about);
        for cue in cues {
            inside.extend(field(2, &id(cue)));
        }
        field(12, &inside)
    };
    let file = [
        field(1, b"\x08\x01"),
        field(3, b"First Light"),
        field(10, &id("arr")),
        field(
            11,
            &[
                field(1, &id("arr")),
                field(2, b"Easter"),
                field(3, &id("g2")),
                field(3, &id("g1")),
            ]
            .concat(),
        ),
        group("Verse 1", "g1", &["c1", "c2"]),
        group("Chorus", "g2", &["c3"]),
        cue("c1", "One"),
        cue("c2", "Two"),
        cue("c3", "Sing"),
        field(14, &field(1, b"A")),
    ]
    .concat();
    let song = one("a.pro", file);
    assert_eq!(parts(&song), ["Verse 1: One//Two", "Chorus: Sing"]);
    assert_eq!(order(&song), [1, 0]);
    assert_eq!(song.song.unwrap().details.author, "A");
}

#[test]
fn a_damaged_propresenter_file_is_reported() {
    let folder = folder();
    let path = write(
        folder.path(),
        "a.pro",
        b"\x0a\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01",
    );
    let read = read(&[path]);
    assert!(read.items.is_empty());
    assert_eq!(read.skipped.len(), 1);
}

#[test]
fn freeshow() {
    let song = one(
        "First Light.show",
        r#"["id1",{"name":"First Light","settings":{"activeLayout":"l1"},"meta":{"author":"A","CCLI":"4"},
        "slides":{"a":{"group":"Verse","globalGroup":"verse","notes":"","children":["b"],
          "items":[{"lines":[{"align":"","text":[{"value":"One "},{"value":"line"}]},{"text":[{"value":"Two"}]}]}]},
          "b":{"group":null,"items":[{"lines":[{"text":[{"value":"Three"}]}]}]},
          "c":{"group":"Chorus","items":[{"lines":[{"text":[{"value":"Sing"}]}]}]},
          "d":{"group":"Verse","items":[{"lines":[{"text":[{"value":"Four"}]}]}]}},
        "layouts":{"l1":{"name":"Default","slides":[{"id":"a"},{"id":"c"},{"id":"d"},{"id":"c"}]},
          "l2":{"name":"Short","slides":[{"id":"a"},{"id":"c"}]}}}]"#,
    );
    assert_eq!(
        parts(&song),
        [
            "Verse 1: One line/Two//Three",
            "Chorus: Sing",
            "Verse 2: Four"
        ]
    );
    assert_eq!(order(&song), [0, 1, 2, 1]);
    let kept = &song.song.unwrap().arrangements;
    assert_eq!(kept[1].order, [0, 1]);
}

#[test]
fn openlp_and_easyworship_databases() {
    let folder = folder();
    let openlp = folder.path().join("songs.sqlite");
    let db = rusqlite::Connection::open(&openlp).unwrap();
    db.execute_batch(
        "CREATE TABLE songs(id INTEGER, title TEXT, lyrics TEXT, verse_order TEXT, copyright TEXT, ccli_number TEXT);
         CREATE TABLE authors(id INTEGER, display_name TEXT);
         CREATE TABLE authors_songs(author_id INTEGER, song_id INTEGER);
         INSERT INTO authors VALUES(3, 'A');
         INSERT INTO authors_songs VALUES(3, 1);
         INSERT INTO songs VALUES(1, 'First Light', '<?xml version=''1.0'' encoding=''UTF-8''?><song version=\"1.0\"><lyrics><verse type=\"v\" label=\"1\"><![CDATA[{b}One{/b}\n[---]\nTwo]]></verse><verse type=\"c\" label=\"1\"><![CDATA[Sing]]></verse></lyrics></song>', 'v1 c1 v1', 'c', '8');",
    )
    .unwrap();
    drop(db);
    let songs = folder.path().join("Songs.db");
    let db = rusqlite::Connection::open(&songs).unwrap();
    db.execute_batch(
        "CREATE TABLE song(title TEXT, author TEXT, copyright TEXT, reference_number TEXT);
         INSERT INTO song VALUES('Second', 'B', '', '');",
    )
    .unwrap();
    drop(db);
    let words = folder.path().join("SongWords.db");
    let db = rusqlite::Connection::open(&words).unwrap();
    db.execute_batch(
        r"CREATE TABLE word(song_id INTEGER, words TEXT);
         INSERT INTO word VALUES(1, '{\rtf1\ansi{\*\sdeasyworship2}Verse 1\par One\par Two\par\par Three\par\par Chorus\par Sing\par}');",
    )
    .unwrap();
    drop(db);
    let read = read(&[folder.path().to_path_buf()]);
    assert_eq!(read.skipped, vec![]);
    assert_eq!(read.items.len(), 2);
    let find = |name: &str| read.items.iter().find(|i| i.name == name).unwrap();
    assert_eq!(
        parts(find("First Light")),
        ["Verse 1: One//Two", "Chorus 1: Sing"]
    );
    assert_eq!(order(find("First Light")), [0, 1, 0]);
    assert_eq!(
        parts(find("Second")),
        ["Verse 1: One/Two//Three", "Chorus: Sing"]
    );
}

#[test]
fn plain_text_with_a_ccli_ending() {
    let song = one(
        "file name.txt",
        "First Light\n\nVerse 1\nG  C\nOne\nTwo\n\nChorus\nSing\n\nA. One | B. Two\nCCLI Song # 4455\n\
         \u{a9} 1999 Somebody\nFor use solely\n",
    );
    assert_eq!(song.name, "First Light");
    assert_eq!(parts(&song), ["Verse 1: One/Two", "Chorus: Sing"]);
    let details = song.song.unwrap().details;
    assert_eq!(
        (
            details.author.as_str(),
            details.ccli.as_str(),
            details.copyright.as_str()
        ),
        ("A. One, B. Two", "4455", "\u{a9} 1999 Somebody")
    );
}

#[test]
fn a_spreadsheet_of_songs() {
    let folder = folder();
    let good = write(
        folder.path(),
        "songs.csv",
        "Title,Author,Tags,Words\n\"First, Light\",A,\"x, y\",\"[Verse 1]\nOne\n\n[Chorus]\nSing\"\nSecond,,,Words\n",
    );
    let bad = write(folder.path(), "money.csv", "Date,Amount\n1,2\n");
    let read = read(&[good, bad]);
    assert_eq!(read.items.len(), 2);
    assert_eq!(read.items[0].name, "First, Light");
    assert_eq!(read.items[0].tags, ["x", "y"]);
    assert_eq!(read.skipped.len(), 1);
}

#[test]
fn slides_without_parts_stay_a_presentation() {
    let item = one(
        "Notices.show",
        r#"["n",{"name":"Notices","settings":{"activeLayout":"l"},"meta":{},"slides":{
          "a":{"group":"","notes":"say hi","items":[{"lines":[{"text":[{"value":"Welcome"}]}]}]},
          "b":{"group":"","items":[{"lines":[{"text":[{"value":"Lunch"}]}]}]}},
          "layouts":{"l":{"name":"","slides":[{"id":"a"},{"id":"b"}]}}}]"#,
    );
    assert!(item.song.is_none());
    assert_eq!(item.slides.len(), 2);
    assert_eq!(item.slides[0].stage_notes, "say hi");
}
