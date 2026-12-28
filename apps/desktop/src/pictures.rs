//! Picture files as they are drawn: small copies for the small slides the
//! operator sees, and whole ones for the outputs. Small ones look smooth
//! and take little memory, so a deck of a hundred pictures is no burden;
//! whole ones not shown for a while are let go.

use crate::language::t;
use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

use gpui::{App, Asset, ImageCacheError, ImageSource, ImgResourceLoader, RenderImage, Window};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader, RgbaImage};
use lucerna_core::PictureFilter;

/// Slides drawn narrower than this use a small copy.
const SMALL: u32 = 480;
/// No side is kept bigger than this: the most a graphics card surely takes,
/// and as much as an 8K screen shows.
const BIGGEST: u32 = 8192;
/// How many whole pictures stay in memory without being shown.
const KEEP: usize = 6;
/// How long a picture not shown stays at least.
const REST: Duration = Duration::from_secs(20);

type Loaded = Result<Arc<RenderImage>, ImageCacheError>;

/// A picture file no bigger than some number of pixels each way.
struct Sized;

/// A file, the most pixels each way, how it looks different, and whether
/// it is for a key: white, and as see-through as the picture is.
type Version = (PathBuf, u32, PictureFilter, bool);

impl Asset for Sized {
    type Source = Version;
    type Output = Loaded;

    #[expect(
        clippy::manual_async_fn,
        reason = "an async fn would hold on to the app"
    )]
    fn load(
        (path, most, filter, key): Self::Source,
        cx: &mut App,
    ) -> impl Future<Output = Loaded> + Send + 'static {
        let svg = cx.svg_renderer();
        async move {
            let read = if key && special(&path) && is_svg(&path) {
                drawing(&path, &svg)
            } else {
                read(&path, most, filter)
            };
            let read = if key {
                read.and_then(|r| whiten(&r))
            } else {
                read
            };
            read.map_err(|e| ImageCacheError::Asset(e.into()))
        }
    }
}

fn is_svg(path: &Path) -> bool {
    let kind = path.extension();
    kind.is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// An SVG file, twice its own size.
fn drawing(path: &Path, svg: &gpui::SvgRenderer) -> Result<Arc<RenderImage>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    svg.render_single_frame(&bytes, 2.0)
        .map_err(|e| e.to_string())
}

/// `picture` all white, as solid as it was.
fn whiten(picture: &RenderImage) -> Result<Arc<RenderImage>, String> {
    let size = picture.size(0);
    let mut pixels = picture.as_bytes(0).unwrap_or_default().to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        *pixel = [255, 255, 255, pixel[3]];
    }
    let (w, h) = (i32::from(size.width) as u32, i32::from(size.height) as u32);
    let pixels = RgbaImage::from_raw(w, h, pixels).ok_or(t("no room"))?;
    Ok(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

fn read(path: &Path, most: u32, filter: PictureFilter) -> Result<Arc<RenderImage>, String> {
    if let Some(text) = path.to_str().and_then(lucerna_core::qr_text) {
        return qr_code(text, most);
    }
    let error = |e: image::ImageError| e.to_string();
    let mut decoder = ImageReader::open(path)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(error)?;
    // Phones store photos lying down and say which way is up.
    let turned = decoder.orientation().map_err(error)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(error)?;
    if picture.width() > most || picture.height() > most {
        picture = picture.thumbnail(most, most);
    }
    picture.apply_orientation(turned);
    let mut pixels = picture.into_rgba8();
    // GPUI wants blue first.
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    if !filter.is_none() {
        let (width, height, changed) =
            lucerna_media::filtered(pixels.width(), pixels.height(), &pixels, &filter);
        pixels = RgbaImage::from_raw(width, height, changed).ok_or(t("no room"))?;
    }
    Ok(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

/// A QR code that opens `text`, dark on white with its quiet edge, no
/// larger than `most` pixels.
fn qr_code(text: &str, most: u32) -> Result<Arc<RenderImage>, String> {
    use qrcodegen::{QrCode, QrCodeEcc};
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).map_err(|e| e.to_string())?;
    const EDGE: i32 = 4;
    let side = (code.size() + 2 * EDGE) as u32;
    // Whole pixels for each square, so its edges are sharp.
    let square = (most.min(1600) / side).max(1);
    let pixels = RgbaImage::from_fn(side * square, side * square, |x, y| {
        let at = |v: u32| (v / square) as i32 - EDGE;
        let ink = if code.get_module(at(x), at(y)) {
            0
        } else {
            255
        };
        image::Rgba([ink, ink, ink, 255])
    });
    Ok(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

thread_local! {
    /// When each version of each picture was last drawn.
    static SHOWN: RefCell<HashMap<Version, Instant>> = RefCell::default();
}

fn note(version: &Version) {
    SHOWN.with_borrow_mut(|shown| match shown.get_mut(version) {
        Some(at) => *at = Instant::now(),
        None => {
            shown.insert(version.clone(), Instant::now());
        }
    });
}

/// Moving pictures and drawings go through GPUI's own reader, which knows
/// no filters.
fn special(path: &Path) -> bool {
    let code = path
        .to_str()
        .is_some_and(|p| lucerna_core::qr_text(p).is_some());
    !code
        && path.extension().is_some_and(|e| {
            ["gif", "webp", "svg"]
                .iter()
                .any(|s| e.eq_ignore_ascii_case(s))
        })
}

/// The picture at `path` for a place `width` pixels wide.
pub fn source(path: &str, width: f32, filter: PictureFilter) -> ImageSource {
    let path = PathBuf::from(path);
    let key = crate::matte::on();
    if special(&path) && !key {
        return ImageSource::from(path);
    }
    let small_copy = (path.clone(), SMALL, filter, key);
    let whole = (path, BIGGEST, filter, key);
    let small = width <= SMALL as f32;
    ImageSource::Custom(Arc::new(move |window, cx| {
        if small {
            note(&small_copy);
            return window.use_asset::<Sized>(&small_copy, cx);
        }
        note(&whole);
        window
            .use_asset::<Sized>(&whole, cx)
            // The small copy is there at once if the operator saw the
            // slide, and stands in for the moment the whole one takes.
            .or_else(|| window.get_asset::<Sized>(&small_copy, cx))
    }))
}

/// The picture at `path` for a place `width` pixels wide, once it is read,
/// and which of its frames to show now.
pub fn now(
    path: &str,
    width: f32,
    window: &mut Window,
    cx: &mut App,
) -> Option<(Arc<RenderImage>, usize)> {
    let image = match source(path, width, PictureFilter::default()) {
        ImageSource::Custom(read) => read(window, cx)?.ok()?,
        ImageSource::Resource(file) => window.use_asset::<ImgResourceLoader>(&file, cx)?.ok()?,
        _ => return None,
    };
    let frames = image.frame_count();
    if frames < 2 {
        return Some((image, 0));
    }
    // Every screen shows a moving picture at the same place.
    static SINCE: LazyLock<Instant> = LazyLock::new(Instant::now);
    window.request_animation_frame();
    let lengths: Vec<Duration> = (0..frames)
        .map(|n| Duration::from(image.delay(n)).max(Duration::from_millis(10)))
        .collect();
    let whole = lengths.iter().sum::<Duration>().as_millis().max(1);
    let mut at = SINCE.elapsed().as_millis() % whole;
    let mut frame = 0;
    for (n, length) in lengths.iter().enumerate() {
        frame = n;
        match at.checked_sub(length.as_millis()) {
            Some(rest) => at = rest,
            None => break,
        }
    }
    Some((image, frame))
}

/// Reads the picture at `path` so it is there when a slide needs it.
pub fn get_ready(path: &str, filter: PictureFilter, cx: &mut App) {
    let path = PathBuf::from(path);
    if !special(&path) {
        let whole = (path, BIGGEST, filter, false);
        note(&whole);
        cx.fetch_asset::<Sized>(&whole);
    }
}

/// Forgets the picture at `path`, because the file changed.
pub fn forget(path: PathBuf, cx: &mut App) {
    if special(&path) {
        ImageSource::from(path.clone()).remove_asset(cx);
    }
    let versions: Vec<Version> = SHOWN.with_borrow_mut(|shown| {
        let of_it: Vec<Version> = shown.keys().filter(|v| v.0 == path).cloned().collect();
        shown.retain(|v, _| v.0 != path);
        of_it
    });
    for version in versions {
        drop_copy(version, cx);
    }
}

fn drop_copy(source: Version, cx: &mut App) {
    // Asking starts reading a picture that isn't there; removing it right
    // after stops that again.
    let image = cx.fetch_asset::<Sized>(&source);
    cx.remove_asset::<Sized>(&source);
    if let Some(Ok(image)) = image {
        cx.drop_image(image, None);
    }
}

/// Lets go of whole pictures, and ones with a filter that was tried, that
/// weren't shown for a while.
pub fn tidy(cx: &mut App) {
    let old = SHOWN.with_borrow_mut(|shown| {
        let mut resting: Vec<(Instant, Version)> = shown
            .iter()
            .filter(|(v, at)| at.elapsed() > REST && (v.1 == BIGGEST || !v.2.is_none() || v.3))
            .map(|(version, at)| (*at, version.clone()))
            .collect();
        resting.sort_by_key(|(at, _)| *at);
        resting.truncate(resting.len().saturating_sub(KEEP));
        for (_, version) in &resting {
            shown.remove(version);
        }
        resting
    });
    for (_, version) in old {
        drop_copy(version, cx);
    }
}
