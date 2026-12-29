//! Opens a small web page through Chromium offscreen and checks that
//! frames come out at the page size with the page's colors.
//!
//! Chromium starts helper processes by running this program again, so it
//! has its own `main` (`harness = false` in Cargo.toml).

use std::time::{Duration, Instant};

fn main() {
    use lucerna_core::MediaRef;
    use lucerna_media::{AudioOutput, AudioRoute, PlayerState, open, web};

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
    let page =
        open(&media, &AudioRoute::Device(AudioOutput::default())).expect("Chromium opens the page");

    let deadline = Instant::now() + Duration::from_secs(60);
    let frame = loop {
        if let Some(frame) = page.latest_frame().filter(|f| f.sequence >= 5) {
            break frame;
        }
        if let PlayerState::Failed(message) = page.state() {
            panic!("page failed: {message}");
        }
        assert!(Instant::now() < deadline, "no page frames after 60 seconds");
        web::wait(Duration::from_millis(50));
    };
    assert_eq!((frame.width, frame.height), web::PAGE_SIZE);
    // Bottom-right pixel is page background: rgb(245,166,35) as BGRA.
    let (_, _, bgra) = frame.to_bgra(u32::MAX).expect("pixels");
    let last = bgra.len() - 4;
    assert_eq!(&bgra[last..last + 3], &[0x23, 0xA6, 0xF5]);
    assert_eq!(page.state(), PlayerState::Playing);
    println!("web page test: ok ({} frames)", page.stats().frames);
    drop(page);

    lyric_video();
    online_video();
    // Leave without shutting CEF down: the spike app doesn't either, and the
    // helper processes exit with this one.
    std::process::exit(0);
}

/// A site's own player says where its video is, goes to another place, holds
/// its last picture at the end, and starts over when it should.
fn online_video() {
    use lucerna_core::MediaRef;
    use lucerna_media::{AudioOutput, AudioRoute, Linked, Player, PlayerState, web, web::WebPage};

    // Eight seconds of silence that the page makes itself.
    let html = r#"<!doctype html><body style="margin:0;background:black">
<div style="width:200px;height:200px;background:white"></div><video id="v"></video>
<script>
const n = 64000, b = new DataView(new ArrayBuffer(44 + n));
const text = (at, s) => [...s].forEach((c, i) => b.setUint8(at + i, c.charCodeAt(0)));
text(0, 'RIFF'); b.setUint32(4, 36 + n, true); text(8, 'WAVEfmt ');
b.setUint32(16, 16, true); b.setUint16(20, 1, true); b.setUint16(22, 1, true);
b.setUint32(24, 8000, true); b.setUint32(28, 8000, true);
b.setUint16(32, 1, true); b.setUint16(34, 8, true);
text(36, 'data'); b.setUint32(40, n, true);
for (let i = 0; i < n; i++) b.setUint8(44 + i, 128);
v.src = URL.createObjectURL(new Blob([b], { type: 'audio/wav' }));
v.play();
</script>"#;
    let file = std::env::temp_dir().join(format!("lucerna-video-{}.html", std::process::id()));
    std::fs::write(&file, html).expect("the page is written");
    let path = file.to_string_lossy().replace('\\', "/");
    let url = format!("file:///{}", path.trim_start_matches('/'));
    let route = AudioRoute::Device(AudioOutput::default());
    let page = WebPage::open_player(Linked::Video, &url, &MediaRef::once(&url), &route)
        .expect("the page opens");
    let until = |what: &str, done: &dyn Fn() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done() {
            let now = (page.state(), page.position(), page.duration());
            assert!(Instant::now() < deadline, "{what}: {now:?}");
            web::wait(Duration::from_millis(50));
        }
    };
    let at = || page.position().unwrap_or_default().as_secs_f64();
    until("plays", &|| at() > 0.5);
    assert_eq!(page.duration(), Some(Duration::from_secs(8)));
    page.pause();
    assert_eq!(page.state(), PlayerState::Paused);
    page.play();
    page.seek(Duration::from_secs(5));
    assert_eq!(at(), 5.0);
    until("ends", &|| page.state() == PlayerState::Ended);
    until("holds the last picture", &|| at() > 7.5);
    assert!(at() < 8.0, "it stopped just before the end");
    assert!(page.set_looping(true));
    page.play();
    until("plays again", &|| at() < 7.0 && at() > 0.5);
    page.seek(Duration::from_secs(6));
    until("starts over", &|| at() < 3.0);
    assert_eq!(page.state(), PlayerState::Playing);
    std::fs::remove_file(&file).ok();
    println!("online video test: ok");
}

/// A page that answers the keys of CCLI's player and shows its icons, but
/// has no video: it must go full screen and play when it goes live, stop
/// when it is taken off, and play again.
fn lyric_video() {
    use lucerna_media::{AudioOutput, AudioRoute, Player, PlayerState, web, web::WebPage};

    // The first pixel says whether this Chromium plays H.264: green or red.
    let html = r#"<!doctype html><body style="margin:0;background:black">
<div id="h" style="width:200px;height:200px"></div><i id="i" class="fa-play">play</i>
<script>
h.style.background = document.createElement('video')
  .canPlayType('video/mp4; codecs="avc1.42E01E, mp4a.40.2"') ? 'rgb(0,255,0)' : 'rgb(255,0,0)';
addEventListener('keydown', (e) => {
  if (e.key == 'f') document.fullscreenElement ? document.exitFullscreen()
    : document.documentElement.requestFullscreen();
  if (e.key == 'k') i.className = i.className == 'fa-play' ? 'fa-pause' : 'fa-play';
});
</script>"#;
    let file = std::env::temp_dir().join(format!("lucerna-lyric-{}.html", std::process::id()));
    std::fs::write(&file, html).expect("the page is written");
    let path = file.to_string_lossy().replace('\\', "/");
    let url = format!("file:///{}", path.trim_start_matches('/'));
    let route = AudioRoute::Device(AudioOutput::default());

    let plays = |page: &WebPage, what: &str| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while page.state() != PlayerState::Playing || page.latest_frame().is_none() {
            assert!(Instant::now() < deadline, "{what}: {:?}", page.state());
            web::wait(Duration::from_millis(50));
        }
    };
    let page = WebPage::open_lyric_video(&url, 0, &route).expect("the page opens");
    assert!(
        page.latest_frame().is_none(),
        "held until it is full screen"
    );
    plays(&page, "first time");
    let frame = page.latest_frame().expect("a picture");
    let (_, _, bgra) = frame.to_bgra(u32::MAX).expect("pixels");
    let h264 = bgra[1] > 200;
    println!("lyric video test: H.264 in web pages: {h264}");
    page.pause();
    web::wait(Duration::from_secs(2));
    assert_eq!(page.state(), PlayerState::Paused);
    drop(page);
    web::wait(Duration::from_secs(6));
    let page = WebPage::open_lyric_video(&url, 0, &route).expect("the page is still there");
    plays(&page, "second time");
    std::fs::remove_file(&file).ok();
    println!("lyric video test: ok");
}
