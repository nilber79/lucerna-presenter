//! Slices and blending, in Outputs: one picture across several projectors,
//! or cut up for the panels of an LED wall. The output and its slices are
//! picked at the left, moved in the middle, and set in numbers at the right.

use crate::language::{t, tf};
use gpui::{
    Context, Div, ElementId, FontWeight, MouseButton, Pixels, Point, Stateful, div, prelude::*, px,
    size,
};
use lucerna_storage::settings::SliceSetting;

use crate::{
    icons::icon,
    library_lists::listing,
    library_screen::{Section, labeled, page, pick_side, side},
    operator::{OperatorWindow, Screen},
    outputs::{DisplayInfo, OutputId, OutputInfo, Status},
    present::info,
    slices::{self, keep_inside},
    theme,
    ui::{Field, choice, detail, heading, icon_button, push_button, switch},
};

/// How wide the settings at the right are.
const SETTINGS: f32 = 330.0;

/// What is picked and dragged on the page.
#[derive(Default)]
pub(crate) struct Slicing {
    output: Option<OutputId>,
    slice: usize,
    drag: Option<Drag>,
}

/// A slice being dragged, in the picture or on its display.
struct Drag {
    on_display: bool,
    mouse: Point<Pixels>,
    /// Where it was, in pixels.
    start: (f32, f32),
    /// How large a pixel is drawn.
    scale: f32,
}

/// The colors of the slices, by their place in the list.
fn tint(index: usize) -> gpui::Hsla {
    let hue = [0.58, 0.11, 0.42, 0.93, 0.76, 0.02][index % 6];
    gpui::hsla(hue, 0.75, 0.62, 1.0)
}

impl OperatorWindow {
    /// Takes the test grid away once its page isn't open anymore.
    pub(crate) fn keep_grid(&mut self, cx: &mut Context<Self>) {
        let Some(on) = self.outputs.read(cx).grid() else {
            return;
        };
        let here = self.screen == Screen::Outputs && self.ui.section == Section::Slices;
        if !here || self.ui.slicing.output != Some(on) {
            self.outputs.update(cx, |o, cx| o.set_grid(None, cx));
        }
    }

    /// Opens the page at an output.
    pub(crate) fn open_slices(&mut self, id: OutputId, cx: &mut Context<Self>) {
        self.pick_slice(id, 0, cx);
        self.go_to(Section::Slices, cx);
    }

    fn pick_slice(&mut self, output: OutputId, slice: usize, cx: &mut Context<Self>) {
        self.ui.slicing = Slicing {
            output: Some(output),
            slice,
            drag: None,
        };
        cx.notify();
    }

    /// Changes the slices of an output, inside its picture.
    fn change_slices(
        &mut self,
        id: OutputId,
        change: impl FnOnce(&mut Vec<SliceSetting>, (u32, u32)),
        cx: &mut Context<Self>,
    ) {
        self.change_outputs(cx, |o, cx| {
            let Some(output) = o.list().into_iter().find(|o| o.id == id) else {
                return;
            };
            let picture = o.picture(&output);
            let change = |list: &mut Vec<SliceSetting>, _: &mut _| {
                change(list, picture);
                for slice in list {
                    keep_inside(slice, picture);
                }
            };
            o.change_slices(id, true, change, cx);
        });
    }

    /// Changes one slice.
    fn change_slice(
        &mut self,
        id: OutputId,
        index: usize,
        change: impl FnOnce(&mut SliceSetting),
        cx: &mut Context<Self>,
    ) {
        let change = |list: &mut Vec<SliceSetting>, _| {
            if let Some(slice) = list.get_mut(index) {
                change(slice);
            }
        };
        self.change_slices(id, change, cx);
    }

    /// Gives an output new slices and a picture of the size they need.
    fn set_slices(
        &mut self,
        id: OutputId,
        picture: (u32, u32),
        list: Vec<SliceSetting>,
        cx: &mut Context<Self>,
    ) {
        self.change_outputs(cx, |o, cx| {
            o.set_resolution(id, Some(picture), cx);
            o.change_slices(id, true, |old, _| *old = list, cx);
        });
        self.pick_slice(id, 0, cx);
    }

    pub(crate) fn slices_section(&mut self, cx: &mut Context<Self>) -> Div {
        let outputs = self.outputs.read(cx).list();
        let picked = outputs
            .iter()
            .find(|o| Some(o.id) == self.ui.slicing.output)
            .or_else(|| outputs.iter().find(|o| !o.slices.is_empty()))
            .or(outputs.first())
            .cloned();
        self.ui.slicing.output = picked.as_ref().map(|o| o.id);
        let Some(output) = picked else {
            return div().size_full().p_6().child(detail(t(
                "No outputs yet. Add one on the Outputs page first, then come back here.",
            )));
        };
        let last = output.slices.len().saturating_sub(1);
        self.ui.slicing.slice = self.ui.slicing.slice.min(last);
        let body = if output.slices.is_empty() {
            self.slices_start(&output, cx)
        } else {
            self.slices_pictures(&output, cx)
        };
        div()
            .size_full()
            .flex()
            .child(self.slices_list(&outputs, &output, cx))
            .child(div().flex_1().min_w_0().h_full().child(body))
            .children((!output.slices.is_empty()).then(|| self.slice_settings(&output, cx)))
    }

    /// The outputs, with the slices of the picked one.
    fn slices_list(
        &self,
        outputs: &[OutputInfo],
        picked: &OutputInfo,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row = |id: String, on: bool| {
            div()
                .id(ElementId::Name(id.into()))
                .mx_2()
                .px_3()
                .py_2()
                .flex()
                .items_center()
                .gap_3()
                .rounded_md()
                .cursor_pointer()
                .when(on, |d| d.bg(theme::selected()))
                .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
        };
        let mut list = div().flex().flex_col().gap_1();
        for output in outputs {
            let (id, here) = (output.id, output.id == picked.id);
            let count = match output.slices.len() {
                0 => t("Whole").to_string(),
                1 => t("1 slice").to_string(),
                n => tf("{n} slices", &[&n]),
            };
            list = list.child(
                row(format!("slices-of-{id}"), here && output.slices.is_empty())
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_slice(id, 0, cx)))
                    .child(icon("monitor", 16.0, theme::mist()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(output.name.clone()),
                    )
                    .child(detail(count)),
            );
            if !here || output.slices.is_empty() {
                continue;
            }
            for (index, slice) in output.slices.iter().enumerate() {
                list = list.child(
                    row(
                        format!("slice-{id}-{index}"),
                        self.ui.slicing.slice == index,
                    )
                    .pl(px(34.0))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_slice(id, index, cx)))
                    .child(div().size(px(10.0)).rounded_sm().bg(tint(index)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(slice.name.clone()),
                    ),
                );
            }
            list = list.child(
                row(format!("slice-add-{id}"), false)
                    .pl(px(32.0))
                    .text_color(theme::mist())
                    .on_click(cx.listener(move |this, _, _, cx| this.add_slice(id, cx)))
                    .child(icon("plus", 14.0, theme::mist()))
                    .child(t("Add a slice")),
            );
        }
        pick_side("slices")
            .child(
                page(
                    t("Slices"),
                    t("A slice is a part of an output\u{2019}s picture with a place of its own. Use \
                     slices to spread one picture over several projectors, or to send parts of it \
                     to the panels of an LED wall. The preview in Present keeps showing the whole \
                     picture."),
                )
                .px_4(),
            )
            .child(list)
    }

    /// The copy of the picked slice, on the same display.
    fn add_slice(&mut self, id: OutputId, cx: &mut Context<Self>) {
        let from = self.ui.slicing.slice;
        let mut at = 0;
        self.change_slices(
            id,
            |list, _| {
                if let Some(mut slice) = list.get(from).or(list.first()).cloned() {
                    slice.name = tf("Slice {}", &[&(list.len() + 1)]);
                    list.push(slice);
                }
                at = list.len().saturating_sub(1);
            },
            cx,
        );
        self.pick_slice(id, at, cx);
    }

    /// What an output without slices can start with.
    fn slices_start(&self, output: &OutputInfo, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = output.id;
        let displays = self.outputs.read(cx).displays().to_vec();
        // From left to right, without the one with Lucerna's own window.
        let mut projectors: Vec<DisplayInfo> =
            displays.iter().filter(|d| !d.primary).cloned().collect();
        projectors.sort_by(|a, b| {
            let left = |d: &DisplayInfo| f32::from(d.bounds.origin.x);
            left(a).total_cmp(&left(b))
        });
        let screens: Vec<(Option<String>, (u32, u32))> = projectors
            .iter()
            .map(|d| (Some(d.key.clone()), d.pixels))
            .collect();
        let own = displays
            .iter()
            .find(|d| output.target.as_ref() == Some(&d.key))
            .map(|d| (d.key.clone(), d.pixels));
        let card = |name: &'static str, about: String| {
            div()
                .w(px(330.0))
                .flex()
                .flex_col()
                .items_start()
                .gap_3()
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(theme::line())
                .bg(theme::deep_navy())
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                .child(detail(about))
        };
        let mut blend = card(
            t("One picture on several projectors"),
            t("They stand side by side and overlap a little. Lucerna fades the edges that overlap, \
             so they look like one.")
                .into(),
        );
        if screens.len() < 2 {
            blend = blend.child(detail(t(
                "Connect two or more projectors besides the display with this window.",
            )));
        }
        for count in 2..=screens.len().min(4) {
            let some = screens[..count].to_vec();
            blend = blend.child(
                push_button(
                    format!("blend-{count}"),
                    None,
                    tf("Use {count} projectors", &[&count]),
                    count == screens.len(),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let overlap = some[0].1.0 / 20 * 3;
                    let (size, list) = slices::side_by_side(&some, overlap);
                    this.set_slices(id, size, list, cx);
                })),
            );
        }
        let mut panels = card(
            t("Parts of the picture on an LED wall"),
            t(
                "Cut the picture into pieces and place each one where the wall\u{2019}s controller \
             expects it.",
            )
            .into(),
        );
        panels = match own {
            None => panels.child(detail(t("Choose a display for this output first."))),
            Some((key, size)) => {
                let mut row = div().flex().gap_2();
                for count in [2u32, 3, 4] {
                    let key = key.clone();
                    row = row.child(
                        push_button(
                            format!("pieces-{count}"),
                            None,
                            tf("{count} pieces", &[&count]),
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let list = slices::pieces(Some(key.clone()), size, count);
                            this.set_slices(id, size, list, cx);
                        })),
                    );
                }
                panels.child(row)
            }
        };
        listing("slices-start")
            .children(self.locked_note(cx))
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(output.name.clone()),
            )
            .child(detail(t(
                "The whole picture is on one display. To spread it out or cut it up, start with \
                 one of these. Everything can be changed afterward.",
            )))
            .child(div().flex().flex_wrap().gap_4().child(blend).child(panels))
    }

    /// The picture with the slices on it, and the displays they are on.
    fn slices_pictures(&self, output: &OutputInfo, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = output.id;
        let outputs = self.outputs.read(cx);
        let picture = outputs.picture(output);
        let grid = outputs.grid() == Some(id);
        let displays = outputs.displays().to_vec();
        let room = (self.outputs_room() - crate::library_screen::PICK_WIDTH - SETTINGS).max(200.0);
        // Both rows of pictures fit in the window at usual sizes.
        let tall = ((f32::from(self.viewport.height) - 330.0) / 2.0).max(130.0);
        let by = (room / picture.0.max(1) as f32).min(tall / picture.1.max(1) as f32);
        let whole = size(px(picture.0 as f32 * by), px(picture.1 as f32 * by));
        let mut canvas = div()
            .relative()
            .flex_none()
            .w(whole.width)
            .h(whole.height)
            .child(self.output_canvas(Some(output), whole, cx));
        for (index, slice) in output.slices.iter().enumerate() {
            let [x, y, w, h] = slice.from.map(|v| v as f32);
            canvas = canvas.child(self.slice_box(id, index, slice, false, [x, y, w, h], by, cx));
        }
        let mut on = div().flex().flex_wrap().items_end().gap_5();
        let used = &output.displays;
        let widest: u32 = displays
            .iter()
            .filter(|d| used.contains(&d.key))
            .map(|d| d.pixels.0)
            .sum();
        let gaps = 20.0 * used.len().saturating_sub(1) as f32;
        for display in displays.iter().filter(|d| used.contains(&d.key)) {
            let (w, h) = display.pixels;
            let by = ((room - gaps) / widest.max(1) as f32).min(tall / h.max(1) as f32);
            let mut screen = div()
                .relative()
                .overflow_hidden()
                .w(px(w as f32 * by))
                .h(px(h as f32 * by))
                .bg(theme::output::output_black())
                .rounded_sm();
            for (index, slice) in output.slices.iter().enumerate() {
                if slice.display.as_ref() != Some(&display.key) {
                    continue;
                }
                let place = [
                    slice.at[0] as f32,
                    slice.at[1] as f32,
                    slice.width as f32,
                    slices::height(slice) as f32,
                ];
                screen = screen.child(self.slice_box(id, index, slice, true, place, by, cx));
            }
            on = on.child(
                div()
                    .w(px((w as f32 * by).max(90.0) + 2.0))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap_1()
                    .child(
                        div()
                            .rounded_sm()
                            .border_1()
                            .border_color(theme::line_strong())
                            .child(screen),
                    )
                    .child(detail(display.name.clone()).max_w_full().truncate())
                    .child(detail(format!("{w} \u{00d7} {h}"))),
            );
        }
        let missing = used
            .iter()
            .filter(|key| !displays.iter().any(|d| &d.key == *key))
            .count();
        let unplaced = output.slices.iter().any(|s| s.display.is_none());
        let head = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(output.name.clone()),
            )
            .child(self.output_switch(output, cx))
            .child(div().flex_1())
            .child(
                switch("slices-grid", t("Test grid"), grid).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.change_outputs(cx, |o, cx| o.set_grid((!grid).then_some(id), cx))
                    },
                )),
            )
            .child(info(
                "slices-grid-info",
                t(
                    "Shows a grid with the name of each slice in place of the picture, to line the \
                 projectors up: where they overlap, the lines have to lie on top of each other. \
                 It goes away when you leave this page.",
                ),
            ))
            .child(self.sure_button(
                "slices-none",
                ("trash-2", t("Remove all slices"), t("Remove?")),
                cx,
                move |this, cx| {
                    this.change_outputs(cx, |o, cx| {
                        o.change_slices(id, true, |list, _| list.clear(), cx);
                        o.set_resolution(id, None, cx);
                    })
                },
            ));
        listing("slices-pictures")
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, _, cx| {
                if e.dragging() {
                    this.drag_slice(e.position, cx);
                } else {
                    this.drop_slice(cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.drop_slice(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.drop_slice(cx)),
            )
            .children(self.locked_note(cx))
            .child(head)
            .child(heading(tf("The picture, {} \u{00d7} {}", &[&picture.0, &picture.1])).pt_1())
            .child(canvas)
            .child(heading(t("On the displays")).pt_3())
            .child(on)
            .children((missing > 0).then(|| {
                detail(match missing {
                    1 => t("One of its displays isn\u{2019}t connected.").to_string(),
                    n => tf("{n} of its displays aren\u{2019}t connected.", &[&n]),
                })
                .text_color(theme::soft_gold())
            }))
            .children(unplaced.then(|| {
                detail(t("A slice has no display yet. Pick one at the right."))
                    .text_color(theme::soft_gold())
            }))
            .children((grid && output.status == Status::Off).then(|| {
                detail(t("The output is off. Turn it on to see the grid."))
                    .text_color(theme::soft_gold())
            }))
    }

    /// A slice in the picture or on its display. A drag moves it.
    #[allow(clippy::too_many_arguments)]
    fn slice_box(
        &self,
        id: OutputId,
        index: usize,
        slice: &SliceSetting,
        on_display: bool,
        [x, y, w, h]: [f32; 4],
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let on = self.ui.slicing.slice == index;
        let color = tint(index);
        div()
            .id(ElementId::Name(
                format!("slice-box-{on_display}-{index}").into(),
            ))
            .absolute()
            .left(px(x * scale))
            .top(px(y * scale))
            .w(px(w * scale))
            .h(px(h * scale))
            .border(px(if on { 3.0 } else { 1.0 }))
            .border_color(color)
            .bg(color.opacity(match (on_display, on) {
                (true, true) => 0.45,
                (true, false) => 0.25,
                (false, true) => 0.15,
                (false, false) => 0.0,
            }))
            .overflow_hidden()
            .cursor_move()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.finish_typing(cx);
                    this.pick_slice(id, index, cx);
                    if !this.outputs_locked(cx) {
                        this.ui.slicing.drag = Some(Drag {
                            on_display,
                            mouse: e.position,
                            start: (x, y),
                            scale,
                        });
                    }
                }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(6.0))
                    // One under the other where slices share a corner.
                    .top(px(if on_display {
                        4.0
                    } else {
                        4.0 + 20.0 * (index % 4) as f32
                    }))
                    .px_1()
                    .rounded_sm()
                    .bg(theme::output::output_black().opacity(0.75))
                    .text_color(color)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(slice.name.clone()),
            )
    }

    fn drag_slice(&mut self, mouse: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.ui.slicing.drag else {
            return;
        };
        let (Some(id), index) = (self.ui.slicing.output, self.ui.slicing.slice) else {
            return;
        };
        let outputs = self.outputs.read(cx);
        let Some(output) = outputs.list().into_iter().find(|o| o.id == id) else {
            return;
        };
        let Some(slice) = output.slices.get(index) else {
            return;
        };
        let by = mouse - drag.mouse;
        let x = drag.start.0 + f32::from(by.x) / drag.scale;
        let y = drag.start.1 + f32::from(by.y) / drag.scale;
        let others = output.slices.iter().enumerate();
        let others = others.filter(|(i, _)| *i != index).map(|(_, s)| s);
        let picture = outputs.picture(&output);
        let on_display = drag.on_display;
        let (mut across, mut down) = (vec![0.0], vec![0.0]);
        let length;
        if on_display {
            let display = outputs
                .displays()
                .iter()
                .find(|d| Some(&d.key) == slice.display.as_ref());
            if let Some(d) = display {
                across.push(d.pixels.0 as f32);
                down.push(d.pixels.1 as f32);
            }
            for s in others.filter(|s| s.display == slice.display) {
                across.extend([s.at[0], s.at[0] + s.width as i32].map(|v| v as f32));
                down.extend([s.at[1], s.at[1] + slices::height(s) as i32].map(|v| v as f32));
            }
            length = (slice.width as f32, slices::height(slice) as f32);
        } else {
            across.push(picture.0 as f32);
            down.push(picture.1 as f32);
            for s in others {
                let [x, y, w, h] = s.from;
                across.extend([x, x + w].map(|v| v as f32));
                down.extend([y, y + h].map(|v| v as f32));
            }
            length = (slice.from[2] as f32, slice.from[3] as f32);
        }
        let x = slices::snapped(x, length.0, &across, drag.scale).round();
        let y = slices::snapped(y, length.1, &down, drag.scale).round();
        let change = move |list: &mut Vec<SliceSetting>, _: &mut _| {
            if let Some(slice) = list.get_mut(index) {
                if on_display {
                    slice.at = [x as i32, y as i32];
                } else {
                    slice.from[0] = x.max(0.0) as u32;
                    slice.from[1] = y.max(0.0) as u32;
                    keep_inside(slice, picture);
                }
            }
        };
        self.outputs
            .update(cx, |o, cx| o.change_slices(id, false, change, cx));
    }

    fn drop_slice(&mut self, cx: &mut Context<Self>) {
        if self.ui.slicing.drag.take().is_some()
            && let Some(id) = self.ui.slicing.output
        {
            self.outputs
                .update(cx, |o, cx| o.change_slices(id, true, |_, _| {}, cx));
        }
    }

    /// The picked slice in numbers, and what counts for all of them.
    fn slice_settings(&self, output: &OutputInfo, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, index) = (output.id, self.ui.slicing.slice);
        let picture = self.outputs.read(cx).picture(output);
        let displays = self.outputs.read(cx).displays().to_vec();
        let mut col = side("slice-settings", SETTINGS);
        let Some(slice) = output.slices.get(index) else {
            return col;
        };
        let display = displays
            .iter()
            .find(|d| Some(&d.key) == slice.display.as_ref());
        let choices = displays
            .iter()
            .map(|d| {
                let key = d.key.clone();
                choice(
                    format!("{} ({})", d.name, d.number),
                    move |this: &mut Self, _, cx| {
                        let key = Some(key.clone());
                        this.change_slice(id, index, |s| s.display = key, cx);
                    },
                )
            })
            .collect();
        let shown = match (display, &slice.display) {
            (Some(d), _) => d.name.clone(),
            (None, Some(_)) => t("Not connected").into(),
            (None, None) => t("Choose a display").into(),
        };
        let number =
            |name: &str, value: i64, cx: &mut Context<Self>, set: fn(&mut SliceSetting, f32)| {
                self.stepper(
                    format!("slice-{name}"),
                    (value as f32, 1.0),
                    value.to_string(),
                    cx,
                    move |this, value, cx| {
                        this.change_slice(id, index, |s| set(s, value.round()), cx);
                    },
                )
            };
        let [x, y, w, h] = slice.from.map(i64::from);
        col = col
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().size(px(12.0)).rounded_sm().bg(tint(index)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.field(
                                Field::SliceName(id, index),
                                &slice.name,
                                t("Name"),
                                cx,
                            )),
                    )
                    .child(self.delete_button(
                        format!("slice-remove-{index}"),
                        t("Remove this slice"),
                        cx,
                        move |this, cx| {
                            let change = |list: &mut Vec<SliceSetting>, _| {
                                if index < list.len() {
                                    list.remove(index);
                                }
                            };
                            this.change_slices(id, change, cx)
                        },
                    )),
            )
            .child(heading(t("Part of the picture")))
            .child(labeled(
                t("Left"),
                number("left", x, cx, |s, v| s.from[0] = v.max(0.0) as u32),
            ))
            .child(labeled(
                t("Top"),
                number("top", y, cx, |s, v| s.from[1] = v.max(0.0) as u32),
            ))
            .child(labeled(
                t("Width"),
                number("width", w, cx, |s, v| s.from[2] = v.max(0.0) as u32),
            ))
            .child(labeled(
                t("Height"),
                number("height", h, cx, |s, v| s.from[3] = v.max(0.0) as u32),
            ))
            .child(heading(t("Where it is shown")).pt_2())
            .child(labeled(
                t("Display"),
                self.dropdown("slice-display", shown, 170.0, choices, cx),
            ))
            .child(labeled(
                t("Left"),
                number("at-left", slice.at[0].into(), cx, |s, v| s.at[0] = v as i32),
            ))
            .child(labeled(
                t("Top"),
                number("at-top", slice.at[1].into(), cx, |s, v| s.at[1] = v as i32),
            ))
            .child(labeled(
                t("Width"),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(number("at-width", slice.width.into(), cx, |s, v| {
                        s.width = v.max(0.0) as u32
                    }))
                    .children(display.map(|d| {
                        let (across, down) = d.pixels;
                        icon_button("slice-fill", "maximize", t("Fill the display"), false, true)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_slice(id, index, |s| fit(s, (across, down)), cx);
                            }))
                    })),
            ))
            .child(labeled(t("Height"), slices::height(slice).to_string()));
        col.child(self.all_slices(output, picture, cx))
    }

    /// The settings of all slices of an output together.
    fn all_slices(&self, output: &OutputInfo, picture: (u32, u32), cx: &mut Context<Self>) -> Div {
        let id = output.id;
        let blend = &output.blend;
        let on = blend.on;
        let mut col = div()
            .flex()
            .flex_col()
            .gap_4()
            .pt_4()
            .border_t_1()
            .border_color(theme::line_strong())
            .child(heading(t("All slices")));
        if let Some(overlap) = slices::overlap(&output.slices) {
            col = col.child(labeled(
                t("Overlap"),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.stepper(
                        "slices-overlap",
                        (overlap as f32, 2.0),
                        overlap.to_string(),
                        cx,
                        move |this, value, cx| this.set_overlap(id, value.max(0.0) as u32, cx),
                    ))
                    .child(info(
                        "slices-overlap-info",
                        t("How many pixels neighbors share. Turn on the test grid and change this \
                         until the lines of both projectors lie on top of each other."),
                    )),
            ));
        }
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    switch("slices-blend", t("Fade where slices overlap"), on).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.change_outputs(cx, |o, cx| {
                                o.change_slices(id, true, |_, blend| blend.on = !on, cx)
                            })
                        },
                    )),
                )
                .child(info(
                    "slices-blend-info",
                    t("Two projectors on the same spot are twice as bright. With this on, each one \
                     fades out toward its edge, so the spot is as bright as the rest. LED walls \
                     don\u{2019}t need it."),
                )),
        );
        if on {
            col = col.child(labeled(
                t("Fade curve"),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.stepper(
                        "slices-curve",
                        (blend.curve as f32 / 10.0, 0.1),
                        format!("{:.1}", blend.curve as f32 / 10.0),
                        cx,
                        move |this, value, cx| {
                            let curve = (value * 10.0).round().clamp(10.0, 30.0) as u32;
                            this.change_outputs(cx, |o, cx| {
                                o.change_slices(id, true, |_, blend| blend.curve = curve, cx)
                            })
                        },
                    ))
                    .child(info(
                        "slices-curve-info",
                        t("The gamma of the projectors, usually 2.2. If the overlap is darker than \
                         the rest, use a higher number, and if it is brighter, a lower one."),
                    )),
            ));
        }
        let size = |name: &'static str, value: u32, wide: bool, cx: &mut Context<Self>| {
            labeled(
                name,
                self.stepper(
                    format!("picture-{wide}"),
                    (value as f32, 2.0),
                    value.to_string(),
                    cx,
                    move |this, value, cx| {
                        let value = value.clamp(64.0, 16_384.0) as u32;
                        let size = if wide {
                            (value, picture.1)
                        } else {
                            (picture.0, value)
                        };
                        this.change_outputs(cx, |o, cx| o.set_resolution(id, Some(size), cx));
                        this.change_slices(id, |_, _| {}, cx);
                    },
                ),
            )
        };
        col.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(heading(t("Size of the picture")))
                .child(info(
                    "slices-size-info",
                    t(
                        "How large the whole picture is, in pixels. Slides fill it, so for a wide \
                     picture use a layout or backgrounds made for that shape.",
                    ),
                )),
        )
        .child(size(t("Width"), picture.0, true, cx))
        .child(size(t("Height"), picture.1, false, cx))
    }

    /// Gives all slices of a row the same overlap. The picture gets as wide
    /// as they are together.
    fn set_overlap(&mut self, id: OutputId, overlap: u32, cx: &mut Context<Self>) {
        self.change_outputs(cx, |o, cx| {
            let Some(output) = o.list().into_iter().find(|o| o.id == id) else {
                return;
            };
            let height = o.picture(&output).1;
            let mut list = output.slices;
            if let Some(width) = slices::set_overlap(&mut list, overlap) {
                o.set_resolution(id, Some((width, height)), cx);
                o.change_slices(id, true, |old, _| *old = list, cx);
            }
        });
    }
}

/// Makes a slice as large as fits on a display of `size`, in its middle.
fn fit(slice: &mut SliceSetting, (w, h): (u32, u32)) {
    let [_, _, fw, fh] = slice.from.map(|v| v.max(1) as f32);
    let by = (w as f32 / fw).min(h as f32 / fh);
    slice.width = (fw * by).round() as u32;
    slice.at = [
        ((w as f32 - fw * by) / 2.0).round() as i32,
        ((h as f32 - fh * by) / 2.0).round() as i32,
    ];
}
