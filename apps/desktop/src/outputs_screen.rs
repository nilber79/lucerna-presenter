//! The Outputs screen: the displays this computer has, the outputs and how
//! each is set, and access from phones and browsers.

use crate::language::{t, tf};
use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, point, prelude::*, px, size};
use lucerna_media::decklink::{SIGNALS, signal_called};
use lucerna_storage::settings::{DeckLinkSetting, KeySetting, NetworkSetting};
use qrcodegen::{QrCode, QrCodeEcc};

use crate::{
    feed::Way,
    library_screen::labeled,
    matte::{self, Matte},
    operator::OperatorWindow,
    outputs::{OutputInfo, RESOLUTIONS, Status, resolution_label},
    present::tooltip_view,
    scrollbar::Scrolls,
    slide, theme,
    ui::{Field, Popover, choice, detail, float, icon_button, push_button, switch},
};

/// How long an output can take to fade from slide to slide.
pub(crate) const FADES: [u32; 7] = [0, 200, 300, 500, 800, 1200, 2000];

/// Pictures per second that an output can be sent with.
const NETWORK_SPEEDS: [u32; 4] = [25, 30, 50, 60];

fn speed_label(fps: u32) -> String {
    tf("{fps} frames per second", &[&fps])
}

/// The link to NDI's own page, which goes wherever it can be chosen.
pub(crate) fn ndi_link(id: String) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .text_size(px(12.0))
        .text_color(theme::warm_gold())
        .cursor_pointer()
        .hover(|d| d.underline())
        .on_click(|_, _, cx| cx.open_url(crate::ndi::PAGE))
        .child("ndi.video")
}

pub(crate) fn fade_label(ms: u32) -> String {
    match ms {
        0 => t("Cut##transition").into(),
        ms => tf("Fade {} s", &[&(f64::from(ms) / 1000.0)]),
    }
}

/// The title of a part of the screen, what it is for, and its buttons.
pub(crate) fn title(name: &'static str, about: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_none()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        )
        .child(crate::present::info(name, about))
        .child(div().flex_1())
}

/// The scrolling middle of a page of the Outputs screen.
pub(crate) fn section_page(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .gap_8()
        .p_6()
        .scrolls(id)
}

/// The widths of the settings of an output, which stand side by side in a
/// row in Outputs and in Looks.
pub(crate) struct Columns {
    pub(crate) name: f32,
    /// On or off, only in Looks.
    pub(crate) extra: f32,
    pub(crate) display: f32,
    pub(crate) layout: f32,
    pub(crate) size: f32,
    pub(crate) fade: f32,
}

impl Columns {
    /// Between two of them.
    pub(crate) const GAP: f32 = 10.0;

    /// Shares `room` between them, with `extra` columns for on or off.
    pub(crate) fn new(room: f32, extra: usize) -> Columns {
        let parts = [125.0, 125.0 * extra as f32, 155.0, 175.0, 155.0, 125.0];
        let room = room - Self::GAP * (4 + extra) as f32;
        let by = (room / parts.iter().sum::<f32>()).clamp(0.7, 1.35);
        let [name, extra, display, layout, size, fade] = parts.map(|w| (w * by).floor());
        Columns {
            name,
            extra,
            display,
            layout,
            size,
            fade,
        }
    }

    /// The names over the columns. `before` is the room left of them.
    pub(crate) fn names(&self, before: Option<f32>, extra: &'static str) -> Div {
        let cell = |width: f32, name: &'static str| {
            crate::ui::heading(name).w(px(width)).flex_none().truncate()
        };
        div()
            .flex()
            .gap(px(Self::GAP))
            .children(before.map(|w| div().w(px(w)).flex_none()))
            .child(cell(self.name, t("Output")))
            .when(self.extra > 0.0, |d| d.child(cell(self.extra, extra)))
            .child(cell(self.display, t("On display")))
            .child(cell(self.layout, t("Layout")))
            .child(cell(self.size, t("Drawn at")))
            .child(cell(self.fade, t("Between slides")))
    }
}

/// How wide an output's picture is in its row.
const PICTURE: f32 = 96.0;
/// The room for its switch and the button that removes it.
const BUTTONS: f32 = 146.0;

/// A row that can be picked, with a border around it.
pub(crate) fn listed_row(id: String, picked: bool) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap_4()
        .px_3()
        .py_2()
        .rounded_lg()
        .border_1()
        .cursor_pointer()
        .border_color(if picked {
            theme::preview_blue()
        } else {
            theme::line()
        })
        .bg(if picked {
            theme::selected()
        } else {
            theme::deep_navy()
        })
        .when(!picked, |d| d.hover(|s| s.border_color(theme::mist())))
}

/// An address with the button for its code beside it.
fn with_code(address: impl IntoElement, button: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(address)
        .child(button)
}

/// `text` as a QR code at most `width` pixels wide, black on white with the
/// margin that readers need.
fn qr_code(text: &str, width: f32) -> Option<Div> {
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let across = code.size() + 8;
    // Whole pixels, so the edges are sharp.
    let dot = (width / across as f32).floor().max(1.0);
    let squares = gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for y in 0..code.size() {
                for x in (0..code.size()).filter(|x| code.get_module(*x, y)) {
                    let place = point(px((x + 4) as f32 * dot), px((y + 4) as f32 * dot));
                    let square = gpui::Bounds::new(bounds.origin + place, size(px(dot), px(dot)));
                    window.paint_quad(gpui::fill(square, gpui::black()));
                }
            }
        },
    );
    Some(
        div()
            .size(px(dot * across as f32))
            .rounded_md()
            .overflow_hidden()
            .bg(gpui::white())
            .child(squares.size_full()),
    )
}

/// The pages for phones and tablets that have a code to scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Remote,
    Stage,
    Draw,
}

impl OperatorWindow {
    pub(crate) fn code_button(&self, page: Page, cx: &mut Context<Self>) -> Stateful<Div> {
        let tip = if page == Page::Draw {
            t("Draw from a phone or tablet")
        } else {
            t("Show a code to scan with a phone")
        };
        icon_button(
            format!("code-{page:?}"),
            "qr-code",
            tip,
            self.ui.popover == Some(Popover::Code(page)),
            true,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_popover(Popover::Code(page), cx)))
    }

    /// The switch that lets phones and browsers connect.
    fn connect_switch(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.settings.read(cx).get().remote_enabled;
        switch("remote-toggle", t("Let them connect"), on).on_click(cx.listener(
            move |this, _, _, cx| {
                this.settings.update(cx, |s, cx| {
                    s.update(
                        |s| {
                            s.remote_enabled = !s.remote_enabled;
                            if s.remote_pin.is_empty() {
                                s.remote_pin = crate::remote::new_pin();
                            }
                        },
                        cx,
                    )
                });
            },
        ))
    }

    /// A large code to scan. The remote's brings the PIN along.
    pub(crate) fn code_popover(&self, page: Page, cx: &mut Context<Self>) -> Div {
        let addresses = self.remote.read(cx).addresses().unwrap_or_default();
        let pin = self.settings.read(cx).get().remote_pin.clone();
        let width = 380.0;
        let left = (f32::from(self.viewport.width) - width) / 2.0;
        let connected = !addresses.is_empty();
        let (title, page, about) = match page {
            Page::Remote => (
                t("Phone remote"),
                format!("#pin={pin}"),
                t(
                    "Scan it with a phone on this network. It connects without asking for the PIN, \
                 so show it only to people who may run the show.",
                ),
            ),
            Page::Draw => (
                t("Draw from a phone or tablet"),
                format!("draw#pin={pin}"),
                t(
                    "The speaker scans it with a phone or tablet on this network, sees the live \
                     slide there, and draws on it, points at it or zooms with two fingers. It \
                     connects without asking for the PIN, and with the PIN a phone can also run \
                     the show.",
                ),
            ),
            Page::Stage => (
                t("Stage screen"),
                "stage".to_string(),
                t("Scan it with a phone or tablet on this network to see the stage screen there."),
            ),
        };
        float()
            .top(px(90.0))
            .left(px(left))
            .w(px(width))
            .p_5()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .children(
                addresses
                    .first()
                    .and_then(|main| qr_code(&format!("{main}/{page}"), 320.0)),
            )
            .child(detail(about).text_center())
            .when(!connected, |d| d.child(self.connect_switch(cx)))
    }

    /// How much room there is beside the list of pages.
    pub(crate) fn outputs_room(&self) -> f32 {
        // The pages' list, and the edges of the page.
        f32::from(self.viewport.width) - 226.0 - 48.0
    }

    /// The displays, and what Lucerna sends to each.
    pub(crate) fn outputs_section(&self, cx: &mut Context<Self>) -> Div {
        let outputs = self.outputs.read(cx).list();
        let columns = Columns::new(
            self.outputs_room() - PICTURE - BUTTONS - 2.0 * Columns::GAP - 26.0,
            0,
        );
        let mut rows = div().flex().flex_col().gap_2();
        if outputs.is_empty() {
            rows = rows.child(detail(t(
                "No outputs. Add one to show slides on a display.",
            )));
        } else {
            rows = rows.child(columns.names(Some(PICTURE), "").px(px(13.0)));
        }
        for output in &outputs {
            rows = rows.child(self.output_row(output, &columns, cx));
        }
        let measuring = self.media.read(cx).overlay();
        div().size_full().flex().child(
            section_page("outputs-main")
                .children(self.locked_note(cx))
                .child(self.displays_part(&outputs, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(
                            title(t("Outputs"), t("What Lucerna sends to each display."))
                                .children(
                                    crate::pointer_guard::POSSIBLE.then(|| self.mouse_switch(cx)),
                                )
                                .children(cfg!(windows).then(|| self.card_switch(cx)))
                                .child(
                                    push_button("add-output", Some("plus"), t("Add output"), false)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.change_outputs(cx, |o, cx| {
                                                o.add(cx);
                                            });
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(rows),
                )
                .children(measuring.then(|| self.display_log(cx))),
        )
    }

    /// The switch that keeps the mouse off outputs that are on.
    fn mouse_switch(&self, cx: &mut Context<Self>) -> Div {
        let on = self.settings.read(cx).get().keep_mouse_off;
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                switch("keep-mouse-off", t("Keep the mouse off outputs"), on).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.settings.update(cx, |s, cx| {
                            s.update(|s| s.keep_mouse_off = !s.keep_mouse_off, cx)
                        });
                    }),
                ),
            )
            .child(crate::present::info(
                "keep-mouse-off-about",
                t(
                    "While an output is on, the mouse stops at the edge of its display. \
                 The display with this window is always left free.",
                ),
            ))
    }

    /// The switch for video straight from the graphics card.
    fn card_switch(&self, cx: &mut Context<Self>) -> Div {
        let on = self.settings.read(cx).get().video_on_card;
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                switch("video-on-card", t("4K video"), on).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.settings.update(cx, |s, cx| {
                            s.update(|s| s.video_on_card = !s.video_on_card, cx)
                        });
                    },
                )),
            )
            .child(crate::present::info(
                "video-on-card-about",
                t(
                    "Sends video straight from the graphics card to the outputs, which 4K at \
                 60 frames per second needs. Turn it off if video flickers or stays black. \
                 It counts from the next video on.",
                ),
            ))
    }

    /// Phones and browsers that connect.
    pub(crate) fn browsers_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .size_full()
            .flex()
            .child(section_page("browsers-main").child(self.browser_access(cx)))
    }

    /// Every display, drawn to scale, with a name the operator can change.
    fn displays_part(&self, outputs: &[OutputInfo], cx: &mut Context<Self>) -> Div {
        let displays = self.outputs.read(cx).displays().to_vec();
        let widest = displays
            .iter()
            .map(|d| d.pixels.0)
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        let mut row = div().flex().flex_wrap().items_end().gap_6();
        for display in displays {
            let (w, h) = (
                display.pixels.0.max(1) as f32,
                display.pixels.1.max(1) as f32,
            );
            // To scale, but never too small to read.
            let width = (200.0 * w / widest).max(130.0);
            let area = size(px(width), px(width * h / w));
            let showing = outputs
                .iter()
                .find(|o| o.displays.contains(&display.key) && o.status != Status::Off);
            let given = self
                .settings
                .read(cx)
                .get()
                .displays
                .iter()
                .any(|d| d.key == display.key);
            let system = if cfg!(windows) {
                tf("Windows display {}", &[&display.number])
            } else {
                tf("Display {}", &[&display.number])
            };
            let scale = w / f32::from(display.bounds.size.width).max(1.0);
            let mut about = format!("{} \u{00d7} {}", display.pixels.0, display.pixels.1);
            if (scale - 1.0).abs() > 0.01 {
                about.push_str(&tf(", scaled {}%", &[&format!("{:.0}", scale * 100.0)]));
            }
            let key = showing.is_some_and(|o| o.is_key_on(&display.key));
            let picture = match showing {
                Some(output) if key => {
                    let draw = || self.output_canvas(Some(output), area, cx);
                    div().child(Matte::new(matte::while_on(true, draw)))
                }
                Some(output) => self.output_canvas(Some(output), area, cx),
                None => div()
                    .w(area.width)
                    .h(area.height)
                    .bg(theme::raised())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(28.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(display.number.to_string()),
            };
            row = row.child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_1()
                    .child(
                        div()
                            .rounded_md()
                            .overflow_hidden()
                            .border_2()
                            .border_color(if showing.is_some() {
                                theme::warm_gold()
                            } else {
                                theme::line_strong()
                            })
                            .child(picture),
                    )
                    .child(
                        div()
                            .pt_1()
                            .max_w(px(210.0))
                            .flex()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.field(
                                Field::DisplayName(display.key.clone()),
                                &display.name,
                                t("Name this display"),
                                cx,
                            )),
                    )
                    .child(detail(match showing {
                        Some(output) if key => tf("{system}, key of {}", &[&system, &output.name]),
                        Some(output) => tf("{system}, showing {}", &[&system, &output.name]),
                        None if display.primary && !given => {
                            tf("{system}, where this window usually is", &[&system])
                        }
                        None => system,
                    }))
                    .child(detail(about)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                title(
                    t("Displays"),
                    t("The screens your computer sees. Click a name to change it; Lucerna remembers \
                     it."),
                )
                .child(
                    push_button("show-numbers", None, t("Show numbers on screens"), false).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.outputs.update(cx, |o, cx| o.show_numbers(cx));
                        }),
                    ),
                ),
            )
            .child(row)
    }

    /// An output: its picture, its settings side by side, and its switch.
    fn output_row(&self, output: &OutputInfo, columns: &Columns, cx: &mut Context<Self>) -> Div {
        let id = output.id;
        let displays = self.outputs.read(cx).displays().to_vec();
        let display = displays
            .iter()
            .find(|d| output.target.as_deref() == Some(d.key.as_str()));
        // What needs saying about its display and size.
        let sliced = output.slices.len();
        let about = match (display, output.resolution) {
            _ if sliced > 0 => {
                let missing = output.displays.iter();
                let missing = missing.filter(|key| !displays.iter().any(|d| &d.key == *key));
                match missing.count() {
                    0 => None,
                    1 => Some(t("One of its displays isn\u{2019}t connected").to_string()),
                    n => Some(tf("{n} of its displays aren\u{2019}t connected", &[&n])),
                }
            }
            (None, _) if output.target.is_some() => {
                Some(t("Its display isn\u{2019}t connected").to_string())
            }
            (None, _) if output.has_place() => None,
            (None, _) => Some(t("Choose a display to turn it on").to_string()),
            (Some(_), None) => None,
            (Some(d), Some((w, h))) => {
                let fit = (d.pixels.0 as f32 / w as f32).min(d.pixels.1 as f32 / h as f32);
                let (fw, fh) = (
                    (w as f32 * fit).round() as u32,
                    (h as f32 * fit).round() as u32,
                );
                (fw.abs_diff(d.pixels.0) >= 2 || fh.abs_diff(d.pixels.1) >= 2).then(|| {
                    tf(
                        "Uses {fw} \u{00d7} {fh} of a {} \u{00d7} {} screen, black around it",
                        &[&fw, &fh, &d.pixels.0, &d.pixels.1],
                    )
                })
            }
        };
        let mut screens: Vec<_> = displays
            .iter()
            .filter(|_| sliced == 0)
            .map(|d| {
                let key = d.key.clone();
                choice(
                    format!("{} ({})", d.name, d.number),
                    move |this: &mut Self, _, cx| {
                        let key = key.clone();
                        this.change_outputs(cx, |o, cx| o.set_target(id, key, cx));
                    },
                )
            })
            .collect();
        screens.push(choice(
            t("Slices and blending\u{2026}"),
            move |this: &mut Self, _, cx| this.open_slices(id, cx),
        ));
        let on = match (sliced, output.displays.len()) {
            (0, _) => display.map_or(t("Choose a display").into(), |d| d.name.clone()),
            (n, 1) => tf("{n} slices", &[&n]),
            (n, on) => tf("{n} slices, {on} displays", &[&n, &on]),
        };
        let layouts = crate::layouts::all(cx);
        let layout_name = layouts
            .iter()
            .find(|l| l.id == output.layout)
            .map_or(t("Slides").to_string(), |l| l.name.clone());
        let mut layouts: Vec<_> = layouts
            .into_iter()
            .map(|l| {
                choice(l.name, move |this: &mut Self, _, cx| {
                    this.change_outputs(cx, |o, cx| o.set_layout(id, &l.id, cx));
                })
            })
            .collect();
        layouts.push(choice(
            t("Edit layouts\u{2026}"),
            |this: &mut Self, _, cx| this.go_to(crate::library_screen::Section::Layouts, cx),
        ));
        let sizes = RESOLUTIONS
            .into_iter()
            .map(|r| {
                choice(resolution_label(r), move |this: &mut Self, _, cx| {
                    this.change_outputs(cx, |o, cx| o.set_resolution(id, r, cx));
                })
            })
            .collect();
        let fades = FADES
            .into_iter()
            .map(|ms| {
                choice(fade_label(ms), move |this: &mut Self, _, cx| {
                    this.change_outputs(cx, |o, cx| o.set_fade(id, ms, cx));
                })
            })
            .collect();
        let area = size(px(PICTURE), px(PICTURE / slide::ASPECT));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_3()
            .py_2()
            .rounded_lg()
            .border_1()
            .border_color(theme::line())
            .bg(theme::deep_navy())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(Columns::GAP))
                    .child(self.output_canvas(Some(output), area, cx).flex_none())
                    .child(
                        div()
                            .w(px(columns.name))
                            .flex_none()
                            .flex()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.field(Field::OutputName(id), &output.name, t("Name"), cx)),
                    )
                    .child(self.dropdown(
                        format!("output-display-{id}"),
                        on,
                        columns.display,
                        screens,
                        cx,
                    ))
                    .child(self.dropdown(
                        format!("output-layout-{id}"),
                        layout_name,
                        columns.layout,
                        layouts,
                        cx,
                    ))
                    .child(self.dropdown(
                        format!("output-size-{id}"),
                        resolution_label(output.resolution),
                        columns.size,
                        sizes,
                        cx,
                    ))
                    .child(self.dropdown(
                        format!("output-fade-{id}"),
                        fade_label(output.fade_ms),
                        columns.fade,
                        fades,
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(self.output_switch(output, cx))
                    .child(self.delete_button(
                        format!("output-remove-{id}"),
                        t("Remove this output"),
                        cx,
                        move |this, cx| this.change_outputs(cx, |o, cx| o.remove(id, cx)),
                    )),
            )
            .children(about.map(|a| detail(a).pl(px(PICTURE + Columns::GAP))))
            .children(self.key_line(output, cx))
            .children(self.network_line(Way::Ndi, output, cx))
            .children(self.network_line(Way::Omt, output, cx))
            .children(self.decklink_line(output, cx))
    }

    /// The Blackmagic card or box an output goes to, while the add-on is on.
    fn decklink_line(&self, output: &OutputInfo, cx: &mut Context<Self>) -> Option<Div> {
        if !self.settings.read(cx).get().decklink {
            return None;
        }
        let id = output.id;
        let set = move |this: &mut Self, new: Option<DeckLinkSetting>, cx: &mut Context<Self>| {
            this.change_outputs(cx, |o, cx| o.set_decklink(id, new, cx));
        };
        let now = output.decklink.clone();
        let cards = self.outputs.read(cx).cards().to_vec();
        let mut choices = vec![choice(t("None##card"), move |this: &mut Self, _, cx| {
            set(this, None, cx);
        })];
        choices.extend(cards.iter().map(|card| {
            let wanted = DeckLinkSetting {
                card: card.clone(),
                ..now.clone().unwrap_or_default()
            };
            choice(card.clone(), move |this: &mut Self, _, cx| {
                set(this, Some(wanted.clone()), cx);
            })
        }));
        let name = match &now {
            None => t("None##card").to_string(),
            Some(now) => now.card.clone(),
        };
        let how = now.map(|now| {
            let signals = SIGNALS.map(|signal| {
                let wanted = DeckLinkSetting {
                    signal: signal.id.into(),
                    ..now.clone()
                };
                choice(signal.name, move |this: &mut Self, _, cx| {
                    set(this, Some(wanted.clone()), cx);
                })
            });
            let turned = DeckLinkSetting {
                key: !now.key,
                ..now.clone()
            };
            let trouble = if !cards.contains(&now.card) {
                Some(t("Not connected").to_string())
            } else {
                output.trouble(Way::DeckLink).cloned()
            };
            div()
                .flex()
                .items_center()
                .gap(px(Columns::GAP))
                .child(self.dropdown(
                    format!("output-signal-{id}"),
                    signal_called(&now.signal).name,
                    130.0,
                    signals.into(),
                    cx,
                ))
                .child(
                    switch(
                        format!("output-card-key-{id}"),
                        t("Key on its second connector"),
                        now.key,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        set(this, Some(turned.clone()), cx);
                    })),
                )
                .children(trouble.map(detail))
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(Columns::GAP))
                .pl(px(PICTURE + Columns::GAP))
                .child(detail(t("Blackmagic device")))
                .child(self.dropdown(format!("output-card-{id}"), name, 190.0, choices, cx))
                .child(crate::present::info(
                    "output-card-about",
                    t(
                        "Gives this output to a DeckLink card or an UltraStudio. Pick the signal \
                         your video switcher is set to. A device with two connectors for a key \
                         gives the words on one and the key on the other, without backgrounds: \
                         use both in a linear key and turn on Pre Multiplied Key. Sound \
                         isn\u{2019}t sent.",
                    ),
                ))
                .children(how),
        )
    }

    /// Whether and how an output goes over the network, while the add-on is
    /// on.
    fn network_line(&self, way: Way, output: &OutputInfo, cx: &mut Context<Self>) -> Option<Div> {
        let is_ndi = way == Way::Ndi;
        let setup = self.settings.read(cx).get();
        if !(if is_ndi { setup.ndi } else { setup.omt }) {
            return None;
        }
        let (id, key) = (output.id, way.key());
        let set = move |this: &mut Self, how: Option<NetworkSetting>, cx: &mut Context<Self>| {
            this.change_outputs(cx, |o, cx| o.set_network(id, way, how, cx));
        };
        let network = output.network(way).cloned();
        let on = network.is_some();
        let label = if is_ndi {
            t("Send with NDI\u{00ae}")
        } else {
            t("Send with OMT")
        };
        let turn = switch(format!("output-{key}-{id}"), label, on).on_click(cx.listener(
            move |this, _, _, cx| {
                set(this, (!on).then(NetworkSetting::default), cx);
            },
        ));
        let how = network.map(|network| {
            let speeds = NETWORK_SPEEDS.map(|fps| {
                let wanted = NetworkSetting {
                    fps,
                    ..network.clone()
                };
                choice(speed_label(fps), move |this: &mut Self, _, cx| {
                    set(this, Some(wanted.clone()), cx);
                })
            });
            let turned = NetworkSetting {
                clear: !network.clear,
                ..network
            };
            let state = if is_ndi && !crate::ndi::is_there() {
                t("NDI isn\u{2019}t installed. See Setup, Add-ons.").to_string()
            } else if let Some(trouble) = output.trouble(way).filter(|_| !is_ndi) {
                trouble.clone()
            } else {
                match (&output.status, output.watchers(way)) {
                    (Status::Off, _) => t("Starts when the output is on").into(),
                    (_, 0) => t("Nobody is watching").into(),
                    (_, 1) => t("One is watching").into(),
                    (_, n) => tf("{n} are watching", &[&n]),
                }
            };
            div()
                .flex()
                .items_center()
                .gap(px(Columns::GAP))
                .child(self.dropdown(
                    format!("output-{key}-speed-{id}"),
                    speed_label(network.fps),
                    200.0,
                    speeds.into(),
                    cx,
                ))
                .child(
                    switch(
                        format!("output-{key}-clear-{id}"),
                        t("See-through background"),
                        network.clear,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        set(this, Some(turned.clone()), cx);
                    })),
                )
                .child(detail(state))
        });
        let about = if is_ndi {
            t(
                "Other computers on your network can pick this output as an NDI source, for \
                 example in OBS or vMix. It doesn\u{2019}t need a display. With a \
                 see-through background they can lay the words over their cameras. Sound \
                 isn\u{2019}t sent.",
            )
        } else {
            t(
                "Other computers on your network can pick this output as an OMT source, for \
                 example in vMix, or in OBS with OMT\u{2019}s plugin. It doesn\u{2019}t need a \
                 display. With a see-through background they can lay the words over their \
                 cameras. Sound isn\u{2019}t sent.",
            )
        };
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(Columns::GAP))
                .pl(px(PICTURE + Columns::GAP))
                .child(turn)
                .child(crate::present::info(
                    if is_ndi {
                        "output-ndi-about"
                    } else {
                        "output-omt-about"
                    },
                    about,
                ))
                .children(is_ndi.then(|| ndi_link(format!("output-ndi-page-{id}"))))
                .children(how),
        )
    }

    /// Where the key of an output goes, while the add-on is on.
    fn key_line(&self, output: &OutputInfo, cx: &mut Context<Self>) -> Option<Div> {
        if !self.settings.read(cx).get().fill_and_key || !output.slices.is_empty() {
            return None;
        }
        let id = output.id;
        let key = output.key.clone();
        let on = key.as_ref().and_then(|k| k.display.clone());
        let backgrounds = key.as_ref().is_some_and(|k| k.backgrounds);
        let displays = self.outputs.read(cx).displays().to_vec();
        let name = match &on {
            None => t("No key").to_string(),
            Some(on) => displays
                .iter()
                .find(|d| d.key == *on)
                .map_or_else(|| t("Not connected").into(), |d| d.name.clone()),
        };
        let mut choices = vec![choice(t("No key"), move |this: &mut Self, _, cx| {
            this.change_outputs(cx, |o, cx| o.set_key(id, None, cx));
        })];
        // The picture itself needs the display it is on.
        let others = displays
            .iter()
            .filter(|d| output.target.as_ref() != Some(&d.key));
        choices.extend(others.map(|d| {
            let display = d.key.clone();
            choice(
                format!("{} ({})", d.name, d.number),
                move |this: &mut Self, _, cx| {
                    let key = KeySetting {
                        display: Some(display.clone()),
                        backgrounds,
                    };
                    this.change_outputs(cx, |o, cx| o.set_key(id, Some(key), cx));
                },
            )
        }));
        let with = key.filter(|k| k.display.is_some()).map(|key| {
            let turned = KeySetting {
                backgrounds: !key.backgrounds,
                ..key
            };
            switch(
                format!("output-key-backgrounds-{id}"),
                t("With backgrounds"),
                backgrounds,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let turned = turned.clone();
                this.change_outputs(cx, |o, cx| o.set_key(id, Some(turned), cx));
            }))
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(Columns::GAP))
                .pl(px(PICTURE + Columns::GAP))
                .child(detail(t("Key on display")))
                .child(self.dropdown(format!("output-key-{id}"), name, 190.0, choices, cx))
                .child(crate::present::info(
                    "output-key-about",
                    t(
                        "For a video switcher such as an ATEM. The display above gets the picture \
                         (the fill), and this one gets the same picture in white on black (the \
                         key). In the switcher, choose the fill and the key as sources of a linear \
                         key and turn on Pre Multiplied Key.",
                    ),
                ))
                .children(with),
        )
    }

    /// Browser access: on or off, the addresses to open, and the PIN.
    fn browser_access(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get().clone();
        let connect = self.connect_switch(cx);
        let remote = self.remote.read(cx);
        let mut col = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(title(
                t("Phones and browsers"),
                t("Run the show from a phone, Stream Deck or Companion, or show a stage screen in any \
                 browser on the same network."),
            ))
            .child(connect);
        if let Some(error) = remote.error() {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::alert())
                    .child(error.to_string()),
            );
        }
        let ports = remote.ports();
        if let Some(addresses) = remote.addresses() {
            let main = addresses[0].clone();
            let address = |a: String| {
                let copy = a.clone();
                div()
                    .id(ElementId::Name(format!("copy-{a}").into()))
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme::soft_gold()))
                    .tooltip(|_, cx| tooltip_view(t("Click to copy").into(), cx))
                    .on_click(move |_, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
                    })
                    .child(a)
            };
            col = col
                .child(labeled(
                    t("Phone remote"),
                    with_code(address(main.clone()), self.code_button(Page::Remote, cx)),
                ))
                .child(labeled(
                    t("Stage screen"),
                    with_code(
                        address(format!("{main}/stage")),
                        self.code_button(Page::Stage, cx),
                    ),
                ))
                .child(labeled(
                    t("Drawing"),
                    with_code(
                        address(format!("{main}/draw")),
                        self.code_button(Page::Draw, cx),
                    ),
                ))
                .child(labeled(t("For programs"), address(format!("{main}/api"))))
                .children(ports.0.map(|port| {
                    let host = main.rsplit_once(':').map_or(main.as_str(), |(h, _)| h);
                    labeled(
                        "WebSocket",
                        address(format!("{}:{port}", host.replacen("http", "ws", 1))),
                    )
                }))
                .child(labeled(
                    t("PIN"),
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(18.0))
                                .text_color(theme::warm_gold())
                                .child(settings.remote_pin.clone()),
                        )
                        .child(
                            push_button("remote-new-pin", None, t("New PIN"), false)
                                .tooltip(|_, cx| {
                                    tooltip_view(
                                        t("Phones that knew the old one will ask for the new one.")
                                            .into(),
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.update(cx, |s, cx| {
                                        s.update(|s| s.remote_pin = crate::remote::new_pin(), cx)
                                    });
                                })),
                        ),
                ));
            let osc = settings.osc_enabled;
            col =
                col.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(switch("remote-osc", t("Take OSC messages"), osc).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.settings.update(cx, |s, cx| {
                                    s.update(|s| s.osc_enabled = !s.osc_enabled, cx)
                                });
                            }),
                        ))
                        .child(crate::present::info(
                            "osc-info",
                            t(
                                "For lighting desks, Companion and show control. OSC has no PIN: \
                             anyone on this network can send it.",
                            ),
                        ))
                        .children(
                            ports
                                .1
                                .map(|port| crate::ui::detail(tf("UDP port {port}", &[&port]))),
                        ),
                );
        }
        col
    }
}
