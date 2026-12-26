//! Writes text onto pages of a PDF file, in the app's own font.

use std::{collections::BTreeMap, fmt::Write as _, io::Write as _};

use ttf_parser::{Face, GlyphId};

/// US Letter, in points.
const PAGE: (f32, f32) = (612.0, 792.0);
/// The empty edge around each page.
const EDGE: f32 = 54.0;

const FONTS: [&[u8]; 2] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
];

/// How some text looks.
#[derive(Clone, Copy)]
pub struct Look {
    /// In points.
    pub size: f32,
    pub bold: bool,
    /// 0 is black, 1 white.
    pub gray: f32,
}

struct Font {
    face: Face<'static>,
    /// The glyphs used, each with a letter it stands for.
    used: BTreeMap<u16, char>,
}

impl Font {
    fn unit(&self) -> f32 {
        1.0 / f32::from(self.face.units_per_em())
    }

    fn glyph(&self, c: char) -> GlyphId {
        self.face.glyph_index(c).unwrap_or_default()
    }

    fn width(&self, text: &str, size: f32) -> f32 {
        let units: u32 = text
            .chars()
            .map(|c| u32::from(self.face.glyph_hor_advance(self.glyph(c)).unwrap_or(0)))
            .sum();
        units as f32 * self.unit() * size
    }
}

/// A PDF being written, from the top of its first page down.
pub struct Pdf {
    title: String,
    fonts: [Font; 2],
    /// What is drawn on each page.
    pages: Vec<String>,
    /// How far from the top the next line goes.
    y: f32,
}

impl Pdf {
    /// An empty one. `None` if the app's font can't be read.
    pub fn new(title: &str) -> Option<Self> {
        let font = |data| {
            Some(Font {
                face: Face::parse(data, 0).ok()?,
                used: BTreeMap::new(),
            })
        };
        Some(Pdf {
            title: title.to_string(),
            fonts: [font(FONTS[0])?, font(FONTS[1])?],
            pages: vec![String::new()],
            y: EDGE,
        })
    }

    /// How wide a line can be.
    pub fn width() -> f32 {
        PAGE.0 - EDGE * 2.0
    }

    /// Moves down.
    pub fn space(&mut self, points: f32) {
        self.y += points;
    }

    /// Starts a new page unless `points` more fit on this one.
    pub fn keep(&mut self, points: f32) {
        if self.y + points > PAGE.1 - EDGE - 14.0 {
            self.pages.push(String::new());
            self.y = EDGE;
        }
    }

    /// Writes `text` from `x` points into the page, wrapped at `width`, and
    /// moves below it.
    pub fn text(&mut self, x: f32, width: f32, text: &str, look: Look) {
        let height = look.size * 1.35;
        for line in self.wrapped(text, width, look) {
            self.keep(height);
            let page = self.pages.len() - 1;
            self.put(page, EDGE + x, self.y + look.size, &line, look);
            self.y += height;
        }
    }

    /// Writes a short `text` at the right edge of the line that comes next,
    /// without moving.
    pub fn at_right(&mut self, text: &str, look: Look, line: f32) {
        self.keep(line * 1.35);
        let wide = self.fonts[usize::from(look.bold)].width(text, look.size);
        let page = self.pages.len() - 1;
        self.put(page, PAGE.0 - EDGE - wide, self.y + line, text, look);
    }

    /// Writes a short `text` at the left edge of the line that comes next,
    /// without moving.
    pub fn beside(&mut self, text: &str, look: Look, line: f32) {
        self.keep(line * 1.35);
        let page = self.pages.len() - 1;
        self.put(page, EDGE, self.y + line, text, look);
    }

    /// Draws a thin line across.
    pub fn rule(&mut self) {
        let y = PAGE.1 - self.y;
        if let Some(page) = self.pages.last_mut() {
            let _ = writeln!(
                page,
                "0.8 G 0.5 w {EDGE} {y:.2} m {} {y:.2} l S",
                PAGE.0 - EDGE
            );
        }
    }

    fn wrapped(&self, text: &str, width: f32, look: Look) -> Vec<String> {
        let font = &self.fonts[usize::from(look.bold)];
        let mut lines = Vec::new();
        for line in text.lines() {
            let mut now = String::new();
            for word in line.split_whitespace() {
                let longer = if now.is_empty() {
                    word.to_string()
                } else {
                    format!("{now} {word}")
                };
                if now.is_empty() || font.width(&longer, look.size) <= width {
                    now = longer;
                } else {
                    lines.push(std::mem::replace(&mut now, word.to_string()));
                }
            }
            lines.push(now);
        }
        lines
    }

    fn put(&mut self, page: usize, x: f32, y: f32, text: &str, look: Look) {
        let which = usize::from(look.bold);
        let font = &mut self.fonts[which];
        let mut codes = String::new();
        for c in text.chars() {
            let glyph = font.glyph(c).0;
            font.used.entry(glyph).or_insert(c);
            let _ = write!(codes, "{glyph:04x}");
        }
        let _ = writeln!(
            self.pages[page],
            "BT /F{which} {} Tf {:.2} g {x:.2} {:.2} Td <{codes}> Tj ET",
            look.size,
            look.gray,
            PAGE.1 - y
        );
    }

    /// The finished file, with the title and page number under each page.
    pub fn finish(mut self) -> Vec<u8> {
        let count = self.pages.len();
        let look = Look {
            size: 8.0,
            bold: false,
            gray: 0.45,
        };
        let title = self.title.clone();
        for page in 0..count {
            let number = format!("{} / {count}", page + 1);
            let wide = self.fonts[0].width(&number, look.size);
            let y = PAGE.1 - EDGE + 18.0;
            self.put(page, EDGE, y, &title, look);
            self.put(page, PAGE.0 - EDGE - wide, y, &number, look);
        }
        let mut file = File::default();
        // The catalog and the list of pages come first, by number.
        let (catalog, tree) = (file.reserve(), file.reserve());
        let fonts: Vec<usize> = self.fonts.iter().map(|font| file.font(font)).collect();
        let mut kids = String::new();
        for page in &self.pages {
            let content = file.stream("", page.as_bytes());
            let id = file.object(format!(
                "<</Type/Page/Parent {tree} 0 R/MediaBox[0 0 {} {}]/Contents {content} 0 R\
                 /Resources<</Font<</F0 {} 0 R/F1 {} 0 R>>>>>>",
                PAGE.0, PAGE.1, fonts[0], fonts[1]
            ));
            let _ = write!(kids, "{id} 0 R ");
        }
        file.fill(
            tree,
            format!("<</Type/Pages/Count {count}/Kids[{kids}]>>").into_bytes(),
        );
        file.fill(
            catalog,
            format!("<</Type/Catalog/Pages {tree} 0 R>>").into_bytes(),
        );
        let info = file.object(format!(
            "<</Title {}/Producer(Lucerna Presenter)>>",
            utf16(&title)
        ));
        file.finish(catalog, info)
    }
}

/// `text` as PDF wants names of things: UTF-16 with its mark, in hex.
fn utf16(text: &str) -> String {
    let codes: String = text.encode_utf16().map(|u| format!("{u:04x}")).collect();
    format!("<feff{codes}>")
}

/// The numbered objects a PDF is made of.
#[derive(Default)]
struct File {
    objects: Vec<Vec<u8>>,
}

impl File {
    /// A number for an object that is made later.
    fn reserve(&mut self) -> usize {
        self.objects.push(Vec::new());
        self.objects.len()
    }

    fn fill(&mut self, id: usize, body: Vec<u8>) {
        self.objects[id - 1] = body;
    }

    fn object(&mut self, body: String) -> usize {
        self.objects.push(body.into_bytes());
        self.objects.len()
    }

    fn stream(&mut self, about: &str, data: &[u8]) -> usize {
        let mut packed =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        // Writing into memory doesn't fail.
        let _ = packed.write_all(data);
        let packed = packed.finish().unwrap_or_default();
        let mut body = format!(
            "<<{about}/Filter/FlateDecode/Length {}>>stream\n",
            packed.len()
        )
        .into_bytes();
        body.extend(packed);
        body.extend(b"\nendstream");
        self.objects.push(body);
        self.objects.len()
    }

    /// Puts a whole font in, and what is needed to copy text from the file.
    fn font(&mut self, font: &Font) -> usize {
        let face = &font.face;
        let data = face.raw_face().data;
        let unit = font.unit() * 1000.0;
        let em = |v: i16| (f32::from(v) * unit).round() as i32;
        let embedded = self.stream(&format!("/Length1 {}", data.len()), data);
        let b = face.global_bounding_box();
        let about = self.object(format!(
            "<</Type/FontDescriptor/FontName/Inter/Flags 4/FontBBox[{} {} {} {}]/ItalicAngle 0\
             /Ascent {}/Descent {}/CapHeight {}/StemV 80/FontFile2 {embedded} 0 R>>",
            em(b.x_min),
            em(b.y_min),
            em(b.x_max),
            em(b.y_max),
            em(face.ascender()),
            em(face.descender()),
            em(face.capital_height().unwrap_or(face.ascender())),
        ));
        let mut widths = String::new();
        let mut letters = Vec::new();
        for (&glyph, &c) in &font.used {
            let wide = face.glyph_hor_advance(GlyphId(glyph)).unwrap_or(0);
            let _ = write!(
                widths,
                "{glyph}[{}]",
                (f32::from(wide) * unit).round() as i32
            );
            let mut pair = [0; 2];
            let codes: String = c
                .encode_utf16(&mut pair)
                .iter()
                .map(|u| format!("{u:04x}"))
                .collect();
            letters.push(format!("<{glyph:04x}><{codes}>\n"));
        }
        let mut map = String::from(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
             /CMapName /Letters def /CMapType 2 def\n\
             1 begincodespacerange <0000><ffff> endcodespacerange\n",
        );
        // At most a hundred at a time.
        for some in letters.chunks(100) {
            let _ = writeln!(
                map,
                "{} beginbfchar\n{}endbfchar",
                some.len(),
                some.concat()
            );
        }
        map.push_str("endcmap end end\n");
        let map = self.stream("", map.as_bytes());
        let inside = self.object(format!(
            "<</Type/Font/Subtype/CIDFontType2/BaseFont/Inter/CIDToGIDMap/Identity\
             /CIDSystemInfo<</Registry(Adobe)/Ordering(Identity)/Supplement 0>>\
             /FontDescriptor {about} 0 R/W[{widths}]>>"
        ));
        self.object(format!(
            "<</Type/Font/Subtype/Type0/BaseFont/Inter/Encoding/Identity-H\
             /DescendantFonts[{inside} 0 R]/ToUnicode {map} 0 R>>"
        ))
    }

    fn finish(self, catalog: usize, info: usize) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut places = Vec::new();
        for (index, body) in self.objects.iter().enumerate() {
            places.push(out.len());
            out.extend(format!("{} 0 obj\n", index + 1).bytes());
            out.extend(body);
            out.extend(b"\nendobj\n");
        }
        let table = out.len();
        let size = places.len() + 1;
        out.extend(format!("xref\n0 {size}\n0000000000 65535 f \n").bytes());
        for place in places {
            out.extend(format!("{place:010} 00000 n \n").bytes());
        }
        out.extend(
            format!(
                "trailer\n<</Size {size}/Root {catalog} 0 R/Info {info} 0 R>>\n\
                 startxref\n{table}\n%%EOF\n"
            )
            .bytes(),
        );
        out
    }
}
