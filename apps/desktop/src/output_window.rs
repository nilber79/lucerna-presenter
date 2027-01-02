//! An output window: its layout drawn full screen, at the shape of the
//! output's resolution (letterboxed if that differs from the display's).

use crate::language::t;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{Context, Entity, FontWeight, Subscription, Task, Window, div, prelude::*, px};
use lucerna_core::{AudienceView, Cursor, LiveSnapshot, MediaRef};

use crate::{
    feed::Way,
    layout_view::{self, Inputs, Motion},
    live::Live,
    matte::{self, Matte},
    media::Media,
    outputs::{OutputId, Outputs},
    slices_view,
    slide::Backdrop,
    theme::output as theme,
    timers::Timers,
};

/// What makes one slide on the output another one: when it changes, the
/// output moves to the new one.
#[derive(PartialEq)]
struct Shown {
    slide: Option<(u64, Option<Cursor>, u64)>,
    cleared: bool,
    blanked: bool,
    background: Option<MediaRef>,
}

impl Shown {
    fn of(snapshot: &LiveSnapshot) -> Self {
        Self {
            slide: snapshot.current_slide().map(|s| {
                let show = snapshot.presentation.as_ref().map_or(0, |p| p.id.0);
                (show, snapshot.shown_cursor(), s.id.0)
            }),
            cleared: snapshot.slide_cleared,
            blanked: snapshot.blanked,
            background: snapshot.background.clone(),
        }
    }
}

/// The last thing drawn, to move from.
struct Last {
    shown: Shown,
    snapshot: Arc<LiveSnapshot>,
    backdrop: Option<Backdrop>,
}

/// A change of slide going on.
struct Moving {
    from: Arc<LiveSnapshot>,
    backdrop: Option<Backdrop>,
    since: Instant,
    /// When everything is in place, in milliseconds.
    end: u32,
}

/// Notices when another slide is up and works out how far it has come in.
/// Each output window has one, and each picture of an output in Present.
#[derive(Default)]
pub(crate) struct Follower {
    last: Option<Last>,
    moving: Option<Moving>,
}

/// Root view of an output window.
pub struct OutputWindow {
    id: OutputId,
    /// The display it is on, for an output in slices.
    display: String,
    live: Entity<Live>,
    media: Entity<Media>,
    outputs: Entity<Outputs>,
    timers: Entity<Timers>,
    follower: Follower,
    /// When the work it is was last noted.
    timed: std::time::Instant,
    _observers: [Subscription; 4],
    _clock: Task<()>,
}

impl OutputWindow {
    /// Creates the view, redrawing when live state, media or the output's
    /// settings change, and once a second for clocks.
    pub fn new(
        (id, display): (OutputId, String),
        live: Entity<Live>,
        media: Entity<Media>,
        outputs: Entity<Outputs>,
        timers: Entity<Timers>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let observers = [
            cx.observe(&live, |_, _, cx| cx.notify()),
            cx.observe(&media, |_, _, cx| cx.notify()),
            cx.observe(&outputs, |_, _, cx| cx.notify()),
            cx.observe(&timers, |_, _, cx| cx.notify()),
        ];
        let clock = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            id,
            display,
            live,
            media,
            outputs,
            timers,
            follower: Follower::default(),
            timed: std::time::Instant::now(),
            _observers: observers,
            _clock: clock,
        }
    }
}

impl Follower {
    /// Notices that another slide is up and starts moving to it. Returns
    /// the move going on, if any.
    pub(crate) fn follow(
        &mut self,
        snapshot: &Arc<LiveSnapshot>,
        backdrop: &Option<Backdrop>,
        fade: u32,
    ) -> Option<Motion> {
        let fade = snapshot.fade_ms().unwrap_or(fade);
        let shown = Shown::of(snapshot);
        if let Some(last) = self.last.take_if(|l| l.shown != shown) {
            let old = AudienceView::from_snapshot(&last.snapshot).elements;
            let end = AudienceView::from_snapshot(snapshot)
                .elements
                .iter()
                .filter(|e| !old.contains(e))
                .filter_map(|e| e.entrance.map(|e| e.end()))
                .fold(fade, u32::max);
            self.moving = None;
            if end > 0 {
                self.moving = Some(Moving {
                    from: last.snapshot,
                    backdrop: last.backdrop,
                    since: Instant::now(),
                    end,
                });
            }
        }
        self.last = Some(Last {
            shown,
            snapshot: snapshot.clone(),
            backdrop: backdrop.clone(),
        });
        let moving = self.moving.as_ref()?;
        let elapsed = moving.since.elapsed().as_millis() as u32;
        if elapsed >= moving.end {
            self.moving = None;
            return None;
        }
        Some(Motion {
            from: moving.from.clone(),
            from_backdrop: moving.backdrop.clone(),
            elapsed,
            fade,
        })
    }
}

impl Render for OutputWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.live.read(cx).snapshot();
        let marks = self.live.read(cx).marks().clone();
        let Some(output) = self
            .outputs
            .read(cx)
            .list()
            .into_iter()
            .find(|o| o.id == self.id)
        else {
            return div().size_full().bg(theme::output_black());
        };
        let layout = crate::layouts::find(&output.layout, cx);
        let outputs = self.outputs.read(cx).layouts(cx);
        let shows_slides = layout.shows_slides();
        let (backdrop, animating, overlay) = self.media.update(cx, |media, cx| {
            if !shows_slides {
                return (None, false, None);
            }
            let backdrop = if snapshot.blanked {
                None
            } else {
                let backdrop = media.backdrop(cx);
                // Its key is another window with the same picture.
                if !output.is_key_on(&self.display) {
                    media.output_drew(&output.name);
                }
                backdrop
            };
            let overlay = media.overlay().then(|| media.measurements());
            (backdrop, media.animating(), overlay)
        });
        let motion = shows_slides
            .then(|| self.follower.follow(&snapshot, &backdrop, output.fade_ms))
            .flatten();
        // Keep drawing every display refresh while video plays or a slide
        // comes in (also when
        // black, so the measurement overlay keeps counting).
        let scrolls = layout_view::scrolls(&layout, &snapshot, Some(self.id));
        let zooms = shows_slides && marks.is_moving();
        if animating || overlay.is_some() || motion.is_some() || scrolls || zooms {
            window.request_animation_frame();
        }
        if self.timed.elapsed() >= Duration::from_secs(1) {
            self.timed = std::time::Instant::now();
            let took = window.take_timings();
            // Its key is a window of its own.
            let name = if output.is_key_on(&self.display) {
                format!("{}, key", output.name)
            } else {
                output.name.clone()
            };
            self.media.update(cx, |m, _| m.window_took(&name, took));
        }
        let area = window.viewport_size();
        let timers = self.timers.read(cx).list();
        let grid = self.outputs.read(cx).grid() == Some(self.id);
        let is_key = output.is_key_on(&self.display);
        let way = Way::of(&self.display);
        let clear = way.is_some_and(|way| output.is_clear(way));
        let draw = |screen| {
            layout_view::draw(
                &layout,
                Inputs {
                    snapshot: &snapshot,
                    backdrop: backdrop.clone(),
                    timers: &timers,
                    outputs: &outputs,
                    motion: motion.as_ref(),
                    output: Some(self.id),
                    moving: true,
                    marks: Some(&marks),
                    bare: match way {
                        Some(_) => clear,
                        None => output.is_bare(),
                    },
                },
                screen,
            )
        };
        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .when(!clear, |d| d.bg(theme::output_black()));
        if output.slices.is_empty() || way.is_some() {
            let screen = layout_view::screen_size(area, output.resolution);
            root = if is_key {
                let key = matte::while_on(true, || draw(screen));
                root.child(Matte::new(key))
            } else if clear {
                root.child(matte::while_clear(|| draw(screen)))
            } else {
                root.child(draw(screen))
            };
        } else {
            let picture = self.outputs.read(cx).picture(&output);
            let scale = window.scale_factor();
            root = root.children(slices_view::on_display(
                &output,
                picture,
                &self.display,
                scale,
                |screen| {
                    if grid {
                        slices_view::grid(&output.slices, picture, screen)
                    } else {
                        draw(screen)
                    }
                },
            ));
        }
        if let Some(lines) = overlay.filter(|_| !is_key && way.is_none()) {
            root = root.child(overlay_box(lines));
        }
        root
    }
}

/// The F9 measurement box in the top-left corner.
fn overlay_box(lines: Vec<String>) -> impl IntoElement {
    div()
        .absolute()
        .top(px(16.0))
        .left(px(16.0))
        .p_3()
        .rounded_md()
        .bg(theme::midnight_navy().opacity(0.85))
        .border_1()
        .border_color(theme::warm_gold())
        .font_family(theme::FONT)
        .text_size(px(16.0))
        .text_color(theme::soft_white())
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::warm_gold())
                .child(t("Measurements (F9)")),
        )
        .children(lines.into_iter().map(|line| div().child(line)))
}
