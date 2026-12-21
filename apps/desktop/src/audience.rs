//! The audience output: the live slide over its background video,
//! letterboxed to 16:9, or black.

use gpui::{Context, Entity, FontWeight, Subscription, Window, div, prelude::*, px};
use lucerna_core::AudienceView;

use crate::{live::Live, media::Media, slide, theme};

/// Root view of an audience output window.
pub struct AudienceWindow {
    live: Entity<Live>,
    media: Entity<Media>,
    _observers: [Subscription; 2],
}

impl AudienceWindow {
    /// Creates the view and redraws it whenever live state or media change.
    pub fn new(live: Entity<Live>, media: Entity<Media>, cx: &mut Context<Self>) -> Self {
        let observers = [
            cx.observe(&live, |_, _, cx| cx.notify()),
            cx.observe(&media, |_, _, cx| cx.notify()),
        ];
        Self {
            live,
            media,
            _observers: observers,
        }
    }
}

impl Render for AudienceWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.live.read(cx).snapshot();
        let view = AudienceView::from_snapshot(&snapshot);
        let area = window.viewport_size();
        let (frame, animating, overlay) = self.media.update(cx, |media, cx| {
            media.audience_drew();
            // Media already follows the live slide (or the operator's own
            // video), so draw whatever it has unless the output is blank.
            let frame = if view.blanked {
                None
            } else {
                media.backdrop(cx)
            };
            let overlay = media.overlay().then(|| media.measurements());
            (frame, media.animating(), overlay)
        });
        // Keep drawing every display refresh while video plays (also when
        // blanked, so the measurement overlay keeps counting).
        if animating || overlay.is_some() {
            window.request_animation_frame();
        }
        let mut root = div()
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::output_black());
        if !view.blanked {
            root = root.child(slide::canvas_with_video(
                &view.elements,
                frame,
                slide::fit(area),
            ));
        }
        if let Some(lines) = overlay {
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
                .child("Measurements (F9)"),
        )
        .children(lines.into_iter().map(|line| div().child(line)))
}
