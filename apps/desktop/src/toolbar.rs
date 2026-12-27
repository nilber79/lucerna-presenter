//! The designer's toolbar: what formats and places things, in groups like
//! other editors have them. Songs, presentations, templates, overlays and
//! layouts all use it.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, MouseButton, SharedString, Stateful, div,
    prelude::*, px,
};
use lucerna_core::{
    BoxContent, Color, Element, ElementKind, HAlign, ListKind, Rect, RunFormat, Shape, ShapeKind,
    Slide, TextBox, TextStyle, VAlign,
};

use crate::{
    designer::{key, line, pct, rgb, unit},
    guides::FULL,
    icons::icon,
    operator::OperatorWindow,
    present::tooltip_view,
    scrollbar::Scrolls,
    slide,
    slide_editor::{Align, HexTarget, align, space_evenly},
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
fn menu_tool(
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
fn tools(name: &'static str, first: Div, second: Div) -> Div {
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

fn named(name: &'static str) -> Div {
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
fn divider() -> Div {
    div()
        .w(px(1.0))
        .h(px(70.0))
        .mx(px(5.0))
        .flex_none()
        .bg(theme::line_strong())
}

/// A tool that adds something: an icon over its name.
fn add_tool(id: &'static str, icon_name: &'static str, label: &'static str) -> Stateful<Div> {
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
        .hover(|s| s.bg(theme::line()))
        .child(icon(icon_name, 18.0, theme::soft_white()))
        .child(label)
}

impl OperatorWindow {
    // The toolbar.

    pub(crate) fn ribbon(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        let design = self.design.as_ref().expect("open");
        let selected = design.selected.and_then(|i| s.elements.get(i));
        let text = selected.and_then(Element::text_box).cloned();
        let has_text = text.is_some();
        let look = text
            .as_ref()
            .map(|t| self.chosen_look(t, cx))
            .unwrap_or_default();
        let style = text.map(|t| t.style).unwrap_or_default();
        let picked = self.picked(cx);
        let some = !picked.is_empty();
        let groups: Vec<_> = picked.iter().map(|i| s.elements[*i].group).collect();
        let grouped =
            groups.first().is_some_and(Option::is_some) && groups.iter().all(|g| *g == groups[0]);
        let flag = |id: &'static str,
                    icon_name: &'static str,
                    tip: String,
                    on: bool,
                    run: fn(&mut Self, &mut Context<Self>),
                    cx: &mut Context<Self>| {
            tool(id, icon_name, tip, on && has_text, has_text).when(has_text, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| run(this, cx)))
            })
        };
        let bold = flag(
            "text-bold",
            "bold",
            format!("Bold ({})", key("B")),
            look.bold,
            Self::toggle_bold,
            cx,
        );
        let italic = flag(
            "text-italic",
            "italic",
            format!("Italic ({})", key("I")),
            look.italic,
            Self::toggle_italic,
            cx,
        );
        let underline = flag(
            "text-underline",
            "underline",
            format!("Underline ({})", key("U")),
            look.underline,
            Self::toggle_underline,
            cx,
        );
        let open = |id: &str| self.ui.menu.as_deref() == Some(id);
        let mut across = div();
        for (at, name, tip) in [
            (HAlign::Left, "align-left", "Align left"),
            (HAlign::Center, "align-center", "Center"),
            (HAlign::Right, "align-right", "Align right"),
        ] {
            let on = has_text && style.align == at;
            across =
                across.child(tool(format!("text-{name}"), name, tip, on, has_text).when(
                    has_text,
                    |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.edit_text(cx, |t| t.style.align = at)
                        }))
                    },
                ));
        }
        let up_down = [
            (VAlign::Top, "Top of its box"),
            (VAlign::Middle, "Middle of its box"),
            (VAlign::Bottom, "Bottom of its box"),
        ]
        .into_iter()
        .filter(|_| has_text)
        .map(|(at, name)| {
            choice(name, move |this: &mut Self, _, cx| {
                this.edit_text(cx, |t| t.style.valign = at)
            })
        })
        .collect();
        let lists = [
            (ListKind::None, "No list"),
            (ListKind::Bullets, "Bullets"),
            (ListKind::Numbers, "Numbers"),
        ]
        .into_iter()
        .filter(|_| has_text)
        .map(|(kind, name)| {
            choice(name, move |this: &mut Self, _, cx| {
                this.edit_text(cx, |t| t.style.list = kind)
            })
        })
        .collect();
        let arrange = self.arrange_menu(picked.len(), grouped, cx);
        let turns = [
            ("Right 90\u{00b0}", Some(90.0)),
            ("Left 90\u{00b0}", Some(-90.0)),
            ("Right 15\u{00b0}", Some(15.0)),
            ("Left 15\u{00b0}", Some(-15.0)),
            ("Upright", None),
        ]
        .into_iter()
        .map(|(name, by)| choice(name, move |this: &mut Self, _, cx| this.turn_picked(by, cx)))
        .collect();
        let live_picture = picked.iter().any(|i| {
            let source = s.elements[*i].source.as_ref();
            source.is_some_and(BoxContent::is_picture)
        });
        let zoom = self.ui.design_zoom;
        let zooms = std::iter::once(choice("Fit", |this: &mut Self, _, cx| {
            this.zoom_design(None, cx)
        }))
        .chain(std::iter::once(choice(
            "Fit with everything beside the slide",
            |this: &mut Self, _, cx| this.zoom_to_all(cx),
        )))
        .chain([0.5_f32, 0.75, 1.5, 2.0, 3.0, 4.0].map(|to| {
            choice(
                format!("{:.0}%", to * 100.0),
                move |this: &mut Self, _, cx| this.zoom_design_to(to, cx),
            )
        }))
        .collect();
        let shapes = [
            (ShapeKind::Rectangle, "Rectangle"),
            (ShapeKind::RoundedRectangle, "Rounded rectangle"),
            (ShapeKind::Ellipse, "Ellipse"),
            (ShapeKind::Line, "Line"),
        ]
        .into_iter()
        .map(|(kind, name)| choice(name, move |this: &mut Self, _, cx| this.add_shape(kind, cx)))
        .collect();
        // Sub-bullets are for the lines being typed or selected.
        let typing = design.editing_words.is_some();
        let level = |id: &'static str, icon_name: &'static str, tip: &'static str| {
            let tip = if typing {
                tip
            } else {
                "Click into the words first, then make a line a sub-bullet or take it back"
            };
            tool(id, icon_name, tip, false, typing)
        };
        let formatted = selected
            .and_then(Element::text_box)
            .is_some_and(|t| t.runs.iter().any(|r| r.format != RunFormat::default()));
        let show_rulers = !self.settings.read(cx).get().hide_rulers;
        let guide_menu = vec![
            choice(
                if show_rulers {
                    "Hide rulers and guides"
                } else {
                    "Show rulers and guides"
                },
                |this: &mut Self, _, cx| this.toggle_rulers(cx),
            ),
            choice("Guide down the middle", |this: &mut Self, _, cx| {
                this.add_middle_guide(true, cx)
            }),
            choice("Guide across the middle", |this: &mut Self, _, cx| {
                this.add_middle_guide(false, cx)
            }),
            choice("Remove all guides", |this: &mut Self, _, cx| {
                this.clear_guides(cx)
            }),
        ];
        let snapping = !self.no_snapping;
        div()
            .flex()
            .flex_none()
            .min_h(px(RIBBON))
            .flex_wrap()
            .items_center()
            .px_3()
            .py_1()
            .bg(theme::deep_navy())
            .border_b_1()
            .border_color(theme::line())
            // Tools don't take the keyboard from words being typed.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(tools(
                "Undo",
                div().child(
                    tool(
                        "undo",
                        "undo-2",
                        format!("Undo ({})", key("Z")),
                        false,
                        !design.undo.is_empty(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.undo_redo(false, cx))),
                ),
                div().child(
                    tool(
                        "redo",
                        "redo-2",
                        format!("Redo ({})", key("Y")),
                        false,
                        !design.redo.is_empty(),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.undo_redo(true, cx))),
                ),
            ))
            .child(divider())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_center()
                    .gap(px(2.0))
                    .child(
                        div()
                            .flex()
                            .h(px(66.0))
                            .items_center()
                            .child(add_tool("add-text", "type", "Text").on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.commit_typing(cx);
                                    this.add_element(
                                        ElementKind::Text(TextBox::plain("New words")),
                                        Rect {
                                            x: 0.2,
                                            y: 0.4,
                                            width: 0.6,
                                            height: 0.2,
                                        },
                                        cx,
                                    );
                                    if let Some(at) = this.design.as_ref().and_then(|d| d.selected)
                                    {
                                        this.edit_words(at, None, window, cx);
                                    }
                                },
                            )))
                            .child(self.menu_under(
                                "pictures",
                                add_tool("add-picture", "image", "Picture"),
                                vec![
                                    choice("Picture file\u{2026}", |this: &mut Self, _, cx| {
                                        this.add_picture(cx)
                                    }),
                                    choice("QR code", |this: &mut Self, window, cx| {
                                        this.add_qr_code(window, cx)
                                    }),
                                ],
                                cx,
                            ))
                            .child(self.menu_under(
                                "shapes",
                                add_tool("add-shape", "square", "Shape"),
                                shapes,
                                cx,
                            )),
                    )
                    .child(named("Add")),
            )
            .child(divider())
            .child(tools(
                "Text",
                div()
                    .child(self.font_menu(&look, has_text, cx))
                    .child(self.size_menu(&look, has_text, cx))
                    .child(self.size_step("text-larger", true, &look, has_text, cx))
                    .child(self.size_step("text-smaller", false, &look, has_text, cx)),
                div()
                    .child(bold)
                    .child(italic)
                    .child(underline)
                    .child(self.color_tool(
                        "words-color",
                        (HexTarget::Words, has_text.then_some(look.color)),
                        ("Text color", None),
                        has_text,
                        None,
                        cx,
                    ))
                    .child(self.color_tool(
                        "text-outline",
                        (HexTarget::Outline, style.outline),
                        ("Text outline", Some("letter-outline")),
                        has_text,
                        style.outline.map(|_| self.outline_width(&style, cx)),
                        cx,
                    ))
                    .child(self.color_tool(
                        "text-shadow",
                        (HexTarget::Shadow, style.shadow),
                        ("Text shadow", Some("letter-shadow")),
                        has_text,
                        has_text.then(|| self.shadow_choices(&style, cx)),
                        cx,
                    ))
                    .child(
                        tool(
                            "text-plain",
                            "format-clear",
                            "Clear formatting: words with a font, size or color of their own get \
                             the look of the rest of the box",
                            false,
                            formatted,
                        )
                        .when(formatted, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| {
                                this.edit_text(cx, |t| {
                                    for run in &mut t.runs {
                                        run.format = RunFormat::default();
                                    }
                                    t.tidy();
                                })
                            }))
                        }),
                    ),
            ))
            .child(divider())
            .child(tools(
                "Paragraph",
                div()
                    .child(self.menu_under(
                        "text-list",
                        menu_tool(
                            "text-list-button",
                            if style.list == ListKind::Numbers {
                                "list-ordered"
                            } else {
                                "list"
                            },
                            "Bullets or numbers. Tab makes a sub-bullet, Ctrl+Enter a new line \
                             without one",
                            (has_text && style.list != ListKind::None, open("text-list")),
                            has_text,
                        ),
                        lists,
                        cx,
                    ))
                    .child(
                        level("text-level-less", "indent-less", "One level up (Shift+Tab)")
                            .when(typing, |d| {
                                d.on_click(cx.listener(|this, _, _, cx| this.indent(false, cx)))
                            }),
                    )
                    .child(
                        level("text-level-more", "indent-more", "Sub-bullet (Tab)")
                            .when(typing, |d| {
                                d.on_click(cx.listener(|this, _, _, cx| this.indent(true, cx)))
                            }),
                    ),
                across
                    .child(self.menu_under(
                        "text-valign",
                        menu_tool(
                            "text-valign-button",
                            match style.valign {
                                VAlign::Top => "align-start-horizontal",
                                VAlign::Middle => "align-center-horizontal",
                                VAlign::Bottom => "align-end-horizontal",
                            },
                            "Top, middle or bottom of its box",
                            (false, open("text-valign")),
                            has_text,
                        ),
                        up_down,
                        cx,
                    ))
                    .child(self.drop_under(
                        "line-spacing",
                        menu_tool(
                            "line-spacing-button",
                            "line-spacing",
                            "Line spacing",
                            (false, open("line-spacing")),
                            has_text,
                        ),
                        has_text,
                        self.spacing_menu(&style, cx),
                        cx,
                    )),
            ))
            .child(divider())
            .child(self.box_tools(selected, cx))
            .child(divider())
            .child(tools(
                "Arrange",
                div()
                    .child(self.drop_under(
                        "arrange",
                        menu_tool(
                            "arrange-button",
                            "layers",
                            "Arrange: align, distribute, order and group",
                            (false, open("arrange")),
                            some,
                        ),
                        some,
                        arrange,
                        cx,
                    ))
                    .child(
                        tool("front", "bring-to-front", "Bring to front", false, some).when(
                            some,
                            |d| {
                                d.on_click(
                                    cx.listener(|this, _, _, cx| this.restack(None, true, cx)),
                                )
                            },
                        ),
                    ),
                div()
                    .child(self.menu_under(
                        "rotate",
                        menu_tool(
                            "rotate-button",
                            "rotate-cw",
                            if live_picture {
                                "A box with the live screen in it can't be rotated"
                            } else {
                                "Rotate"
                            },
                            (false, open("rotate")),
                            some && !live_picture,
                        ),
                        if some && !live_picture {
                            turns
                        } else {
                            Vec::new()
                        },
                        cx,
                    ))
                    .child(
                        tool("back", "send-to-back", "Send to back", false, some).when(some, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| this.restack(None, false, cx)))
                        }),
                    ),
            ))
            .child(div().flex_1())
            .child(tools(
                "View",
                div()
                    .child(
                        tool(
                            "zoom-out",
                            "zoom-out",
                            "Zoom out (Ctrl and the wheel)",
                            false,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.zoom_design(Some(1.0 / crate::slide_views::ZOOM_STEP), cx)
                        })),
                    )
                    .child(self.dropdown(
                        "design-zoom",
                        zoom.map_or("Fit".to_string(), |z| format!("{:.0}%", z * 100.0)),
                        76.0,
                        zooms,
                        cx,
                    ))
                    .child(
                        tool(
                            "zoom-in",
                            "zoom-in",
                            "Zoom in (Ctrl and the wheel)",
                            false,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.zoom_design(Some(crate::slide_views::ZOOM_STEP), cx)
                        })),
                    ),
                div()
                    .justify_end()
                    .child(self.menu_under(
                        "guides",
                        menu_tool(
                            "guides-button",
                            "guides",
                            "Rulers and guides. Drag a guide out of the ruler at the top or left.",
                            (show_rulers, open("guides")),
                            true,
                        ),
                        guide_menu,
                        cx,
                    ))
                    .child(
                        tool(
                            "snapping",
                            "magnet",
                            "Snapping: things stick to guides, to the slide's middle and edges \
                             and to each other while you drag. Hold Alt to do the opposite for \
                             one drag.",
                            snapping,
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.no_snapping = !this.no_snapping;
                            cx.notify();
                        })),
                    ),
            ))
    }

    /// Makes the lines being typed sub-bullets, or takes that back.
    fn indent(&mut self, deeper: bool, cx: &mut Context<Self>) {
        self.design_words
            .update(cx, |e, cx| e.change_level(deeper, cx));
    }

    /// A button for the next text size up or down.
    fn size_step(
        &self,
        id: &'static str,
        larger: bool,
        look: &TextStyle,
        usable: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let to = next_size(look.size * FULL.1, larger);
        let tip = if larger {
            "Larger text"
        } else {
            "Smaller text"
        };
        tool(id, id, tip, false, usable).when(usable, |d| {
            d.on_click(cx.listener(move |this, _, _, cx| this.set_text_size(to, cx)))
        })
    }

    /// The line around the letters, under its colors.
    fn outline_width(&self, style: &TextStyle, cx: &mut Context<Self>) -> Div {
        line(
            "Width",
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
    fn shadow_choices(&self, style: &TextStyle, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(line(
                "Distance",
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
            .child(detail(
                "A black shadow can\u{2019}t be seen on a black slide. Pick another color there.",
            ))
    }

    fn spacing_menu(&self, style: &TextStyle, cx: &mut Context<Self>) -> AnyElement {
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
                "Line spacing",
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
    fn box_tools(&self, selected: Option<&Element>, cx: &mut Context<Self>) -> Div {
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
            None => (None, None, 0.0, None, None, None),
        };
        let some = selected.is_some();
        let is_text = matches!(selected.map(|e| &e.kind), Some(ElementKind::Text(_)));
        let open = self.ui.menu.as_deref() == Some("box-shape");
        let border_width = border.filter(|(_, color)| color.is_some()).map(|_| {
            line(
                "Width",
                self.stepper(
                    "box-border-width",
                    (width * FULL.1, 1.0),
                    format!("{:.0} px", width * FULL.1),
                    cx,
                    |this, to, cx| {
                        let to = (to / FULL.1).clamp(1.0 / FULL.1, 0.2);
                        this.edit_selected(cx, |e| match &mut e.kind {
                            ElementKind::Text(t) => t.style.border_width = to,
                            ElementKind::Shape(s) => s.border_width = to,
                            ElementKind::Picture(_) => {}
                        })
                    },
                ),
            )
        });
        let opacity = |cx: &mut Context<Self>| {
            see.map(|see| {
                line(
                    if is_text {
                        "Background opacity"
                    } else {
                        "Opacity"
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
                    "Round corners",
                    self.stepper(
                        "box-corners",
                        (corners * FULL.1, 5.0),
                        format!("{:.0} px", corners * FULL.1),
                        cx,
                        |this, to, cx| {
                            let to = (to / FULL.1).clamp(0.0, 0.5);
                            this.edit_selected(cx, |e| match &mut e.kind {
                                ElementKind::Text(t) => t.style.corner_radius = to,
                                ElementKind::Shape(s) => s.corner_radius = to,
                                ElementKind::Picture(p) => p.corner_radius = to,
                            })
                        },
                    ),
                )
            }))
            .children(padding.map(|padding| {
                line(
                    "Padding",
                    self.stepper(
                        "box-padding",
                        (padding * FULL.1, 5.0),
                        format!("{:.0} px", padding * FULL.1),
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
            "Box",
            div()
                .child(self.color_tool(
                    "box-fill",
                    fill.unwrap_or((HexTarget::BoxFill, None)),
                    ("Background color", Some("fill")),
                    fill_usable,
                    under_fill,
                    cx,
                ))
                .child(self.color_tool(
                    "box-border",
                    border.unwrap_or((HexTarget::BoxBorder, None)),
                    ("Border: color and width", Some("square")),
                    border_usable,
                    border_width,
                    cx,
                )),
            div().child(self.drop_under(
                "box-shape",
                menu_tool(
                    "box-shape-button",
                    "corners",
                    "Opacity, round corners and padding",
                    (false, open),
                    some,
                ),
                some,
                shape,
                cx,
            )),
        )
    }

    /// Everything that places the `count` selected things: to the slide or
    /// each other, in front of or behind, and as a group.
    fn arrange_menu(&self, count: usize, grouped: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut edges = div().flex();
        for (how, name, tip) in [
            (Align::Left, "align-start-vertical", "Left edges"),
            (Align::Center, "align-center-vertical", "Centers"),
            (Align::Right, "align-end-vertical", "Right edges"),
            (Align::Top, "align-start-horizontal", "Top edges"),
            (Align::Middle, "align-center-horizontal", "Middles"),
            (Align::Bottom, "align-end-horizontal", "Bottom edges"),
        ] {
            edges = edges.child(
                tool(format!("arrange-{name}"), name, tip, false, true).on_click(
                    cx.listener(move |this, _, _, cx| this.arrange(cx, |rects| align(rects, how))),
                ),
            );
        }
        let mut spread = div().flex();
        for (across, name, tip) in [
            (true, "align-horizontal-space-around", "Horizontally"),
            (false, "align-vertical-space-around", "Vertically"),
        ] {
            let can = count >= 3;
            let tip = if can {
                tip
            } else {
                "Select three or more things first (Shift+click)"
            };
            spread = spread.child(tool(format!("arrange-{name}"), name, tip, false, can).when(
                can,
                |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.arrange(cx, |rects| space_evenly(rects, across))
                    }))
                },
            ));
        }
        let order = div()
            .flex()
            .child(
                tool("to-front", "bring-to-front", "Bring to front", false, true)
                    .on_click(cx.listener(|this, _, _, cx| this.restack(None, true, cx))),
            )
            .child(
                tool("to-back", "send-to-back", "Send to back", false, true)
                    .on_click(cx.listener(|this, _, _, cx| this.restack(None, false, cx))),
            );
        let group = if grouped {
            tool("ungroup", "ungroup", "Ungroup", true, true)
                .on_click(cx.listener(|this, _, _, cx| this.ungroup_picked(cx)))
        } else {
            let can = count >= 2;
            tool(
                "group",
                "group",
                if can {
                    "Group"
                } else {
                    "Select two or more things first (Shift+click)"
                },
                false,
                can,
            )
            .when(can, |d| {
                d.on_click(cx.listener(|this, _, _, cx| this.group_picked(cx)))
            })
        };
        let part =
            |name: &'static str, tools: Div| div().child(detail(name)).child(tools.mt(px(2.0)));
        div()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(part(
                if count > 1 {
                    "Align to each other"
                } else {
                    "Align to the slide"
                },
                edges,
            ))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(part("Distribute", spread))
                    .child(part("Order", order))
                    .child(part("Group", div().flex().child(group))),
            )
            .into_any_element()
    }

    /// A button that opens a list under it.
    fn menu_under(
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
    fn drop_under(
        &self,
        id: &'static str,
        button: Stateful<Div>,
        usable: bool,
        content: AnyElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = usable && self.ui.menu.as_deref() == Some(id);
        let button = button.when(usable, |d| {
            d.on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(id, cx);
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

    fn font_menu(&self, look: &TextStyle, usable: bool, cx: &mut Context<Self>) -> Div {
        const APP_FONT: &str = "Inter";
        let shown = look.font.clone().unwrap_or_else(|| APP_FONT.into());
        if !usable {
            return div().w(px(120.0)).opacity(0.4).child(self.dropdown(
                "no-font",
                "Font",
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
    fn size_menu(&self, look: &TextStyle, usable: bool, cx: &mut Context<Self>) -> Div {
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
                            tooltip_view("Text size. Click to type a number".into(), cx)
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
        Some(self.chosen_look(slide.elements.get(at)?.text_box()?, cx))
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

    fn add_shape(&mut self, kind: ShapeKind, cx: &mut Context<Self>) {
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
    fn color_tool(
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
        self.color_drop(id, target, current, button, usable, more, cx)
    }

    /// A button showing a color, with the colors to choose from under it.
    pub(crate) fn color_button(
        &self,
        id: &'static str,
        target: HexTarget,
        current: Option<Color>,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = current.unwrap_or(Color {
            a: 0,
            ..Color::BLACK
        });
        let button = div()
            .id(id)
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
                None => "None".into(),
            });
        self.color_drop(id, target, current, button, true, None, cx)
    }

    #[allow(clippy::too_many_arguments)]
    fn color_drop(
        &self,
        id: &'static str,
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
                | HexTarget::BoxFill
                | HexTarget::BoxBorder
                | HexTarget::Outline
                | HexTarget::Shadow
        );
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
                    .child(div().text_color(theme::mist()).child("Code"))
                    .child(self.boxed_field(
                        Field::ColorCode(target),
                        &current.map(Color::to_hex).unwrap_or_default(),
                        "#ffffff",
                        cx,
                    ))
                    .child(div().flex_1())
                    .children(none.then(|| {
                        crate::ui::pill(format!("{id}-none"), "No color", current.is_none())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ui.menu = None;
                                this.apply_color(target, None, cx);
                            }))
                    })),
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
