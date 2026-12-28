//! Sends pictures to ourselves over the network.

use std::{
    net::{Ipv4Addr, SocketAddr, TcpStream},
    sync::mpsc,
    time::{Duration, Instant},
};

use lucerna_omt::{Picture, Pixels, Receiver, Sender};

const SIZE: (u32, u32) = (640, 360);

fn send_until(sender: &mut Sender, has_alpha: bool, is_done: impl Fn() -> bool) {
    let start = Instant::now();
    let bytes = [200, 100, 50, 128].repeat((SIZE.0 * SIZE.1) as usize);
    while !is_done() {
        assert!(start.elapsed() < Duration::from_secs(20), "nothing came");
        assert!(sender.send(&Picture {
            bytes: &bytes,
            size: SIZE,
            is_rgba: true,
            has_alpha,
            rate: (30, 1),
        }));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn pictures_arrive() {
    let mut sender = Sender::new("Test at a place").unwrap();
    assert_eq!(sender.watchers(), 0);
    // Someone who only connects isn't watching, and does no harm.
    let place = SocketAddr::from((Ipv4Addr::LOCALHOST, sender.port()));
    let silent = TcpStream::connect(place).unwrap();
    let (tell, frames) = mpsc::channel();
    let receiver = Receiver::at(place, move |frame| tell.send(frame).is_ok()).unwrap();
    let got = std::cell::RefCell::new(None);
    send_until(&mut sender, true, || {
        *got.borrow_mut() = frames.try_recv().ok();
        got.borrow().is_some()
    });
    let frame = got.take().unwrap();
    assert_eq!((frame.size, frame.rate), (SIZE, (30, 1)));
    assert_eq!(frame.pixels, Pixels::Bgra);
    let middle = &frame.bytes[(640 * 180 + 320) * 4..][..4];
    for (got, sent) in middle.iter().zip([50u8, 100, 200, 128]) {
        assert!(got.abs_diff(sent) < 6, "{middle:?}");
    }
    assert_eq!(sender.watchers(), 1);
    drop(silent);
    send_until(&mut sender, false, || {
        frames.try_iter().any(|f| f.pixels == Pixels::Uyvy)
    });
    drop(receiver);
    let start = Instant::now();
    while sender.watchers() > 0 {
        assert!(start.elapsed() < Duration::from_secs(5), "it still watches");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Needs a network that lets computers find each other, which build
/// machines don't always have: `cargo test -p lucerna-omt -- --ignored`.
#[test]
#[ignore = "needs a network with multicast"]
fn sources_are_found_by_name() {
    let mut sender = Sender::new("Test 1.5 (caf\u{e9})").unwrap();
    let name = |names: &[String]| {
        names
            .iter()
            .find(|n| n.contains("(Test 1 5 (caf\u{e9}))"))
            .cloned()
    };
    let start = Instant::now();
    let found = loop {
        if let Some(found) = name(&lucerna_omt::sources()) {
            break found;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "not found");
        std::thread::sleep(Duration::from_millis(100));
    };
    let (tell, frames) = mpsc::channel();
    let _receiver = Receiver::new(&found, move |frame| tell.send(frame).is_ok()).unwrap();
    send_until(&mut sender, true, || frames.try_recv().is_ok());
    drop(sender);
    let start = Instant::now();
    while name(&lucerna_omt::sources()).is_some() {
        assert!(start.elapsed() < Duration::from_secs(10), "still listed");
        std::thread::sleep(Duration::from_millis(100));
    }
}
