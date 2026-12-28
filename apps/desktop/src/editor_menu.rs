//! The right-click menu in the slide editor: the tools used most for what is
//! under the pointer. All of them are in the ribbon or the right bar too.

use crate::language::t;
use gpui::{Context, Div, MouseDownEvent, Stateful, Window, div, prelude::*, px};
use lucerna_core::{
    DataLook, Element, ElementKind, HAlign, PictureFit, Rect, Slide, TextBox, qr_text,
};

use crate::{
    designer::rgb,
    operator::OperatorWindow,
    present::tooltip_view,
    ribbon::NEW_WORDS,
    slide,
    slide_editor::HexTarget,
    table_edit::table_in,
    theme,
    toolbar::{COLORS, tool},
    ui::{ContextRow, Popover, context_line, context_row},
};

/// The colors of [`COLORS`] a shape's menu offers: the first of every other
/// column, and the brights.
const QUICK: [usize; 8] = [0, 7, 8, 10, 11, 12, 13, 14];

/// What a menu is called, for the thing it is about.
fn title_of(e: &Element) -> &'static str {
    match &e.kind {
        _ if e.source.is_some() => t("Live box"),
        ElementKind::Text(_) => t("Text box"),
        ElementKind::Picture(p) if qr_text(&p.path).is_some() => t("QR code"),
        ElementKind::Picture(_) => t("Picture"),
        ElementKind::Shape(_) => t("Shape"),
        ElementKind::Effect(_) => t("Effect"),
        ElementKind::Data(d) if d.look == DataLook::Table => t("Table"),
        ElementKind::Data(_) => t("Chart"),
    }
}

impl OperatorWindow {
    /// A right-click on the slide: selects what is there, if it isn't
    /// selected yet, and opens its menu.
    pub(crate) fn open_editor_menu(
        &mut self,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let Some(slide) = self.typed_slide(cx) else {
            return;
        };
        let under = (0..slide.elements.len()).rev().find(|i| {
            let e2 = &slide.elements[*i];
            !e2.hidden && self.is_on(e2.bounds, e2.turn, e.position)
        });
        let typing = self.design.as_ref().and_then(|d| d.editing_words);
        let Some(index) = under else {
            self.select(None, cx);
            window.focus(&self.focus, cx);
            let rows = self.slide_rows(&slide);
            return self.open_context(e.position, t("Slide"), rows, cx);
        };
        let element = &slide.elements[index];
        if table_in(element).is_some() {
            // The menu is about the cell under the pointer, or about all the
            // selected ones when it is one of them.
            let cell = self.cell_at(element, e.position).unwrap_or_default();
            let inside = self
                .picked_cells(cx)
                .is_some_and(|(at, range)| at == index && range.has(cell.0, cell.1));
            if !inside {
                self.click_cell(index, Some(e.position), window, cx);
            }
        } else if typing != Some(index) && !self.picked(cx).contains(&index) {
            self.select(Some(index), cx);
            window.focus(&self.focus, cx);
        }
        let several = self.picked(cx).len() > 1;
        let title = if several {
            t("Selected things")
        } else {
            title_of(element)
        };
        let rows = self.element_rows(index, element, &slide, cx);
        self.open_context(e.position, title, rows, cx);
        if let Some(menu) = self.ui.context.as_mut() {
            menu.tools = true;
        }
    }

    fn slide_rows(&self, slide: &Slide) -> Vec<ContextRow> {
        let mut rows = vec![
            context_row("clipboard-paste", t("Paste"), |this, window, cx| {
                this.paste_design(false, window, cx)
            }),
            context_row("maximize", t("Select everything"), |this, _, cx| {
                this.select_all(cx)
            }),
            context_line(),
            context_row("type", t("Add a text box"), |this, _, cx| {
                this.add_element(ElementKind::Text(TextBox::plain("")), NEW_WORDS, cx)
            }),
            context_row("image", t("Add a picture\u{2026}"), |this, _, cx| {
                this.add_picture(cx)
            }),
            context_line(),
            context_row(
                "video",
                t("Background video or picture\u{2026}"),
                |this, _, cx| this.choose_background(cx),
            ),
        ];
        if slide.background.is_some() {
            rows.push(context_row(
                "x",
                t("Remove the background"),
                |this, _, cx| this.design_edit(cx, |s, _| s.background = None),
            ));
        }
        rows
    }

    fn element_rows(
        &self,
        index: usize,
        element: &Element,
        slide: &Slide,
        cx: &Context<Self>,
    ) -> Vec<ContextRow> {
        let picked = self.picked(cx);
        let several = picked.len() > 1;
        let typing = self
            .design
            .as_ref()
            .is_some_and(|d| d.editing_words.is_some());
        let mut rows = Vec::new();
        if self.can_copy(cx) {
            rows.push(context_row("scissors", t("Cut"), |this, _, cx| {
                this.copy_design(true, cx)
            }));
            rows.push(context_row("copy", t("Copy"), |this, _, cx| {
                this.copy_design(false, cx)
            }));
        }
        rows.push(context_row(
            "clipboard-paste",
            t("Paste"),
            |this, window, cx| this.paste_design(false, window, cx),
        ));
        if typing {
            rows.push(context_row(
                "clipboard-type",
                t("Paste as plain text"),
                |this, window, cx| this.paste_design(true, window, cx),
            ));
        }
        if !several {
            let own = self.own_rows(index, element, typing, cx);
            if !own.is_empty() {
                rows.push(context_line());
            }
            rows.extend(own);
        }
        // While words are typed, the menu is about them.
        if typing && table_in(element).is_none() {
            return rows;
        }
        rows.push(context_line());
        if table_in(element).is_none() || several {
            rows.push(context_row("plus", t("Duplicate"), |this, _, cx| {
                this.duplicate_selected(cx)
            }));
        }
        if !several {
            rows.push(context_row(
                "bring-to-front",
                t("Bring to front"),
                |this, _, cx| this.restack(None, true, cx),
            ));
            rows.push(context_row(
                "send-to-back",
                t("Send to back"),
                |this, _, cx| this.restack(None, false, cx),
            ));
        }
        let group = |i: &usize| slide.elements.get(*i).and_then(|e| e.group);
        let first = picked.first().and_then(group);
        if first.is_some() && picked.iter().all(|i| group(i) == first) {
            rows.push(context_row("ungroup", t("Ungroup"), |this, _, cx| {
                this.ungroup_picked(cx)
            }));
        } else if several {
            rows.push(context_row("group", t("Group"), |this, _, cx| {
                this.group_picked(cx)
            }));
        }
        let locked = element.locked;
        rows.push(context_row(
            if locked { "lock-open" } else { "lock" },
            if locked {
                t("Unlock")
            } else {
                t("Lock in place")
            },
            move |this, _, cx| this.edit_picked(cx, |e| e.locked = !locked),
        ));
        rows.push(context_row(
            "trash-2",
            if table_in(element).is_some() && !several {
                t("Delete the table")
            } else {
                t("Delete")
            },
            |this, window, cx| {
                // Of a table all of it goes, not only what is in the cells.
                this.leave_cells(cx);
                window.focus(&this.focus, cx);
                this.delete_selected(cx)
            },
        ));
        rows
    }

    /// The rows only this kind of thing has.
    fn own_rows(
        &self,
        index: usize,
        element: &Element,
        typing: bool,
        cx: &Context<Self>,
    ) -> Vec<ContextRow> {
        match &element.kind {
            _ if element.source.is_some() => Vec::new(),
            ElementKind::Text(_) if typing => Vec::new(),
            ElementKind::Text(_) => vec![context_row(
                "pencil",
                t("Edit the words"),
                move |this, window, cx| this.edit_words(index, None, window, cx),
            )],
            ElementKind::Picture(p) if qr_text(&p.path).is_some() => Vec::new(),
            ElementKind::Picture(p) => {
                let whole = p.fit == PictureFit::Fit;
                vec![
                    context_row("image", t("Change the picture\u{2026}"), |this, _, cx| {
                        this.choose_file(t("Use this picture"), cx, |this, path, cx| {
                            this.edit_picture(cx, |p| {
                                p.path = path;
                                p.crop = Rect::FULL;
                            })
                        })
                    }),
                    context_row(
                        "crop",
                        if whole {
                            t("Fill its box")
                        } else {
                            t("Show the whole picture")
                        },
                        move |this, _, cx| {
                            this.edit_picture(cx, |p| {
                                p.fit = if whole {
                                    PictureFit::Fill
                                } else {
                                    PictureFit::Fit
                                }
                            })
                        },
                    ),
                    context_row(
                        "maximize",
                        t("Make it as large as the slide"),
                        |this, _, cx| {
                            this.edit_selected(cx, |e| {
                                e.turn = 0.0;
                                e.bounds = Rect::FULL;
                            })
                        },
                    ),
                ]
            }
            ElementKind::Shape(_) => Vec::new(),
            ElementKind::Data(d) if d.look == DataLook::Table => {
                // The rows of a file's table are changed in that file.
                if !d.file.is_empty() {
                    return Vec::new();
                }
                let add = |icon: &'static str, name: &'static str, column: bool, after: bool| {
                    context_row(icon, name, move |this, _, cx| {
                        this.and_go_on(cx, |this, cx| this.insert_lines(column, after, cx))
                    })
                };
                let take = |icon: &'static str, name: &'static str, column: bool| {
                    context_row(icon, name, move |this, _, cx| {
                        this.and_go_on(cx, |this, cx| this.remove_picked_lines(column, cx))
                    })
                };
                let mut rows = vec![
                    add("row-above", t("Insert a row above"), false, false),
                    add("row-below", t("Insert a row below"), false, true),
                    add("column-left", t("Insert a column to the left"), true, false),
                    add(
                        "column-right",
                        t("Insert a column to the right"),
                        true,
                        true,
                    ),
                    context_line(),
                ];
                let (high, wide) = lucerna_core::DataBox::shape_of(&d.rows);
                if high > 1 {
                    rows.push(take("row-delete", t("Delete the row"), false));
                }
                if wide > 1 {
                    rows.push(take("column-delete", t("Delete the column"), true));
                }
                let (join, split) = self.can_merge(d, cx);
                if join {
                    rows.push(context_row(
                        "cells-merge",
                        t("Merge cells"),
                        |this, _, cx| this.merge_picked(cx),
                    ));
                }
                if split {
                    rows.push(context_row(
                        "cells-split",
                        t("Split cells"),
                        |this, _, cx| this.split_picked(cx),
                    ));
                }
                rows
            }
            ElementKind::Data(_) => {
                vec![context_row("table", t("Edit the cells"), |this, _, _| {
                    this.ui.popover = Some(Popover::Cells)
                })]
            }
            ElementKind::Effect(_) => Vec::new(),
        }
    }

    /// The tools above the rows of the editor's menu, which stays open for
    /// the next one: for words how they look, for a shape its color.
    pub(crate) fn editor_menu_tools(&self, cx: &mut Context<Self>) -> Option<Div> {
        let slide = self.typed_slide(cx)?;
        let element = slide.elements.get(self.design.as_ref()?.selected?)?;
        let bar = div().flex().items_center().px_1().pb_1();
        if let ElementKind::Shape(shape) = &element.kind {
            return Some(bar.gap_1().px_2().children(QUICK.map(|n| {
                let color = rgb(COLORS[n]);
                self.swatch(n, color, shape.fill == Some(color), cx)
            })));
        }
        let look = match self.data_look(element, cx) {
            Some(look) => look,
            None => self.chosen_look(element.text_box()?, cx),
        };
        type Run = fn(&mut OperatorWindow, &mut Context<OperatorWindow>);
        let flags: [(&'static str, &'static str, bool, Run); 3] = [
            ("bold", t("Bold"), look.bold, Self::toggle_bold),
            ("italic", t("Italic"), look.italic, Self::toggle_italic),
            (
                "underline",
                t("Underline"),
                look.underline,
                Self::toggle_underline,
            ),
        ];
        let sides = [
            ("align-left", t("Align left"), HAlign::Left),
            ("align-center", t("Align center"), HAlign::Center),
            ("align-right", t("Align right"), HAlign::Right),
        ];
        Some(
            bar.child(self.size_step("text-smaller", false, &look, true, cx))
                .child(self.size_step("text-larger", true, &look, true, cx))
                .children(flags.map(|(name, tip, on, run)| {
                    tool(format!("menu-{name}"), name, tip, on, true)
                        .on_click(cx.listener(move |this, _, _, cx| run(this, cx)))
                }))
                .children(sides.map(|(name, tip, side)| {
                    tool(format!("menu-{name}"), name, tip, look.align == side, true).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.align_cells(Some(side), None, cx);
                            this.edit_text(cx, |t| t.style.align = side);
                        }),
                    )
                })),
        )
    }

    fn swatch(
        &self,
        n: usize,
        color: lucerna_core::Color,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(("menu-color", n))
            .size(px(20.0))
            .rounded_sm()
            .border_1()
            .border_color(if on {
                theme::preview_blue()
            } else {
                theme::line_strong()
            })
            .bg(slide::hsla(color))
            .cursor_pointer()
            .tooltip(|_, cx| tooltip_view(t("Color of the shape").into(), cx))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.apply_color(HexTarget::ShapeInside, Some(color), cx)
            }))
    }
}
