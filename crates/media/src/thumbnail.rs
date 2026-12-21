//! Still pictures of video files for the media library.

use std::time::Duration;

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app as gst_app;

use crate::OpenError;

/// A still from a video, and how long the video is.
#[derive(Debug, Clone)]
pub struct Thumbnail {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Tightly packed BGRA.
    pub bgra: Vec<u8>,
    /// The video's length, when the file says.
    pub duration: Option<Duration>,
}

/// How long to wait for a file to open or a seek to finish.
const WAIT: gst::ClockTime = gst::ClockTime::from_seconds(5);

/// Makes a still `width` pixels wide from a frame a little way into the
/// video at `path` (a tenth of its length, at most 2 s), so it isn't a
/// black first frame. Blocks: call it off the UI thread.
pub fn thumbnail(path: &str, width: u32) -> Result<Thumbnail, OpenError> {
    crate::gst::init()?;
    let uri = crate::gst::uri_for(path)?;
    let description = format!(
        "uridecodebin name=src caps=video/x-raw(ANY) ! videoconvert ! videoscale ! \
         video/x-raw,format=BGRA,width={width},pixel-aspect-ratio=1/1 ! \
         appsink name=sink sync=false max-buffers=1 drop=true"
    );
    let pipeline = gst::parse::launch(&description)
        .map_err(|e| OpenError(format!("{path}: {e}")))?
        .downcast::<gst::Pipeline>()
        .map_err(|_| OpenError("not a pipeline".into()))?;
    let src = pipeline
        .by_name("src")
        .ok_or_else(|| OpenError("no source".into()))?;
    src.set_property("uri", &uri);
    let sink = pipeline
        .by_name("sink")
        .and_then(|s| s.downcast::<gst_app::AppSink>().ok())
        .ok_or_else(|| OpenError("no sink".into()))?;
    let result = grab(&pipeline, &sink, path);
    let _ = pipeline.set_state(gst::State::Null);
    result
}

fn grab(
    pipeline: &gst::Pipeline,
    sink: &gst_app::AppSink,
    path: &str,
) -> Result<Thumbnail, OpenError> {
    let fail = |what: &str| OpenError(format!("{path}: {what}"));
    pipeline
        .set_state(gst::State::Paused)
        .map_err(|_| fail("can't be opened"))?;
    let (ready, _, _) = pipeline.state(WAIT);
    ready.map_err(|_| fail("can't be played"))?;
    let duration = pipeline.query_duration::<gst::ClockTime>();
    let at = duration
        .map(|d| (d / 10).min(gst::ClockTime::from_seconds(2)))
        .unwrap_or(gst::ClockTime::ZERO);
    if at > gst::ClockTime::ZERO
        && pipeline
            .seek_simple(gst::SeekFlags::FLUSH | gst::SeekFlags::KEY_UNIT, at)
            .is_ok()
    {
        let _ = pipeline.state(WAIT);
    }
    let sample = sink
        .try_pull_preroll(Some(WAIT))
        .ok_or_else(|| fail("no picture"))?;
    let caps = sample.caps().ok_or_else(|| fail("no picture size"))?;
    let s = caps.structure(0).ok_or_else(|| fail("no picture size"))?;
    let w = s.get::<i32>("width").map_err(|_| fail("no width"))? as u32;
    let h = s.get::<i32>("height").map_err(|_| fail("no height"))? as u32;
    let buffer = sample.buffer().ok_or_else(|| fail("no picture"))?;
    let map = buffer.map_readable().map_err(|_| fail("no picture"))?;
    // Rows can be padded; keep `w * 4` bytes of each.
    let stride = map.len() / h.max(1) as usize;
    let row = w as usize * 4;
    let mut bgra = Vec::with_capacity(row * h as usize);
    for y in 0..h as usize {
        let start = y * stride;
        bgra.extend_from_slice(
            map.get(start..start + row)
                .ok_or_else(|| fail("short picture"))?,
        );
    }
    Ok(Thumbnail {
        width: w,
        height: h,
        bgra,
        duration: duration.map(|d| Duration::from_nanos(d.nseconds())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stills_from_the_test_clip() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/160x90-1s.mp4");
        let still = thumbnail(path, 64).expect("a still");
        assert_eq!(still.width, 64);
        assert_eq!(still.height, 36);
        assert_eq!(still.bgra.len(), 64 * 36 * 4);
        assert!(still.duration.is_some());
        assert!(thumbnail("/no/such/file.mp4", 64).is_err());
    }
}
