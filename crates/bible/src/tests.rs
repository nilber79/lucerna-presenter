use super::*;

const USFX: &str = r#"<?xml version="1.0"?><usfx><languageCode>eng</languageCode>
<book id="FRT"><h>Preface</h><p sfm="mt">Words before</p></book>
<book id="PSA"><id id="PSA">x</id><h>Psalms
</h><c id="23"/><s>The Shepherd</s><d>A Psalm by David.</d>
<q><v id="1"/>The LORD is my shepherd;</q><q level="2">I shall lack nothing.<f caller="+"><ft>note</ft></f><ve/></q></book>
<book id="JHN"><h>John</h><c id="3"/>
<p><v id="16"/>For <w s="G1">God</w> so loved the world.<ve/> <v id="17-18"/>For God didn&#8217;t send his Son to judge.<ve/></p>
<p sfm="r">(See elsewhere)</p>
<v id="19"/>This is the judgment.<ve/><c id="4"/><v id="1"/>Therefore.<ve/></book>
<book id="JUD"><h>Jude</h><c id="1"/><v id="1"/>One.<ve/><v id="5"/>Five.<ve/></book></usfx>"#;

fn bible() -> Bible {
    read("web", USFX).unwrap()
}

fn text(typed: &str) -> Option<String> {
    let b = bible();
    let p = b.passage(&b.reference(typed)?)?;
    Some(label(&p.book, &p.verses))
}

#[test]
fn usfx_keeps_the_verses_and_nothing_else() {
    let b = bible();
    assert_eq!(b.books.len(), 3);
    assert_eq!(b.short, "web");
    assert_eq!(
        b.books[0].chapters[22],
        ["The LORD is my shepherd; I shall lack nothing."]
    );
    assert_eq!(b.books[1].chapters[2][15], "For God so loved the world.");
    assert_eq!(b.books[1].chapters[2][17], "");

    let file = std::env::temp_dir().join(format!("lucerna-bible-{}", std::process::id()));
    std::fs::write(&file, b.to_text()).unwrap();
    assert_eq!(Bible::load(&file).unwrap(), b);
    assert_eq!(Bible::about(&file).unwrap().short, "web");
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn other_files_come_out_the_same() {
    let osis = r#"<osis xmlns="x"><osisText><header><work><title>King James Version</title></work></header>
      <div type="book" osisID="John"><title>JOHN</title><chapter sID="a" osisRef="John.3" n="3"/><p>
      <verse osisID="John.3.16" sID="b" n="16"/>&#182; For <transChange>God</transChange> so<note>n</note> loved<verse eID="b"/></p><chapter eID="a"/></div></osisText></osis>"#;
    let zefania = r#"<XMLBIBLE biblename="King James Version"><INFORMATION><identifier>KJV</identifier></INFORMATION>
      <BIBLEBOOK bnumber="43" bname="John"><CHAPTER cnumber="3"><VERS vnumber="16">For God so loved</VERS></CHAPTER></BIBLEBOOK></XMLBIBLE>"#;
    let opensong = r#"<bible n="King James Version"><b n="John"><c n="3"><v n="16">For God so loved</v></c></b></bible>"#;
    let numbered = r#"<bible translation="King James Version"><testament name="New"><book number="43"><chapter number="3"><verse number="16">For God so loved</verse></chapter></book></testament></bible>"#;
    let freeshow = r#"["id1",{"name":"King James Version","books":[{"number":43,"name":"John","chapters":[{"number":3,"verses":[{"number":16,"text":"For God so loved"}]}]}]}]"#;
    for file in [osis, zefania, opensong, numbered, freeshow] {
        let b = read("King James Version", file).unwrap();
        assert_eq!(b.short, "KJV", "{file}");
        assert_eq!(b.books[0].code, "JHN", "{file}");
        assert_eq!(b.books[0].name, "John", "{file}");
        assert_eq!(b.books[0].chapters[2][15], "For God so loved", "{file}");
    }
    assert!(read("x", "<song/>").is_err());
    assert!(read("x", "{}").is_err());
}

#[test]
fn references_as_people_type_them() {
    for typed in [
        "john 3 16",
        "jn 3:16",
        "John 3.16",
        "j 3 16",
        "Joh 3:16-",
        "john3:16",
    ] {
        assert_eq!(text(typed).as_deref(), Some("John 3:16"), "{typed}");
    }
    assert_eq!(text("john 3 16 19").as_deref(), Some("John 3:16\u{2013}19"));
    assert_eq!(
        text("john 3:16-4:1").as_deref(),
        Some("John 3:16\u{2013}4:1")
    );
    assert_eq!(text("john 3-4").as_deref(), Some("John 3:16\u{2013}4:1"));
    assert_eq!(text("john 3:16, 19").as_deref(), Some("John 3:16, 19"));
    assert_eq!(text("john 3:16; 4:1").as_deref(), Some("John 3:16; 4:1"));
    assert_eq!(text("ps 23").as_deref(), Some("Psalm 23:1"));
    assert_eq!(text("jude 5").as_deref(), Some("Jude 1:5"));
    assert_eq!(text("john 99"), None);
    assert_eq!(text("love one another"), None);
    let b = bible();
    assert_eq!(b.books_like("jo"), [1]);
    assert_eq!(b.books_like("j").len(), 2);
    assert!(b.books_like("john 3").is_empty());
}

#[test]
fn numbered_books() {
    let xml = r#"<bible><b n="1 Peter"><c n="1"><v n="1">A</v></c></b><b n="2 Peter"><c n="1"><v n="1">B</v></c></b><b n="Isaiah"><c n="1"><v n="1">C</v></c></b></bible>"#;
    let b = read("x", xml).unwrap();
    for (typed, code) in [
        ("1 pet 1", "1PE"),
        ("1pe1:1", "1PE"),
        ("II Peter 1", "2PE"),
        ("2nd peter 1", "2PE"),
        ("isa 1", "ISA"),
        ("I peter 1", "1PE"),
    ] {
        let r = b.reference(typed).expect(typed);
        assert_eq!(b.books[r.book].code, code, "{typed}");
    }
}

#[test]
fn words_are_found() {
    let b = bible();
    assert_eq!(b.find("world loved", 9)[0].reference, "John 3:16");
    assert_eq!(b.find("\"world loved\"", 9), []);
    assert_eq!(b.find("didn't send", 9)[0].reference, "John 3:17");
    assert_eq!(b.find("shepherd", 9)[0].reference, "Psalm 23:1");
    assert_eq!(b.find("a", 9), []);
}

#[test]
fn a_phrase_comes_before_its_words_apart() {
    let book = |verses: &[&str]| Book {
        code: "GEN".into(),
        name: "Genesis".into(),
        chapters: vec![verses.iter().map(|v| v.to_string()).collect()],
    };
    let b = Bible {
        books: vec![book(&[
            "And God said, Let there be light: and there was light over the deep.",
            "God saw the light, that it was good.",
            "The lights in the heaven.",
            "Other delights.",
        ])],
        ..Default::default()
    };
    let found = |words: &str| -> Vec<String> {
        b.find(words, 9)
            .into_iter()
            .map(|h| h.reference.rsplit(':').next().unwrap_or_default().into())
            .collect()
    };
    assert_eq!(found("the light"), ["2", "3", "1"]);
    assert_eq!(found("\"the light\""), ["2", "3"]);
    // Across the comma, and with parts of words only if need be.
    assert_eq!(found("light that it"), ["2"]);
    assert_eq!(found("delight"), ["4"]);
    assert_eq!(b.chapter(0, 1).len(), 4);
    assert!(b.chapter(0, 0).is_empty());
}

#[test]
fn slides_hold_what_fits() {
    let verse = |number, text: &str| Verse {
        chapter: 1,
        number,
        until: Some(number),
        text: text.into(),
    };
    let short: Vec<_> = (1..=4).map(|n| verse(n, "Twenty letters here.")).collect();
    let sizes = |s: Vec<SlideVerses>| s.iter().map(Vec::len).collect::<Vec<_>>();
    assert_eq!(sizes(slides(&short, 0, 45)), [2, 2]);
    assert_eq!(sizes(slides(&short, 1, 45)), [1, 1, 1, 1]);
    assert_eq!(sizes(slides(&short, 3, 45)), [3, 1]);
    let long = [
        verse(
            1,
            "The first part of it ends here; the second part goes on for a while, and then it stops.",
        ),
        verse(2, "Short."),
    ];
    let cut = slides(&long, 0, 45);
    assert_eq!(cut.len(), 3);
    assert_eq!(cut[0][0].text, "The first part of it ends here;");
    assert_eq!(cut[2][0].number, 2);
}
