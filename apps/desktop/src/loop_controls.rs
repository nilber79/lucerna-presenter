//! Controls for the media loop: start one from a media folder, see that
//! it runs (and whether it shuffles) at a glance, skip and stop. Shown in
//! the Present screen's footer and above the Media screen's grid.

use std::path::PathBuf;

use gpui::{Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px};

use crate::{operator::OperatorWindow, present::tooltip_view, theme};

/// The shortest and longest an image can stay up, in seconds.
const IMAGE_SECONDS: (u32, u32) = (1, 600);

impl OperatorWindow {
    /// The loop controls. `here` is the folder on screen, if any: then
    /// the start button loops it; otherwise it lists the media folders.
    pub(crate) fn loop_controls(&self, here: Option<PathBuf>, cx: &mut Context<Self>) -> Div {
        let status = self.media.read(cx).loop_status();
        let settings = self.settings.read(cx).get().clone();
        let mut row = div().flex().items_center().gap_2().text_size(px(12.0));

        let mut pill = None;
        match status {
            Some(status) => {
                let shown = format!(
                    "Looping {} \u{00b7} {} of {} \u{00b7} {}",
                    status.folder, status.position, status.count, status.file
                );
                row = row
                    .child(
                        button("loop-stop", "\u{25a0} Stop loop".to_string(), false)
                            .tooltip(|_, cx| {
                                tooltip_view(
                                    "Stop the loop and clear the background layer".into(),
                                    cx,
                                )
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.media.update(cx, |m, cx| m.stop_loop(cx));
                            })),
                    )
                    .child(
                        button("loop-skip", "Next \u{23ed}".to_string(), false)
                            .tooltip(|_, cx| {
                                tooltip_view("Go to the loop's next file now".into(), cx)
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.media.update(cx, |m, cx| m.skip_loop(cx));
                            })),
                    );
                pill = Some(
                    div()
                        .id("loop-state")
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py(px(3.0))
                        .rounded_md()
                        .bg(theme::warm_gold())
                        .text_color(theme::ink())
                        .font_weight(FontWeight::SEMIBOLD)
                        .tooltip(|_, cx| {
                            tooltip_view(
                                "A media loop is on the background layer. Slides you show \
                                 go over it; a slide with its own background, Clear \
                                 Background or Stop ends it."
                                    .into(),
                                cx,
                            )
                        })
                        .child("\u{21bb}")
                        .child(div().truncate().max_w(px(320.0)).child(shown)),
                );
            }
            None => {
                let label = match &here {
                    Some(folder) => format!("\u{25b6} Loop {}", folder_name(folder)),
                    None => "\u{25b6} Loop a folder \u{25be}".to_string(),
                };
                let here_click = here.clone();
                let mut start = div().relative().child(
                    button("loop-start", label, false)
                        .tooltip(|_, cx| {
                            tooltip_view(
                                "Play every video and image in a media folder, one \
                                     after another, on the background layer: for before \
                                     the service or a lobby screen."
                                    .into(),
                                cx,
                            )
                        })
                        .on_click(cx.listener(move |this, _, _, cx| match &here_click {
                            Some(folder) => this.start_loop(folder.clone(), cx),
                            None => {
                                this.loop_menu_open = !this.loop_menu_open;
                                cx.notify();
                            }
                        })),
                );
                if self.loop_menu_open && here.is_none() {
                    start = start.child(
                        gpui::deferred(self.loop_menu(&settings.media_folders, cx))
                            .with_priority(1),
                    );
                }
                row = row.child(start);
            }
        }

        let shuffle = settings.loop_shuffle;
        row = row.child(
            button(
                "loop-shuffle",
                if shuffle {
                    "Shuffle on".to_string()
                } else {
                    "Shuffle off".to_string()
                },
                shuffle,
            )
            .tooltip(move |_, cx| {
                tooltip_view(
                    if shuffle {
                        "The loop plays its folder in a random order. Click to play it in \
                         name order."
                    } else {
                        "The loop plays its folder in name order. Click to shuffle."
                    }
                    .into(),
                    cx,
                )
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.settings
                    .update(cx, |s, cx| s.update(|s| s.loop_shuffle ^= true, cx));
            })),
        );
        let seconds = settings.loop_image_seconds;
        let step = |id: &'static str, arrow: &'static str, by: i32| {
            div()
                .id(id)
                .px_1()
                .text_size(px(8.0))
                .line_height(px(10.0))
                .text_color(theme::mist())
                .cursor_pointer()
                .hover(|d| d.text_color(theme::warm_gold()))
                .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                    // Shift moves five at a time.
                    let by = if e.modifiers().shift { by * 5 } else { by };
                    let next = seconds
                        .saturating_add_signed(by)
                        .clamp(IMAGE_SECONDS.0, IMAGE_SECONDS.1);
                    this.settings
                        .update(cx, |s, cx| s.update(|s| s.loop_image_seconds = next, cx));
                }))
                .child(arrow)
        };
        let (up, down) = (
            step("loop-seconds-up", "\u{25b2}", 1),
            step("loop-seconds-down", "\u{25bc}", -1),
        );
        row = row.child(
            div()
                .id("loop-seconds")
                .flex_none()
                .flex()
                .items_center()
                .gap_1()
                .text_color(theme::mist())
                .tooltip(|_, cx| {
                    tooltip_view(
                        "Seconds each image stays up (Shift+click moves by 5). Videos play to \
                         their end."
                            .into(),
                        cx,
                    )
                })
                .child("Images")
                .child(
                    div()
                        .flex()
                        .items_center()
                        .pl_2()
                        .rounded_md()
                        .border_1()
                        .border_color(theme::line_strong())
                        .bg(theme::midnight_navy())
                        .text_color(theme::soft_white())
                        .child(format!("{seconds}"))
                        .child(div().flex().flex_col().child(up).child(down)),
                )
                .child("s"),
        );
        row.children(pill)
    }

    fn start_loop(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        self.loop_menu_open = false;
        let files = self
            .media_library
            .update(cx, |l, _| l.folder_files(&folder));
        let name = folder_name(&folder);
        self.media.update(cx, |m, cx| m.start_loop(name, files, cx));
        cx.notify();
    }

    fn loop_menu(&self, folders: &[PathBuf], cx: &mut Context<Self>) -> Stateful<Div> {
        let mut menu = div()
            .id("loop-menu")
            .absolute()
            .bottom(px(32.0))
            .left_0()
            .w(px(240.0))
            .py_1()
            .rounded_md()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::line_strong())
            .shadow_lg()
            .occlude();
        if folders.is_empty() {
            menu = menu.child(
                div()
                    .px_3()
                    .py_1()
                    .text_color(theme::mist())
                    .child("Add a media folder on the Media screen first."),
            );
        }
        for (index, folder) in folders.iter().enumerate() {
            let picked = folder.clone();
            menu = menu.child(
                div()
                    .id(ElementId::Name(format!("loop-folder-{index}").into()))
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.start_loop(picked.clone(), cx);
                    }))
                    .child(folder_name(folder)),
            );
        }
        menu
    }
}

fn folder_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A small control button; `on` fills it gold, so a state that is on can
/// be seen from across the room.
fn button(id: &'static str, label: String, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px_2()
        .py(px(3.0))
        .rounded_md()
        .border_1()
        .cursor_pointer()
        .when(on, |d| {
            d.bg(theme::warm_gold())
                .border_color(theme::warm_gold())
                .text_color(theme::ink())
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!on, |d| {
            d.border_color(theme::line_strong())
                .bg(theme::raised())
                .text_color(theme::soft_white())
                .hover(|s| s.border_color(theme::mist()))
        })
        .child(label)
}
