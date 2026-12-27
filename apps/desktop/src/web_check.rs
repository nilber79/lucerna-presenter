//! For building Lucerna: started with `LUCERNA_CHECK_WEB` set, it opens a
//! small web page like one on an output, says whether pictures of it come,
//! and closes. Only the finished app shows whether Chromium runs in it.

use std::time::{Duration, Instant};

use gpui::App;
use lucerna_core::MediaRef;
use lucerna_media::{AudioOutput, AudioRoute};

/// A page whose color keeps changing. (No '#' or '%': they mean something
/// else in this kind of address.)
const PAGE: &str = "data:text/html,<body><script>let n=0;function f(){\
    document.body.style.background='rgb('+(n++&255)+',90,160)';\
    requestAnimationFrame(f)}f()</script></body>";

/// Checks and closes Lucerna, if that is what it was started for.
pub fn run_if_asked(cx: &mut App) {
    if std::env::var_os("LUCERNA_CHECK_WEB").is_none() {
        return;
    }
    cx.spawn(async move |cx| {
        let wait = |time| cx.background_executor().timer(Duration::from_millis(time));
        // First the app itself, as on a Sunday.
        wait(3000).await;
        let route = AudioRoute::Device(AudioOutput::default());
        let page = match lucerna_media::open(&MediaRef::looping(PAGE), &route) {
            Ok(page) => page,
            Err(error) => {
                println!("Web pages: {error}");
                std::process::exit(1);
            }
        };
        let started = Instant::now();
        while page.stats().frames < 60 && started.elapsed() < Duration::from_secs(60) {
            wait(100).await;
        }
        let frames = page.stats().frames;
        println!("Web pages: {frames} pictures in {:?}", started.elapsed());
        // It has to close well, too.
        drop(page);
        wait(2000).await;
        println!("Web pages: closed");
        std::process::exit(if frames < 60 { 1 } else { 0 });
    })
    .detach();
}
