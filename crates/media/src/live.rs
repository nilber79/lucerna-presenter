//! Pictures that happen now: cameras, capture cards and screens.
//!
//! They are named by address: `camera://` with the name the computer gives
//! the device, or `screen://` with something the app finds the display by.
//! Names survive replugging, and mostly another computer with the same
//! camera.

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app::{AppSrc, AppStreamType};

use crate::OpenError;

/// How GStreamer ends the names of Blackmagic's cards that take a picture.
const DECKLINK: &str = " (Video Capture)";

/// How cameras' addresses start.
pub const CAMERA: &str = "camera://";

/// A display to show, in real pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenArea {
    /// Windows' handle of the display; 0 elsewhere.
    pub handle: u64,
    /// The display's place in the system's list, from 0.
    pub index: u32,
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// Takes pictures from the network into a pipeline.
pub(crate) fn from_network() -> AppSrc {
    let to = AppSrc::builder()
        .is_live(true)
        .do_timestamp(true)
        .format(gst::Format::Time)
        .stream_type(AppStreamType::Stream)
        .build();
    // The newest picture matters most.
    to.set_property("max-buffers", 2u64);
    to.set_property_from_str("leaky-type", "downstream");
    to
}

/// The names of the cameras and capture cards. Asking takes a moment: call
/// it off the UI thread.
pub fn cameras() -> Result<Vec<String>, OpenError> {
    let mut names: Vec<String> = devices()?.into_iter().map(|(name, _)| name).collect();
    names.extend(crate::ndi::sources());
    names.extend(crate::omt::sources());
    Ok(names)
}

/// Every camera with its name; two of a kind get numbers.
fn devices() -> Result<Vec<(String, gst::Device)>, OpenError> {
    crate::gst::init()?;
    let found: Vec<gst::Device> = crate::gst::devices("Video/Source")
        .ok_or_else(|| OpenError("could not list the cameras".into()))?
        .into_iter()
        // Screens are listed too on some systems.
        .filter(|d| !d.device_class().contains("Monitor"))
        // GStreamer's own way to NDI, which not every system has.
        .filter(|d| !d.device_class().contains("Network"))
        .collect();
    let mut named: Vec<(String, gst::Device)> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for device in found {
        let name = device.display_name();
        let name = name.trim_end_matches(DECKLINK).to_string();
        // Windows can list one camera through two of its systems.
        let api = |d: &gst::Device| {
            d.properties()
                .and_then(|p| p.get::<String>("device.api").ok())
        };
        if named
            .iter()
            .any(|(n, other)| *n == name && api(other) != api(&device))
        {
            continue;
        }
        seen.push(name.clone());
        let count = seen.iter().filter(|n| **n == name).count();
        named.push((
            if count == 1 {
                name
            } else {
                format!("{name} #{count}")
            },
            device,
        ));
    }
    Ok(named)
}

/// The camera called `name` as a pipeline element, with the picture size to
/// ask it for.
pub(crate) fn camera(name: &str) -> Result<(gst::Element, Option<gst::Caps>), OpenError> {
    if let Some(source) = crate::ndi::source(name).or_else(|| crate::omt::source(name)) {
        return source.map(|element| (element, None));
    }
    let device = devices()?
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, d)| d)
        .ok_or_else(|| OpenError("this camera isn\u{2019}t connected".into()))?;
    // It finds out itself what comes in, and says it can do everything.
    let is_decklink = device.display_name().ends_with(DECKLINK);
    let element = device
        .create_element(None)
        .map_err(|_| OpenError("this camera can\u{2019}t be opened".into()))?;
    let caps = device.caps().filter(|_| !is_decklink);
    Ok((element, caps.and_then(|caps| best(&caps))))
}

/// The best picture a camera offers that computers can keep up with: up to
/// 1080p, smooth before sharp. Cameras list what they can do in no useful
/// order, and many are only smooth in their compressed form.
fn best(caps: &gst::Caps) -> Option<gst::Caps> {
    let number = |s: &gst::StructureRef, field: &str| {
        let value = s.value(field).ok()?;
        value
            .get::<i32>()
            .ok()
            .or_else(|| value.get::<gst::IntRange<i32>>().ok().map(|r| r.max()))
    };
    let rate = |s: &gst::StructureRef| {
        let fraction = |f: gst::Fraction| f64::from(f.numer()) / f64::from(f.denom().max(1));
        let Ok(value) = s.value("framerate") else {
            return 30.0;
        };
        if let Ok(f) = value.get::<gst::Fraction>() {
            return fraction(f);
        }
        if let Ok(range) = value.get::<gst::FractionRange>() {
            return fraction(range.max());
        }
        value
            .get::<gst::List>()
            .ok()
            .and_then(|l| {
                l.iter()
                    .filter_map(|v| v.get::<gst::Fraction>().ok())
                    .map(fraction)
                    .reduce(f64::max)
            })
            .unwrap_or(30.0)
    };
    let (index, _) = caps
        .iter()
        .enumerate()
        .filter(|(_, s)| s.name() == "video/x-raw" || s.name() == "image/jpeg")
        .filter_map(|(i, s)| {
            let (w, h) = (number(s, "width")?, number(s, "height")?);
            (w <= 1920 && h <= 1200).then(|| {
                let smooth = rate(s) >= 24.0;
                let raw = s.name() == "video/x-raw";
                (i, (smooth, w * h, rate(s).min(60.0) as i32, raw))
            })
        })
        .max_by_key(|(_, worth)| *worth)?;
    let mut chosen = gst::Caps::new_empty();
    chosen
        .get_mut()?
        .append_structure(caps.structure(index)?.to_owned());
    chosen.fixate();
    Some(chosen)
}

/// A pipeline element that films a display.
pub(crate) fn screen(area: ScreenArea) -> Result<gst::Element, OpenError> {
    crate::gst::init()?;
    let made = if cfg!(target_os = "windows") {
        gst::ElementFactory::make("d3d11screencapturesrc")
            .property("monitor-handle", area.handle)
            .property("show-cursor", true)
            .build()
    } else if cfg!(target_os = "macos") {
        gst::ElementFactory::make("avfvideosrc")
            .property("capture-screen", true)
            .property("capture-screen-cursor", true)
            .property("device-index", area.index as i32)
            .build()
    } else {
        gst::ElementFactory::make("ximagesrc")
            .property("use-damage", false)
            .property("startx", area.x.max(0) as u32)
            .property("starty", area.y.max(0) as u32)
            // The last pixel counts.
            .property(
                "endx",
                (area.x.max(0) as u32 + area.width).saturating_sub(1),
            )
            .property(
                "endy",
                (area.y.max(0) as u32 + area.height).saturating_sub(1),
            )
            .build()
    };
    made.map_err(|_| OpenError("this build of GStreamer can\u{2019}t film the screen".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smooth_picture_is_better_than_a_sharp_one() {
        crate::gst::init().expect("GStreamer starts");
        let raw = |w: i32, h: i32, fps: i32| {
            gst::Structure::builder("video/x-raw")
                .field("format", "YUY2")
                .field("width", w)
                .field("height", h)
                .field("framerate", gst::Fraction::new(fps, 1))
                .build()
        };
        let jpeg = gst::Structure::builder("image/jpeg")
            .field("width", 1280)
            .field("height", 720)
            .field("framerate", gst::Fraction::new(30, 1))
            .build();
        let caps: gst::Caps = [
            raw(640, 480, 30),
            raw(1920, 1080, 5),
            jpeg,
            raw(3840, 2160, 30),
        ]
        .into_iter()
        .collect();
        let best = best(&caps).expect("one fits");
        let chosen = best.structure(0).unwrap();
        assert_eq!(chosen.name(), "image/jpeg");
        assert_eq!(chosen.get::<i32>("width").unwrap(), 1280);
    }

    #[test]
    fn listing_cameras_works_without_any() {
        assert!(cameras().is_ok());
        assert!(camera("no such camera").is_err());
    }
}
