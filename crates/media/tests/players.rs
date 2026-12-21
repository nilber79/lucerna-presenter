//! Plays a one-second 160×90 test clip through every backend in this build
//! and checks the frames, pausing, ending and looping.

use std::time::{Duration, Instant};

use lucerna_core::MediaRef;
use lucerna_media::{AudioOutput, AudioRoute, Backend, Player, PlayerState, open};

const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/160x90-1s.mp4");

fn clip(looping: bool) -> MediaRef {
    MediaRef {
        path: CLIP.into(),
        looping,
        trim_db: 0,
    }
}

/// Waits up to ten seconds for `done`, failing early if the player fails.
fn wait_for(player: &dyn Player, backend: Backend, what: &str, done: impl Fn(&dyn Player) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(player) {
        if let PlayerState::Failed(message) = player.state() {
            panic!(
                "{}: failed while waiting for {what}: {message}",
                backend.label()
            );
        }
        assert!(
            Instant::now() < deadline,
            "{}: no {what} after 10 seconds (state {:?})",
            backend.label(),
            player.state()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn every_backend_produces_opaque_frames_and_pauses() {
    for backend in Backend::available() {
        let player = open(
            &clip(true),
            backend,
            &AudioRoute::Device(AudioOutput::default()),
        )
        .expect("the backend opens the test clip");
        wait_for(&*player, backend, "frames", |p| {
            p.latest_frame().is_some_and(|f| f.sequence >= 3)
        });
        let frame = player.latest_frame().expect("a frame");
        assert_eq!(
            (frame.width, frame.height),
            (160, 90),
            "{}",
            backend.label()
        );
        assert_eq!(frame.bgra.len(), 160 * 90 * 4);
        assert!(
            frame
                .bgra
                .iter()
                .skip(3)
                .step_by(4)
                .all(|&alpha| alpha == 255),
            "{}: frames must be opaque",
            backend.label()
        );
        wait_for(&*player, backend, "Playing", |p| {
            p.state() == PlayerState::Playing
        });
        assert_eq!(player.stats().video_size, Some((160, 90)));

        player.pause();
        wait_for(&*player, backend, "Paused", |p| {
            p.state() == PlayerState::Paused
        });
    }
}

#[test]
fn every_backend_ends_a_clip_that_does_not_loop_on_its_last_frame() {
    for backend in Backend::available() {
        let player = open(
            &clip(false),
            backend,
            &AudioRoute::Device(AudioOutput::default()),
        )
        .expect("the backend opens the test clip");
        wait_for(&*player, backend, "the end", |p| {
            p.state() == PlayerState::Ended
        });
        let last = player.latest_frame().expect("the last frame stays");
        assert_eq!((last.width, last.height), (160, 90), "{}", backend.label());
    }
}

#[test]
fn every_backend_loops_a_looping_clip() {
    for backend in Backend::available() {
        let player = open(
            &clip(true),
            backend,
            &AudioRoute::Device(AudioOutput::default()),
        )
        .expect("the backend opens the test clip");
        // The clip has 30 frames; more than 45 means it went round again.
        // It must not look paused while it goes round, or the app would
        // stop redrawing the output.
        wait_for(&*player, backend, "a second pass", |p| {
            assert_ne!(p.state(), PlayerState::Paused, "{}", backend.label());
            p.latest_frame().is_some_and(|f| f.sequence > 45)
        });
        assert_eq!(player.state(), PlayerState::Playing, "{}", backend.label());
    }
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
