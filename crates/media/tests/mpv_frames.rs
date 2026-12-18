//! Plays a generated test pattern through libmpv and checks that frames
//! come out the right size and fully opaque.

#![cfg(feature = "mpv")]

use std::time::{Duration, Instant};

use lucerna_core::MediaRef;
use lucerna_media::{Backend, PlayerState, open};

#[test]
fn mpv_produces_opaque_frames() {
    let media = MediaRef {
        // mpv's built-in FFmpeg filter source: no file needed.
        path: "av://lavfi:testsrc=size=320x180:rate=30".into(),
        looping: false,
    };
    let player = open(&media, Backend::Mpv).expect("libmpv should open a test pattern");

    let deadline = Instant::now() + Duration::from_secs(10);
    let frame = loop {
        if let Some(frame) = player.latest_frame().filter(|f| f.sequence >= 3) {
            break frame;
        }
        if let PlayerState::Failed(message) = player.state() {
            panic!("player failed: {message}");
        }
        assert!(Instant::now() < deadline, "no frames after 10 seconds");
        std::thread::sleep(Duration::from_millis(20));
    };

    assert_eq!((frame.width, frame.height), (320, 180));
    assert_eq!(frame.bgra.len(), 320 * 180 * 4);
    assert!(
        frame
            .bgra
            .iter()
            .skip(3)
            .step_by(4)
            .all(|&alpha| alpha == 255)
    );
    assert_eq!(player.state(), PlayerState::Playing);
    assert_eq!(player.stats().video_size, Some((320, 180)));

    player.pause();
    assert_eq!(player.state(), PlayerState::Paused);
}

#[test]
fn a_clip_that_does_not_loop_ends_and_keeps_its_last_frame() {
    let media = MediaRef {
        path: "av://lavfi:testsrc=size=160x90:rate=30:duration=0.5".into(),
        looping: false,
    };
    let player = open(&media, Backend::Mpv).expect("libmpv opens a generated clip");
    let deadline = Instant::now() + Duration::from_secs(10);
    while player.state() != PlayerState::Ended {
        assert!(
            Instant::now() < deadline,
            "never ended: {:?}",
            player.state()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let last = player.latest_frame().expect("the last frame stays");
    assert_eq!((last.width, last.height), (160, 90));
}
