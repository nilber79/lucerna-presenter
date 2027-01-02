//! Snow, rain, confetti and other things that move, on slides and overlays:
//! how they are drawn, and where the operator sets them.

use std::{
    cell::Cell,
    sync::LazyLock,
    time::{Duration, Instant},
};

use gpui::{Bounds, Context, Corners, Div, point, prelude::*, px, size};
use lucerna_core::{
    ElementKind, Rect,
    particles::{Effect, EffectKind},
};

use crate::{
    designer::line,
    language::t,
    metronome::add_on,
    operator::OperatorWindow,
    slide::hsla,
    slide_editor::HexTarget,
    ui::{choice, switch},
};

/// When the time of every effect started, so all screens show the same.
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// Where they are in a picture that doesn't move.
const STILL: Duration = Duration::from_secs(20);

thread_local! {
    /// While the designer is drawn with an effect picked.
    static MOVING: Cell<bool> = const { Cell::new(false) };
}

/// Makes effects move in whatever is drawn until it is called again.
pub(crate) fn move_all(on: bool) {
    MOVING.set(on);
}

pub(crate) fn name(kind: EffectKind) -> &'static str {
    match kind {
        EffectKind::Snow => t("Snow"),
        EffectKind::Rain => t("Rain"),
        EffectKind::Confetti => t("Confetti"),
        EffectKind::Embers => t("Embers"),
        EffectKind::Bubbles => t("Bubbles"),
        EffectKind::LightSpots => t("Light spots"),
        EffectKind::Stars => t("Stars"),
    }
}

/// An effect in its box on a slide `slide_h` high.
pub(crate) fn draw(frame: Div, effect: Effect, slide_h: f32, moving: bool) -> Div {
    let moving = moving || MOVING.get();
    frame.overflow_hidden().child(
        gpui::canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let high = f32::from(bounds.size.height);
                let wide = f32::from(bounds.size.width);
                if high < 1.0 || wide < 1.0 {
                    return;
                }
                let seconds = if moving {
                    START.elapsed() + STILL
                } else {
                    STILL
                };
                let all = effect.particles(seconds.as_secs_f64(), wide / high, slide_h / high);
                for p in all {
                    // Less than a pixel is painted as one, only fainter.
                    let (w, h) = (p.width * high, p.height * high);
                    let thin = w.min(1.0) * h.min(1.0);
                    let (w, h) = (w.max(1.0), h.max(1.0));
                    let mut color = hsla(p.color);
                    color.a *= thin;
                    let at =
                        bounds.origin + point(px(p.x * high - w / 2.0), px(p.y * high - h / 2.0));
                    let place = Bounds::new(at, size(px(w), px(h)));
                    match p.ring {
                        Some(ring) => {
                            let glass = color.opacity(0.12);
                            let round = Corners::all(px(w / 2.0));
                            window.paint_soft_box(place, round, px(0.0), glass);
                            window.paint_ring(place, px((ring * high).max(1.0)), color);
                            // Light on its upper left.
                            let shine = px(w * 0.16);
                            let at = place.origin + point(px(w * 0.24), px(w * 0.2));
                            let place = Bounds::new(at, size(shine, shine));
                            let round = Corners::all(shine / 2.0);
                            window.paint_soft_box(place, round, px(w * 0.03), color);
                        }
                        None => {
                            let round = Corners::all(px((p.corner * high).min(w.min(h) / 2.0)));
                            window.paint_soft_box(place, round, px(p.blur * high), color);
                        }
                    }
                }
            },
        )
        .size_full(),
    )
}

impl OperatorWindow {
    /// Adds an effect over the whole slide: behind what a slide has, but on
    /// top of an overlay, where there is nothing to read.
    pub(crate) fn add_effect(&mut self, kind: EffectKind, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        self.add_element(ElementKind::Effect(Effect::new(kind)), Rect::FULL, cx);
        if !self.designing_overlay(cx) {
            self.design_edit(cx, |slide, _| slide.elements.rotate_right(1));
            if let Some(design) = self.design.as_mut() {
                design.selected = Some(0);
            }
        }
        cx.notify();
    }

    pub(crate) fn edit_effect(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Effect)) {
        self.edit_selected(cx, |e| {
            if let ElementKind::Effect(effect) = &mut e.kind {
                change(effect);
            }
        });
    }

    pub(crate) fn effect_settings(
        &self,
        panel: Div,
        effect: Effect,
        cx: &mut Context<Self>,
    ) -> Div {
        let kinds = EffectKind::ALL
            .into_iter()
            .map(|kind| {
                choice(name(kind), move |this: &mut Self, _, cx| {
                    this.edit_effect(cx, |e| e.kind = kind)
                })
            })
            .collect();
        let mut percent = |id: &'static str,
                           value: f32,
                           (step, least, most): (f32, f32, f32),
                           set: fn(&mut Effect, f32)| {
            self.stepper(
                id,
                (value * 100.0, step),
                format!("{:.0}%", value * 100.0),
                cx,
                move |this, to, cx| {
                    let to = to.clamp(least, most) / 100.0;
                    this.edit_effect(cx, |e| set(e, to))
                },
            )
        };
        let amount = percent(
            "effect-amount",
            effect.amount,
            (5.0, 5.0, 100.0),
            |e, to| e.amount = to,
        );
        let size = percent("effect-size", effect.size, (10.0, 20.0, 500.0), |e, to| {
            e.size = to
        });
        let speed = percent("effect-speed", effect.speed, (10.0, 0.0, 500.0), |e, to| {
            e.speed = to
        });
        panel
            .child(line(
                t("Kind"),
                self.dropdown("effect-kind", name(effect.kind), 150.0, kinds, cx),
            ))
            .child(line(t("Amount"), amount))
            .child(line(t("Size"), size))
            .child(line(t("Speed"), speed))
            .child(line(
                t("Color"),
                self.color_button(
                    "effect-color",
                    HexTarget::Effect,
                    effect.color.or(effect.kind.color()),
                    cx,
                ),
            ))
    }

    /// Whether the picked effect has the color it comes with.
    pub(crate) fn effect_has_own_color(&self, cx: &gpui::App) -> bool {
        let picked = self.design.as_ref().and_then(|d| d.selected);
        picked
            .and_then(|at| self.design_slide(cx)?.elements.get(at).cloned())
            .is_some_and(|e| matches!(e.kind, ElementKind::Effect(e) if e.color.is_none()))
    }

    /// Whether an effect is picked in the designer, which then moves.
    pub(crate) fn effect_picked(&self, cx: &gpui::App) -> bool {
        let picked = self.design.as_ref().and_then(|d| d.selected);
        picked.is_some_and(|at| {
            self.design_slide(cx)
                .and_then(|s| s.elements.get(at).cloned())
                .is_some_and(|e| matches!(e.kind, ElementKind::Effect(_)))
        })
    }

    /// Their card in the add-ons.
    pub(crate) fn visual_effects_card(&self, cx: &mut Context<Self>) -> Div {
        let on = self.settings.read(cx).get().visual_effects;
        add_on(
            "sparkles",
            t("Visual effects"),
            t(
                "Snow, confetti, light spots and other things that move. It adds them to New \
                 overlay in Library, Templates, to lie over everything, and to Insert in the \
                 designer, for a slide.",
            ),
            switch(
                "add-on-visual-effects",
                if on { t("On") } else { t("Off") },
                on,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                if this.may_set_up(cx) {
                    this.settings
                        .update(cx, |s, cx| s.update(|s| s.visual_effects ^= true, cx));
                    cx.notify();
                }
            })),
        )
    }
}
