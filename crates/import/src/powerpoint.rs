//! PowerPoint's `.pptx` read into ordinary slides: text boxes, pictures,
//! simple shapes and backgrounds, with the sizes and colors they take from
//! the slide's layout, its master and the theme.

use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
};

use lucerna_core::{
    Color, Element, ElementKind, Fill, HAlign, Item, ListKind, MediaRef, Picture, PictureFit, Rect,
    Run, RunFormat, SOFT_BREAK, Shape, ShapeKind, Slide, TextBox, TextStyle, VAlign,
};
use roxmltree::{Document, Node};

type Zip = zip::ZipArchive<std::io::BufReader<std::fs::File>>;

const BAD: &str = "it isn't a PowerPoint file Lucerna can read (.pptx)";

fn open(path: &Path) -> Result<Zip, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|_| BAD.to_string())
}

fn bytes(zip: &mut Zip, name: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    zip.by_name(name)
        .ok()?
        .take(256 * 1024 * 1024)
        .read_to_end(&mut out)
        .ok()?;
    Some(out)
}

fn text(zip: &mut Zip, name: &str) -> Option<String> {
    String::from_utf8(bytes(zip, name)?).ok()
}

/// The files a part refers to, by id: the kind of link and the file.
fn links(zip: &mut Zip, part: &str) -> HashMap<String, (String, String)> {
    let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
    let Some(xml) = text(zip, &format!("{folder}/_rels/{file}.rels")) else {
        return HashMap::new();
    };
    let Ok(document) = Document::parse(&xml) else {
        return HashMap::new();
    };
    document
        .root_element()
        .children()
        .filter(|n| n.attribute("TargetMode") != Some("External"))
        .filter_map(|n| {
            let kind = n.attribute("Type")?.rsplit('/').next()?.to_string();
            let target = resolve(folder, n.attribute("Target")?);
            Some((n.attribute("Id")?.to_string(), (kind, target)))
        })
        .collect()
}

fn resolve(folder: &str, target: &str) -> String {
    if let Some(whole) = target.strip_prefix('/') {
        return whole.to_string();
    }
    let mut parts: Vec<&str> = folder.split('/').collect();
    for piece in target.split('/') {
        match piece {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            piece => parts.push(piece),
        }
    }
    parts.join("/")
}

/// The slides that aren't hidden, in order, and the deck's size.
fn slide_parts(zip: &mut Zip) -> Result<(Vec<String>, f32, f32), String> {
    let main = "ppt/presentation.xml";
    let xml = text(zip, main).ok_or(BAD)?;
    let links = links(zip, main);
    let document = Document::parse(&xml).map_err(|_| BAD)?;
    let size = find(document.root_element(), "sldSz");
    let side = |name: &str, usual: f32| {
        size.and_then(|n| n.attribute(name)?.parse().ok())
            .filter(|v: &f32| *v > 0.0)
            .unwrap_or(usual)
    };
    let (width, height) = (side("cx", 12_192_000.0), side("cy", 6_858_000.0));
    let ids: Vec<String> = document
        .descendants()
        .filter(|n| n.tag_name().name() == "sldId")
        .filter_map(|n| {
            n.attributes()
                .find(|a| a.name() == "id" && a.namespace().is_some())
        })
        .filter_map(|a| links.get(a.value()).map(|(_, target)| target.clone()))
        .collect();
    let shown = ids
        .into_iter()
        .filter(|part| {
            text(zip, part).is_some_and(|xml| {
                Document::parse(&xml).is_ok_and(|d| d.root_element().attribute("show") != Some("0"))
            })
        })
        .collect();
    Ok((shown, width, height))
}

/// The speaker's notes of every slide that isn't hidden.
pub(crate) fn notes(path: &Path) -> Option<Vec<String>> {
    let mut zip = open(path).ok()?;
    let (parts, ..) = slide_parts(&mut zip).ok()?;
    Some(parts.iter().map(|p| slide_notes(&mut zip, p)).collect())
}

fn slide_notes(zip: &mut Zip, part: &str) -> String {
    let Some((_, file)) = links(zip, part)
        .into_values()
        .find(|(kind, _)| kind == "notesSlide")
    else {
        return String::new();
    };
    let Some(xml) = text(zip, &file) else {
        return String::new();
    };
    let Ok(document) = Document::parse(&xml) else {
        return String::new();
    };
    document
        .descendants()
        .filter(|n| n.tag_name().name() == "sp")
        .filter(|n| find(*n, "ph").and_then(|p| p.attribute("type")) == Some("body"))
        .filter_map(|n| child(n, "txBody"))
        .map(plain_words)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn plain_words(body: Node) -> String {
    body.children()
        .filter(|n| n.tag_name().name() == "p")
        .map(|p| {
            p.children()
                .map(|n| match n.tag_name().name() {
                    "br" => "\n".to_string(),
                    "r" | "fld" => child(n, "t")
                        .and_then(|t| t.text())
                        .unwrap_or_default()
                        .to_string(),
                    _ => String::new(),
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn child<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.children().find(|n| n.tag_name().name() == name)
}

fn find<'a>(node: Node<'a, 'a>, name: &str) -> Option<Node<'a, 'a>> {
    node.descendants().find(|n| n.tag_name().name() == name)
}

/// Where things are, in the deck's own units, after the groups they are in.
#[derive(Clone, Copy)]
struct Place {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    /// Turned about its middle, clockwise in degrees.
    turn: f32,
}

/// Turns a group's inner coordinates into the slide's.
#[derive(Clone, Copy)]
struct Shift {
    x: f32,
    y: f32,
    scale_x: f32,
    scale_y: f32,
}

const NO_SHIFT: Shift = Shift {
    x: 0.0,
    y: 0.0,
    scale_x: 1.0,
    scale_y: 1.0,
};

fn numbers(node: Option<Node>, a: &str, b: &str) -> Option<(f32, f32)> {
    let node = node?;
    Some((
        node.attribute(a)?.parse().ok()?,
        node.attribute(b)?.parse().ok()?,
    ))
}

fn place(properties: Option<Node>) -> Option<Place> {
    let xfrm = child(properties?, "xfrm")?;
    let (x, y) = numbers(child(xfrm, "off"), "x", "y")?;
    let (width, height) = numbers(child(xfrm, "ext"), "cx", "cy")?;
    Some(Place {
        x,
        y,
        width,
        height,
        // In sixty thousandths of a degree.
        turn: xfrm
            .attribute("rot")
            .and_then(|r| r.parse::<f32>().ok())
            .map_or(0.0, |r| r / 60_000.0),
    })
}

/// One of the three files a slide is made of: itself, its layout and the
/// layout's master.
struct Sheet {
    xml: String,
    links: HashMap<String, (String, String)>,
}

impl Sheet {
    fn read(zip: &mut Zip, part: &str) -> Option<Sheet> {
        Some(Sheet {
            xml: text(zip, part)?,
            links: links(zip, part),
        })
    }

    fn linked(&self, kind: &str) -> Option<String> {
        self.links
            .values()
            .find(|(k, _)| k == kind)
            .map(|(_, target)| target.clone())
    }
}

/// The theme's colors, by the names slides use for them.
#[derive(Clone, Default)]
struct Theme {
    colors: HashMap<String, Color>,
}

impl Theme {
    /// `roots` are the slide, its layout and its master.
    fn read(xml: &str, roots: [Node; 3]) -> Theme {
        let mut colors = HashMap::new();
        if let Ok(document) = Document::parse(xml)
            && let Some(scheme) = find(document.root_element(), "clrScheme")
        {
            for entry in scheme.children().filter(Node::is_element) {
                let value = entry.children().find(Node::is_element).and_then(|c| {
                    c.attribute("lastClr")
                        .or_else(|| c.attribute("val"))
                        .and_then(Color::from_hex)
                });
                if let Some(color) = value {
                    colors.insert(entry.tag_name().name().to_string(), color);
                }
            }
        }
        // The master says which theme color is the background and so on,
        // unless the slide or its layout swaps them, as dark slides do.
        let map = roots[..2]
            .iter()
            .find_map(|root| find(*root, "overrideClrMapping"))
            .or_else(|| find(roots[2], "clrMap"));
        if let Some(map) = map {
            let named: Vec<(String, Color)> = map
                .attributes()
                .filter_map(|a| Some((a.name().to_string(), *colors.get(a.value())?)))
                .collect();
            colors.extend(named);
        }
        Theme { colors }
    }

    /// The same colors, with `own` for what the theme's fills call "phClr".
    fn with_own(&self, own: Option<Color>) -> Theme {
        let mut theme = self.clone();
        theme.colors.extend(own.map(|c| ("phClr".to_string(), c)));
        theme
    }

    /// The first and last color of a `gradFill`.
    fn blend(&self, fill: Node) -> Option<(Color, Color)> {
        let mut stops: Vec<(f32, Color)> = fill
            .descendants()
            .filter(|n| n.tag_name().name() == "gs")
            .filter_map(|n| {
                let at = n.attribute("pos").and_then(|p| p.parse().ok());
                Some((at.unwrap_or(0.0), self.color(n)?))
            })
            .collect();
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        Some((stops.first()?.1, stops.last()?.1))
    }

    /// The color in `holder`, such as a `solidFill`.
    fn color(&self, holder: Node) -> Option<Color> {
        let stored = holder.children().find(Node::is_element)?;
        let value = stored.attribute("val").unwrap_or_default();
        let mut color = match stored.tag_name().name() {
            "srgbClr" => Color::from_hex(value)?,
            "sysClr" => Color::from_hex(stored.attribute("lastClr")?)?,
            "schemeClr" => *self.colors.get(value)?,
            "scrgbClr" => {
                let part = |name: &str| {
                    let share = stored.attribute(name)?.trim_end_matches('%').parse::<f32>();
                    // Light is counted evenly here, unlike in "FF8000".
                    let light = (share.ok()? / 100_000.0).clamp(0.0, 1.0);
                    Some((light.powf(1.0 / 2.2) * 255.0).round() as u8)
                };
                Color::rgb(part("r")?, part("g")?, part("b")?)
            }
            "prstClr" => match value {
                "black" => Color::BLACK,
                "white" => Color::WHITE,
                "red" => Color::rgb(255, 0, 0),
                "green" => Color::rgb(0, 128, 0),
                "blue" => Color::rgb(0, 0, 255),
                "yellow" => Color::rgb(255, 255, 0),
                "orange" => Color::rgb(255, 165, 0),
                "purple" => Color::rgb(128, 0, 128),
                "gray" | "grey" => Color::rgb(128, 128, 128),
                "ltGray" | "lightGray" => Color::rgb(211, 211, 211),
                "dkGray" | "darkGray" => Color::rgb(169, 169, 169),
                "navy" => Color::rgb(0, 0, 128),
                "teal" => Color::rgb(0, 128, 128),
                "maroon" => Color::rgb(128, 0, 0),
                _ => return None,
            },
            _ => return None,
        };
        for change in stored.children().filter(Node::is_element) {
            let share = change
                .attribute("val")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(100_000.0)
                / 100_000.0;
            let each = |c: Color, f: &dyn Fn(f32) -> f32| Color {
                r: (f(f32::from(c.r) / 255.0).clamp(0.0, 1.0) * 255.0).round() as u8,
                g: (f(f32::from(c.g) / 255.0).clamp(0.0, 1.0) * 255.0).round() as u8,
                b: (f(f32::from(c.b) / 255.0).clamp(0.0, 1.0) * 255.0).round() as u8,
                a: c.a,
            };
            color = match change.tag_name().name() {
                "alpha" => Color {
                    a: (share.clamp(0.0, 1.0) * 255.0).round() as u8,
                    ..color
                },
                "lumMod" => lightness(color, |l| l * share),
                "lumOff" => lightness(color, |l| l + share),
                "shade" => each(color, &|v| v * share),
                "tint" => each(color, &|v| 1.0 - (1.0 - v) * share),
                _ => color,
            };
        }
        Some(color)
    }
}

/// Changes how light a color is, keeping its hue.
fn lightness(color: Color, change: impl Fn(f32) -> f32) -> Color {
    let [r, g, b] = [color.r, color.g, color.b].map(|v| f32::from(v) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let light = f32::midpoint(most, least);
    let new = change(light).clamp(0.0, 1.0);
    // Mixing towards white or black by the same share is the same as
    // changing the lightness alone.
    let mix = |v: f32| {
        let room = 1.0 - (2.0 * light - 1.0).abs();
        let new_room = 1.0 - (2.0 * new - 1.0).abs();
        if room <= f32::EPSILON {
            new
        } else {
            new + (v - light) * new_room / room
        }
    };
    let byte = |v: f32| (mix(v).clamp(0.0, 1.0) * 255.0).round() as u8;
    Color {
        r: byte(r),
        g: byte(g),
        b: byte(b),
        a: color.a,
    }
}

/// How words look, gathered from the master down to the box.
#[derive(Clone, Default)]
struct Look {
    size: Option<f32>,
    color: Option<Color>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    font: Option<String>,
    align: Option<HAlign>,
    list: Option<ListKind>,
    /// How many levels under the first its paragraph is.
    level: usize,
}

impl Look {
    /// Takes what a paragraph's properties (`lvl1pPr`, `pPr`) say.
    fn paragraph(&mut self, node: Node, theme: &Theme) {
        match node.attribute("algn") {
            Some("l" | "just") => self.align = Some(HAlign::Left),
            Some("ctr") => self.align = Some(HAlign::Center),
            Some("r") => self.align = Some(HAlign::Right),
            _ => {}
        }
        if let Some(level) = node.attribute("lvl").and_then(|l| l.parse().ok()) {
            self.level = level;
        }
        for inside in node.children().filter(Node::is_element) {
            match inside.tag_name().name() {
                "buNone" => self.list = Some(ListKind::None),
                "buChar" | "buBlip" => self.list = Some(ListKind::Bullets),
                "buAutoNum" => self.list = Some(ListKind::Numbers),
                "defRPr" => self.run(inside, theme),
                _ => {}
            }
        }
    }

    /// Takes what a run's properties (`rPr`, `defRPr`) say.
    fn run(&mut self, node: Node, theme: &Theme) {
        let yes = |name: &str| node.attribute(name).map(|v| v == "1" || v == "true");
        self.bold = yes("b").or(self.bold);
        self.italic = yes("i").or(self.italic);
        self.underline = node.attribute("u").map(|u| u != "none").or(self.underline);
        self.size = node
            .attribute("sz")
            .and_then(|s| s.parse::<f32>().ok())
            .map(|s| s / 100.0)
            .or(self.size);
        if let Some(fill) = child(node, "solidFill") {
            self.color = theme.color(fill).or(self.color);
        } else if let Some(fill) = child(node, "gradFill") {
            self.color = theme.blend(fill).map(|b| b.0).or(self.color);
        }
        if let Some(face) = child(node, "latin").and_then(|n| n.attribute("typeface"))
            // "+mj-lt" means the theme's font; Lucerna's own is used.
            && !face.starts_with('+')
        {
            self.font = Some(face.to_string());
        }
    }
}

/// Which placeholder a shape fills, if it is one: its kind and number.
fn holder(shape: Node) -> Option<(String, Option<String>)> {
    let named = shape
        .children()
        .find(|n| n.tag_name().name().starts_with("nv"))?;
    let ph = find(named, "ph")?;
    let kind = match ph.attribute("type").unwrap_or("obj") {
        "ctrTitle" => "title",
        "subTitle" | "obj" => "body",
        kind => kind,
    };
    Some((kind.to_string(), ph.attribute("idx").map(str::to_string)))
}

/// The shape in `sheet` that a placeholder takes its place and look from.
fn matching<'a>(
    sheet: Node<'a, 'a>,
    wanted: &(String, Option<String>),
    by_number: bool,
) -> Option<Node<'a, 'a>> {
    let shapes = || {
        sheet
            .descendants()
            .filter(|n| n.tag_name().name() == "sp")
            .filter_map(|n| Some((n, holder(n)?)))
    };
    by_number
        .then(|| shapes().find(|(_, h)| h.1.is_some() && h.1 == wanted.1))
        .flatten()
        .or_else(|| shapes().find(|(_, h)| h.0 == wanted.0))
        .map(|(n, _)| n)
}

struct Reader<'a> {
    zip: &'a mut Zip,
    folder: &'a Path,
    /// The page's size in the deck's units.
    width: f32,
    height: f32,
    /// Where the page lies on a slide here: a page of another shape keeps
    /// its proportions, with room at its sides.
    page: Rect,
    /// Pictures already written out, by their name in the file.
    pictures: HashMap<String, Option<PathBuf>>,
    /// Charts and diagrams that were left out.
    missing: usize,
}

/// Makes ordinary slides from the `.pptx` at `path`. Its pictures go into
/// `folder`, which is made if needed. Also returns how many charts and
/// diagrams were left out, as slides here can't have them.
pub fn as_slides(path: &Path, folder: &Path) -> Result<(Item, usize), String> {
    let mut zip = open(path)?;
    let (parts, width, height) = slide_parts(&mut zip)?;
    if parts.is_empty() {
        return Err("it has no slides".into());
    }
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let mut reader = Reader {
        zip: &mut zip,
        folder,
        width,
        height,
        page: page(width / height),
        pictures: HashMap::new(),
        missing: 0,
    };
    let mut slides = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let mut slide = reader
            .slide(part)
            .ok_or_else(|| format!("slide {} is damaged", index + 1))?;
        slide.id = lucerna_core::SlideId(index as u64 + 1);
        slide.stage_notes = slide_notes(reader.zip, part);
        slides.push(slide);
    }
    let missing = reader.missing;
    let name = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Slides".into());
    Ok((Item::new(1, name, slides), missing))
}

/// The shape of Lucerna's slides.
const ASPECT: f32 = 16.0 / 9.0;

/// The largest place on a slide for a page `aspect` times as wide as high.
fn page(aspect: f32) -> Rect {
    let width = (aspect / ASPECT).min(1.0);
    let height = (ASPECT / aspect).min(1.0);
    Rect {
        x: (1.0 - width) / 2.0,
        y: (1.0 - height) / 2.0,
        width,
        height,
    }
}

impl Reader<'_> {
    /// The deck's units in the width and the height of a slide here.
    fn units(&self) -> (f32, f32) {
        (self.width / self.page.width, self.height / self.page.height)
    }

    fn slide(&mut self, part: &str) -> Option<Slide> {
        let own = Sheet::read(self.zip, part)?;
        let empty = || Sheet {
            xml: "<none/>".into(),
            links: HashMap::new(),
        };
        let layout = own
            .linked("slideLayout")
            .and_then(|p| Sheet::read(self.zip, &p))
            .unwrap_or_else(empty);
        let master = layout
            .linked("slideMaster")
            .and_then(|p| Sheet::read(self.zip, &p))
            .unwrap_or_else(empty);
        let theme_sheet = master
            .linked("theme")
            .and_then(|p| Sheet::read(self.zip, &p))
            .unwrap_or_else(empty);
        let documents = [&own, &layout, &master].map(|s| Document::parse(&s.xml));
        let [Ok(own_xml), Ok(layout_xml), Ok(master_xml)] = &documents else {
            return None;
        };
        let roots = [own_xml, layout_xml, master_xml].map(|d| d.root_element());
        let theme = Theme::read(&theme_sheet.xml, roots);
        let sheets = [&own, &layout, &master];

        let mut slide = Slide::text(1, "");
        slide.elements.clear();
        slide.fill = Some(Fill::Color(
            theme.colors.get("bg1").copied().unwrap_or(Color::WHITE),
        ));
        for (root, sheet) in roots.iter().zip(sheets) {
            if let Some(bg) = find(*root, "bg")
                && self.background(bg, sheet, &theme_sheet, &theme, &mut slide)
            {
                break;
            }
        }
        // The master's and the layout's own drawings lie under the slide's.
        let shown = |root: Node| root.attribute("showMasterSp") != Some("0");
        for (index, root) in roots.iter().enumerate().rev() {
            let visible = match index {
                2 => shown(roots[0]) && shown(roots[1]),
                1 => shown(roots[0]),
                _ => true,
            };
            if visible && let Some(tree) = find(*root, "spTree") {
                self.shapes(tree, NO_SHIFT, index, roots, sheets, &theme, &mut slide);
            }
        }
        Some(slide)
    }

    fn background(
        &mut self,
        bg: Node,
        sheet: &Sheet,
        theme_sheet: &Sheet,
        theme: &Theme,
        slide: &mut Slide,
    ) -> bool {
        if let Some(reference) = child(bg, "bgRef") {
            // One of the theme's own backgrounds, in the color given here.
            let color = theme.color(reference);
            let number = reference
                .attribute("idx")
                .and_then(|i| i.parse::<usize>().ok()?.checked_sub(1001));
            let drawn = number.is_some_and(|number| {
                Document::parse(&theme_sheet.xml).is_ok_and(|document| {
                    find(document.root_element(), "bgFillStyleLst")
                        .and_then(|list| list.children().filter(Node::is_element).nth(number))
                        .is_some_and(|fill| {
                            self.fill(fill, theme_sheet, &theme.with_own(color), slide)
                        })
                })
            });
            if !drawn && let Some(color) = color {
                slide.fill = Some(Fill::Color(color));
            }
            return true;
        }
        child(bg, "bgPr").is_some_and(|properties| {
            properties
                .children()
                .filter(Node::is_element)
                .any(|fill| self.fill(fill, sheet, theme, slide))
        })
    }

    /// Fills the slide with a `solidFill`, `gradFill` or `blipFill`.
    fn fill(&mut self, inside: Node, sheet: &Sheet, theme: &Theme, slide: &mut Slide) -> bool {
        match inside.tag_name().name() {
            "solidFill" => {
                if let Some(color) = theme.color(inside) {
                    slide.fill = Some(Fill::Color(color));
                    return true;
                }
            }
            "gradFill" => {
                if let Some((from, to)) = theme.blend(inside) {
                    let angle = child(inside, "lin")
                        .and_then(|n| n.attribute("ang")?.parse::<f32>().ok())
                        .unwrap_or(5_400_000.0);
                    slide.fill = Some(Fill::Gradient {
                        from,
                        to,
                        // PowerPoint counts from left to right,
                        // Lucerna from bottom to top.
                        angle: (angle / 60_000.0 + 90.0) % 360.0,
                    });
                    return true;
                }
            }
            "blipFill" => {
                if let Some(path) = self.picture(inside, sheet) {
                    if self.page.width > 0.99 && self.page.height > 0.99 {
                        slide.background = Some(MediaRef::once(path.to_string_lossy()));
                    } else {
                        // Only as large as the page it was made for.
                        let mut picture = Picture::new(path.to_string_lossy());
                        picture.fit = PictureFit::Stretch;
                        slide.fill = Some(Fill::Color(Color::BLACK));
                        slide
                            .elements
                            .push(Element::new(ElementKind::Picture(picture), self.page));
                    }
                    return true;
                }
            }
            _ => {}
        }
        false
    }

    /// Writes out the picture a `blipFill` names.
    fn picture(&mut self, fill: Node, sheet: &Sheet) -> Option<PathBuf> {
        let blip = find(fill, "blip")?;
        let id = blip.attributes().find(|a| a.name() == "embed")?.value();
        let (_, part) = sheet.links.get(id)?;
        if let Some(known) = self.pictures.get(part) {
            return known.clone();
        }
        let name = part.rsplit('/').next().unwrap_or(part);
        let usable = matches!(
            crate::extension(Path::new(name)).as_str(),
            "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp" | "tif" | "tiff"
        );
        let written = usable
            .then(|| bytes(self.zip, part))
            .flatten()
            .and_then(|data| {
                let path = self.folder.join(name);
                std::fs::write(&path, data).ok()?;
                Some(path)
            });
        self.pictures.insert(part.clone(), written.clone());
        written
    }

    #[expect(clippy::too_many_arguments, reason = "one walk over three files")]
    fn shapes(
        &mut self,
        tree: Node,
        shift: Shift,
        level: usize,
        roots: [Node; 3],
        sheets: [&Sheet; 3],
        theme: &Theme,
        slide: &mut Slide,
    ) {
        for node in tree.children().filter(Node::is_element) {
            let named = node
                .children()
                .find(|n| n.tag_name().name().starts_with("nv"))
                .and_then(|n| child(n, "cNvPr"));
            if named.and_then(|n| n.attribute("hidden")) == Some("1") {
                continue;
            }
            match node.tag_name().name() {
                "grpSp" => {
                    let inner = child(node, "grpSpPr").and_then(|p| {
                        let outer = place(Some(p))?;
                        let xfrm = child(p, "xfrm")?;
                        let (x, y) = numbers(child(xfrm, "chOff"), "x", "y")?;
                        let (width, height) = numbers(child(xfrm, "chExt"), "cx", "cy")?;
                        let scale = |out: f32, inside: f32| {
                            if inside > 0.0 { out / inside } else { 1.0 }
                        };
                        let (sx, sy) = (scale(outer.width, width), scale(outer.height, height));
                        Some(Shift {
                            x: shift.x + (outer.x - x * sx) * shift.scale_x,
                            y: shift.y + (outer.y - y * sy) * shift.scale_y,
                            scale_x: shift.scale_x * sx,
                            scale_y: shift.scale_y * sy,
                        })
                    });
                    self.shapes(
                        node,
                        inner.unwrap_or(shift),
                        level,
                        roots,
                        sheets,
                        theme,
                        slide,
                    );
                }
                "pic" => {
                    let Some((bounds, turn)) =
                        place(child(node, "spPr")).map(|p| (self.rect(p, shift), p.turn))
                    else {
                        continue;
                    };
                    let Some(fill) = child(node, "blipFill") else {
                        continue;
                    };
                    let Some(path) = self.picture(fill, sheets[level]) else {
                        continue;
                    };
                    let mut picture = Picture::new(path.to_string_lossy());
                    picture.fit = PictureFit::Stretch;
                    if let Some(crop) = child(fill, "srcRect") {
                        let side = |name: &str| {
                            crop.attribute(name)
                                .and_then(|v| v.parse::<f32>().ok())
                                .unwrap_or(0.0)
                                .clamp(0.0, 99_000.0)
                                / 100_000.0
                        };
                        let (l, t, r, b) = (side("l"), side("t"), side("r"), side("b"));
                        if l + r < 1.0 && t + b < 1.0 {
                            picture.crop = Rect {
                                x: l,
                                y: t,
                                width: 1.0 - l - r,
                                height: 1.0 - t - b,
                            };
                        }
                    }
                    push(slide, ElementKind::Picture(picture), bounds, turn);
                }
                // Newer drawings come with a simpler one for programs that
                // don't know them.
                "AlternateContent" => {
                    let inside = child(node, "Fallback")
                        .filter(|n| n.children().any(|c| c.is_element()))
                        .or_else(|| child(node, "Choice"));
                    if let Some(inside) = inside {
                        self.shapes(inside, shift, level, roots, sheets, theme, slide);
                    }
                }
                "graphicFrame" => {
                    let table = find(node, "tbl");
                    match (table, place(Some(node)).map(|p| self.rect(p, shift))) {
                        (Some(table), Some(bounds)) => self.table(table, bounds, theme, slide),
                        _ => self.missing += 1,
                    }
                }
                "sp" | "cxnSp" => self.shape(node, shift, level, roots, sheets, theme, slide),
                _ => {}
            }
        }
    }

    /// A table as a text box for each cell, with the cell's color behind it.
    fn table(&self, table: Node, bounds: Rect, theme: &Theme, slide: &mut Slide) {
        let sizes = |nodes: Vec<Node>, name: &str| -> Vec<f32> {
            let all: Vec<f32> = nodes
                .iter()
                .map(|n| {
                    n.attribute(name)
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1.0)
                })
                .collect();
            let sum = all.iter().sum::<f32>().max(1.0);
            all.into_iter().map(|v| v / sum).collect()
        };
        let named = |node: Node<'_, '_>, name: &str| -> usize {
            node.attribute(name)
                .and_then(|v| v.parse().ok())
                .unwrap_or(1)
        };
        let columns: Vec<Node> = child(table, "tblGrid")
            .map(|g| {
                g.children()
                    .filter(|n| n.tag_name().name() == "gridCol")
                    .collect()
            })
            .unwrap_or_default();
        let columns = sizes(columns, "w");
        let rows: Vec<Node> = table
            .children()
            .filter(|n| n.tag_name().name() == "tr")
            .collect();
        let heights = sizes(rows.clone(), "h");
        let mut y = bounds.y;
        for (r, row) in rows.iter().enumerate() {
            let mut x = bounds.x;
            let cells = row.children().filter(|n| n.tag_name().name() == "tc");
            for (c, cell) in cells.enumerate() {
                let Some(width) = columns.get(c) else { break };
                // A cell can reach over the ones after it.
                let across = columns.iter().skip(c).take(named(cell, "gridSpan"));
                let down = heights.iter().skip(r).take(named(cell, "rowSpan"));
                let place = Rect {
                    x,
                    y,
                    width: across.sum::<f32>() * bounds.width,
                    height: down.sum::<f32>() * bounds.height,
                };
                x += width * bounds.width;
                if cell.attribute("hMerge").is_some() || cell.attribute("vMerge").is_some() {
                    continue;
                }
                let look = child(cell, "tcPr");
                if let Some(color) = look
                    .and_then(|p| child(p, "solidFill"))
                    .and_then(|f| theme.color(f))
                {
                    let shape = Shape {
                        kind: ShapeKind::Rectangle,
                        fill: Some(color),
                        border: None,
                        border_width: 0.0,
                        corner_radius: 0.0,
                        opacity: 1.0,
                    };
                    slide
                        .elements
                        .push(Element::new(ElementKind::Shape(shape), place));
                }
                let Some(body) = child(cell, "txBody") else {
                    continue;
                };
                if plain_words(body).trim().is_empty() {
                    continue;
                }
                let mut words = self.words(body, Look::default(), 1.0, theme);
                words.style.valign = match look.and_then(|p| p.attribute("anchor")) {
                    Some("ctr") => VAlign::Middle,
                    Some("b") => VAlign::Bottom,
                    _ => VAlign::Top,
                };
                slide.elements.push(Element::new(
                    ElementKind::Text(words),
                    inset(place, body, self.units()),
                ));
            }
            y += heights[r] * bounds.height;
        }
    }

    fn rect(&self, place: Place, shift: Shift) -> Rect {
        let (across, down) = self.units();
        Rect {
            x: self.page.x + (shift.x + place.x * shift.scale_x) / across,
            y: self.page.y + (shift.y + place.y * shift.scale_y) / down,
            width: place.width * shift.scale_x / across,
            height: place.height * shift.scale_y / down,
        }
    }

    #[expect(clippy::too_many_arguments, reason = "one walk over three files")]
    fn shape(
        &mut self,
        node: Node,
        shift: Shift,
        level: usize,
        roots: [Node; 3],
        sheets: [&Sheet; 3],
        theme: &Theme,
        slide: &mut Slide,
    ) {
        let holder = holder(node);
        // Placeholders of the layout and master are empty frames, and the
        // page number, date and footer aren't for the screen.
        if let Some((kind, _)) = &holder
            && (level > 0 || matches!(kind.as_str(), "sldNum" | "dt" | "ftr" | "hdr"))
        {
            return;
        }
        let from_layout = holder.as_ref().and_then(|h| matching(roots[1], h, true));
        let from_master = holder.as_ref().and_then(|h| {
            // The layout says what kind a numbered placeholder is.
            let kind = from_layout.and_then(self::holder).unwrap_or(h.clone());
            matching(roots[2], &kind, false)
        });
        let chain: Vec<Node> = [from_master, from_layout, Some(node)]
            .into_iter()
            .flatten()
            .collect();
        let Some((bounds, turn)) = chain
            .iter()
            .rev()
            .find_map(|n| place(child(*n, "spPr")))
            .map(|p| (self.rect(p, shift), p.turn))
        else {
            return;
        };
        if let Some(properties) = child(node, "spPr") {
            if let Some(fill) = child(properties, "blipFill")
                && let Some(path) = self.picture(fill, sheets[level])
            {
                let picture = Picture::new(path.to_string_lossy());
                push(slide, ElementKind::Picture(picture), bounds, turn);
            } else if let Some(shape) = self.outline(node, &chain, theme) {
                let mut bounds = bounds;
                // A line has no thickness of its own, but needs a box.
                bounds.width = bounds.width.max(0.002);
                bounds.height = bounds.height.max(0.002);
                push(slide, ElementKind::Shape(shape), bounds, turn);
            }
        }
        let Some(body) = child(node, "txBody") else {
            return;
        };
        if plain_words(body).trim().is_empty() {
            return;
        }
        let mut look = Look::default();
        let styles = find(roots[2], "txStyles").and_then(|styles| {
            child(
                styles,
                match holder.as_ref().map(|h| h.0.as_str()) {
                    Some("title") => "titleStyle",
                    Some("body") => "bodyStyle",
                    _ => "otherStyle",
                },
            )
        });
        let first_level = |list: Node, look: &mut Look| {
            if let Some(level) = list.children().find(|n| n.tag_name().name() == "lvl1pPr") {
                look.paragraph(level, theme);
            }
        };
        if let Some(styles) = styles {
            first_level(styles, &mut look);
        }
        // Words in a shape take the color its style names.
        if let Some(color) = child(node, "style")
            .and_then(|s| child(s, "fontRef"))
            .and_then(|f| theme.color(f))
        {
            look.color = Some(color);
        }
        let mut anchor = None;
        let mut shrink = 1.0;
        for shape in &chain {
            let Some(body) = child(*shape, "txBody") else {
                continue;
            };
            if let Some(list) = child(body, "lstStyle") {
                first_level(list, &mut look);
            }
            if let Some(properties) = child(body, "bodyPr") {
                anchor = properties.attribute("anchor").or(anchor);
                shrink = child(properties, "normAutofit")
                    .and_then(|n| n.attribute("fontScale")?.parse::<f32>().ok())
                    .map_or(1.0, |s| s / 100_000.0);
            }
        }
        let bounds = inset(bounds, body, self.units());
        let words = self.words(body, look, shrink, theme);
        let mut words = words;
        words.style.valign = match anchor {
            Some("ctr") => VAlign::Middle,
            Some("b") => VAlign::Bottom,
            _ => VAlign::Top,
        };
        push(slide, ElementKind::Text(words), bounds, turn);
    }

    /// The shape itself, if it can be seen. What the shape leaves out comes
    /// from the placeholders it fills, before it in `chain`.
    fn outline(&self, node: Node, chain: &[Node], theme: &Theme) -> Option<Shape> {
        let given = |names: &[&str]| {
            chain.iter().rev().find_map(|n| {
                child(*n, "spPr")?
                    .children()
                    .find(|n| names.contains(&n.tag_name().name()))
            })
        };
        let geometry = given(&["prstGeom"]).and_then(|n| n.attribute("prst"));
        let line = node.tag_name().name() == "cxnSp" || geometry == Some("line");
        let kind = match geometry {
            _ if line => ShapeKind::Line,
            Some("ellipse") => ShapeKind::Ellipse,
            Some(name) if name.starts_with("round") => ShapeKind::RoundedRectangle,
            // Placeholders often don't say that they are rectangles, and
            // shapes drawn by hand have no simpler outline.
            _ => ShapeKind::Rectangle,
        };
        let style = child(node, "style");
        let from_style = |name: &str| {
            style
                .and_then(|s| child(s, name))
                .filter(|r| r.attribute("idx") != Some("0"))
                .and_then(|r| theme.color(r))
        };
        let inside = given(&["noFill", "solidFill", "gradFill", "blipFill", "pattFill"]);
        let fill = match inside.map(|n| (n, n.tag_name().name())) {
            Some((n, "solidFill")) => theme.color(n),
            Some((n, "gradFill")) => theme.blend(n).map(|b| b.0),
            Some((n, "pattFill")) => child(n, "fgClr").and_then(|c| theme.color(c)),
            Some(_) => None,
            None => from_style("fillRef"),
        };
        let edge = given(&["ln"]);
        let border = match edge {
            Some(ln) if child(ln, "noFill").is_some() => None,
            Some(ln) => child(ln, "solidFill")
                .and_then(|f| theme.color(f))
                .or_else(|| from_style("lnRef")),
            None => from_style("lnRef"),
        };
        if fill.is_none() && border.is_none() {
            return None;
        }
        let thickness = edge
            .and_then(|ln| ln.attribute("w")?.parse::<f32>().ok())
            .unwrap_or(9525.0);
        Some(Shape {
            kind,
            fill: fill.filter(|_| !line),
            border,
            border_width: thickness / self.units().1,
            corner_radius: 0.03,
            opacity: 1.0,
        })
    }

    fn words(&self, body: Node, base: Look, shrink: f32, theme: &Theme) -> TextBox {
        let size = |points: f32| points * shrink * 12_700.0 / self.units().1;
        let mut runs: Vec<(String, Look)> = Vec::new();
        let mut first: Option<Look> = None;
        let paragraphs: Vec<Node> = body
            .children()
            .filter(|n| n.tag_name().name() == "p")
            .collect();
        for (index, paragraph) in paragraphs.iter().enumerate() {
            let mut look = base.clone();
            if let Some(properties) = child(*paragraph, "pPr") {
                look.paragraph(properties, theme);
            }
            if index > 0 {
                runs.push(("\n".into(), look.clone()));
            }
            // In a list, a line's level is the tabs at its start.
            let listed = look.list.is_some_and(|l| l != ListKind::None);
            if listed && look.level > 0 {
                runs.push(("\t".repeat(look.level.min(8)), look.clone()));
            }
            let row = if listed {
                SOFT_BREAK.to_string()
            } else {
                "\n".to_string()
            };
            for piece in paragraph.children().filter(Node::is_element) {
                let mut here = look.clone();
                if let Some(properties) = child(piece, "rPr") {
                    here.run(properties, theme);
                }
                let words = match piece.tag_name().name() {
                    "br" => row.clone(),
                    "r" | "fld" => child(piece, "t")
                        .and_then(|t| t.text())
                        .unwrap_or_default()
                        .replace('\u{b}', &row),
                    _ => continue,
                };
                if first.is_none() && !words.trim().is_empty() {
                    first = Some(here.clone());
                }
                runs.push((words, here));
            }
        }
        let main = first.unwrap_or(base);
        let style = TextStyle {
            font: main.font.clone(),
            size: size(main.size.unwrap_or(18.0)),
            color: main
                .color
                .or_else(|| theme.colors.get("tx1").copied())
                .unwrap_or(Color::BLACK),
            bold: main.bold.unwrap_or(false),
            italic: main.italic.unwrap_or(false),
            underline: main.underline.unwrap_or(false),
            align: main.align.unwrap_or(HAlign::Left),
            list: main.list.unwrap_or(ListKind::None),
            line_spacing: 1.2,
            ..TextStyle::default()
        };
        let runs = runs
            .into_iter()
            .map(|(text, look)| {
                let differs = |a: bool, b: Option<bool>| b.filter(|b| *b != a);
                Run {
                    text,
                    format: RunFormat {
                        font: look.font.filter(|f| Some(f) != style.font.as_ref()),
                        size: look
                            .size
                            .map(size)
                            .filter(|s| (s - style.size).abs() > 0.0005),
                        color: look.color.filter(|c| *c != style.color),
                        bold: differs(style.bold, look.bold),
                        italic: differs(style.italic, look.italic),
                        underline: differs(style.underline, look.underline),
                    },
                }
            })
            .collect();
        let mut words = TextBox { runs, style };
        words.tidy();
        words
    }
}

fn push(slide: &mut Slide, kind: ElementKind, bounds: Rect, turn: f32) {
    let mut element = Element::new(kind, bounds);
    element.set_turn(turn);
    slide.elements.push(element);
}

/// PowerPoint keeps words a little away from their box's edges.
fn inset(bounds: Rect, body: Node, (width, height): (f32, f32)) -> Rect {
    let properties = child(body, "bodyPr");
    let side = |name: &str, usual: f32| {
        properties
            .and_then(|p| p.attribute(name)?.parse::<f32>().ok())
            .unwrap_or(usual)
    };
    let (l, r) = (
        side("lIns", 91_440.0) / width,
        side("rIns", 91_440.0) / width,
    );
    let (t, b) = (
        side("tIns", 45_720.0) / height,
        side("bIns", 45_720.0) / height,
    );
    if l + r >= bounds.width || t + b >= bounds.height {
        return bounds;
    }
    Rect {
        x: bounds.x + l,
        y: bounds.y + t,
        width: bounds.width - l - r,
        height: bounds.height - t - b,
    }
}
