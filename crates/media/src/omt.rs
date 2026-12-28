//! Pictures from the network with OMT, the open alternative to NDI.

use std::sync::atomic::{AtomicBool, Ordering};

use gstreamer as gst;
use gstreamer::prelude::*;
use lucerna_omt::{Frame, Pixels, Receiver};

use crate::OpenError;

/// How the names of sources start among the cameras.
const SOURCE: &str = "OMT: ";

/// Whether sources are listed among the cameras.
static LISTED: AtomicBool = AtomicBool::new(false);

/// Lists the sources on the network among the cameras, or not.
pub fn list_sources(on: bool) {
    LISTED.store(on, Ordering::Release);
}

/// The names of the sources on the network, for the list of cameras. Takes
/// up to a second and a half.
pub(crate) fn sources() -> Vec<String> {
    if !LISTED.load(Ordering::Acquire) {
        return Vec::new();
    }
    let names = lucerna_omt::sources().into_iter();
    names.map(|name| format!("{SOURCE}{name}")).collect()
}

/// If `camera` is a source on the network, a pipeline element with its
/// pictures. It needn't be there yet.
pub(crate) fn source(camera: &str) -> Option<Result<gst::Element, OpenError>> {
    camera.strip_prefix(SOURCE).map(watch)
}

fn watch(name: &str) -> Result<gst::Element, OpenError> {
    crate::gst::init()?;
    let to = crate::live::from_network();
    let element: gst::Element = to.clone().upcast();
    let to = to.downgrade();
    let mut known = None;
    let receiver = Receiver::new(name, move |frame| {
        // Ends once the pipeline is gone.
        let Some(to) = to.upgrade() else {
            return false;
        };
        let caps = caps(&frame);
        if known.as_ref() != Some(&caps) {
            to.set_caps(Some(&caps));
            known = Some(caps);
        }
        // While the pipeline starts or stops there is nowhere to put it.
        to.push_buffer(gst::Buffer::from_slice(frame.bytes)).ok();
        true
    })
    .map_err(|error| OpenError(format!("could not watch this source: {error}")))?;
    // It goes with the element, also if no picture ever came.
    element.add_weak_ref_notify(move || drop(receiver));
    Ok(element)
}

fn caps(frame: &Frame) -> gst::Caps {
    let (width, height) = frame.size;
    let (rate, per) = frame.rate;
    let (format, colors) = match frame.pixels {
        Pixels::Bgra => ("BGRA", "sRGB"),
        Pixels::Uyvy if frame.is_709 => ("UYVY", "bt709"),
        Pixels::Uyvy => ("UYVY", "bt601"),
    };
    let fields = if frame.has_fields {
        "interleaved"
    } else {
        "progressive"
    };
    let rate = i32::try_from(rate).unwrap_or(0);
    let per = i32::try_from(per).unwrap_or(1).max(1);
    gst::Caps::builder("video/x-raw")
        .field("format", format)
        .field("width", width as i32)
        .field("height", height as i32)
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .field("framerate", gst::Fraction::new(rate, per))
        .field("interlace-mode", fields)
        .field("colorimetry", colors)
        .build()
}
