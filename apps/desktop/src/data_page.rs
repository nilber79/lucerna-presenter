//! Tables and charts in the designer: adding them, their settings, and the
//! box their cells are typed in.

use crate::language::{t, tf, tr};
use gpui::{
    AnyElement, Context, Div, ElementId, PathPromptOptions, Window, div, prelude::*, px, relative,
};
use lucerna_core::{DataBox, DataLook, ElementKind, Rect, cells_from_text};

use crate::{
    designer::{file_name, line},
    operator::OperatorWindow,
    sheets::{self, MOST_COLUMNS, MOST_ROWS},
    slide_editor::HexTarget,
    theme,
    ui::{Field, Popover, choice, detail, float, heading, icon_button, push_button, switch},
};

/// The kinds of charts, with their icons and names.
pub(crate) const CHARTS: [(DataLook, &str, &str); 4] = [
    (DataLook::Columns, "chart-column", tr!("Column chart")),
    (DataLook::Bars, "chart-bar", tr!("Bar chart")),
    (DataLook::Line, "chart-line", tr!("Line chart")),
    (DataLook::Pie, "chart-pie", tr!("Pie chart")),
];

/// The icon and name of a look.
pub(crate) fn look_of(look: DataLook) -> (&'static str, &'static str) {
    CHARTS
        .iter()
        .find(|(kind, _, _)| *kind == look)
        .map_or(("table", t("Table")), |(_, icon, name)| (icon, t(name)))
}

/// The width of a cell in the box, in pixels.
const CELL: f32 = 118.0;

impl OperatorWindow {
    /// Adds a table or chart and opens its cells.
    pub(crate) fn add_data(&mut self, look: DataLook, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        let data = DataBox {
            look,
            ..DataBox::default()
        };
        let place = Rect::new(0.15, 0.2, 0.7, 0.6);
        self.add_element(ElementKind::Data(data), place, cx);
        if look == DataLook::Table {
            // Its cells are typed on the slide.
            self.ui.ribbon = crate::ribbon::RibbonTab::Table;
        } else {
            self.ui.popover = Some(Popover::Cells);
        }
        cx.notify();
    }

    pub(crate) fn edit_data(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut DataBox)) {
        self.edit_selected(cx, |e| {
            if let ElementKind::Data(data) = &mut e.kind {
                change(data);
            }
        });
    }

    /// The selected table or chart.
    fn picked_data(&self, cx: &gpui::App) -> Option<DataBox> {
        let at = self.design.as_ref()?.selected?;
        match &self.design_slide(cx)?.elements.get(at)?.kind {
            ElementKind::Data(data) => Some(data.clone()),
            _ => None,
        }
    }

    /// Has the selected table or chart follow `file`, a file or address.
    /// What is read now is kept with the slide too, for when it is gone.
    pub(crate) fn follow_sheet(&mut self, file: String, cx: &mut Context<Self>) {
        let from = file.clone();
        self.edit_data(cx, |d| d.file = from);
        let from = file.clone();
        let work = cx.background_spawn(async move { sheets::read(&from) });
        cx.spawn(async move |this, cx| {
            let read = work.await;
            let _ = this.update(cx, |this, cx| {
                sheets::keep(&file, read.clone(), None);
                let same = this.picked_data(cx).is_some_and(|d| d.file == file);
                if let (Ok(rows), true) = (read, same) {
                    this.edit_data(cx, |d| d.rows = rows);
                }
                cx.refresh_windows();
            });
        })
        .detach();
    }

    fn pick_sheet(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Use this CSV file").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.follow_sheet(path.to_string_lossy().into_owned(), cx)
                });
            }
        })
        .detach();
    }

    /// Back to cells that are typed: the ones shown last.
    fn own_cells(&mut self, cx: &mut Context<Self>) {
        self.edit_data(cx, |d| {
            d.rows = sheets::rows(d);
            d.file.clear();
        });
    }

    /// A cell was typed.
    pub(crate) fn cell_typed(
        &mut self,
        row: usize,
        column: usize,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        self.edit_data(cx, |d| {
            if let Some(row) = d.rows.get_mut(row) {
                if row.len() <= column {
                    row.resize(column + 1, String::new());
                }
                row[column] = text.to_string();
            }
        });
    }

    /// Puts the cells copied from a spreadsheet in the place of these.
    fn paste_cells(&mut self, cx: &mut Context<Self>) {
        let copied = cx.read_from_clipboard().and_then(|c| c.text());
        let mut rows = cells_from_text(&copied.unwrap_or_default());
        rows.truncate(MOST_ROWS);
        for row in &mut rows {
            row.truncate(MOST_COLUMNS);
        }
        if rows.is_empty() {
            let told = t("Copy the cells in your spreadsheet first, then click Paste cells");
            self.document
                .update(cx, |d, cx| d.tell(told.to_string(), cx));
            return;
        }
        self.edit_data(cx, |d| d.rows = rows);
    }

    pub(crate) fn data_settings(&self, panel: Div, data: &DataBox, cx: &mut Context<Self>) -> Div {
        let looks = std::iter::once((DataLook::Table, "table", t("Table")))
            .chain(CHARTS)
            .map(|(look, _, name)| {
                choice(t(name), move |this: &mut Self, _, cx| {
                    this.edit_data(cx, |d| d.look = look)
                })
            })
            .collect();
        let address = data.file.starts_with("http");
        let from = match data.file.as_str() {
            "" => t("Typed here"),
            _ if address => t("Web address"),
            _ => t("CSV file"),
        };
        let sources = vec![
            choice(t("Typed here"), |this: &mut Self, _, cx| this.own_cells(cx)),
            choice(t("CSV file\u{2026}"), |this: &mut Self, _, cx| {
                this.pick_sheet(cx)
            }),
            choice(
                t("Web address\u{2026}"),
                move |this: &mut Self, window, cx| {
                    if !address {
                        this.own_cells(cx);
                        this.edit_data(cx, |d| d.file = "https://".into());
                    }
                    let file = this.picked_data(cx).map(|d| d.file).unwrap_or_default();
                    this.edit_field(Field::SheetAddress, &file, window, cx);
                },
            ),
        ];
        let chart = data.look != DataLook::Table;
        panel
            .child(line(
                t("Show as"),
                self.dropdown("data-look", look_of(data.look).1, 150.0, looks, cx),
            ))
            .child(line(
                t("Cells from"),
                self.dropdown("data-from", from, 150.0, sources, cx),
            ))
            .when(address, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(self.boxed_field(Field::SheetAddress, &data.file, "https://", cx))
                        .child(crate::present::info(
                            "sheet-about",
                            t(
                                "The address of a CSV file, or the link to a Google sheet that \
                             anyone with the link can see. Lucerna looks for changes every \
                             minute.",
                            ),
                        )),
                )
            })
            .when(!address && !data.file.is_empty(), |d| {
                d.child(detail(file_name(&data.file)).truncate())
            })
            .children(sheets::trouble(&data.file).map(|why| {
                detail(tf("{why} The slide shows the last cells.", &[&why]))
                    .text_color(theme::alert())
            }))
            // A table's cells are typed in on the slide.
            .when(chart, |d| {
                d.child(
                    push_button(
                        "data-cells",
                        Some("table"),
                        if data.file.is_empty() {
                            t("Edit all cells")
                        } else {
                            t("See the cells")
                        },
                        false,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ui.popover = Some(Popover::Cells);
                        cx.notify();
                    })),
                )
            })
            // The rest of a table is in the ribbon.
            .when(chart, |d| {
                d.child(
                    switch("data-heading", t("First row has names"), data.heading).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.edit_data(cx, |d| d.heading = !d.heading)
                        }),
                    ),
                )
                .child(
                    switch("data-numbers", t("Show the numbers"), data.numbers).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.edit_data(cx, |d| d.numbers = !d.numbers)
                        }),
                    ),
                )
                .child(line(
                    t("First color"),
                    self.color_button("data-color", HexTarget::Data, Some(data.color), cx),
                ))
            })
    }

    /// The box with the cells of the selected table or chart.
    pub(crate) fn cells_popover(&self, cx: &mut Context<Self>) -> Div {
        let Some(data) = self.picked_data(cx) else {
            return float().child(detail(t("Select a table or chart first.")).p_4());
        };
        let rows = sheets::rows(&data);
        let own = data.file.is_empty();
        let wide = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let mut grid = div()
            .id("data-grid")
            .max_h(px((f32::from(self.viewport.height) - 330.0).max(160.0)))
            .overflow_scroll()
            .flex()
            .flex_col();
        for (r, row) in rows.iter().enumerate() {
            let head = data.heading && r == 0;
            let mut across = div().flex().flex_none().items_center();
            for c in 0..wide {
                let text = row.get(c).map_or("", String::as_str);
                across = across.child(
                    div()
                        .flex_none()
                        .w(px(CELL))
                        .h(px(34.0))
                        .border_1()
                        .border_color(theme::line_strong())
                        .when(head, |d| d.bg(theme::line()))
                        .child(self.cell(r, c, text, own, cx)),
                );
            }
            if own {
                across = across.child(self.cell_remover(format!("row-{r}"), rows.len() > 1, cx, {
                    move |d| d.remove_lines(false, (r, r))
                }));
            }
            grid = grid.child(across);
        }
        if own && wide > 1 {
            let mut under = div().flex().flex_none();
            for c in 0..wide {
                under = under.child(div().flex_none().w(px(CELL)).flex().justify_center().child(
                    self.cell_remover(format!("column-{c}"), true, cx, move |d| {
                        d.remove_lines(true, (c, c))
                    }),
                ));
            }
            grid = grid.child(under);
        }
        let about = match (own, data.look) {
            (false, _) => t(
                "These cells come from a file or web address, and are changed there. To change \
                 them here, set \u{201c}Cells from\u{201d} to \u{201c}Typed here\u{201d}.",
            ),
            (true, DataLook::Table) => t("Click a cell to type. Tab goes to the next one."),
            (true, DataLook::Pie) => t(
                "The first column has the names and the second the numbers. Tab goes to the next \
                 cell.",
            ),
            (true, _) => t(
                "The first column has the names. Each column after it is a color in the chart. \
                 Tab goes to the next cell.",
            ),
        };
        float()
            .top(px(170.0))
            .left(px(10.0))
            .max_w(relative(0.75))
            .min_w(px(420.0))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        heading(tf(
                            "Cells of the {}",
                            &[&look_of(data.look).1.to_lowercase()],
                        ))
                        .flex_1(),
                    )
                    .child(
                        icon_button("cells-close", "x", t("Close"), false, true)
                            .size(px(28.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ui.popover = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(detail(about))
            .child(grid)
            .when(own, |d| {
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .when(rows.len() < MOST_ROWS, |d| {
                            d.child(
                                push_button("cells-row", Some("plus"), t("Row"), false).on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.edit_data(cx, |d| {
                                            let last = d.rows.len();
                                            d.insert_line(false, last, last - 1)
                                        })
                                    }),
                                ),
                            )
                        })
                        .when(wide < MOST_COLUMNS, |d| {
                            d.child(
                                push_button("cells-column", Some("plus"), t("Column"), false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.edit_data(cx, |d| d.insert_line(true, wide, wide - 1))
                                    })),
                            )
                        })
                        .child(
                            push_button(
                                "cells-paste",
                                Some("clipboard-paste"),
                                t("Paste cells from a spreadsheet"),
                                false,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.paste_cells(cx))),
                        ),
                )
            })
    }

    /// One cell: its words, or the text box while it is typed in.
    fn cell(
        &self,
        row: usize,
        column: usize,
        text: &str,
        own: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let place = div()
            .id(ElementId::Name(format!("cell-{row}-{column}").into()))
            .size_full()
            .px_2()
            .flex()
            .items_center();
        if !own {
            return place
                .child(div().truncate().child(text.to_string()))
                .into_any_element();
        }
        let field = Field::Cell(row, column);
        self.on_screen(&field, text);
        if self.ui.field.as_ref() == Some(&field) {
            return div()
                .size_full()
                .child(self.field_editor.clone())
                .into_any_element();
        }
        let value = text.to_string();
        place
            .cursor_text()
            .hover(|s| s.bg(theme::selected()))
            .child(div().truncate().child(value.clone()))
            .on_click(cx.listener(move |this, _, window: &mut Window, cx| {
                this.edit_field(field.clone(), &value, window, cx)
            }))
            .into_any_element()
    }

    /// The small button that takes a row or column out.
    fn cell_remover(
        &self,
        id: String,
        can: bool,
        cx: &mut Context<Self>,
        take: impl Fn(&mut DataBox) + 'static,
    ) -> AnyElement {
        let what = if id.starts_with("row") {
            t("Delete this row")
        } else {
            t("Delete this column")
        };
        icon_button(format!("cells-{id}"), "x", what, false, can)
            .size(px(24.0))
            .when(can, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| this.edit_data(cx, &take)))
            })
            .into_any_element()
    }
}
