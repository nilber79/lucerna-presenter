//! Pictures for Blackmagic Design's DeckLink cards and UltraStudio boxes,
//! which give SDI or HDMI to video switchers. GStreamer talks to them
//! through the driver that comes with Blackmagic's own Desktop Video
//! software.

use gstreamer as gst;
use gstreamer::prelude::*;
use gstreamer_app::AppSrc;

use crate::OpenError;

/// A signal a card can give.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signal {
    /// GStreamer's name for it, which the settings keep.
    pub id: &'static str,
    /// The name video equipment uses.
    pub name: &'static str,
    /// Pixels across and down.
    pub size: (u32, u32),
    /// Whole pictures in a number of seconds.
    pub rate: (u32, u32),
    /// Whether a picture goes out as two halves, every other line first.
    pub interlaced: bool,
}

const fn signal(
    id: &'static str,
    name: &'static str,
    size: (u32, u32),
    rate: (u32, u32),
    interlaced: bool,
) -> Signal {
    Signal {
        id,
        name,
        size,
        rate,
        interlaced,
    }
}

const HD: (u32, u32) = (1920, 1080);
const SMALL_HD: (u32, u32) = (1280, 720);
const UHD: (u32, u32) = (3840, 2160);

/// The signals video switchers use.
pub const SIGNALS: [Signal; 16] = [
    signal("1080p5994", "1080p59.94", HD, (60000, 1001), false),
    signal("1080p60", "1080p60", HD, (60, 1), false),
    signal("1080p50", "1080p50", HD, (50, 1), false),
    signal("1080p2997", "1080p29.97", HD, (30000, 1001), false),
    signal("1080p30", "1080p30", HD, (30, 1), false),
    signal("1080p25", "1080p25", HD, (25, 1), false),
    signal("1080i5994", "1080i59.94", HD, (30000, 1001), true),
    signal("1080i50", "1080i50", HD, (25, 1), true),
    signal("720p5994", "720p59.94", SMALL_HD, (60000, 1001), false),
    signal("720p60", "720p60", SMALL_HD, (60, 1), false),
    signal("720p50", "720p50", SMALL_HD, (50, 1), false),
    signal("2160p2997", "2160p29.97", UHD, (30000, 1001), false),
    signal("2160p30", "2160p30", UHD, (30, 1), false),
    signal("2160p25", "2160p25", UHD, (25, 1), false),
    signal("2160p5994", "2160p59.94", UHD, (60000, 1001), false),
    signal("2160p50", "2160p50", UHD, (50, 1), false),
];

/// The signal with an id, or the first one.
pub fn signal_called(id: &str) -> Signal {
    SIGNALS
        .into_iter()
        .find(|s| s.id == id)
        .unwrap_or(SIGNALS[0])
}

fn devices() -> Result<Vec<(String, gst::Device)>, OpenError> {
    crate::gst::init()?;
    let found = gst::DeviceProviderFactory::by_name("decklinkdeviceprovider")
        .ok_or_else(|| OpenError("GStreamer has no DeckLink support here".into()))?;
    Ok(found
        .devices()
        .into_iter()
        .filter(|d| d.has_classes("Video/Sink"))
        .map(|device| {
            let name = device
                .properties()
                .and_then(|p| p.get::<String>("display-name").ok());
            let name = name.unwrap_or_else(|| device.display_name().to_string());
            (name, device)
        })
        .collect())
}

/// The names of the cards and boxes that give a picture, as they were when
/// first asked for: the driver's list doesn't change while the program runs.
/// Asking takes a moment: call it off the UI thread.
pub fn decklinks() -> Result<Vec<String>, OpenError> {
    Ok(devices()?.into_iter().map(|(name, _)| name).collect())
}

/// A card that is giving a picture.
pub struct DeckLink {
    pipeline: gst::Pipeline,
    source: AppSrc,
}

impl DeckLink {
    /// Starts giving `signal` on the card called `name`. With `key`, a card
    /// with two outputs gives the picture on one and how solid it is on the
    /// other. Pictures are blue, green, red, alpha, or red first if
    /// `is_rgba`.
    pub fn open(name: &str, signal: Signal, key: bool, is_rgba: bool) -> Result<Self, OpenError> {
        let device = devices()?.into_iter().find(|(n, _)| n == name);
        let (_, device) =
            device.ok_or_else(|| OpenError(format!("{name} isn\u{2019}t connected")))?;
        let sink = device
            .create_element(None)
            .map_err(|_| OpenError(format!("{name} can\u{2019}t be opened")))?;
        set_up(&sink, signal, key);
        // Older drivers have no lasting number for a card.
        let place = device.properties();
        if let Some(number) = place.and_then(|p| p.get::<u32>("device-number").ok()) {
            sink.set_property("device-number", number as i32);
        }
        Self::with_sink(sink, signal, key, is_rgba)
    }

    fn with_sink(
        sink: gst::Element,
        signal: Signal,
        key: bool,
        is_rgba: bool,
    ) -> Result<Self, OpenError> {
        let source = AppSrc::builder()
            .caps(&caps(if is_rgba { "RGBA" } else { "BGRA" }, signal))
            .is_live(true)
            .do_timestamp(true)
            .format(gst::Format::Time)
            .build();
        // If the card can't keep up, the newest picture matters most.
        source.set_property("max-buffers", 2u64);
        source.set_property_from_str("leaky-type", "downstream");
        let make = |kind: &str| {
            gst::ElementFactory::make(kind)
                .build()
                .map_err(|_| OpenError(format!("GStreamer has no {kind}")))
        };
        // The card wants exactly one picture after another.
        let (steady, convert) = (make("videorate")?, make("videoconvert")?);
        let as_sent = gst::ElementFactory::make("capsfilter")
            .property("caps", caps(if key { "BGRA" } else { "UYVY" }, signal))
            .build()
            .map_err(|_| OpenError("GStreamer has no capsfilter".into()))?;
        let pipeline = gst::Pipeline::new();
        let chain = [source.upcast_ref(), &steady, &convert, &as_sent, &sink];
        let linked = pipeline
            .add_many(chain)
            .and_then(|()| gst::Element::link_many(chain));
        linked.map_err(|e| OpenError(format!("could not connect the card: {e}")))?;
        let card = Self { pipeline, source };
        card.pipeline.set_state(gst::State::Playing).map_err(|_| {
            OpenError("the card doesn\u{2019}t start. Another program may use it".into())
        })?;
        Ok(card)
    }

    /// Gives a picture: four bytes per pixel, nothing between the rows.
    pub fn send(&self, picture: &[u8]) -> Result<(), OpenError> {
        let bus = self.pipeline.bus();
        let trouble = bus.and_then(|bus| bus.pop_filtered(&[gst::MessageType::Error]));
        if let Some(gst::MessageView::Error(error)) = trouble.as_ref().map(|m| m.view()) {
            return Err(OpenError(format!(
                "the card doesn\u{2019}t take the picture: {}",
                error.error()
            )));
        }
        // While it starts or stops there is nowhere to put it.
        let buffer = gst::Buffer::from_slice(picture.to_vec());
        self.source.push_buffer(buffer).ok();
        Ok(())
    }
}

impl Drop for DeckLink {
    fn drop(&mut self) {
        self.pipeline.set_state(gst::State::Null).ok();
    }
}

fn set_up(sink: &gst::Element, signal: Signal, key: bool) {
    sink.set_property_from_str("mode", signal.id);
    sink.set_property_from_str("video-format", if key { "8bit-bgra" } else { "8bit-yuv" });
    sink.set_property_from_str("keyer-mode", if key { "external" } else { "off" });
}

fn caps(format: &str, signal: Signal) -> gst::Caps {
    let (across, down) = signal.size;
    let (pictures, seconds) = signal.rate;
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", format)
        .field("width", across as i32)
        .field("height", down as i32)
        .field("pixel-aspect-ratio", gst::Fraction::new(1, 1))
        .field(
            "framerate",
            gst::Fraction::new(pictures as i32, seconds as i32),
        );
    if signal.interlaced {
        caps.field("interlace-mode", "interleaved")
            .field("field-order", "top-field-first")
            .build()
    } else {
        caps.field("interlace-mode", "progressive").build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_works_without_a_card() {
        assert!(decklinks().is_ok_and(|cards| cards.is_empty()));
        assert!(DeckLink::open("None", SIGNALS[0], false, false).is_err());
    }

    /// The real element takes every signal as it is made here, though
    /// without a card it can't show it.
    #[test]
    fn cards_know_every_signal() {
        crate::gst::init().unwrap();
        for signal in SIGNALS {
            for key in [false, true] {
                let sink = gst::ElementFactory::make("decklinkvideosink")
                    .build()
                    .unwrap();
                set_up(&sink, signal, key);
                let pad = sink.static_pad("sink").unwrap();
                let taken = pad.query_caps(None);
                let given = caps(if key { "BGRA" } else { "UYVY" }, signal);
                assert!(taken.can_intersect(&given), "{} {key}: {taken}", signal.id);
            }
        }
    }

    #[test]
    fn the_picture_arrives_as_the_card_wants_it() {
        crate::gst::init().unwrap();
        for (key, pixel, wanted) in [
            (true, [255, 0, 0, 128], vec![0, 0, 255, 128]),
            (false, [255, 255, 255, 255], vec![128, 235, 128, 235]),
        ] {
            let sink = gstreamer_app::AppSink::builder().sync(false).build();
            let signal = signal("test", "", (64, 4), (30, 1), false);
            let card = DeckLink::with_sink(sink.clone().upcast(), signal, key, true).unwrap();
            let mut got = None;
            for _ in 0..100 {
                card.send(&pixel.repeat(64 * 4)).unwrap();
                got = sink.try_pull_sample(gst::ClockTime::from_mseconds(30));
                if got.is_some() {
                    break;
                }
            }
            let sample = got.expect("a picture arrives");
            let buffer = sample.buffer().unwrap().map_readable().unwrap();
            assert_eq!(buffer[..4], wanted);
        }
    }
}
