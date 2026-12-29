//! Drawing on the live slide from a phone or tablet: the picture of the
//! screens that it shows, and what is drawn there.

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use gpui::{
    AnyWindowHandle, AsyncApp, Context, DevicePixels, Entity, FrameCapture, Subscription,
    WeakEntity, Window, div, prelude::*, size,
};
use image::ExtendedColorType;
use lucerna_core::DEFAULT_LAYOUT;
use lucerna_remote::{DrawStep, Drawn};

use crate::{
    draw_page::{COLORS, HIGHLIGHTER, WIDTHS},
    layout_view::{self, Inputs},
    live::Live,
    marks::Marks,
    media::Media,
    outputs::Outputs,
    remote::Remote,
    slide,
    theme::output as theme,
    timers::Timers,
};

/// The picture's size: enough for a tablet, and little to send.
const SIZE: (u32, u32) = (960, 540);

/// The time between two pictures.
const STEP: Duration = Duration::from_millis(70);

/// How good the picture is, of 100.
const QUALITY: u8 = 75;

/// What the audience sees, in a window nobody sees.
struct Screens {
    live: Entity<Live>,
    media: Entity<Media>,
    outputs: Entity<Outputs>,
    timers: Entity<Timers>,
    _observers: [Subscription; 4],
}

impl Render for Screens {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let live = self.live.read(cx);
        let (snapshot, marks) = (live.snapshot(), live.marks().clone());
        let layout = crate::layouts::find(DEFAULT_LAYOUT, cx);
        let outputs = self.outputs.read(cx).layouts(cx);
        let (backdrop, animating) = self.media.update(cx, |media, cx| {
            let backdrop = (!snapshot.blanked).then(|| media.backdrop(cx)).flatten();
            (backdrop, media.animating())
        });
        if animating || marks.is_moving() || layout_view::scrolls(&layout, &snapshot, None) {
            window.request_animation_frame();
        }
        let timers = self.timers.read(cx).list();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::output_black())
            .child(layout_view::draw(
                &layout,
                Inputs {
                    snapshot: &snapshot,
                    backdrop,
                    timers: &timers,
                    outputs: &outputs,
                    motion: None,
                    output: None,
                    moving: true,
                    marks: Some(&marks),
                    bare: false,
                },
                slide::fit(window.viewport_size()),
            ))
    }
}

/// A picture as it comes from the graphics card: its bytes, four for each
/// pixel, and whether red comes first.
type Raw = (Vec<u8>, bool);

/// Makes pictures as long as a phone wants them.
pub(crate) async fn show(remote: WeakEntity<Remote>, cx: &mut AsyncApp) {
    let Ok(window) = remote.update(cx, |remote, cx| {
        let options = crate::feed::window_options(cx);
        let (live, media, outputs, timers) = remote.shown();
        cx.open_window(options, move |_, cx| {
            cx.new(|cx| Screens {
                _observers: [
                    cx.observe(&live, |_, _, cx| cx.notify()),
                    cx.observe(&media, |_, _, cx| cx.notify()),
                    cx.observe(&outputs, |_, _, cx| cx.notify()),
                    cx.observe(&timers, |_, _, cx| cx.notify()),
                ],
                live,
                media,
                outputs,
                timers,
            })
        })
    }) else {
        return;
    };
    let window: AnyWindowHandle = match window.await {
        Ok(window) => window.into(),
        Err(error) => {
            eprintln!("no picture for phones: {error:#}");
            // Not again at once.
            cx.background_executor().timer(Duration::from_secs(5)).await;
            return;
        }
    };
    let newest = Arc::<Mutex<Option<Raw>>>::default();
    let taking = newest.clone();
    let capture = FrameCapture::new(
        size(DevicePixels(SIZE.0 as i32), DevicePixels(SIZE.1 as i32)),
        move |frame| {
            let mut bytes = Vec::with_capacity(frame.width * frame.height * 4);
            for line in frame.bytes.chunks(frame.stride).take(frame.height) {
                bytes.extend_from_slice(&line[..frame.width * 4]);
            }
            *taking.lock().unwrap_or_else(PoisonError::into_inner) = Some((bytes, frame.is_rgba));
        },
    );
    while remote
        .read_with(cx, |r, _| r.is_drawn_on())
        .unwrap_or(false)
    {
        let drawn = window.update(cx, |_, window, cx| {
            window.capture_frame(&capture, cx);
        });
        if drawn.is_err() {
            break;
        }
        let picture = newest.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(picture) = picture {
            let file = cx.background_spawn(async move { jpeg(&picture) }).await;
            if let Some(file) = file {
                remote.read_with(cx, |r, _| r.show_picture(file)).ok();
            }
        }
        cx.background_executor().timer(STEP).await;
    }
    window
        .update(cx, |_, window, _| window.remove_window())
        .ok();
    // A phone that went away may have left its pointer.
    remote.update(cx, |remote, cx| remote.pointer_off(cx)).ok();
}

fn jpeg((bytes, is_rgba): &Raw) -> Option<Vec<u8>> {
    let mut colors = Vec::with_capacity(bytes.len() / 4 * 3);
    for pixel in bytes.as_chunks::<4>().0 {
        let [a, green, c, _] = *pixel;
        colors.extend(if *is_rgba {
            [a, green, c]
        } else {
            [c, green, a]
        });
    }
    let mut file = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, QUALITY)
        .encode(&colors, SIZE.0, SIZE.1, ExtendedColorType::Rgb8)
        .ok()?;
    Some(file)
}

/// Does on the slide what was done on a phone.
pub(crate) fn draw(marks: &mut Marks, drawn: &Drawn) {
    let pen = drawn.pen;
    for step in &drawn.steps {
        let on = |marks: &Marks, at| marks.view().on_slide(at);
        match *step {
            DrawStep::Start {
                color,
                width,
                highlighter,
                at,
            } => {
                let (_, h, s, l) = COLORS[color.min(COLORS.len() - 1)];
                let color = gpui::hsla(h, s, l, 1.0);
                let width = WIDTHS[width.min(WIDTHS.len() - 1)].1 / marks.view().scale;
                let at = on(marks, at);
                if highlighter {
                    let color = color.opacity(HIGHLIGHTER.1);
                    marks.start(pen, at, color, width * HIGHLIGHTER.0);
                } else {
                    marks.start(pen, at, color, width);
                }
            }
            DrawStep::To(at) => {
                marks.draw_to(pen, on(marks, at));
            }
            DrawStep::Erase(at) => {
                marks.erase(on(marks, at));
            }
            DrawStep::Point(at) => {
                marks.point(at.map(|at| on(marks, at)));
            }
            DrawStep::Zoom(by, at) => marks.zoom(by, at),
            DrawStep::Move(by) => marks.drag(by),
            DrawStep::Undo => marks.undo_of(pen),
            DrawStep::Clear => marks.clear_strokes(),
            DrawStep::Whole => marks.whole(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_draws_its_own_lines() {
        let mut marks = Marks::default();
        let start = |at| DrawStep::Start {
            color: 99,
            width: 99,
            highlighter: false,
            at,
        };
        let drawn = |pen, steps| Drawn { pen, steps };
        // A line that went with its slide doesn't come back.
        draw(&mut marks, &drawn(5, vec![DrawStep::To((0.5, 0.5))]));
        assert!(marks.is_empty());
        draw(&mut marks, &drawn(5, vec![start((0.1, 0.1))]));
        marks.start(0, (0.9, 0.9), gpui::white(), 0.01);
        draw(
            &mut marks,
            &drawn(5, vec![DrawStep::To((0.3, 0.1)), DrawStep::Undo]),
        );
        assert!(!marks.erase((0.2, 0.1)));
        assert!(marks.erase((0.9, 0.9)));
    }

    #[test]
    fn the_picture_is_a_jpeg() {
        let raw = (vec![40; (SIZE.0 * SIZE.1 * 4) as usize], false);
        assert_eq!(jpeg(&raw).unwrap()[..2], [0xff, 0xd8]);
    }
}
