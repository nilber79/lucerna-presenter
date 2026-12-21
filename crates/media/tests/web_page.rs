//! Opens a small web page through Chromium offscreen and checks that
//! frames come out at the page size with the page's colours.
//!
//! Chromium starts helper processes by running this program again, so it
//! has its own `main` (`harness = false` in Cargo.toml).

use std::time::{Duration, Instant};

#[cfg(not(target_os = "macos"))]
fn main() {
    use lucerna_core::MediaRef;
    use lucerna_media::{AudioOutput, AudioRoute, Backend, PlayerState, open, web};

    if let Some(code) = web::run_helper_process() {
        std::process::exit(code);
    }

    // Solid gold page with a moving box, so frames keep coming.
    // (No '#' or '%' in it: they mean something else in a data: address.)
    let html = "<body style='margin:0;background:rgb(245,166,35)'><div id=b \
        style='width:100px;height:100px;background:black'></div><script>\
        function f(t){b.style.transform='translateX('+(400+300*Math.sin(t/300))+'px)';\
        requestAnimationFrame(f)}requestAnimationFrame(f)</script></body>";
    let media = MediaRef::looping(format!("data:text/html,{html}"));
    assert!(web::is_web(&media));
    let page = open(
        &media,
        Backend::available()[0],
        &AudioRoute::Device(AudioOutput::default()),
    )
    .expect("Chromium opens the page");

    let deadline = Instant::now() + Duration::from_secs(60);
    let frame = loop {
        if let Some(frame) = page.latest_frame().filter(|f| f.sequence >= 5) {
            break frame;
        }
        if let PlayerState::Failed(message) = page.state() {
            panic!("page failed: {message}");
        }
        assert!(Instant::now() < deadline, "no page frames after 60 seconds");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!((frame.width, frame.height), web::PAGE_SIZE);
    // Bottom-right pixel is page background: rgb(245,166,35) as BGRA.
    let last = frame.bgra.len() - 4;
    assert_eq!(&frame.bgra[last..], &[0x23, 0xA6, 0xF5, 0xFF]);
    assert_eq!(page.state(), PlayerState::Playing);
    println!("web page test: ok ({} frames)", page.stats().frames);
    drop(page);
    // Leave without shutting CEF down: the spike app doesn't either, and the
    // helper processes exit with this one.
    std::process::exit(0);
}

#[cfg(target_os = "macos")]
fn main() {
    println!("web pages are not built on macOS yet");
}
