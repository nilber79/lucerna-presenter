//! Picture files as they are drawn: small copies for the small slides the
//! operator sees, and whole ones for the outputs. Small ones look smooth
//! and take little memory, so a deck of a hundred pictures is no burden;
//! whole ones not shown for a while are let go.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{App, Asset, ImageCacheError, ImageSource, RenderImage};
use image::{DynamicImage, Frame, ImageDecoder, ImageReader};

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

impl Asset for Sized {
    type Source = (PathBuf, u32);
    type Output = Loaded;

    #[expect(
        clippy::manual_async_fn,
        reason = "an async fn would hold on to the app"
    )]
    fn load(
        (path, most): Self::Source,
        _: &mut App,
    ) -> impl Future<Output = Loaded> + Send + 'static {
        async move { read(&path, most).map_err(|e| ImageCacheError::Asset(e.into())) }
    }
}

fn read(path: &Path, most: u32) -> Result<Arc<RenderImage>, String> {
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
    Ok(Arc::new(RenderImage::new([Frame::new(pixels)])))
}

thread_local! {
    /// When each whole picture was last drawn.
    static SHOWN: RefCell<HashMap<PathBuf, Instant>> = RefCell::default();
}

/// Moving pictures and drawings go through GPUI's own reader.
fn special(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        ["gif", "webp", "svg"]
            .iter()
            .any(|s| e.eq_ignore_ascii_case(s))
    })
}

/// The picture at `path` for a place `width` pixels wide.
pub fn source(path: &str, width: f32) -> ImageSource {
    let path = PathBuf::from(path);
    if special(&path) {
        return ImageSource::from(path);
    }
    let small = width <= SMALL as f32;
    ImageSource::Custom(Arc::new(move |window, cx| {
        let small_copy = (path.clone(), SMALL);
        if small {
            return window.use_asset::<Sized>(&small_copy, cx);
        }
        SHOWN.with_borrow_mut(|shown| shown.insert(path.clone(), Instant::now()));
        window
            .use_asset::<Sized>(&(path.clone(), BIGGEST), cx)
            // The small copy is there at once if the operator saw the
            // slide, and stands in for the moment the whole one takes.
            .or_else(|| window.get_asset::<Sized>(&small_copy, cx))
    }))
}

/// Reads the picture at `path` so it is there when a slide needs it.
pub fn get_ready(path: &str, cx: &mut App) {
    let path = PathBuf::from(path);
    if !special(&path) {
        SHOWN.with_borrow_mut(|shown| shown.insert(path.clone(), Instant::now()));
        cx.fetch_asset::<Sized>(&(path, BIGGEST));
    }
}

/// Forgets the picture at `path`, because the file changed.
pub fn forget(path: PathBuf, cx: &mut App) {
    if special(&path) {
        ImageSource::from(path).remove_asset(cx);
        return;
    }
    SHOWN.with_borrow_mut(|shown| shown.remove(&path));
    for size in [SMALL, BIGGEST] {
        drop_copy((path.clone(), size), cx);
    }
}

fn drop_copy(source: (PathBuf, u32), cx: &mut App) {
    // Asking starts reading a picture that isn't there; removing it right
    // after stops that again.
    let image = cx.fetch_asset::<Sized>(&source);
    cx.remove_asset::<Sized>(&source);
    if let Some(Ok(image)) = image {
        cx.drop_image(image, None);
    }
}

/// Lets go of whole pictures that weren't shown for a while.
pub fn tidy(cx: &mut App) {
    let old = SHOWN.with_borrow_mut(|shown| {
        let mut resting: Vec<(Instant, PathBuf)> = shown
            .iter()
            .filter(|(_, at)| at.elapsed() > REST)
            .map(|(path, at)| (*at, path.clone()))
            .collect();
        resting.sort();
        resting.truncate(resting.len().saturating_sub(KEEP));
        for (_, path) in &resting {
            shown.remove(path);
        }
        resting
    });
    for (_, path) in old {
        drop_copy((path, BIGGEST), cx);
    }
}
