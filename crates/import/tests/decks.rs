//! Decks: a PDF written by hand, and a small PowerPoint file.

use std::io::Write;

use lucerna_core::{Color, ElementKind, Fill, HAlign, ListKind};
use lucerna_import::decks;

/// A PDF with two pages, one with a black box in its top left quarter.
fn pdf() -> Vec<u8> {
    let content = "0 0 0 rg 0 50 80 50 re f";
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        "<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 160 100]/Contents 5 0 R>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 160 90]>>".into(),
        format!("<</Length {}>>stream\n{content}\nendstream", content.len()),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut places = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        places.push(out.len());
        writeln!(out, "{} 0 obj{object}endobj", i + 1).unwrap();
    }
    let start = out.len();
    write!(out, "xref\n0 6\n0000000000 65535 f \n").unwrap();
    for place in places {
        writeln!(out, "{place:010} 00000 n ").unwrap();
    }
    write!(
        out,
        "trailer<</Size 6/Root 1 0 R>>\nstartxref\n{start}\n%%EOF"
    )
    .unwrap();
    out
}

#[test]
fn a_pdf_becomes_a_picture_per_page() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Week 1.2.pdf");
    std::fs::write(&file, pdf()).unwrap();
    let out = folder.path().join("out");
    let item = decks::as_pictures(&file, &out).unwrap();
    assert_eq!(item.name, "Week 1.2");
    assert_eq!(item.slides.len(), 2);
    let ElementKind::Picture(picture) = &item.slides[0].elements[0].kind else {
        panic!("a picture");
    };
    let png = std::fs::read(&picture.path).unwrap();
    // The size in a PNG's header: as tall as a full HD screen.
    let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    assert_eq!((side(16), side(20)), (1728, 1080));
}

#[test]
fn a_broken_pdf_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.pdf");
    std::fs::write(&file, "not a pdf").unwrap();
    assert!(decks::as_pictures(&file, &folder.path().join("out")).is_err());
}

/// `size` is the page's; `title` goes into the title's `spPr`, and `map`
/// after slide 1's drawings.
fn pptx(path: &std::path::Path, size: (u32, u32), title: &str, map: &str) {
    let (wide, high) = size;
    const A: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
                     xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" \
                     xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
    let rels = |links: &[(&str, &str, &str)]| {
        let links: String = links
            .iter()
            .map(|(id, kind, target)| {
                format!("<Relationship Id=\"{id}\" Type=\"http://x/{kind}\" Target=\"{target}\"/>")
            })
            .collect();
        format!("<Relationships xmlns=\"http://y\">{links}</Relationships>")
    };
    let frame = |x: u32, y: u32, w: u32, h: u32| {
        format!("<a:xfrm><a:off x=\"{x}\" y=\"{y}\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm>")
    };
    let holder = |kind: &str| {
        format!(
            "<p:nvSpPr><p:cNvPr id=\"1\" name=\"\"/><p:nvPr><p:ph type=\"{kind}\"/></p:nvPr></p:nvSpPr>"
        )
    };
    let files = [
        (
            "ppt/presentation.xml",
            format!(
                "<p:presentation {A}><p:sldIdLst><p:sldId id=\"256\" r:id=\"a\"/><p:sldId id=\"257\" r:id=\"b\"/>\
                 </p:sldIdLst><p:sldSz cx=\"{wide}\" cy=\"{high}\"/></p:presentation>"
            ),
        ),
        (
            "ppt/_rels/presentation.xml.rels",
            rels(&[
                ("a", "slide", "slides/slide1.xml"),
                ("b", "slide", "slides/slide2.xml"),
            ]),
        ),
        (
            "ppt/slides/slide1.xml",
            format!(
                "<p:sld {A}><p:cSld><p:spTree>\
                 <p:sp>{}<p:spPr>{title}</p:spPr><p:txBody><a:bodyPr lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"/><a:p><a:r><a:t>Hello </a:t></a:r>\
                 <a:r><a:rPr b=\"1\"><a:solidFill><a:srgbClr val=\"FF0000\"/></a:solidFill></a:rPr><a:t>you</a:t></a:r></a:p></p:txBody></p:sp>\
                 <p:grpSp><p:grpSpPr><a:xfrm><a:off x=\"500\" y=\"0\"/><a:ext cx=\"200\" cy=\"200\"/>\
                 <a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"100\" cy=\"100\"/></a:xfrm></p:grpSpPr>\
                 <p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"\"/></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"ellipse\"/>\
                 <a:solidFill><a:schemeClr val=\"accent1\"><a:lumMod val=\"50000\"/></a:schemeClr></a:solidFill></p:spPr></p:sp></p:grpSp>\
                 <p:graphicFrame><p:xfrm><a:off x=\"0\" y=\"100\"/><a:ext cx=\"400\" cy=\"100\"/></p:xfrm><a:graphic><a:graphicData><a:tbl>\
                 <a:tblGrid><a:gridCol w=\"1\"/><a:gridCol w=\"3\"/></a:tblGrid><a:tr h=\"5\"><a:tc><a:txBody><a:p><a:r><a:t>Sunday</a:t></a:r></a:p></a:txBody></a:tc>\
                 <a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>Potluck</a:t></a:r></a:p></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>\
                 <p:graphicFrame><p:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"4\" cy=\"1\"/></p:xfrm></p:graphicFrame>\
                 </p:spTree></p:cSld>{map}</p:sld>",
                holder("title"),
                frame(50, 0, 50, 50).replace("<a:xfrm>", "<a:xfrm rot=\"2700000\">"),
            ),
        ),
        (
            "ppt/slides/_rels/slide1.xml.rels",
            rels(&[
                ("l", "slideLayout", "../slideLayouts/slideLayout1.xml"),
                ("n", "notesSlide", "../notesSlides/notesSlide1.xml"),
            ]),
        ),
        (
            "ppt/slides/slide2.xml",
            format!("<p:sld {A} show=\"0\"><p:cSld><p:spTree/></p:cSld></p:sld>"),
        ),
        (
            "ppt/notesSlides/notesSlide1.xml",
            format!(
                "<p:notes {A}><p:cSld><p:spTree><p:sp>{}<p:txBody><a:p><a:r><a:t>Wave</a:t></a:r></a:p>\
                 </p:txBody></p:sp></p:spTree></p:cSld></p:notes>",
                holder("body")
            ),
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml",
            format!(
                "<p:sldLayout {A}><p:cSld><p:spTree><p:sp>{}<p:spPr>{}</p:spPr><p:txBody><a:bodyPr anchor=\"b\"/>\
                 <a:lstStyle><a:lvl1pPr algn=\"r\"/></a:lstStyle><a:p/></p:txBody></p:sp></p:spTree></p:cSld></p:sldLayout>",
                holder("title"),
                frame(100, 50, 400, 100)
            ),
        ),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
            rels(&[("m", "slideMaster", "../slideMasters/slideMaster1.xml")]),
        ),
        (
            "ppt/slideMasters/slideMaster1.xml",
            format!(
                "<p:sldMaster {A}><p:cSld><p:bg><p:bgPr><a:solidFill><a:schemeClr val=\"bg1\"/></a:solidFill></p:bgPr></p:bg>\
                 <p:spTree/></p:cSld><p:clrMap bg1=\"dk1\" tx1=\"lt1\"/><p:txStyles><p:titleStyle><a:lvl1pPr algn=\"ctr\">\
                 <a:buNone/><a:defRPr sz=\"400\"/></a:lvl1pPr></p:titleStyle></p:txStyles></p:sldMaster>"
            ),
        ),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels",
            rels(&[("t", "theme", "../theme/theme1.xml")]),
        ),
        (
            "ppt/theme/theme1.xml",
            format!(
                "<a:theme {A}><a:themeElements><a:clrScheme name=\"\"><a:dk1><a:srgbClr val=\"102030\"/></a:dk1>\
                 <a:lt1><a:srgbClr val=\"F0F0F0\"/></a:lt1><a:accent1><a:srgbClr val=\"0000FF\"/></a:accent1></a:clrScheme></a:themeElements></a:theme>"
            ),
        ),
    ];
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, contents) in files {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(contents.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn powerpoint_slides_keep_what_they_take_from_layout_master_and_theme() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Deck.pptx");
    pptx(&file, (1000, 500), "", "");
    let (item, missing) = decks::as_slides(&file, &folder.path().join("out")).unwrap();
    assert_eq!(missing, 1, "the chart is counted");
    assert_eq!(item.slides.len(), 1, "the hidden slide is left out");
    let slide = &item.slides[0];
    assert_eq!(slide.stage_notes, "Wave");
    assert_eq!(slide.fill, Some(Fill::Color(Color::rgb(0x10, 0x20, 0x30))));
    let title = &slide.elements[0];
    // The page is a little wider than a slide, so it is less high.
    assert!((title.bounds.x - 0.1).abs() < 1e-6);
    assert!((title.bounds.height - 0.2 * 8.0 / 9.0).abs() < 1e-6);
    let words = title.text_box().unwrap();
    assert_eq!(words.text(), "Hello you");
    assert_eq!(words.style.align, HAlign::Right);
    assert_eq!(words.style.list, ListKind::None);
    assert_eq!(words.style.color, Color::rgb(0xF0, 0xF0, 0xF0));
    assert_eq!(words.runs[1].format.color, Some(Color::rgb(255, 0, 0)));
    assert_eq!(words.runs[1].format.bold, Some(true));
    let circle = &slide.elements[1];
    assert!((circle.bounds.x - 0.6).abs() < 1e-6 && (circle.bounds.width - 0.1).abs() < 1e-6);
    assert_eq!((title.turn, circle.turn), (0.0, 45.0));
    let ElementKind::Shape(shape) = &circle.kind else {
        panic!("a shape");
    };
    assert_eq!(shape.fill, Some(Color::rgb(0, 0, 128)));
    let cells: Vec<_> = slide.elements[2..]
        .iter()
        .map(|e| (e.text_box().unwrap().text(), e.bounds.x))
        .collect();
    assert_eq!(cells[0].0, "Sunday");
    assert_eq!(cells[1].0, "Potluck");
    assert!((cells[1].1 - 0.1).abs() < 0.02, "a quarter of the table in");
}

#[test]
fn a_powerpoint_page_keeps_its_shape_fills_and_swapped_colors() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Letter.pptx");
    // A page as wide as high, a filled title that doesn't say what shape
    // it is, and a slide that swaps dark and light.
    pptx(
        &file,
        (900, 900),
        "<a:solidFill><a:schemeClr val=\"accent1\"/></a:solidFill>",
        "<p:clrMapOvr><a:overrideClrMapping bg1=\"lt1\" tx1=\"dk1\"/></p:clrMapOvr>",
    );
    let (item, _) = decks::as_slides(&file, &folder.path().join("out")).unwrap();
    let slide = &item.slides[0];
    assert_eq!(slide.fill, Some(Fill::Color(Color::rgb(0xF0, 0xF0, 0xF0))));
    let ElementKind::Shape(behind) = &slide.elements[0].kind else {
        panic!("the title's box");
    };
    assert_eq!(behind.fill, Some(Color::rgb(0, 0, 255)));
    let words = slide.elements[1].text_box().unwrap();
    assert_eq!(words.style.color, Color::rgb(0x10, 0x20, 0x30));
    // The circle is 100 by 100 on the page, so it must stay round on a
    // slide of 16 by 9.
    let circle = slide.elements[2].bounds;
    let (width, height) = (circle.width * 16.0, circle.height * 9.0);
    assert!((width - height).abs() < 1e-4, "{width} by {height}");
}

#[test]
fn powerpoint_lists_keep_their_levels_and_rows() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Deck.pptx");
    // Another box before the title's words, with a list in it.
    let list = "</p:spPr><p:txBody><a:bodyPr/>\
                <a:p><a:pPr><a:buChar char=\"x\"/></a:pPr><a:r><a:t>Choir</a:t></a:r></a:p>\
                <a:p><a:pPr lvl=\"1\"><a:buChar char=\"x\"/></a:pPr><a:r><a:t>Wednesday</a:t></a:r>\
                <a:br/><a:r><a:t>7 PM</a:t></a:r></a:p></p:txBody></p:sp><p:sp><p:spPr>";
    pptx(&file, (1000, 500), list, "");
    let (item, _) = decks::as_slides(&file, &folder.path().join("out")).unwrap();
    let words = item.slides[0].elements[0].text_box().unwrap();
    assert_eq!(words.style.list, ListKind::Bullets);
    assert_eq!(words.text(), "Choir\n\tWednesday\u{2028}7 PM");
}
