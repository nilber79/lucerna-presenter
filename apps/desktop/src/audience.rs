//! The audience output: the live slide, letterboxed to 16:9, or black.

use gpui::{Context, Entity, Subscription, Window, div, prelude::*};
use lucerna_core::AudienceView;

use crate::{live::Live, slide, theme};

/// Root view of an audience output window.
pub struct AudienceWindow {
    live: Entity<Live>,
    _observe: Subscription,
}

impl AudienceWindow {
    /// Creates the view and redraws it whenever live state changes.
    pub fn new(live: Entity<Live>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&live, |_, _, cx| cx.notify());
        Self {
            live,
            _observe: observe,
        }
    }
}

impl Render for AudienceWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snapshot = self.live.read(cx).snapshot();
        let view = AudienceView::from_snapshot(&snapshot);
        let area = window.viewport_size();
        let root = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme::output_black());
        if view.blanked {
            root
        } else {
            root.child(slide::canvas(&view.elements, slide::fit(area)))
        }
    }
}
