//! The ribbon over the slide being designed. Its tabs are in the bar with
//! the name, and hold what presentation programs keep there: Home (words
//! and paragraphs), Insert, Slide (background, transition, timing),
//! Animations, Format (looks, order, alignment, place and size) and View.
//! Songs, presentations, templates, overlays and layouts all use it.

use crate::language::{t, tf};
use gpui::{Context, Div, MouseButton, Stateful, div, prelude::*, px};
use lucerna_core::{
    BoxContent, DataLook, Element, ElementKind, HAlign, ListKind, Rect, RunFormat, ShapeKind,
    Slide, TextBox, VAlign,
};

use crate::{
    designer::{Shows, key, percent_of},
    guides::FULL,
    icons::icon,
    operator::OperatorWindow,
    present::tooltip_view,
    slide_editor::{Align, HexTarget, align, space_evenly},
    theme,
    toolbar::{RIBBON, add_tool, divider, menu_tool, named, tool, tools},
    ui::{Field, choice, switch, tab, tab_row},
};

/// The ribbon's tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum RibbonTab {
    #[default]
    Home,
    Insert,
    Slide,
    Animations,
    Format,
    /// Only while a table is selected.
    Table,
    View,
}

/// Where new words go.
pub(crate) const NEW_WORDS: Rect = Rect {
    x: 0.2,
    y: 0.4,
    width: 0.6,
    height: 0.2,
};

/// A small label before a control in the ribbon.
fn label(text: &'static str) -> Div {
    div()
        .flex_none()
        .text_size(px(12.0))
        .text_color(theme::mist())
        .child(text)
}

/// A group whose tools are as high as the ribbon, with its name under them.
pub(crate) fn tall(name: &'static str, tools: Div) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .gap(px(2.0))
        .child(tools.flex().h(px(66.0)).items_center().gap_1())
        .child(named(name))
}

impl OperatorWindow {
    /// The tabs that make sense for what is being designed.
    fn ribbon_offers(&self, cx: &gpui::App) -> Vec<(RibbonTab, &'static str)> {
        let layout = self.designing_layout(cx);
        [
            (RibbonTab::Home, t("Home"), true),
            (RibbonTab::Insert, t("Insert"), true),
            (RibbonTab::Slide, t("Slide"), !self.designing_overlay(cx)),
            (RibbonTab::Animations, t("Animations"), !layout),
            (RibbonTab::Format, t("Format"), true),
            (RibbonTab::Table, t("Table"), self.table_is_picked(cx)),
            (RibbonTab::View, t("View"), true),
        ]
        .into_iter()
        .filter(|(_, _, on)| *on)
        .map(|(tab, name, _)| (tab, name))
        .collect()
    }

    fn ribbon_tab(&self, cx: &gpui::App) -> RibbonTab {
        let offers = self.ribbon_offers(cx);
        let now = self.ui.ribbon;
        if offers.iter().any(|(tab, _)| *tab == now) {
            now
        } else {
            RibbonTab::Home
        }
    }

    /// The ribbon's tabs, for the bar with the name.
    pub(crate) fn ribbon_tabs(&self, cx: &mut Context<Self>) -> Div {
        let now = self.ribbon_tab(cx);
        let mut row = tab_row()
            // They don't take the keyboard from words being typed.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
        for (to, name) in self.ribbon_offers(cx) {
            row = row.child(
                tab(format!("ribbon-{name}"), None, name, now == to)
                    .flex_none()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.ribbon = to;
                        this.ui.menu = None;
                        cx.notify();
                    })),
            );
        }
        row
    }

    /// The tools of the open tab.
    pub(crate) fn ribbon(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        let bar = div()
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
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(self.undo_tools(cx));
        let groups = match self.ribbon_tab(cx) {
            RibbonTab::Home => self.home_tab(s, cx),
            RibbonTab::Insert => self.insert_tab(s, cx),
            RibbonTab::Slide => self.slide_tab(s, cx),
            RibbonTab::Animations => vec![self.animation_tools(self.one_picked(s, cx), cx)],
            RibbonTab::Format => self.format_tab(s, cx),
            RibbonTab::Table => self.table_tab(s, cx),
            RibbonTab::View => self.view_tab(cx),
        };
        groups
            .into_iter()
            .fold(bar, |bar, group| bar.child(divider()).child(group))
    }

    /// What is selected, when it is one thing.
    fn one_picked<'a>(&self, s: &'a Slide, cx: &gpui::App) -> Option<&'a Element> {
        match self.picked(cx)[..] {
            [one] => s.elements.get(one),
            _ => None,
        }
    }

    fn undo_tools(&self, cx: &mut Context<Self>) -> Div {
        let design = self.design.as_ref().expect("open");
        let (undo, redo) = (!design.undo.is_empty(), !design.redo.is_empty());
        tools(
            t("Undo"),
            div().child(
                tool("undo", "undo-2", tf("Undo ({})", &[&key("Z")]), false, undo)
                    .on_click(cx.listener(|this, _, _, cx| this.undo_redo(false, cx))),
            ),
            div().child(
                tool("redo", "redo-2", tf("Redo ({})", &[&key("Y")]), false, redo)
                    .on_click(cx.listener(|this, _, _, cx| this.undo_redo(true, cx))),
            ),
        )
    }

    // Home.

    fn home_tab(&self, s: &Slide, cx: &mut Context<Self>) -> Vec<Div> {
        let design = self.design.as_ref().expect("open");
        let selected = design.selected.and_then(|i| s.elements.get(i));
        let some = !self.picked(cx).is_empty();
        let arrange = self.arrange_menu(s, cx);
        vec![
            self.clipboard_tools(cx),
            self.font_tools(selected, cx),
            self.paragraph_tools(selected, cx),
            self.box_tools(selected, cx),
            tall(
                t("Arrange"),
                div().child(
                    self.drop_under(
                        "arrange",
                        add_tool("arrange-button", "bring-to-front", t("Arrange"), false)
                            .when(!some, |d| d.opacity(0.4))
                            .when(self.ui.menu.as_deref() != Some("arrange"), |d| {
                                d.tooltip(|_, cx| {
                                    tooltip_view(
                                        t("Order, group and align what is selected").into(),
                                        cx,
                                    )
                                })
                            }),
                        some,
                        arrange,
                        cx,
                    ),
                ),
            ),
        ]
    }

    fn clipboard_tools(&self, cx: &mut Context<Self>) -> Div {
        let can = self.can_copy(cx);
        tools(
            t("Clipboard"),
            div()
                .child(
                    tool(
                        "design-paste",
                        "clipboard-paste",
                        tf("Paste ({})", &[&key("V")]),
                        false,
                        true,
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.paste_design(false, window, cx)),
                    ),
                )
                .child(
                    tool(
                        "design-cut",
                        "scissors",
                        tf("Cut ({})", &[&key("X")]),
                        false,
                        can,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.copy_design(true, cx))),
                ),
            div()
                .child(
                    tool(
                        "design-paste-plain",
                        "clipboard-type",
                        tf(
                            "Paste as plain text ({}). The words take the look of the box they \
                             go into.",
                            &[&key("Shift+V")],
                        ),
                        false,
                        true,
                    )
                    .on_click(
                        cx.listener(|this, _, window, cx| this.paste_design(true, window, cx)),
                    ),
                )
                .child(
                    tool(
                        "design-copy",
                        "copy",
                        tf("Copy ({})", &[&key("C")]),
                        false,
                        can,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.copy_design(false, cx))),
                ),
        )
    }

    fn font_tools(&self, selected: Option<&Element>, cx: &mut Context<Self>) -> Div {
        let text = selected.and_then(Element::text_box);
        let is_box = text.is_some();
        let table = selected.and_then(|e| self.data_look(e, cx));
        let has_text = is_box || table.is_some();
        let look = match table {
            Some(look) => look,
            None => text.map(|t| self.chosen_look(t, cx)).unwrap_or_default(),
        };
        let style = text.map(|t| t.style.clone()).unwrap_or_default();
        let formatted =
            text.is_some_and(|t| t.runs.iter().any(|r| r.format != RunFormat::default()));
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
        tools(
            t("Font"),
            div()
                .child(self.font_menu(&look, has_text, cx))
                .child(self.size_menu(&look, has_text, cx))
                .child(self.size_step("text-larger", true, &look, has_text, cx))
                .child(self.size_step("text-smaller", false, &look, has_text, cx)),
            div()
                .child(flag(
                    "text-bold",
                    "bold",
                    tf("Bold ({})", &[&key("B")]),
                    look.bold,
                    Self::toggle_bold,
                    cx,
                ))
                .child(flag(
                    "text-italic",
                    "italic",
                    tf("Italic ({})", &[&key("I")]),
                    look.italic,
                    Self::toggle_italic,
                    cx,
                ))
                .child(flag(
                    "text-underline",
                    "underline",
                    tf("Underline ({})", &[&key("U")]),
                    look.underline,
                    Self::toggle_underline,
                    cx,
                ))
                .child(self.color_tool(
                    "words-color",
                    (HexTarget::Words, has_text.then_some(look.color)),
                    (t("Text color"), None),
                    has_text,
                    None,
                    cx,
                ))
                .child(self.color_tool(
                    "text-outline",
                    (HexTarget::Outline, style.outline),
                    (t("Text outline"), Some("letter-outline")),
                    is_box,
                    style.outline.map(|_| self.outline_width(&style, cx)),
                    cx,
                ))
                .child(self.color_tool(
                    "text-shadow",
                    (HexTarget::Shadow, style.shadow),
                    (t("Text shadow"), Some("letter-shadow")),
                    is_box,
                    is_box.then(|| self.shadow_choices(&style, cx)),
                    cx,
                ))
                .child(
                    tool(
                        "text-plain",
                        "format-clear",
                        t("Clear formatting: words with a font, size or color of their own get the \
                         look of the rest of the box"),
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
        )
    }

    fn paragraph_tools(&self, selected: Option<&Element>, cx: &mut Context<Self>) -> Div {
        let text = selected.and_then(Element::text_box);
        let has_text = text.is_some();
        // The words in a table's cells are placed with the same tools.
        let cells = selected.and_then(|e| {
            crate::table_edit::table_in(e)?;
            self.data_look(e, cx)
        });
        let placed = has_text || cells.is_some();
        let style = text.map(|t| t.style.clone()).or(cells).unwrap_or_default();
        let open = |id: &str| self.ui.menu.as_deref() == Some(id);
        // Sub-bullets are for the lines being typed or selected.
        let typing = self
            .design
            .as_ref()
            .is_some_and(|d| d.editing_words.is_some());
        let level = |id: &'static str, icon_name: &'static str, tip: &'static str| {
            let tip = if typing {
                tip
            } else {
                t("Click into the words first, then make a line a sub-bullet or take it back")
            };
            tool(id, icon_name, tip, false, typing)
        };
        let lists = [
            ("minus", t("No list"), ListKind::None),
            ("list", t("Bullets"), ListKind::Bullets),
            ("list-ordered", t("Numbers"), ListKind::Numbers),
        ]
        .map(|(icon, name, kind)| {
            let on = style.list == kind;
            (
                icon,
                name,
                on,
                move |this: &mut Self, cx: &mut Context<Self>| {
                    this.edit_text(cx, |t| t.style.list = kind)
                },
            )
        });
        let across = [
            ("align-left", t("Left"), HAlign::Left),
            ("align-center", t("Center"), HAlign::Center),
            ("align-right", t("Right"), HAlign::Right),
        ]
        .map(|(icon, name, at)| {
            let on = style.align == at;
            (
                icon,
                name,
                on,
                move |this: &mut Self, cx: &mut Context<Self>| {
                    this.align_cells(Some(at), None, cx);
                    this.edit_text(cx, |t| t.style.align = at)
                },
            )
        });
        let up_down = [
            ("align-start-horizontal", t("Top"), VAlign::Top),
            ("align-center-horizontal", t("Middle"), VAlign::Middle),
            ("align-end-horizontal", t("Bottom"), VAlign::Bottom),
        ]
        .map(|(icon, name, at)| {
            let on = style.valign == at;
            (
                icon,
                name,
                on,
                move |this: &mut Self, cx: &mut Context<Self>| {
                    this.align_cells(None, Some(at), cx);
                    this.edit_text(cx, |t| t.style.valign = at)
                },
            )
        });
        let now = |all: [(&'static str, bool); 3]| {
            all.into_iter()
                .find(|(_, on)| *on)
                .map_or(all[0].0, |a| a.0)
        };
        tools(
            t("Paragraph"),
            div()
                .child(self.look_menu(
                    "text-list",
                    menu_tool(
                        "text-list-button",
                        if style.list == ListKind::Numbers {
                            "list-ordered"
                        } else {
                            "list"
                        },
                        t(
                            "Bullets or numbers. Tab makes a sub-bullet, Ctrl+Enter a new line \
                         without one",
                        ),
                        (has_text && style.list != ListKind::None, open("text-list")),
                        has_text,
                    ),
                    has_text,
                    lists,
                    cx,
                ))
                .child(
                    level(
                        "text-level-less",
                        "indent-less",
                        t("One level up (Shift+Tab)"),
                    )
                    .when(typing, |d| {
                        d.on_click(cx.listener(|this, _, _, cx| this.indent(false, cx)))
                    }),
                )
                .child(
                    level("text-level-more", "indent-more", t("Sub-bullet (Tab)"))
                        .when(typing, |d| {
                            d.on_click(cx.listener(|this, _, _, cx| this.indent(true, cx)))
                        }),
                ),
            div()
                .child(self.look_menu(
                    "text-align",
                    menu_tool(
                        "text-align-button",
                        now([
                            (across[0].0, across[0].2),
                            (across[1].0, across[1].2),
                            (across[2].0, across[2].2),
                        ]),
                        t("Align text: left, center or right"),
                        (false, open("text-align")),
                        placed,
                    ),
                    placed,
                    across,
                    cx,
                ))
                .child(self.look_menu(
                    "text-valign",
                    menu_tool(
                        "text-valign-button",
                        now([
                            (up_down[0].0, up_down[0].2),
                            (up_down[1].0, up_down[1].2),
                            (up_down[2].0, up_down[2].2),
                        ]),
                        t("Align text: top, middle or bottom of its box"),
                        (false, open("text-valign")),
                        placed,
                    ),
                    placed,
                    up_down,
                    cx,
                ))
                .child(self.drop_under(
                    "line-spacing",
                    menu_tool(
                        "line-spacing-button",
                        "line-spacing",
                        t("Line spacing"),
                        (false, open("line-spacing")),
                        has_text,
                    ),
                    has_text,
                    self.spacing_menu(&style, cx),
                    cx,
                )),
        )
    }

    /// A button with three looks of a text box under it, each with its
    /// icon; the one the box has is marked.
    fn look_menu(
        &self,
        id: &'static str,
        button: Stateful<Div>,
        usable: bool,
        looks: [(
            &'static str,
            &'static str,
            bool,
            impl Fn(&mut Self, &mut Context<Self>) + Copy + 'static,
        ); 3],
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = div().min_w(px(140.0)).flex().flex_col();
        for (icon_name, name, on, set) in looks {
            list = list.child(
                div()
                    .id(name)
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .py(px(6.0))
                    .rounded_sm()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .hover(|s| s.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.menu = None;
                        set(this, cx);
                        cx.notify();
                    }))
                    .child(icon(icon_name, 16.0, theme::soft_white()))
                    .child(name),
            );
        }
        self.drop_under(id, button, usable, list.into_any_element(), cx)
    }

    // Insert.

    fn insert_tab(&self, s: &Slide, cx: &mut Context<Self>) -> Vec<Div> {
        // Into the words being typed or the selected box, if it has words of
        // its own.
        let into = self
            .one_picked(s, cx)
            .is_some_and(|e| e.text_box().is_some() && e.slot.is_none() && e.source.is_none());
        let variables = self
            .variable_names(cx)
            .into_iter()
            .map(|name| {
                choice(name.clone(), move |this: &mut Self, _, cx| {
                    let words = format!("{{{name}}}");
                    if into {
                        this.insert_words(&words, cx)
                    } else {
                        this.commit_typing(cx);
                        this.add_element(ElementKind::Text(TextBox::plain(&words)), NEW_WORDS, cx)
                    }
                })
            })
            .collect();
        let live = self
            .source_kinds(cx)
            .into_iter()
            .filter(|kind| *kind != Shows::Variable)
            .filter_map(|kind| {
                let (_, source) = self.sources_of(kind, cx).into_iter().next()?;
                Some(choice(kind.name(), move |this: &mut Self, _, cx| {
                    let source = source.clone();
                    this.commit_typing(cx);
                    this.add_element(ElementKind::Text(TextBox::plain("")), NEW_WORDS, cx);
                    this.edit_selected(cx, |e| e.set_source(Some(source)));
                }))
            })
            .collect();
        let charts = crate::data_page::CHARTS
            .map(|(look, _, name)| {
                choice(t(name), move |this: &mut Self, _, cx| {
                    this.add_data(look, cx)
                })
            })
            .into();
        let effects = lucerna_core::particles::EffectKind::ALL
            .map(|kind| {
                choice(
                    crate::visual_effects::name(kind),
                    move |this: &mut Self, _, cx| this.add_effect(kind, cx),
                )
            })
            .into();
        let has_effects = self.settings.read(cx).get().visual_effects;
        let shape = |id: &'static str,
                     icon_name: &'static str,
                     name: &'static str,
                     kind: ShapeKind,
                     cx: &mut Context<Self>| {
            add_tool(id, icon_name, name, false)
                .on_click(cx.listener(move |this, _, _, cx| this.add_shape(kind, cx)))
        };
        let mut groups =
            vec![
                tall(
                    t("Text"),
                    div()
                        .child(add_tool("add-text", "type", t("Text box"), false).on_click(
                            cx.listener(|this, _, window, cx| {
                                this.commit_typing(cx);
                                this.add_element(
                                    ElementKind::Text(TextBox::plain(t("New words"))),
                                    NEW_WORDS,
                                    cx,
                                );
                                if let Some(at) = this.design.as_ref().and_then(|d| d.selected) {
                                    this.edit_words(at, None, window, cx);
                                }
                            }),
                        ))
                        .child(self.menu_under(
                            "insert-variable",
                            add_tool("add-variable", "variable", t("Variable"), false).when(
                                self.ui.menu.as_deref() != Some("insert-variable"),
                                |d| {
                                    d.tooltip(|_, cx| {
                                        tooltip_view(
                                        t("Words that change by themselves: your own variables, or \
                                         the title, artist and other details of the music that \
                                         plays. While typing, { opens the same list.")
                                            .into(),
                                        cx,
                                    )
                                    })
                                },
                            ),
                            variables,
                            cx,
                        )),
                ),
                tall(
                    t("Live"),
                    div().child(self.menu_under(
                        "insert-live",
                        add_tool(
                            "add-live",
                            "clock",
                            if self.designing_layout(cx) {
                                t("Live content")
                            } else {
                                t("Clock")
                            },
                            false,
                        ),
                        live,
                        cx,
                    )),
                ),
                tall(
                    t("Pictures"),
                    div()
                        .child(
                            add_tool("add-picture", "image", t("Picture"), false)
                                .on_click(cx.listener(|this, _, _, cx| this.add_picture(cx))),
                        )
                        .child(add_tool("add-qr", "qr-code", t("QR code"), false).on_click(
                            cx.listener(|this, _, window, cx| this.add_qr_code(window, cx)),
                        )),
                ),
                tall(
                    t("Data"),
                    div()
                        .child(add_tool("add-table", "table", t("Table"), false).on_click(
                            cx.listener(|this, _, _, cx| this.add_data(DataLook::Table, cx)),
                        ))
                        .child(self.menu_under(
                            "insert-chart",
                            add_tool("add-chart", "chart-column", t("Chart"), false),
                            charts,
                            cx,
                        ))
                        .child(
                            add_tool("add-weather", "cloud-sun", t("Weather"), false).on_click(
                                cx.listener(|this, _, window, cx| this.open_weather(window, cx)),
                            ),
                        ),
                ),
                tall(
                    t("Shapes"),
                    div()
                        .child(shape(
                            "add-rectangle",
                            "square",
                            t("Rectangle"),
                            ShapeKind::Rectangle,
                            cx,
                        ))
                        .child(shape(
                            "add-rounded",
                            "corners",
                            t("Rounded"),
                            ShapeKind::RoundedRectangle,
                            cx,
                        ))
                        .child(shape(
                            "add-ellipse",
                            "circle",
                            t("Ellipse"),
                            ShapeKind::Ellipse,
                            cx,
                        ))
                        .child(shape("add-line", "slash", t("Line"), ShapeKind::Line, cx)),
                ),
            ];
        if has_effects {
            groups.push(tall(
                t("Effects"),
                div().child(self.menu_under(
                    "insert-effect",
                    add_tool("add-effect", "sparkles", t("Effect"), false),
                    effects,
                    cx,
                )),
            ));
        }
        groups
    }

    // Slide.

    fn slide_tab(&self, s: &Slide, cx: &mut Context<Self>) -> Vec<Div> {
        let color = match s.fill {
            Some(lucerna_core::Fill::Color(c)) => Some(c),
            _ => None,
        };
        let layout = self.designing_layout(cx);
        let behind = s.background.is_some();
        let mut groups = vec![tall(
            t("Background"),
            div()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .child(self.color_button("ribbon-slide-color", HexTarget::Slide, color, cx))
                        .child(div().text_size(px(11.0)).child(t("Background color"))),
                )
                .when(!layout, |d| {
                    d.child(
                        add_tool("slide-media", "image", t("Video or picture"), behind)
                            .on_click(cx.listener(|this, _, _, cx| this.choose_background(cx))),
                    )
                })
                .when(!layout && behind, |d| {
                    d.child(add_tool("slide-media-off", "x", t("Remove"), false).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.design_edit(cx, |s, _| s.background = None)
                        }),
                    ))
                })
                .child(
                    add_tool("slide-more", "blend", t("Gradient and playback"), false)
                        .tooltip(|_, cx| {
                            tooltip_view(
                                t("Opens the background\u{2019}s settings in the panel on the right: \
                                 a gradient of two colors, and how its video plays and fits")
                                    .into(),
                                cx,
                            )
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.commit_typing(cx);
                            this.select(None, cx)
                        })),
                ),
        )];
        if !self.designing_one(cx) {
            groups.push(self.transition_tools(s, cx));
            groups.push(self.timing_tools(s, cx));
        }
        groups
    }

    // Format.

    /// What puts the selected things in front of and behind others, and
    /// makes them a group.
    fn order_tools(&self, s: &Slide, cx: &mut Context<Self>) -> [Vec<Stateful<Div>>; 2] {
        let picked = self.picked(cx);
        let some = !picked.is_empty();
        let groups: Vec<_> = picked
            .iter()
            .filter_map(|i| s.elements.get(*i))
            .map(|e| e.group)
            .collect();
        let grouped =
            groups.first().is_some_and(Option::is_some) && groups.iter().all(|g| *g == groups[0]);
        let order = |id: &'static str,
                     icon_name: &'static str,
                     tip: &'static str,
                     by: Option<i32>,
                     front: bool,
                     cx: &mut Context<Self>| {
            tool(id, icon_name, tip, false, some).when(some, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| this.restack(by, front, cx)))
            })
        };
        let can_group = picked.len() >= 2 && !grouped;
        [
            vec![
                order(
                    "front",
                    "bring-to-front",
                    t("Bring to front"),
                    None,
                    true,
                    cx,
                ),
                order(
                    "forward",
                    "bring-forward",
                    t("Bring forward one step"),
                    Some(1),
                    true,
                    cx,
                ),
                tool(
                    "group",
                    "group",
                    if picked.len() >= 2 {
                        t("Group")
                    } else {
                        t("Group: select two or more things first (Shift+click)")
                    },
                    false,
                    can_group,
                )
                .when(can_group, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| this.group_picked(cx)))
                }),
            ],
            vec![
                order("back", "send-to-back", t("Send to back"), None, false, cx),
                order(
                    "backward",
                    "send-backward",
                    t("Send backward one step"),
                    Some(-1),
                    false,
                    cx,
                ),
                tool("ungroup", "ungroup", t("Ungroup"), false, grouped).when(grouped, |d| {
                    d.on_click(cx.listener(|this, _, _, cx| this.ungroup_picked(cx)))
                }),
            ],
        ]
    }

    /// What lines the selected things up and spaces them evenly: the left,
    /// middle and right with even gaps across, then top to bottom.
    fn align_tools(&self, cx: &mut Context<Self>) -> [Vec<Stateful<Div>>; 2] {
        let count = self.picked(cx).len();
        let to = if count > 1 {
            t("to each other")
        } else {
            t("to the slide")
        };
        let edge = |how: Align, name: &'static str, tip: &'static str, cx: &mut Context<Self>| {
            let tip = tf("{tip} {to}", &[&tip, &to]);
            tool(format!("arrange-{name}"), name, tip, false, count > 0).when(count > 0, |d| {
                d.on_click(
                    cx.listener(move |this, _, _, cx| this.arrange(cx, |rects| align(rects, how))),
                )
            })
        };
        let spread =
            |across: bool, name: &'static str, tip: &'static str, cx: &mut Context<Self>| {
                let can = count >= 3;
                let tip = if can {
                    tip.to_string()
                } else {
                    tf(
                        "{tip}: select three or more things first (Shift+click)",
                        &[&tip],
                    )
                };
                tool(format!("arrange-{name}"), name, tip, false, can).when(can, |d| {
                    d.on_click(cx.listener(move |this, _, _, cx| {
                        this.arrange(cx, |rects| space_evenly(rects, across))
                    }))
                })
            };
        [
            vec![
                edge(Align::Left, "align-start-vertical", t("Align left"), cx),
                edge(
                    Align::Center,
                    "align-center-vertical",
                    t("Align center"),
                    cx,
                ),
                edge(Align::Right, "align-end-vertical", t("Align right"), cx),
                spread(
                    true,
                    "align-horizontal-space-around",
                    t("Distribute horizontally"),
                    cx,
                ),
            ],
            vec![
                edge(Align::Top, "align-start-horizontal", t("Align top"), cx),
                edge(
                    Align::Middle,
                    "align-center-horizontal",
                    t("Align middle"),
                    cx,
                ),
                edge(Align::Bottom, "align-end-horizontal", t("Align bottom"), cx),
                spread(
                    false,
                    "align-vertical-space-around",
                    t("Distribute vertically"),
                    cx,
                ),
            ],
        ]
    }

    /// Whether everything selected can be rotated: pictures of the live
    /// screen and effects can't.
    fn can_turn(&self, s: &Slide, cx: &gpui::App) -> bool {
        let picked = self.picked(cx);
        !picked.is_empty()
            && !picked.iter().filter_map(|i| s.elements.get(*i)).any(|e| {
                e.source.as_ref().is_some_and(BoxContent::is_picture)
                    || matches!(e.kind, lucerna_core::ElementKind::Effect(_))
            })
    }

    fn turn_tools(&self, can: bool, cx: &mut Context<Self>) -> [Stateful<Div>; 2] {
        [
            (
                "rotate-left",
                "rotate-ccw",
                t("Rotate left 90\u{00b0}"),
                -90.0,
            ),
            (
                "rotate-right",
                "rotate-cw",
                t("Rotate right 90\u{00b0}"),
                90.0,
            ),
        ]
        .map(|(id, icon_name, tip, by)| {
            tool(id, icon_name, tip, false, can).when(can, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| this.turn_picked(Some(by), cx)))
            })
        })
    }

    /// Everything that arranges, for Home.
    fn arrange_menu(&self, s: &Slide, cx: &mut Context<Self>) -> gpui::AnyElement {
        let part = |name: &'static str, rows: Vec<Vec<Stateful<Div>>>| {
            div()
                .child(crate::ui::detail(name))
                .children(rows.into_iter().map(|row| div().flex().children(row)))
        };
        div()
            .p_2()
            .flex()
            .gap_4()
            .child(part(t("Order and group"), self.order_tools(s, cx).into()))
            .child(part(t("Align and distribute"), self.align_tools(cx).into()))
            .into_any_element()
    }

    fn format_tab(&self, s: &Slide, cx: &mut Context<Self>) -> Vec<Div> {
        let one = self.one_picked(s, cx).cloned();
        let selected = self
            .design
            .as_ref()
            .and_then(|d| d.selected)
            .and_then(|i| s.elements.get(i));
        let [order, group] = self.order_tools(s, cx);
        let [across, down] = self.align_tools(cx);
        let can = self.can_turn(s, cx);
        let [left, right] = self.turn_tools(can, cx);
        let angle = one
            .as_ref()
            .filter(|_| can)
            .map(|e| (e.turn, format!("{}\u{00b0}", e.turn)));
        vec![
            self.box_tools(selected, cx),
            tools(t("Arrange"), div().children(order), div().children(group)),
            tools(t("Align"), div().children(across), div().children(down)),
            tools(
                t("Rotate"),
                div().justify_center().child(left).child(right),
                div().child(self.number_box(
                    "place-turn",
                    angle,
                    1.0,
                    |this, to, cx| this.edit_selected(cx, |e| e.set_turn(to)),
                    cx,
                )),
            ),
            self.place_tools(one.as_ref(), cx),
        ]
    }

    /// A stepper, or its empty box while nothing is there to change.
    fn number_box(
        &self,
        id: &'static str,
        now: Option<(f32, String)>,
        step: f32,
        set: impl Fn(&mut Self, f32, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        match now {
            Some((value, shown)) => self.stepper(id, (value, step), shown, cx, set),
            None => div()
                .w(px(114.0))
                .h(px(30.0))
                .flex_none()
                .rounded_md()
                .border_1()
                .border_color(theme::line()),
        }
    }

    /// Where the selected thing is and how large.
    fn place_tools(&self, one: Option<&Element>, cx: &mut Context<Self>) -> Div {
        let percent = self.settings.read(cx).get().places_in_percent;
        let (wide, high) = FULL;
        let place = |name: &'static str,
                     tip: &'static str,
                     id: &'static str,
                     value: fn(&Rect) -> f32,
                     full: f32,
                     set: fn(&mut Rect, f32),
                     cx: &mut Context<Self>| {
            let whole = if percent { 100.0 } else { full };
            let now = one.map(|e| {
                let value = value(&e.bounds);
                let shown = if percent {
                    percent_of(value)
                } else {
                    tf("{} px", &[&format!("{:.0}", value * full)])
                };
                (value * whole, shown)
            });
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_1()
                .mr_2()
                .child(
                    div()
                        .id(id)
                        .w(px(14.0))
                        .text_size(px(12.0))
                        .text_color(theme::mist())
                        .tooltip(move |_, cx| tooltip_view(tip.into(), cx))
                        .child(name),
                )
                .child(self.number_box(
                    id,
                    now,
                    1.0,
                    move |this, to, cx| this.edit_selected(cx, |e| set(&mut e.bounds, to / whole)),
                    cx,
                ))
        };
        let measures = [(t("Pixels"), false), (t("Percent"), true)]
            .into_iter()
            .map(|(name, percent)| {
                choice(name, move |this: &mut Self, _, cx| {
                    this.settings
                        .update(cx, |s, cx| s.update(|s| s.places_in_percent = percent, cx));
                    cx.notify();
                })
            })
            .collect();
        tools(
            t("Position and size"),
            div()
                .child(place(
                    "X",
                    t("Distance from the slide's left edge"),
                    "place-left",
                    |b| b.x,
                    wide,
                    |b, to| b.x = to,
                    cx,
                ))
                .child(place(
                    "W",
                    t("Width"),
                    "place-width",
                    |b| b.width,
                    wide,
                    |b, to| b.width = to.max(0.01),
                    cx,
                ))
                .child(self.dropdown(
                    "places-in",
                    if percent { t("Percent") } else { t("Pixels") },
                    92.0,
                    measures,
                    cx,
                )),
            div()
                .child(place(
                    "Y",
                    t("Distance from the slide's top edge"),
                    "place-top",
                    |b| b.y,
                    high,
                    |b, to| b.y = to,
                    cx,
                ))
                .child(place(
                    "H",
                    t("Height"),
                    "place-height",
                    |b| b.height,
                    high,
                    |b, to| b.height = to.max(0.01),
                    cx,
                ))
                .child(crate::present::info(
                    "places-info",
                    t("Counted on a slide 1920 pixels wide and 1080 high, whatever the size of the \
                     screen. The arrow keys move things one pixel, with Shift ten."),
                )),
        )
    }

    // View.

    fn view_tab(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let show_rulers = !self.settings.read(cx).get().hide_rulers;
        let guides = vec![
            choice(t("Guide down the middle"), |this: &mut Self, _, cx| {
                this.add_middle_guide(true, cx)
            }),
            choice(t("Guide across the middle"), |this: &mut Self, _, cx| {
                this.add_middle_guide(false, cx)
            }),
            choice(t("Remove all guides"), |this: &mut Self, _, cx| {
                this.clear_guides(cx)
            }),
        ];
        let mut show = div()
            .child(
                add_tool("rulers", "ruler", t("Rulers"), show_rulers)
                    .tooltip(|_, cx| {
                        tooltip_view(
                            t("Rulers and guides. Drag a guide out of the ruler at the top or left.")
                                .into(),
                            cx,
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_rulers(cx))),
            )
            .child(self.menu_under(
                "guides",
                add_tool("guides-button", "guides", t("Guides"), false),
                guides,
                cx,
            ))
            .child(
                add_tool("snapping", "magnet", t("Snapping"), !self.no_snapping)
                    .tooltip(|_, cx| {
                        tooltip_view(
                            t("Things stick to guides, to the slide's middle and edges and to each \
                             other while you drag. Hold Alt to do the opposite for one drag.")
                                .into(),
                            cx,
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.no_snapping = !this.no_snapping;
                        cx.notify();
                    })),
            );
        let checks = !self.settings.read(cx).get().no_spell_check;
        show =
            show.child(
                add_tool("spell-check", "spell-check", t("Spelling"), checks)
                    .tooltip(|_, cx| {
                        tooltip_view(
                        t("Underlines misspelled words while you type. Right-click one for other \
                         spellings, or to add it to your dictionary.")
                            .into(),
                        cx,
                    )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.turn_spelling(!checks, cx))),
            );
        if !self.designing_one(cx) {
            let hidden = self.settings.read(cx).get().prepare_left_hidden;
            show = show.child(
                add_tool("view-left", "panel-left-close", t("Left bar"), !hidden)
                    .on_click(cx.listener(|this, _, _, cx| this.fold_prepare_left(cx))),
            );
        }
        vec![
            tall(t("Show"), show),
            tall(
                t("Zoom"),
                div()
                    .child(
                        add_tool("zoom-fit", "maximize", t("Fit slide"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_design(None, cx))),
                    )
                    .child(
                        add_tool("zoom-all", "zoom-out", t("Fit everything"), false)
                            .tooltip(|_, cx| {
                                tooltip_view(t("With what is parked beside the slide").into(), cx)
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.zoom_to_all(cx))),
                    ),
            ),
        ]
    }

    /// How large the slide is drawn, for the bar under it.
    pub(crate) fn zoom_tools(&self, cx: &mut Context<Self>) -> Div {
        let step = crate::slide_views::ZOOM_STEP;
        let zooms = std::iter::once(choice(t("Fit"), |this: &mut Self, _, cx| {
            this.zoom_design(None, cx)
        }))
        .chain([0.5_f32, 0.75, 1.5, 2.0, 3.0, 4.0].map(|to| {
            choice(
                format!("{:.0}%", to * 100.0),
                move |this: &mut Self, _, cx| this.zoom_design_to(to, cx),
            )
        }))
        .collect();
        let button = |id: &'static str, tip: &'static str, by: f32, cx: &mut Context<Self>| {
            tool(id, id, tip, false, true)
                .size(px(26.0))
                .on_click(cx.listener(move |this, _, _, cx| this.zoom_design(Some(by), cx)))
        };
        let shown = self
            .ui
            .design_zoom
            .map_or(t("Fit").to_string(), |z| format!("{:.0}%", z * 100.0));
        div()
            .flex()
            .flex_none()
            .items_center()
            .child(button(
                "zoom-out",
                t("Zoom out (Ctrl and the wheel)"),
                1.0 / step,
                cx,
            ))
            .child(self.dropdown("design-zoom", shown, 100.0, zooms, cx))
            .child(button(
                "zoom-in",
                t("Zoom in (Ctrl and the wheel)"),
                step,
                cx,
            ))
    }

    /// Folds Prepare's left bar away, or brings it back.
    pub(crate) fn fold_prepare_left(&mut self, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, cx| {
            s.update(|s| s.prepare_left_hidden = !s.prepare_left_hidden, cx)
        });
        cx.notify();
    }

    /// When the next slide comes by itself, and the sound that plays.
    fn timing_tools(&self, s: &Slide, cx: &mut Context<Self>) -> Div {
        let sound = s.cue.audio.clone();
        let next = s.cue.next_after_sound;
        tools(
            t("Timing"),
            div()
                .gap_2()
                .child(label(t("Next slide after")))
                .child(div().w(px(60.0)).flex().child(self.boxed_field(
                    Field::NextAfter(None),
                    &crate::slide_menu::next_after_text(s.cue.next_after_ms),
                    t("Off##next slide"),
                    cx,
                )))
                .child(label(t("seconds"))),
            div()
                .gap_2()
                .child(label(t("Play sound")))
                .child(self.sound_button(sound.as_deref(), cx))
                .children(sound.is_some().then(|| {
                    switch("slide-sound-next", t("Next slide when it ends"), next).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.design_edit(cx, |s, _| s.cue.next_after_sound = !next)
                        }),
                    )
                })),
        )
    }
}
