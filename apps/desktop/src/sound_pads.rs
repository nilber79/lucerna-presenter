//! The Sounds tab in Present: buttons that each play a short sound, over
//! whatever else plays. They are on the Music strip of the mixer.

use crate::language::{t, tf};
use std::path::PathBuf;

use gpui::{
    Context, Div, ElementId, ExternalPaths, MouseButton, SharedString, Stateful, div, prelude::*,
    px, relative,
};
use lucerna_storage::settings::{Right, SoundPad};

use crate::{
    background_bar::clock,
    icons::icon,
    music::{is_audio, song_name},
    operator::OperatorWindow,
    present::tooltip_view,
    theme,
    ui::{Field, context_line, context_row, detail, push_button},
};

/// The frame of a sound button, marked while it plays.
pub(crate) fn pad_frame(id: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .relative()
        .flex_1()
        .min_w(px(130.0))
        .max_w(px(220.0))
        .h(px(46.0))
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .overflow_hidden()
        .rounded_md()
        .border_1()
        .border_color(if on {
            theme::warm_gold()
        } else {
            theme::line_strong()
        })
        .bg(theme::raised())
        .text_size(px(13.0))
        .cursor_pointer()
        .hover(|s| s.border_color(theme::mist()))
}

/// The picture of a sound button: what a click does.
pub(crate) fn pad_icon(on: bool) -> impl IntoElement {
    icon(
        if on { "square" } else { "play" },
        16.0,
        if on {
            theme::warm_gold()
        } else {
            theme::mist()
        },
    )
}

/// A sound button being dragged to a new place.
#[derive(Clone)]
struct PadDrag(usize, String);

impl OperatorWindow {
    /// The Sounds tab.
    pub(crate) fn sound_pads(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get();
        let (pads, metronome) = (settings.sound_pads.clone(), settings.metronome.on);
        let mut grid = div().flex().flex_wrap().gap_2().pt_1();
        for (index, pad) in pads.iter().enumerate() {
            grid = grid.child(self.sound_pad(index, pad, cx));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .on_drop(cx.listener(|this, dropped: &ExternalPaths, _, cx| {
                this.add_sounds(dropped.paths().to_vec(), cx);
            }))
            // Beside the scroll bar.
            .pr_1()
            .children(metronome.then(|| self.metronome_pad(cx).mt_1()))
            .children(self.metronome_settings(cx))
            .child(grid)
            .children(pads.is_empty().then(|| {
                detail(t(
                    "Buttons for short sounds: applause, a bell, a buzzer. Add sound files or \
                     drag them here.",
                ))
            }))
            .children(self.may(Right::Setup, cx).then(|| {
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        push_button("add-sounds", Some("plus"), t("Add sounds"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_sounds(cx))),
                    )
                    .children((!metronome).then(|| {
                        push_button(
                            "add-metronome",
                            Some("metronome"),
                            t("Add metronome"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.turn_metronome(true, cx)))
                    }))
            }))
    }

    fn sound_pad(&self, index: usize, pad: &SoundPad, cx: &mut Context<Self>) -> impl IntoElement {
        let id = pad.id;
        let place = self.music.read(cx).pad_place(id);
        let on = place.is_some();
        let missing = !pad.path.exists();
        let naming = self.ui.field == Some(Field::SoundName(id));
        let (at, length) = place.unwrap_or_default();
        let gone = if length.is_zero() {
            0.0
        } else {
            (at.as_secs_f32() / length.as_secs_f32()).clamp(0.0, 1.0)
        };
        let tip = match (missing, on) {
            (true, _) => tf("The file is missing: {}", &[&pad.path.display()]),
            (_, true) => tf("Click to stop {}", &[&pad.name]),
            _ => tf("Click to play {}. Right-click for more.", &[&pad.name]),
        };
        let (path, name) = (pad.path.to_string_lossy().into_owned(), pad.name.clone());
        let drag = PadDrag(index, pad.name.clone());
        let label = if naming {
            div().flex_1().min_w_0().child(self.field(
                Field::SoundName(id),
                &pad.name,
                t("Name"),
                cx,
            ))
        } else {
            div().flex_1().min_w_0().truncate().child(pad.name.clone())
        };
        pad_frame(format!("pad-{id}"), on)
            .when(missing, |d| d.text_color(theme::slate()))
            .tooltip(move |_, cx| tooltip_view(tip.clone(), cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.ui.field != Some(Field::SoundName(id)) {
                    this.music.update(cx, |m, cx| m.toggle_pad(id, &path, cx));
                    if let Some(error) = this.music.read(cx).last_error().map(str::to_string) {
                        this.document.update(cx, |d, cx| d.tell(error, cx));
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.sound_menu_at(index, id, &name, e.position, cx)
                }),
            )
            .on_drag(drag, |drag, _, _, cx| {
                cx.new(|_| crate::run_list::Ghost(drag.1.clone()))
            })
            .drag_over::<PadDrag>(|s, _, _, _| s.border_color(theme::preview_blue()))
            .on_drop(cx.listener(move |this, drag: &PadDrag, _, cx| {
                this.move_sound(drag.0, index, cx);
            }))
            // How far along it is.
            .children(on.then(|| {
                div()
                    .absolute()
                    .left_0()
                    .bottom_0()
                    .h(px(3.0))
                    .w(relative(gone))
                    .bg(theme::warm_gold())
            }))
            .child(pad_icon(on))
            .child(label)
            .children((on && !length.is_zero()).then(|| detail(clock(length.saturating_sub(at)))))
    }

    fn sound_menu_at(
        &mut self,
        index: usize,
        id: u32,
        name: &str,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.may_set_up(cx) {
            return;
        }
        let title = name.to_string();
        let name = name.to_string();
        let rows = vec![
            context_row("text-cursor-input", t("Rename"), move |this, window, cx| {
                this.edit_field(Field::SoundName(id), &name, window, cx)
            }),
            context_row("arrow-up", t("Move forward"), move |this, _, cx| {
                this.move_sound(index, index.saturating_sub(1), cx)
            }),
            context_row("arrow-down", t("Move back"), move |this, _, cx| {
                this.move_sound(index, index + 1, cx)
            }),
            context_line(),
            context_row("trash-2", t("Remove the button"), move |this, _, cx| {
                this.music.update(cx, |m, cx| m.stop_pad(id, cx));
                this.settings.update(cx, |s, cx| {
                    s.update(|s| s.sound_pads.retain(|p| p.id != id), cx)
                });
            }),
        ];
        self.open_context(at, title, rows, cx);
    }

    fn move_sound(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if !self.may_set_up(cx) {
            return;
        }
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if from < s.sound_pads.len() && to < s.sound_pads.len() {
                        let pad = s.sound_pads.remove(from);
                        s.sound_pads.insert(to, pad);
                    }
                },
                cx,
            )
        });
    }

    pub(crate) fn rename_sound(&mut self, id: u32, name: String, cx: &mut Context<Self>) {
        if name.is_empty() {
            return;
        }
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(pad) = s.sound_pads.iter_mut().find(|p| p.id == id) {
                        pad.name = name;
                    }
                },
                cx,
            )
        });
    }

    fn choose_sounds(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("Add sounds").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await {
                let _ = this.update(cx, |this, cx| this.add_sounds(paths, cx));
            }
        })
        .detach();
    }

    fn add_sounds(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if !self.may_set_up(cx) {
            return;
        }
        let (sounds, others): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|p| is_audio(&p.to_string_lossy()));
        if !others.is_empty() {
            self.document.update(cx, |d, cx| {
                d.tell(t("Only sound files can be sound buttons").into(), cx)
            });
        }
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    for path in sounds {
                        let id = s.sound_pads.iter().map(|p| p.id).max().unwrap_or(0) + 1;
                        s.sound_pads.push(SoundPad {
                            id,
                            name: song_name(&path.to_string_lossy()),
                            path,
                        });
                    }
                },
                cx,
            )
        });
    }
}
