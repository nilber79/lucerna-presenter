//! The strip over an item's slides in Present for recording when they come
//! on, and the times shown on the slides.

use crate::language::{t, tf, tr};
use gpui::{AnyElement, Context, Div, ElementId, div, prelude::*, px};
use lucerna_core::{
    Item, ItemId, Mark, Timecode, format_place, from_lines, parse_place, timecode::parse_timecode,
};
use lucerna_import::words::line_times;
use lucerna_storage::settings::Right;

use crate::{
    background_bar::media_name,
    media_library::MediaDrag,
    operator::OperatorWindow,
    present::{info, tooltip_view},
    slide_timing::Doing,
    theme,
    ui::{Field, detail, icon_button, push_button, switch},
};

const ABOUT: &str = tr!(
    "Record when each slide comes on while a recording plays, and Lucerna shows \
    them at those moments from then on. Record shows the first slide and starts the sound; change \
    the slides as usual, and press Stop at the end. While it plays by itself you can still go to \
    any slide: the sound plays on, and the slides wait for you until you press Follow again."
);

const LINES: &str = tr!(
    "The words of this song came from LRCLIB with the time of every line. They fit \
    the recording they were made for; move them all with the arrows if yours starts earlier or \
    later."
);

const SHIFT: &str = tr!("Moves every slide but the first");

impl OperatorWindow {
    /// The button that opens the strip.
    pub(crate) fn timing_button(&self, item: &Item, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.timing_open(item, cx);
        icon_button(
            "slide-timing",
            "timer",
            t("Slide timing: show the slides by themselves, along with a recording"),
            open,
            true,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.ui.timing_open = !this.ui.timing_open;
            cx.notify();
        }))
    }

    /// Whether the strip shows. While something goes on it always does.
    pub(crate) fn timing_open(&self, item: &Item, cx: &Context<Self>) -> bool {
        self.ui.timing_open || self.timing.read(cx).doing(item.id).is_some()
    }

    pub(crate) fn timing_strip(&self, item: &Item, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        let changes = self.may(Right::Slides, cx);
        let (doing, place) = {
            let timing = self.timing.read(cx);
            (timing.doing(id), timing.place(cx))
        };
        let own = item.timing.clone().unwrap_or_default();
        let has_code = self.timecode.read(cx).setting(cx).on;
        let by_code = self.timing.read(cx).by_timecode(item, cx);
        let mut first = row();
        first = match doing {
            Some(doing) => {
                let label = if matches!(doing, Doing::Recording | Doing::Waiting) {
                    t("Stop and keep")
                } else {
                    t("Stop")
                };
                let stop = push_button("timing-stop", Some("square"), label, true).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.timing.update(cx, |t, cx| t.stop(cx));
                    }),
                );
                let told = match doing {
                    Doing::Waiting => {
                        t("Waiting for the timecode. It records from the moment that begins")
                    }
                    Doing::Recording => t("Recording: change the slides as usual"),
                    Doing::Following if by_code => t("The slides follow the timecode"),
                    Doing::Following => t("The slides follow the recording"),
                    Doing::LetGo => t("You changed the slide, so they wait for you"),
                };
                let again = (doing == Doing::LetGo).then(|| {
                    push_button("timing-again", Some("play"), t("Follow again"), true).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.timing.update(cx, |t, cx| t.follow_again(cx));
                        }),
                    )
                });
                first
                    .children(again)
                    .child(stop)
                    .child(
                        div()
                            .w(px(64.0))
                            .flex_none()
                            .text_color(theme::warm_gold())
                            .child(format_place(place.unwrap_or(0))),
                    )
                    .child(detail(told))
            }
            None => {
                let play = (own.is_recorded() && !by_code).then(|| {
                    push_button("timing-play", Some("play"), t("Play"), true).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.timing.update(cx, |t, cx| t.play(id, cx));
                        },
                    ))
                });
                let record = changes.then(|| {
                    let name = if own.is_recorded() {
                        t("Record again")
                    } else {
                        t("Record")
                    };
                    push_button("timing-record", Some("circle"), name, !own.is_recorded())
                        .tooltip(move |_, cx| {
                            tooltip_view(
                                if by_code {
                                    t("Shows the first slide on the outputs and waits for the \
                                       timecode")
                                } else {
                                    t("Shows the first slide on the outputs and starts the sound")
                                }
                                .into(),
                                cx,
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.timing.update(cx, |t, cx| t.record(id, cx));
                        }))
                });
                first
                    .children(play)
                    .children(record)
                    .children((!by_code).then(|| self.timing_sound(item, changes, cx)))
                    .children(has_code.then(|| self.timing_code(item, changes, cx)))
            }
        };
        first = first
            .child(div().flex_1())
            .child(info("timing-info", t(ABOUT)));
        let mut strip = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .rounded_md()
            .bg(theme::raised())
            .text_size(px(13.0))
            .drag_over::<MediaDrag>(|s, _, _, _| s.opacity(0.6))
            .on_drop(cx.listener(move |this, drag: &MediaDrag, _, cx| {
                this.set_timing_sound(id, drag.path.to_string_lossy().into_owned(), cx);
            }))
            .child(first);
        if doing.is_none() && changes {
            strip = strip.children(self.timing_settings(item, cx));
        }
        if own.is_recorded() && own.slides != item.slides.len() && doing != Some(Doing::Recording) {
            strip = strip.child(div().text_color(theme::warm_gold()).child(t(
                "The slides have changed since this was recorded. Check their times, or record \
                 again.",
            )));
        }
        strip
    }

    /// The second line: what changes a recording that is there.
    fn timing_settings(&self, item: &Item, cx: &mut Context<Self>) -> Option<Div> {
        let id = item.id;
        let own = item.timing.clone().unwrap_or_default();
        let lines = item.song.as_ref().is_some_and(|s| !s.lyricsfile.is_empty());
        if !own.is_recorded() && !lines {
            return None;
        }
        let mut second = row();
        if own.is_recorded() {
            let step = |name: &'static str, icon: &'static str, tip: String, by: i32| {
                icon_button(format!("timing-{name}"), icon, tip, false, true)
                    .size(px(28.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.document.update(cx, |d, cx| {
                            d.change_timing(id, cx, |t| t.shift(by));
                        });
                    }))
            };
            second = second
                .child(
                    row()
                        .gap_1()
                        .child(detail(t("Move all")))
                        .child(step(
                            "earlier",
                            "chevron-left",
                            tf("{SHIFT} 0.1 seconds earlier", &[&t(SHIFT)]),
                            -100,
                        ))
                        .child(step(
                            "later",
                            "chevron-right",
                            tf("{SHIFT} 0.1 seconds later", &[&t(SHIFT)]),
                            100,
                        )),
                )
                .children((!self.timing.read(cx).by_timecode(item, cx)).then(|| {
                    switch(
                        "timing-auto",
                        t("Start when the first slide is shown"),
                        own.auto,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.document.update(cx, |d, cx| {
                            d.change_timing(id, cx, |t| t.auto = !t.auto);
                        });
                    }))
                }));
        }
        if lines {
            second = second.child(
                push_button(
                    "timing-lines",
                    None,
                    t("Use the song\u{2019}s line times"),
                    false,
                )
                .tooltip(|_, cx| tooltip_view(t(LINES).into(), cx))
                .on_click(cx.listener(move |this, _, _, cx| this.timing_from_lines(id, cx))),
            );
        }
        if own.is_recorded() {
            second = second.child(div().flex_1()).child(self.delete_button(
                "timing-delete",
                t("Delete the times"),
                cx,
                move |this, cx| {
                    this.document.update(cx, |d, cx| {
                        d.change_timing(id, cx, |t| {
                            *t = lucerna_core::Timing {
                                audio: t.audio.take(),
                                timecode: None,
                                ..Default::default()
                            }
                        });
                    });
                },
            ));
        }
        Some(second)
    }

    /// Which sound the slides go with.
    fn timing_sound(&self, item: &Item, changes: bool, cx: &mut Context<Self>) -> Div {
        let id = item.id;
        let own = item.timing.as_ref().and_then(|t| t.audio.clone());
        let by_slide = item.slides.first().and_then(|s| s.cue.audio.clone());
        let (label, tip) = match (&own, by_slide) {
            (Some(path), _) => (media_name(path), path.clone()),
            (None, Some(path)) => (
                media_name(&path),
                t("The sound that the first slide plays").to_string(),
            ),
            (None, None) => (
                t("Choose a recording\u{2026}").into(),
                t("The sound to play along. Without one, the slides go with the video behind them, \
                 or with the time since the first slide.")
                    .to_string(),
            ),
        };
        let choose = push_button("timing-sound", Some("music"), label, false)
            .max_w(px(280.0))
            .tooltip(move |_, cx| tooltip_view(tip.clone(), cx))
            .when(changes, |b| {
                b.on_click(cx.listener(move |this, _, _, cx| {
                    this.choose_file(t("Play with the slides"), cx, move |this, path, cx| {
                        this.set_timing_sound(id, path, cx)
                    })
                }))
            });
        let remove = (own.is_some() && changes).then(|| {
            icon_button(
                "timing-no-sound",
                "x",
                t("Take the sound away"),
                false,
                true,
            )
            .size(px(28.0))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.document
                    .update(cx, |d, cx| d.change_timing(id, cx, |t| t.audio = None));
            }))
        });
        row().gap_1().child(choose).children(remove)
    }

    /// Whether the item goes by the timecode, and where it begins.
    fn timing_code(&self, item: &Item, changes: bool, cx: &mut Context<Self>) -> Div {
        let (id, slides) = (item.id, item.slides.len());
        let from = item.timing.as_ref().and_then(|t| t.timecode);
        let on = from.is_some();
        let clock = self.timecode.read(cx);
        let rate = clock.setting(cx).rate;
        // Where the code is, or an hour, as most begin there.
        let usual = clock.shown().map_or(3_600_000, |(code, _)| code.ms());
        row()
            .child(
                switch("timing-code", t("Follow the timecode"), on).when(changes, |s| {
                    s.on_click(cx.listener(move |this, _, _, cx| {
                        let from = (!on).then_some(usual);
                        this.document.update(cx, |d, cx| {
                            d.change_timing(id, cx, |t| t.begin_at(from, slides));
                        });
                    }))
                }),
            )
            .children(from.map(|ms| {
                let shown = Timecode::at(ms, rate).to_string();
                let from = if changes {
                    self.boxed_field(Field::ItemTimecode(id.0), &shown, t("Timecode"), cx)
                } else {
                    div().id("timing-from").child(shown)
                };
                row().gap_2().child(detail(t("starting at"))).child(from)
            }))
    }

    /// A typed timecode, or a word about how to type one.
    pub(crate) fn read_timecode(&self, text: &str, cx: &mut Context<Self>) -> Option<u32> {
        if text.trim().is_empty() {
            return None;
        }
        let read = parse_timecode(text, self.timecode.read(cx).setting(cx).rate);
        if read.is_none() {
            self.document.update(cx, |d, cx| {
                let how = t("Type a timecode like 01:00:12:15: hours, minutes, seconds and frames");
                d.tell(how.into(), cx)
            });
        }
        read
    }

    /// The timecode an item begins at was typed. Its slides move along.
    pub(crate) fn item_timecode_typed(&mut self, id: u64, text: &str, cx: &mut Context<Self>) {
        if let Some(ms) = self.read_timecode(text, cx) {
            self.document.update(cx, |d, cx| {
                d.change_timing(ItemId(id), cx, |t| t.timecode = Some(ms));
            });
        }
    }

    /// The timecode an item begins at, while that is its clock.
    fn code_base(&self, item: &Item, cx: &Context<Self>) -> Option<u32> {
        let by_code = self.timing.read(cx).by_timecode(item, cx);
        let from = item.timing.as_ref().and_then(|t| t.timecode);
        from.filter(|_| by_code)
    }

    fn set_timing_sound(&mut self, id: ItemId, path: String, cx: &mut Context<Self>) {
        self.document.update(cx, |d, cx| {
            if crate::music::is_audio(&path) {
                d.change_timing(id, cx, |t| t.audio = Some(path));
            } else {
                d.tell(t("That isn\u{2019}t a sound file").into(), cx);
            }
        });
    }

    /// Takes the times that came with the words of a song.
    fn timing_from_lines(&mut self, id: ItemId, cx: &mut Context<Self>) {
        self.document.update(cx, |d, cx| {
            let Some(item) = d.presentation().items.iter().find(|i| i.id == id) else {
                return;
            };
            let slides = item.slides.len();
            let song = item.song.as_ref();
            let lines = song.map_or(Vec::new(), |s| line_times(&s.lyricsfile));
            match from_lines(&item.first_lines(), &lines) {
                Some(marks) => d.change_timing(id, cx, |t| {
                    t.marks = marks;
                    t.slides = slides;
                }),
                None => d.tell(
                    t("The words were changed too much to find their times").into(),
                    cx,
                ),
            }
        });
    }

    /// When slide `slide` of `item` comes on, to click and type.
    pub(crate) fn slide_times(
        &self,
        item: &Item,
        slide: usize,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.timing_open(item, cx) {
            return None;
        }
        let recorded: Option<Vec<Mark>> = self.timing.read(cx).recorded(item.id).map(<[_]>::to_vec);
        let fixed = recorded.is_some() || !self.may(Right::Slides, cx);
        let marks = recorded.unwrap_or_else(|| {
            let own = item.timing.as_ref().map(|t| t.marks.clone());
            own.unwrap_or_default()
        });
        let from = self
            .code_base(item, cx)
            .filter(|_| self.timing.read(cx).recorded(item.id).is_none());
        let rate = self.timecode.read(cx).setting(cx).rate;
        let mut times = div()
            .id(ElementId::Name(format!("times-{slide}").into()))
            .flex()
            .flex_none()
            .gap_2()
            .text_color(theme::warm_gold())
            .on_click(|_, _, cx| cx.stop_propagation());
        let mut any = false;
        for (n, mark) in marks.iter().enumerate().filter(|(_, m)| m.slide == slide) {
            any = true;
            let shown = match from {
                Some(from) => Timecode::at(from + mark.at_ms, rate).to_string(),
                None => format_place(mark.at_ms),
            };
            times = times.child(if fixed {
                div().child(shown).into_any_element()
            } else {
                self.time_field(Field::SlideTime(item.id.0, n), &shown, cx)
            });
        }
        if !any && !fixed && !marks.is_empty() {
            // A slide that was never shown while recording.
            let add = self.time_field(Field::SlideTimeNew(item.id.0, slide), "", cx);
            times = times.child(add);
            any = true;
        }
        any.then(|| times.into_any_element())
    }

    /// A time to click and type, without moving what is around it.
    fn time_field(&self, field: Field, shown: &str, cx: &mut Context<Self>) -> AnyElement {
        let typing = self.ui.field.as_ref() == Some(&field);
        div()
            .flex()
            .when(typing, |d| d.w(px(84.0)).h(px(18.0)).items_center())
            .child(self.field(field, shown, t("No time"), cx))
            .into_any_element()
    }

    /// A typed time: of mark `n`, or of a slide that had none.
    pub(crate) fn slide_time_typed(
        &mut self,
        id: u64,
        mark: Result<usize, usize>,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let setting = self.timecode.read(cx).setting(cx);
        let (by_code, rate) = (setting.on, setting.rate);
        self.document.update(cx, |d, cx| {
            let from = d.presentation().items.iter().find(|i| i.id.0 == id);
            let from = from.and_then(|i| i.timing.as_ref()?.timecode);
            // A whole timecode, or a time since the item began.
            let code = from.filter(|_| by_code).zip(parse_timecode(text, rate));
            let at_ms = match code {
                Some((from, code)) => code.checked_sub(from),
                None => parse_place(text),
            };
            let Some(at_ms) = at_ms else {
                let how = if code.is_some() {
                    t("That is before the item begins")
                } else {
                    t("Type a time like 1:02.5")
                };
                return d.tell(how.into(), cx);
            };
            d.change_timing(ItemId(id), cx, |t| match mark {
                Ok(n) => t.set_mark(n, at_ms),
                Err(slide) => t.set(slide, at_ms),
            });
        });
    }
}

fn row() -> Div {
    div().flex().flex_wrap().items_center().gap_3()
}
