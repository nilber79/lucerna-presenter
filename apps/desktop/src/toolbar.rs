//! The pieces of the designer's ribbon: its buttons, menus and colors. What
//! is on which tab is in `ribbon.rs`.

use crate::language::{t, tf};
use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, SharedString, Stateful, div, prelude::*, px,
};
use lucerna_core::{Color, Element, ElementKind, Rect, Shape, ShapeKind, TextStyle};

use crate::{
    designer::{line, pct, rgb, unit},
    guides::FULL,
    icons::icon,
    operator::OperatorWindow,
    present::tooltip_view,
    scrollbar::Scrolls,
    slide,
    slide_editor::HexTarget,
    theme,
    ui::{Choice, Field, choice, detail, icon_button},
};

/// Height of the toolbar: two rows of tools and the names of the groups.
pub(crate) const RIBBON: f32 = 92.0;

/// Text sizes offered, for a slide 1080 tall.
const SIZES: [u32; 16] = [
    24, 32, 40, 48, 56, 64, 72, 80, 96, 110, 128, 150, 180, 220, 260, 320,
];

/// Colors offered everywhere, from grays to brights, eight in a row.
pub(crate) const COLORS: [(u8, u8, u8); 40] = [
    (0xff, 0xff, 0xff),
    (0xe0, 0xe4, 0xea),
    (0xb4, 0xbc, 0xc8),
    (0x8a, 0x94, 0xa3),
    (0x5e, 0x68, 0x78),
    (0x38, 0x40, 0x4c),
    (0x1a, 0x1f, 0x27),
    (0x00, 0x00, 0x00),
    (0xff, 0x5a, 0x5a),
    (0xff, 0x9f, 0x43),
    (0xff, 0xd6, 0x4a),
    (0x6d, 0xd4, 0x7e),
    (0x4e, 0xcd, 0xc4),
    (0x5a, 0xa9, 0xff),
    (0x9b, 0x8c, 0xff),
    (0xf2, 0x7e, 0xc4),
    (0xd6, 0x30, 0x31),
    (0xf5, 0xa6, 0x23),
    (0xe1, 0xb1, 0x2c),
    (0x2e, 0x8b, 0x57),
    (0x15, 0x8f, 0x8a),
    (0x1f, 0x5f, 0xa8),
    (0x5b, 0x4b, 0xc4),
    (0xb8, 0x3b, 0x8a),
    (0x8b, 0x1e, 0x2d),
    (0x9c, 0x52, 0x10),
    (0x7a, 0x62, 0x12),
    (0x1b, 0x5e, 0x3a),
    (0x0d, 0x56, 0x5a),
    (0x12, 0x3c, 0x70),
    (0x35, 0x2a, 0x80),
    (0x6d, 0x1f, 0x55),
    (0x4a, 0x0f, 0x18),
    (0x54, 0x2b, 0x07),
    (0x40, 0x33, 0x08),
    (0x0e, 0x33, 0x1f),
    (0x07, 0x2f, 0x33),
    (0x07, 0x16, 0x29),
    (0x1b, 0x15, 0x46),
    (0x3a, 0x0f, 0x2d),
];

/// How big a button of the toolbar is: small enough that all groups fit side
/// by side on a laptop.
const TOOL: f32 = 30.0;

pub(crate) fn tool(
    id: impl Into<SharedString>,
    name: &'static str,
    tip: impl Into<SharedString>,
    on: bool,
    enabled: bool,
) -> Stateful<Div> {
    icon_button(id, name, tip, on, enabled).size(px(TOOL))
}

/// A [`tool`] that opens a menu, which its arrow says.
pub(crate) fn menu_tool(
    id: &'static str,
    name: &'static str,
    tip: &'static str,
    (on, open): (bool, bool),
    enabled: bool,
) -> Stateful<Div> {
    // The menu says it all once it is open.
    tool(id, name, if open { "" } else { tip }, on, enabled)
        .w(px(TOOL + 12.0))
        .gap(px(2.0))
        .child(icon(
            "chevron-down",
            11.0,
            if enabled {
                theme::mist()
            } else {
                theme::slate()
            },
        ))
}

/// Tools that belong together: two rows with the group's name under them.
pub(crate) fn tools(name: &'static str, first: Div, second: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .child(first.flex().h(px(32.0)).items_center().w_full())
        .child(second.flex().h(px(32.0)).items_center().w_full())
        .child(named(name))
}

pub(crate) fn named(name: &'static str) -> Div {
    div()
        .h(px(12.0))
        .text_size(px(10.0))
        .line_height(px(12.0))
        .text_color(theme::mist())
        .child(name)
}

/// The next offered text size over or under `size`, or a tenth further
/// where none is.
fn next_size(size: f32, larger: bool) -> f32 {
    let mut sizes = SIZES.iter().map(|s| *s as f32);
    let found = if larger {
        sizes.find(|s| *s > size + 0.5)
    } else {
        sizes.rfind(|s| *s < size - 0.5)
    };
    found.unwrap_or_else(|| (size * if larger { 1.1 } else { 0.9 }).round())
}

/// A line between groups of tools.
pub(crate) fn divider() -> Div {
    div()
        .w(px(1.0))
        .h(px(70.0))
        .mx(px(5.0))
        .flex_none()
        .bg(theme::line_strong())
}

/// A larger tool: an icon over its name, marked when it is `on`.
pub(crate) fn add_tool(
    id: &'static str,
    icon_name: &'static str,
    label: &'static str,
    on: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .px_2()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .text_size(px(11.0))
        .when(on, |d| d.bg(theme::selected()))
        .hover(|s| s.bg(theme::line()))
        .child(icon(icon_name, 18.0, theme::soft_white()))
        .child(label)
}

impl OperatorWindow {
    /// Makes the lines being typed sub-bullets, or takes that back.
    pub(crate) fn indent(&mut self, deeper: bool, cx: &mut Context<Self>) {
        self.design_words
            .update(cx, |e, cx| e.change_level(deeper, cx));
    }

    /// A button for the next text size up or down.
    pub(crate) fn size_step(
        &self,
        id: &'static str,
        larger: bool,
        look: &TextStyle,
        usable: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let to = next_size(look.size * FULL.1, larger);
        let tip = if larger {
            t("Larger text")
        } else {
            t("Smaller text")
        };
        tool(id, id, tip, false, usable).when(usable, |d| {
            d.on_click(cx.listener(move |this, _, _, cx| this.set_text_size(to, cx)))
        })
    }

    /// The line around the letters, under its colors.
    pub(crate) fn outline_width(&self, style: &TextStyle, cx: &mut Context<Self>) -> Div {
        line(
            t("Width"),
            self.stepper(
                "outline-width",
                (style.outline_width * 100.0, 1.0),
                format!("{:.0}%", style.outline_width * 100.0),
                cx,
                |this, to, cx| {
                    this.edit_text(cx, |t| {
                        t.style.outline_width = (to / 100.0).clamp(0.01, 0.2)
                    })
                },
            ),
        )
    }

    /// How far the shadow is from the words.
    pub(crate) fn shadow_choices(&self, style: &TextStyle, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(line(
                t("Distance"),
                self.stepper(
                    "shadow-distance",
                    (style.shadow_distance * 100.0, 1.0),
                    format!("{:.0}%", style.shadow_distance * 100.0),
                    cx,
                    |this, to, cx| {
                        this.edit_text(cx, |t| {
                            t.style.shadow_distance = (to / 100.0).clamp(0.01, 0.5);
                            t.style.shadow.get_or_insert(lucerna_core::SHADOW);
                        })
                    },
                ),
            ))
            .child(detail(t(
                "A black shadow can\u{2019}t be seen on a black slide. Pick another color there.",
            )))
    }

    pub(crate) fn spacing_menu(&self, style: &TextStyle, cx: &mut Context<Self>) -> AnyElement {
        let mut offers = div().flex().gap_1();
        for spacing in [0.9_f32, 1.0, 1.25, 1.5, 2.0] {
            let on = (style.line_spacing - spacing).abs() < 0.001;
            offers = offers.child(
                crate::ui::pill(format!("spacing-{spacing}"), format!("{spacing}"), on).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.edit_text(cx, |t| t.style.line_spacing = spacing)
                    }),
                ),
            );
        }
        div()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(offers)
            .child(line(
                t("Line spacing"),
                self.stepper(
                    "line-spacing",
                    (style.line_spacing, 0.05),
                    format!("{:.2}", style.line_spacing),
                    cx,
                    |this, to, cx| {
                        this.edit_text(cx, |t| t.style.line_spacing = to.clamp(0.6, 3.0))
                    },
                ),
            ))
            .into_any_element()
    }

    /// Colors, lines and corners of what is selected: a text box's own box,
    /// a shape or a picture.
    pub(crate) fn box_tools(&self, selected: Option<&Element>, cx: &mut Context<Self>) -> Div {
        let (fill, border, width, see, corners, padding) = match selected.map(|e| &e.kind) {
            Some(ElementKind::Text(t)) => (
                Some((HexTarget::BoxFill, t.style.fill)),
                Some((HexTarget::BoxBorder, t.style.border)),
                t.style.border_width,
                t.style.fill.map(|c| f32::from(c.a) / 255.0),
                Some(t.style.corner_radius),
                Some(t.style.padding),
            ),
            Some(ElementKind::Shape(s)) => (
                (s.kind != ShapeKind::Line).then_some((HexTarget::ShapeInside, s.fill)),
                Some((HexTarget::ShapeEdge, s.border)),
                s.border_width,
                Some(s.opacity),
                (s.kind == ShapeKind::RoundedRectangle).then_some(s.corner_radius),
                None,
            ),
            Some(ElementKind::Picture(p)) => (
                None,
                None,
                0.0,
                Some(p.opacity),
                Some(p.corner_radius),
                None,
            ),
            Some(ElementKind::Effect(e)) => (None, None, 0.0, Some(e.opacity), None, None),
            Some(ElementKind::Data(_)) | None => (None, None, 0.0, None, None, None),
        };
        let some = selected.is_some();
        let is_text = matches!(selected.map(|e| &e.kind), Some(ElementKind::Text(_)));
        let open = self.ui.menu.as_deref() == Some("box-shape");
        let border_width = border.filter(|(_, color)| color.is_some()).map(|_| {
            line(
                t("Width"),
                self.stepper(
                    "box-border-width",
                    (width * FULL.1, 1.0),
                    tf("{} px", &[&format!("{:.0}", width * FULL.1)]),
                    cx,
                    |this, to, cx| {
                        let to = (to / FULL.1).clamp(1.0 / FULL.1, 0.2);
                        this.edit_selected(cx, |e| match &mut e.kind {
                            ElementKind::Text(t) => t.style.border_width = to,
                            ElementKind::Shape(s) => s.border_width = to,
                            ElementKind::Picture(_)
                            | ElementKind::Data(_)
                            | ElementKind::Effect(_) => {}
                        })
                    },
                ),
            )
        });
        let opacity = |cx: &mut Context<Self>| {
            see.map(|see| {
                line(
                    if is_text {
                        t("Background opacity")
                    } else {
                        t("Opacity")
                    },
                    self.stepper(
                        "box-opacity",
                        (see * 100.0, 5.0),
                        pct(see),
                        cx,
                        |this, to, cx| {
                            this.edit_selected(cx, |e| match &mut e.kind {
                                ElementKind::Text(t) => {
                                    if let Some(c) = &mut t.style.fill {
                                        c.a = (unit(to) * 255.0).round() as u8;
                                    }
                                }
                                ElementKind::Shape(s) => s.opacity = unit(to),
                                ElementKind::Picture(p) => p.opacity = unit(to),
                                ElementKind::Effect(e) => e.opacity = unit(to),
                                ElementKind::Data(_) => {}
                            })
                        },
                    ),
                )
            })
        };
        let under_fill = if is_text { opacity(cx) } else { None };
        let shape = div()
            .w(px(250.0))
            .px_2()
            .py_1()
            .flex()
            .flex_col()
            .children(opacity(cx))
            .children(corners.map(|corners| {
                line(
                    t("Round corners"),
                    self.stepper(
                        "box-corners",
                        (corners * FULL.1, 5.0),
                        tf("{} px", &[&format!("{:.0}", corners * FULL.1)]),
                        cx,
                        |this, to, cx| {
                            let to = (to / FULL.1).clamp(0.0, 0.5);
                            this.edit_selected(cx, |e| match &mut e.kind {
                                ElementKind::Text(t) => t.style.corner_radius = to,
                                ElementKind::Shape(s) => s.corner_radius = to,
                                ElementKind::Picture(p) => p.corner_radius = to,
                                ElementKind::Data(_) | ElementKind::Effect(_) => {}
                            })
                        },
                    ),
                )
            }))
            .children(padding.map(|padding| {
                line(
                    t("Padding"),
                    self.stepper(
                        "box-padding",
                        (padding * FULL.1, 5.0),
                        tf("{} px", &[&format!("{:.0}", padding * FULL.1)]),
                        cx,
                        |this, to, cx| {
                            this.edit_text(cx, |t| t.style.padding = (to / FULL.1).clamp(0.0, 0.3))
                        },
                    ),
                )
            }))
            .into_any_element();
        let fill_usable = fill.is_some();
        let border_usable = border.is_some();
        tools(
            t("Box"),
            div()
                .child(self.color_tool(
                    "box-fill",
                    fill.unwrap_or((HexTarget::BoxFill, None)),
                    (t("Background color"), Some("fill")),
                    fill_usable,
                    under_fill,
                    cx,
                ))
                .child(self.color_tool(
                    "box-border",
                    border.unwrap_or((HexTarget::BoxBorder, None)),
                    (t("Border: color and width"), Some("square")),
                    border_usable,
                    border_width,
                    cx,
                )),
            div().child(self.drop_under(
                "box-shape",
                menu_tool(
                    "box-shape-button",
                    "corners",
                    t("Opacity, round corners and padding"),
                    (false, open),
                    some,
                ),
                some,
                shape,
                cx,
            )),
        )
    }

    /// A button that opens a list under it.
    pub(crate) fn menu_under(
        &self,
        id: &'static str,
        button: Stateful<Div>,
        choices: Vec<Choice>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = div()
            .id(ElementId::Name(format!("list-{id}").into()))
            .min_w(px(150.0))
            .max_h(px(360.0))
            .scrolls_over(format!("list-{id}"));
        let usable = !choices.is_empty();
        for (n, (label, pick)) in choices.into_iter().enumerate() {
            list = list.child(
                div()
                    .id(n)
                    .px_2()
                    .py(px(6.0))
                    .rounded_sm()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ui.menu = None;
                        pick(this, window, cx);
                        cx.notify();
                    }))
                    .child(label),
            );
        }
        self.drop_under(id, button, usable, list.into_any_element(), cx)
    }

    /// A button that opens `content` under it.
    pub(crate) fn drop_under(
        &self,
        id: impl Into<SharedString>,
        button: Stateful<Div>,
        usable: bool,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let id: SharedString = id.into();
        let open = usable && self.ui.menu.as_deref() == Some(&*id);
        let button = button.when(usable, |d| {
            d.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(&id, cx);
            }))
        });
        let mut holder = div().relative().flex().flex_col().flex_none().child(button);
        if open {
            holder = holder.child(crate::ui::under(
                div()
                    .mt_1()
                    .p_1()
                    .rounded_md()
                    .bg(theme::raised())
                    .border_1()
                    .border_color(theme::line_strong())
                    .shadow_lg()
                    .occlude()
                    .on_mouse_down_out(cx.listener(move |this, _, _, cx| {
                        // The color's code is typed in a box
                        // inside; a click there isn't outside.
                        this.close_menu(cx)
                    }))
                    .child(content),
            ));
        }
        holder
    }

    pub(crate) fn font_menu(&self, look: &TextStyle, usable: bool, cx: &mut Context<Self>) -> Div {
        const APP_FONT: &str = "Inter";
        let shown = look.font.clone().unwrap_or_else(|| APP_FONT.into());
        if !usable {
            return div().w(px(120.0)).opacity(0.4).child(self.dropdown(
                "no-font",
                t("Font"),
                120.0,
                Vec::new(),
                cx,
            ));
        }
        let choices = std::iter::once(APP_FONT.to_string())
            .chain(self.font_names.iter().filter(|n| *n != APP_FONT).cloned())
            .map(|name| {
                let font = (name != APP_FONT).then(|| name.clone());
                choice(name, move |this: &mut Self, _, cx| {
                    let (whole, part) = (font.clone(), font.clone());
                    this.format_words(
                        cx,
                        move |s| s.font = whole.clone(),
                        move |f, _| f.font = part.clone(),
                    );
                })
            })
            .collect();
        div()
            .mr_1()
            .child(self.dropdown("font", shown, 120.0, choices, cx))
    }

    /// The text size: a click on the number types one, the arrow has a list.
    pub(crate) fn size_menu(&self, look: &TextStyle, usable: bool, cx: &mut Context<Self>) -> Div {
        const ID: &str = "text-size";
        let shown = if usable {
            format!("{:.0}", look.size * FULL.1)
        } else {
            String::new()
        };
        let choices = SIZES
            .into_iter()
            .filter(|_| usable)
            .map(|size| {
                choice(size.to_string(), move |this: &mut Self, _, cx| {
                    this.set_text_size(size as f32, cx)
                })
            })
            .collect();
        let field = Field::Number(ID.into());
        let typing = self.ui.field.as_ref() == Some(&field);
        if usable {
            self.on_screen(&field, &shown);
            self.ui.numbers.borrow_mut().insert(
                ID.into(),
                std::rc::Rc::new(|this: &mut Self, to, cx: &mut Context<Self>| {
                    this.set_text_size(to, cx)
                }),
            );
        }
        let number = div()
            .id("text-size-number")
            .flex_1()
            .min_w_0()
            .h_full()
            .pl_2()
            .flex()
            .items_center();
        let number = if typing && usable {
            number.child(self.field_editor.clone())
        } else {
            number
                .when(usable, |d| {
                    d.cursor_text()
                        .tooltip(|_, cx| {
                            tooltip_view(t("Text size. Click to type a number").into(), cx)
                        })
                        .on_click(cx.listener({
                            let shown = shown.clone();
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.edit_field(field.clone(), &shown, window, cx);
                            }
                        }))
                })
                .child(shown)
        };
        let arrow = div()
            .id("text-size-list")
            .h(px(28.0))
            .w(px(20.0))
            .flex()
            .items_center()
            .justify_center()
            .when(usable, |d| {
                d.cursor_pointer().hover(|s| s.bg(theme::line()))
            })
            .child(icon("chevron-down", 12.0, theme::mist()));
        div()
            .mr_1()
            .h(px(TOOL))
            .w(px(66.0))
            .flex()
            .flex_none()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(if typing {
                theme::preview_blue()
            } else {
                theme::line_strong()
            })
            .bg(theme::raised())
            .text_size(px(13.0))
            .when(!usable, |d| d.opacity(0.4))
            .child(number)
            .child(self.menu_under("text-sizes", arrow, choices, cx))
    }

    pub(crate) fn set_text_size(&mut self, size: f32, cx: &mut Context<Self>) {
        let size = (size / 1080.0).clamp(0.008, 1.0);
        self.format_words(cx, |s| s.size = size, |f, _| f.size = Some(size));
    }

    fn look_now(&self, cx: &gpui::App) -> Option<TextStyle> {
        let at = self.design.as_ref()?.selected?;
        let slide = self.typed_slide(cx)?;
        let element = slide.elements.get(at)?;
        if let Some(look) = self.data_look(element, cx) {
            return Some(look);
        }
        Some(self.chosen_look(element.text_box()?, cx))
    }

    pub(crate) fn toggle_bold(&mut self, cx: &mut Context<Self>) {
        let on = !self.look_now(cx).unwrap_or_default().bold;
        self.format_words(cx, |s| s.bold = on, |f, _| f.bold = Some(on));
    }

    pub(crate) fn toggle_italic(&mut self, cx: &mut Context<Self>) {
        let on = !self.look_now(cx).unwrap_or_default().italic;
        self.format_words(cx, |s| s.italic = on, |f, _| f.italic = Some(on));
    }

    pub(crate) fn toggle_underline(&mut self, cx: &mut Context<Self>) {
        let on = !self.look_now(cx).unwrap_or_default().underline;
        self.format_words(cx, |s| s.underline = on, |f, _| f.underline = Some(on));
    }

    pub(crate) fn add_shape(&mut self, kind: ShapeKind, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let (bounds, color) = if kind == ShapeKind::Line {
            (
                Rect {
                    x: 0.3,
                    y: 0.49,
                    width: 0.4,
                    height: 0.02,
                },
                Color::WHITE,
            )
        } else {
            (
                Rect {
                    x: 0.3,
                    y: 0.3,
                    width: 0.4,
                    height: 0.4,
                },
                Color::rgb(0x1f, 0x5f, 0xa8),
            )
        };
        self.add_element(ElementKind::Shape(Shape::filled(kind, color)), bounds, cx);
    }

    /// A tool with a color: its icon (or the letter A) over a bar in that
    /// color, with the colors to choose from under it and `more` below them.
    pub(crate) fn color_tool(
        &self,
        id: &'static str,
        (target, current): (HexTarget, Option<Color>),
        (tip, picture): (&'static str, Option<&'static str>),
        usable: bool,
        more: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let ink = if usable {
            theme::soft_white()
        } else {
            theme::slate()
        };
        let button = div()
            .id(id)
            .size(px(TOOL))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(1.0))
            .rounded_md()
            .when(self.ui.menu.as_deref() != Some(id), |d| {
                d.tooltip(move |_, cx| tooltip_view(tip.into(), cx))
            })
            .when(usable, |d| {
                d.cursor_pointer().hover(|s| s.bg(theme::line()))
            })
            .child(match picture {
                Some(name) => icon(name, 15.0, ink).into_any_element(),
                None => div()
                    .text_size(px(14.0))
                    .line_height(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink)
                    .child("A")
                    .into_any_element(),
            })
            .child(div().w(px(18.0)).h(px(4.0)).rounded_sm().map(|d| {
                match current.filter(|_| usable) {
                    Some(color) => d.bg(slide::hsla(color)),
                    // No color: an empty bar.
                    None => d.border_1().border_color(theme::slate()),
                }
            }));
        self.color_drop(id.into(), target, current, button, usable, more, cx)
    }

    /// A button showing a color, with the colors to choose from under it.
    pub(crate) fn color_button(
        &self,
        id: impl Into<SharedString>,
        target: HexTarget,
        current: Option<Color>,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = current.unwrap_or(Color {
            a: 0,
            ..Color::BLACK
        });
        let id: SharedString = id.into();
        let button = div()
            .id(ElementId::Name(id.clone()))
            .h(px(30.0))
            .w(px(120.0))
            .px_2()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(theme::line_strong())
            .bg(theme::raised())
            .cursor_pointer()
            .hover(|s| s.border_color(theme::mist()))
            .text_size(px(12.0))
            .child(
                div()
                    .size(px(16.0))
                    .rounded_sm()
                    .border_1()
                    .border_color(theme::mist())
                    .bg(slide::hsla(shown)),
            )
            .child(match current {
                Some(c) => c.to_hex(),
                // Confetti as it comes.
                None if target == HexTarget::Effect => t("Several").into(),
                None => t("None").into(),
            });
        self.color_drop(id, target, current, button, true, None, cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn color_drop(
        &self,
        id: SharedString,
        target: HexTarget,
        current: Option<Color>,
        button: Stateful<Div>,
        usable: bool,
        more: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut grid = div().w(px(232.0)).p_1().flex().flex_wrap().gap(px(4.0));
        for (n, color) in COLORS.into_iter().map(rgb).enumerate() {
            let on = current == Some(color);
            grid = grid.child(
                div()
                    .id(n)
                    .size(px(24.0))
                    .rounded_sm()
                    .border_2()
                    .border_color(if on {
                        theme::preview_blue()
                    } else {
                        theme::line_strong()
                    })
                    .bg(slide::hsla(color))
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::soft_white()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.menu = None;
                        this.apply_color(target, Some(color), cx);
                    })),
            );
        }
        let none = matches!(
            target,
            HexTarget::Slide
                | HexTarget::ShapeInside
                | HexTarget::ShapeEdge
                | HexTarget::CellFill
                | HexTarget::BoxFill
                | HexTarget::BoxBorder
                | HexTarget::Outline
                | HexTarget::Shadow
        );
        // What has a color of its own can go back to it.
        let own = match target {
            HexTarget::Effect => Some(self.effect_has_own_color(cx)),
            HexTarget::Chords => Some(self.settings.read(cx).get().chords.color.is_none()),
            HexTarget::Audience => Some(self.settings.read(cx).get().audience.color.is_none()),
            _ => None,
        };
        let content = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(grid)
            .child(
                div()
                    .px_1()
                    .pb_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(12.0))
                    .child(div().text_color(theme::mist()).child(t("Code")))
                    .child(self.boxed_field(
                        Field::ColorCode(target),
                        &current.map(Color::to_hex).unwrap_or_default(),
                        "#ffffff",
                        cx,
                    ))
                    .child(div().flex_1())
                    .children(
                        none.then(|| (t("No color"), current.is_none()))
                            .or(own.map(|own| (t("Original"), own)))
                            .map(|(label, on)| {
                                crate::ui::pill(format!("{id}-none"), label, on).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.ui.menu = None;
                                        this.apply_color(target, None, cx);
                                    }),
                                )
                            }),
                    ),
            )
            .children(more.map(|more| {
                more.px_1()
                    .pt_1()
                    .border_t_1()
                    .border_color(theme::line_strong())
            }))
            .into_any_element();
        self.drop_under(id, button, usable, content, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_sizes_go_up_and_down_the_list() {
        assert_eq!(next_size(72.0, true), 80.0);
        assert_eq!(next_size(72.0, false), 64.0);
        assert_eq!(next_size(75.0, false), 72.0);
        assert_eq!(next_size(320.0, true), 352.0);
        assert_eq!(next_size(20.0, false), 18.0);
    }
}
