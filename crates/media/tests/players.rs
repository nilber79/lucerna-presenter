//! Plays a one-second 160×90 test clip through GStreamer and checks the frames, pausing, ending and looping.

use std::time::{Duration, Instant};

use lucerna_core::MediaRef;
use lucerna_media::{AudioOutput, AudioRoute, Player, PlayerState, open};

const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/160x90-1s.mp4");

fn clip(looping: bool) -> MediaRef {
    MediaRef {
        looping,
        ..MediaRef::once(CLIP)
    }
}

/// Waits up to ten seconds for `done`, failing early if the player fails.
fn wait_for(player: &dyn Player, what: &str, done: impl Fn(&dyn Player) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(player) {
        if let PlayerState::Failed(message) = player.state() {
            panic!("failed while waiting for {what}: {message}");
        }
        assert!(
            Instant::now() < deadline,
            "no {what} after 10 seconds (state {:?})",
            player.state()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_clip_gives_opaque_frames_and_pauses() {
    let player = open(&clip(true), &AudioRoute::Device(AudioOutput::default()))
        .expect("GStreamer opens the test clip");
    wait_for(&*player, "frames", |p| {
        p.latest_frame().is_some_and(|f| f.sequence >= 3)
    });
    let frame = player.latest_frame().expect("a frame");
    assert_eq!((frame.width, frame.height), (160, 90));
    assert_eq!(frame.bgra.len(), 160 * 90 * 4);
    assert!(
        frame
            .bgra
            .iter()
            .skip(3)
            .step_by(4)
            .all(|&alpha| alpha == 255),
        "frames must be opaque"
    );
    wait_for(&*player, "Playing", |p| p.state() == PlayerState::Playing);
    assert_eq!(player.stats().video_size, Some((160, 90)));

    player.pause();
    wait_for(&*player, "Paused", |p| p.state() == PlayerState::Paused);
}

#[test]
fn a_clip_that_does_not_loop_ends_on_its_last_frame() {
    let player = open(&clip(false), &AudioRoute::Device(AudioOutput::default()))
        .expect("GStreamer opens the test clip");
    wait_for(&*player, "the end", |p| p.state() == PlayerState::Ended);
    let last = player.latest_frame().expect("the last frame stays");
    assert_eq!((last.width, last.height), (160, 90));
}

#[test]
fn a_looping_clip_starts_over() {
    let player = open(&clip(true), &AudioRoute::Device(AudioOutput::default()))
        .expect("GStreamer opens the test clip");
    // The clip has 30 frames; more than 45 means it went round again.
    // It must not look paused while it goes round, or the app would
    // stop redrawing the output.
    wait_for(&*player, "a second pass", |p| {
        assert_ne!(p.state(), PlayerState::Paused);
        p.latest_frame().is_some_and(|f| f.sequence > 45)
    });
    assert_eq!(player.state(), PlayerState::Playing);
}

/// Listing audio outputs works even on a computer with none (CI, servers).
#[cfg(feature = "gstreamer")]
#[test]
fn audio_outputs_can_be_listed() {
    let devices = lucerna_media::output_devices().expect("GStreamer lists audio outputs");
    for device in devices {
        assert!(
            !device.id.is_empty() && !device.name.is_empty(),
            "{device:?}"
        );
    }
}
