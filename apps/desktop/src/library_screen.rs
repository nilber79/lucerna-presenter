//! The Library screen: everything Lucerna keeps, one section each, in the
//! list at the left. This file has the list, the runs of show (as a table
//! or a calendar) and the presentations; the other sections are in their
//! own files.

use gpui::{AnyElement, Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px, size};
use lucerna_storage::shows::ShowEntry;

use crate::{
    icons::icon,
    operator::{OperatorWindow, Screen},
    shell::{changed_on, show_date, today},
    slide, theme,
    ui::{Field, context_row, detail, heading, icon_button, pill, push_button, search_box},
};

/// The Library's sections, in order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Section {
    #[default]
    Shows,
    Presentations,
    Media,
    Playlists,
    Templates,
    Layouts,
    Timers,
    Messages,
    Overlays,
    Actions,
    Variables,
    Usage,
    Shortcuts,
}

impl Section {
    const ALL: [Section; 13] = [
        Section::Shows,
        Section::Presentations,
        Section::Media,
        Section::Playlists,
        Section::Templates,
        Section::Layouts,
        Section::Timers,
        Section::Messages,
        Section::Overlays,
        Section::Actions,
        Section::Variables,
        Section::Usage,
        Section::Shortcuts,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::Shows => "Runs of show",
            Section::Presentations => "Presentations",
            Section::Media => "Media",
            Section::Playlists => "Playlists",
            Section::Templates => "Templates",
            Section::Layouts => "Layouts",
            Section::Timers => "Timers",
            Section::Messages => "Messages",
            Section::Overlays => "Overlays",
            Section::Actions => "Actions",
            Section::Variables => "Variables",
            Section::Usage => "Song usage",
            Section::Shortcuts => "Shortcuts",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Shows => "calendar",
            Section::Presentations => "file-text",
            Section::Media => "image",
            Section::Playlists => "list-video",
            Section::Templates => "palette",
            Section::Layouts => "layout-dashboard",
            Section::Timers => "timer",
            Section::Messages => "message-square",
            Section::Overlays => "layers",
            Section::Actions => "zap",
            Section::Variables => "variable",
            Section::Usage => "history",
            Section::Shortcuts => "keyboard",
        }
    }
}

/// The frame of a section: its title and buttons, then what is in it.
pub(crate) fn page(title: &'static str, tip: &'static str) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .child(
            div()
                .flex_none()
                .text_size(px(20.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(crate::present::info(title, tip))
}

/// A column at the right of a section, for what is picked in it.
pub(crate) fn side(id: &'static str, width: f32) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(width))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .gap_4()
        .p_5()
        .bg(theme::deep_navy())
        .border_l_1()
        .border_color(theme::line())
        .overflow_y_scroll()
}

/// A setting's name with the setting beside it.
pub(crate) fn labeled(label: &'static str, setting: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .child(
            div()
                .w(px(110.0))
                .flex_none()
                .text_size(px(13.0))
                .text_color(theme::mist())
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .child(setting),
        )
}

impl OperatorWindow {
    /// Opens a section of the Library.
    pub(crate) fn go_to(&mut self, section: Section, cx: &mut Context<Self>) {
        self.screen = Screen::Library;
        self.ui.section = section;
        self.ui.popover = None;
        self.ui.picked_id = None;
        self.ui.picked_name = None;
        self.ui.show_filter = None;
        self.ui.keys_note = None;
        self.stop_listening(cx);
        self.show_search.update(cx, |e, cx| e.set_text("", cx));
        self.document.update(cx, |d, cx| {
            d.reload_shows(cx);
            d.reload_library(cx);
        });
        cx.notify();
    }

    pub(crate) fn library_screen(&mut self, cx: &mut Context<Self>) -> Div {
        let body: AnyElement = match self.ui.section {
            Section::Shows => self.shows_section(cx).into_any_element(),
            Section::Presentations => self.presentations_section(cx).into_any_element(),
            Section::Media => self.media_screen(cx).into_any_element(),
            Section::Playlists => self.playlists_section(cx).into_any_element(),
            Section::Templates => self.templates_section(cx).into_any_element(),
            Section::Layouts => self.layouts_section(cx).into_any_element(),
            Section::Timers => self.timers_section(cx).into_any_element(),
            Section::Messages => self.messages_section(cx).into_any_element(),
            Section::Overlays => self.overlays_section(cx).into_any_element(),
            Section::Actions => self.actions_section(cx).into_any_element(),
            Section::Variables => self.variables_section(cx).into_any_element(),
            Section::Usage => self.usage_section(cx).into_any_element(),
            Section::Shortcuts => self.shortcuts_section(cx).into_any_element(),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(self.library_nav(cx))
            .child(div().flex_1().min_w_0().h_full().flex().child(body))
    }

    fn library_nav(&self, cx: &mut Context<Self>) -> Div {
        let mut nav = div()
            .w(px(210.0))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .bg(theme::deep_navy())
            .border_r_1()
            .border_color(theme::line());
        for section in Section::ALL {
            let on = self.ui.section == section;
            let count = self.section_count(section, cx);
            nav = nav.child(
                div()
                    .id(ElementId::Name(format!("section-{section:?}").into()))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .on_click(cx.listener(move |this, _, _, cx| this.go_to(section, cx)))
                    .child(icon(
                        section.icon(),
                        18.0,
                        if on {
                            theme::soft_white()
                        } else {
                            theme::mist()
                        },
                    ))
                    .child(div().flex_1().child(section.label()))
                    .children(count.map(|n| detail(n.to_string()))),
            );
        }
        nav
    }

    fn section_count(&self, section: Section, cx: &Context<Self>) -> Option<usize> {
        let document = self.document.read(cx);
        let settings = self.settings.read(cx).get();
        Some(match section {
            Section::Shows => document.shows().len(),
            Section::Presentations => document.library().len(),
            Section::Media | Section::Usage | Section::Shortcuts => return None,
            Section::Playlists => settings.playlists.len(),
            Section::Templates => document.templates().len(),
            Section::Layouts => crate::layouts::all(cx).len(),
            Section::Timers => self.timers.read(cx).list().len(),
            Section::Messages => settings.messages.len(),
            Section::Overlays => settings.overlays.len(),
            Section::Actions => self.sequences.read(cx).list().len(),
            Section::Variables => settings.variables.len(),
        })
    }

    fn shows_section(&self, cx: &mut Context<Self>) -> Div {
        let query = self.show_search.read(cx).text().to_string();
        let document = self.document.read(cx);
        let all = document.shows().to_vec();
        let message = document.message().map(str::to_string);
        let today = today();
        let filter = self.ui.show_filter.clone();
        let mut tags: Vec<String> = all.iter().flat_map(|s| s.tags.clone()).collect();
        tags.sort_by_key(|t| t.to_lowercase());
        tags.dedup();
        let calendar = self.ui.calendar;

        let mut pills = div().flex().flex_wrap().gap_2();
        let choices = [
            ("All".to_string(), None),
            ("Upcoming".into(), Some(String::new())),
        ]
        .into_iter()
        .chain(tags.into_iter().map(|t| (t.clone(), Some(t))));
        for (label, value) in choices {
            let on = filter == value;
            pills = pills.child(pill(format!("show-filter-{label}"), label, on).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.ui.show_filter = value.clone();
                    cx.notify();
                }),
            ));
        }
        let head = page(
            "Runs of show",
            "Every run of show in Documents, Lucerna Presenter, and others you opened. \
             Double-click one to open it.",
        )
        .child(search_box(&self.show_search))
        .child(
            icon_button("shows-table", "list", "As a list", calendar.is_none(), true).on_click(
                cx.listener(|this, _, _, cx| {
                    this.ui.calendar = None;
                    cx.notify();
                }),
            ),
        )
        .child(
            icon_button(
                "shows-calendar",
                "calendar",
                "As a calendar",
                calendar.is_some(),
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.ui.calendar.get_or_insert(0);
                cx.notify();
            })),
        )
        .child(
            push_button("shows-new", Some("plus"), "New run of show", true)
                .on_click(cx.listener(|this, _, window, cx| this.new_show(window, cx))),
        );
        let mut found: Vec<ShowEntry> = all
            .into_iter()
            .filter(|s| s.matches(&query))
            .filter(|s| match filter.as_deref() {
                None => true,
                Some("") => s.date.as_deref().is_some_and(|d| d >= today.as_str()),
                Some(tag) => s.tags.iter().any(|t| t == tag),
            })
            .collect();
        if filter.as_deref() == Some("") {
            found.sort_by(|a, b| a.date.cmp(&b.date));
        }
        let picked = self
            .ui
            .picked_show
            .clone()
            .filter(|p| found.iter().any(|s| &s.path == p))
            .or_else(|| self.document.read(cx).path().map(|p| p.to_path_buf()));
        let preview = found
            .iter()
            .find(|s| Some(&s.path) == picked.as_ref())
            .cloned();
        let list = match calendar {
            Some(month) => self.show_calendar(month, &found, cx).into_any_element(),
            None => self
                .show_table(&found, picked.as_deref(), cx)
                .into_any_element(),
        };
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_5()
                    .child(head)
                    .child(pills)
                    .children(message.map(detail))
                    .child(list),
            )
            .children(preview.map(|show| self.show_side(show, cx)))
    }

    fn show_table(
        &self,
        found: &[ShowEntry],
        picked: Option<&std::path::Path>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = self.document.read(cx).path().map(|p| p.to_path_buf());
        let cell = |width: f32| div().w(px(width)).flex_none().truncate();
        let mut table = div()
            .id("shows")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .px_3()
                    .pb_2()
                    .border_b_1()
                    .border_color(theme::line_strong())
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child(div().flex_1().child("Name"))
                    .child(cell(130.0).child("Date"))
                    .child(cell(60.0).child("Items"))
                    .child(cell(150.0).child("Tags")),
            );
        if found.is_empty() {
            table = table.child(detail("No run of show matches.").p_3());
        }
        for show in found {
            let on = picked == Some(show.path.as_path());
            let path = show.path.clone();
            let is_open = open.as_ref() == Some(&show.path);
            table = table.child(
                div()
                    .id(ElementId::Name(
                        format!("show-{}", show.path.display()).into(),
                    ))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .h(px(40.0))
                    .border_b_1()
                    .border_color(theme::line())
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        this.ui.picked_show = Some(path.clone());
                        if e.click_count() >= 2 {
                            this.open_show(&path, cx);
                            this.screen = Screen::Present;
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener({
                            let (path, name) = (show.path.clone(), show.name.clone());
                            move |this, e: &gpui::MouseDownEvent, _, cx| {
                                this.show_menu(&path, &name, is_open, e.position, cx)
                            }
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                self.name_in_list(&Field::ShowName(show.path.clone()), &show.name)
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .children(is_open.then(|| detail("open now"))),
                    )
                    .child(cell(130.0).child(match &show.date {
                        Some(date) => show_date(date),
                        None => String::new(),
                    }))
                    .child(cell(60.0).child(show.size().to_string()))
                    .child(
                        cell(150.0)
                            .text_color(theme::mist())
                            .child(show.tags.join(", ")),
                    ),
            );
        }
        table
    }

    /// A month with the runs of show and the timed actions on their days.
    fn show_calendar(
        &self,
        month: i32,
        found: &[ShowEntry],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        use jiff::{ToSpan, civil::Date};
        let today: Date = jiff::Zoned::now().date();
        let first = today
            .first_of_month()
            .checked_add(month.months())
            .unwrap_or(today.first_of_month());
        // Weeks start on Sunday.
        let lead = i64::from(first.weekday().to_sunday_zero_offset());
        let start = first.checked_sub(lead.days()).unwrap_or(first);
        let actions = self.sequences.read(cx).list().to_vec();
        let mut grid = div()
            .id("calendar")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .pb_3()
                    .child(
                        icon_button(
                            "month-back",
                            "chevron-left",
                            "The month before",
                            false,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.ui.calendar = Some(month - 1);
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .w(px(160.0))
                            .flex()
                            .justify_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(first.strftime("%B %Y").to_string()),
                    )
                    .child(
                        icon_button("month-next", "chevron-right", "The next month", false, true)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ui.calendar = Some(month + 1);
                                cx.notify();
                            })),
                    )
                    .children((month != 0).then(|| {
                        push_button("month-today", None, "Today", false).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.ui.calendar = Some(0);
                                cx.notify();
                            },
                        ))
                    })),
            )
            .child(
                div().flex().children(
                    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
                        .map(|d| detail(d).flex_1().px_2().pb_1()),
                ),
            );
        for week in 0..6i64 {
            let monday = start.checked_add((week * 7).days()).unwrap_or(start);
            if week > 3 && monday.month() != first.month() && monday > first {
                break;
            }
            let mut row = div().flex().flex_1().min_h(px(76.0));
            for day in 0..7i64 {
                let date = monday.checked_add(day.days()).unwrap_or(monday);
                let text = date.strftime("%Y-%m-%d").to_string();
                let inside = date.month() == first.month();
                let mut cell = div()
                    .flex_1()
                    .min_w_0()
                    .p_1()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .border_1()
                    .border_color(theme::line())
                    .when(date == today, |d| d.bg(theme::raised()))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(if inside {
                                theme::soft_white()
                            } else {
                                theme::slate()
                            })
                            .child(date.day().to_string()),
                    );
                for show in found.iter().filter(|s| s.date.as_deref() == Some(&text)) {
                    let path = show.path.clone();
                    cell = cell.child(
                        calendar_entry(format!("cal-{}", path.display()), "list-video", &show.name)
                            .bg(theme::selected())
                            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                this.ui.picked_show = Some(path.clone());
                                if e.click_count() >= 2 {
                                    this.open_show(&path, cx);
                                    this.screen = Screen::Present;
                                }
                                cx.notify();
                            })),
                    );
                }
                let weekday = 1u8 << date.weekday().to_monday_zero_offset();
                for action in &actions {
                    let id = action.id;
                    let at = action.triggers.iter().find_map(|t| match t {
                        lucerna_core::Trigger::At {
                            seconds,
                            days,
                            date,
                        } if match date {
                            Some(date) => *date == text,
                            None => days & weekday != 0,
                        } =>
                        {
                            Some(crate::timers::time_of_day(*seconds))
                        }
                        _ => None,
                    });
                    if let Some(at) = at {
                        cell = cell.child(
                            calendar_entry(
                                format!("cal-{text}-{id}"),
                                "zap",
                                &format!("{at} {}", action.name),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.go_to(Section::Actions, cx);
                                    this.ui.picked_id = Some(id);
                                },
                            )),
                        );
                    }
                }
                row = row.child(cell);
            }
            grid = grid.child(row);
        }
        grid
    }

    /// The picked run of show: what it is called, when it is, and what is
    /// in it.
    fn show_side(&self, show: ShowEntry, cx: &mut Context<Self>) -> Stateful<Div> {
        let path = show.path.clone();
        let is_open = self.document.read(cx).path() == Some(path.as_path());
        let date = show.date.as_deref().map(show_date).unwrap_or_default();
        let mut rows = div().flex().flex_col().gap_1();
        for (name, kind) in show.rows.iter().take(40) {
            let head = *kind == "Heading";
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(head, |d| {
                        d.pt_2().text_size(px(12.0)).text_color(theme::mist())
                    })
                    .children((!head).then(|| {
                        icon(
                            match *kind {
                                "Song" => "music",
                                "Video" => "video",
                                "Action" => "zap",
                                "Playlist" => "list-video",
                                _ => "file-text",
                            },
                            15.0,
                            theme::mist(),
                        )
                    }))
                    .child(div().truncate().child(name.clone())),
            );
        }
        let shift = |days: i64, path: std::path::PathBuf| {
            move |this: &mut Self,
                  _: &gpui::ClickEvent,
                  _: &mut gpui::Window,
                  cx: &mut Context<Self>| { this.move_show_date(&path, days, cx) }
        };
        side("show-side", 330.0)
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex()
                    .child(show.name.clone()),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child({
                        let path = path.clone();
                        push_button(
                            "side-open",
                            None,
                            if is_open { "Go to Present" } else { "Open" },
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_show(&path, cx);
                            this.screen = Screen::Present;
                        }))
                    })
                    .child({
                        let path = path.clone();
                        push_button("side-copy", Some("copy"), "Make a copy", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let copy = this.document.update(cx, |d, cx| d.copy_show(&path, cx));
                                if copy.is_some() {
                                    this.ui.picked_show = copy;
                                }
                                cx.notify();
                            }),
                        )
                    })
                    .child({
                        let path = path.clone();
                        icon_button(
                            "side-delete",
                            "trash-2",
                            if is_open {
                                "This one is open. Open another one before deleting it."
                            } else {
                                "Delete (it goes to Lucerna\u{2019}s Deleted folder)"
                            },
                            false,
                            !is_open,
                        )
                        .when(!is_open, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.document.update(cx, |d, cx| d.delete_show(&path, cx));
                                this.ui.picked_show = None;
                            }))
                        })
                    }),
            )
            .child(labeled(
                "Date",
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .child(
                        icon_button("date-back", "chevron-left", "A week earlier", false, true)
                            .size(px(26.0))
                            .on_click(cx.listener(shift(-7, path.clone()))),
                    )
                    .child(self.field(Field::ShowDate(path.clone()), &date, "Set a date", cx))
                    .child(
                        icon_button("date-next", "chevron-right", "A week later", false, true)
                            .size(px(26.0))
                            .on_click(cx.listener(shift(7, path.clone()))),
                    ),
            ))
            .child(labeled(
                "Tags",
                self.field(
                    Field::ShowTags(path.clone()),
                    &show.tags.join(", "),
                    "Add tags",
                    cx,
                ),
            ))
            .child(labeled("Changed", detail(changed_on(show.changed))))
            .child(heading("In this run of show"))
            .child(rows)
    }

    /// The right-click menu of a run of show.
    fn show_menu(
        &mut self,
        path: &std::path::Path,
        name: &str,
        is_open: bool,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.ui.picked_show = Some(path.to_path_buf());
        let (open, rename, copy, delete) = (
            path.to_path_buf(),
            path.to_path_buf(),
            path.to_path_buf(),
            path.to_path_buf(),
        );
        let name = name.to_string();
        let mut rows = vec![
            context_row("play", "Open", move |this, _, cx| {
                this.open_show(&open, cx);
                this.screen = Screen::Present;
            }),
            context_row("text-cursor-input", "Rename", move |this, window, cx| {
                this.edit_field(Field::ShowName(rename.clone()), &name, window, cx)
            }),
            context_row("copy", "Make a copy", move |this, _, cx| {
                let copy = this.document.update(cx, |d, cx| d.copy_show(&copy, cx));
                if copy.is_some() {
                    this.ui.picked_show = copy;
                }
            }),
        ];
        // The open one can't be deleted.
        if !is_open {
            rows.push(context_row("trash-2", "Delete", move |this, _, cx| {
                this.document.update(cx, |d, cx| d.delete_show(&delete, cx));
                this.ui.picked_show = None;
            }));
        }
        self.open_context(at, rows, cx);
    }

    /// The right-click menu of a presentation in the library.
    fn presentation_menu(
        &mut self,
        path: &std::path::Path,
        name: &str,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.ui.picked_show = Some(path.to_path_buf());
        let (edit, rename, add, delete) = (
            path.to_path_buf(),
            path.to_path_buf(),
            path.to_path_buf(),
            path.to_path_buf(),
        );
        let name = name.to_string();
        let rows = vec![
            context_row("pencil", "Edit", move |this, _, cx| {
                this.edit_library(&edit, cx)
            }),
            context_row("text-cursor-input", "Rename", move |this, window, cx| {
                this.edit_field(Field::LibraryName(rename.clone()), &name, window, cx)
            }),
            context_row("plus", "Add to run of show", move |this, _, cx| {
                this.add_from_library(&add, cx)
            }),
            context_row("trash-2", "Delete", move |this, _, cx| {
                this.document
                    .update(cx, |d, cx| d.delete_from_library(&delete, cx));
                this.ui.picked_show = None;
            }),
        ];
        self.open_context(at, rows, cx);
    }

    fn add_from_library(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let after = self.after_selected(cx);
        self.add_library_row(path, after, cx);
        let name = self.document.read(cx).display_name();
        self.document
            .update(cx, |d, cx| d.tell(format!("Added to {name}"), cx));
    }

    /// Moves a run of show's date by `days`; without a date, to the next
    /// Sunday.
    fn move_show_date(&mut self, path: &std::path::Path, days: i64, cx: &mut Context<Self>) {
        use jiff::{ToSpan, civil::Date};
        let now = self
            .document
            .read(cx)
            .shows()
            .iter()
            .find(|s| s.path == path)
            .and_then(|s| s.date.as_deref())
            .and_then(|d| d.parse::<Date>().ok());
        let next = match now {
            Some(date) => date.checked_add(days.days()).ok(),
            None => jiff::Zoned::now()
                .date()
                .nth_weekday(1, jiff::civil::Weekday::Sunday)
                .ok(),
        };
        let text = next.map(|d| d.strftime("%Y-%m-%d").to_string());
        self.document.update(cx, |d, cx| {
            d.edit_show(path, |p| p.date = text, cx);
        });
        cx.notify();
    }

    fn presentations_section(&self, cx: &mut Context<Self>) -> Div {
        let query = self.show_search.read(cx).text().to_string();
        let filter = self.ui.show_filter.clone();
        let entries = self.document.read(cx).library().to_vec();
        let mut tags: Vec<String> = entries.iter().flat_map(|e| e.tags.clone()).collect();
        tags.sort_by_key(|t| t.to_lowercase());
        tags.dedup();
        let mut pills = div().flex().flex_wrap().items_center().gap_2();
        let choices = [
            ("All".to_string(), None),
            ("Songs".into(), Some("Song".to_string())),
            ("Presentations".into(), Some("Presentation".into())),
        ]
        .into_iter()
        .chain(tags.into_iter().map(|t| (t.clone(), Some(format!("#{t}")))));
        for (label, value) in choices {
            let on = filter == value;
            pills = pills.child(pill(format!("lib-filter-{label}"), label, on).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.ui.show_filter = value.clone();
                    cx.notify();
                }),
            ));
        }
        let mut found: Vec<_> = entries
            .into_iter()
            .filter_map(|e| Some((e.rank(&query)?, e)))
            .filter(|(_, e)| match filter.as_deref() {
                None => true,
                Some(f) => match f.strip_prefix('#') {
                    Some(tag) => e.tags.iter().any(|t| t == tag),
                    None => e.kind == f,
                },
            })
            .collect();
        // Those with the words in their name come first.
        found.sort_by_key(|(rank, _)| *rank);
        let found: Vec<_> = found.into_iter().map(|(_, e)| e).collect();
        let picked = self.ui.picked_show.clone();
        let mut list = div()
            .id("presentations")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_y_scroll();
        if found.is_empty() {
            list = list.child(
                detail(
                    "Nothing here yet. Songs and presentations you make are kept here, so you \
                     can use them again.",
                )
                .p_3(),
            );
        }
        for entry in &found {
            let path = entry.path.clone();
            let on = picked.as_ref() == Some(&path);
            list = list.child(
                div()
                    .id(ElementId::Name(format!("pres-{}", path.display()).into()))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .h(px(44.0))
                    .border_b_1()
                    .border_color(theme::line())
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        this.ui.picked_show = Some(path.clone());
                        if e.click_count() >= 2 {
                            this.edit_library(&path, cx);
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener({
                            let (path, name) = (entry.path.clone(), entry.name.clone());
                            move |this, e: &gpui::MouseDownEvent, _, cx| {
                                this.presentation_menu(&path, &name, e.position, cx)
                            }
                        }),
                    )
                    .child(icon(
                        if entry.kind == "Song" {
                            "music"
                        } else {
                            "file-text"
                        },
                        18.0,
                        theme::mist(),
                    ))
                    .child(
                        div()
                            .w(px(260.0))
                            .flex_none()
                            .flex()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.name_in_list(
                                &Field::LibraryName(entry.path.clone()),
                                &entry.name,
                            )),
                    )
                    .child(
                        detail(entry.first_line.clone())
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(detail(entry.tags.join(", ")).max_w(px(160.0)).truncate()),
            );
        }
        let preview = found.into_iter().find(|e| Some(&e.path) == picked.as_ref());
        div()
            .size_full()
            .flex()
            .on_drop(cx.listener(|this, dropped: &gpui::ExternalPaths, _, cx| {
                this.import(dropped.paths().to_vec(), cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_5()
                    .child(
                        page(
                            "Presentations",
                            "Songs and presentations, ready for any run of show. Double-click \
                             one to edit it.",
                        )
                        .child(search_box(&self.show_search))
                        .child(
                            icon_button(
                                "manage-tags",
                                "tag",
                                "Rename or delete a tag everywhere",
                                false,
                                true,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_popover(crate::ui::Popover::Tags, cx)
                            })),
                        )
                        .child(
                            push_button("lib-import", Some("import"), "Import", false)
                                .on_click(cx.listener(|this, _, _, cx| this.open_import(cx))),
                        )
                        .child(
                            push_button("lib-new-pres", Some("plus"), "Presentation", false)
                                .tooltip(|_, cx| {
                                    crate::present::tooltip_view(
                                        "Make a new presentation".into(),
                                        cx,
                                    )
                                })
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.new_library_item(false, cx)),
                                ),
                        )
                        .child(
                            push_button("lib-new-song", Some("plus"), "Song", true)
                                .tooltip(|_, cx| {
                                    crate::present::tooltip_view("Make a new song".into(), cx)
                                })
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.new_library_item(true, cx)),
                                ),
                        ),
                    )
                    .child(pills)
                    .child(list),
            )
            .children(preview.map(|entry| self.presentation_side(entry, cx)))
    }

    /// Every tag, to rename or delete it everywhere.
    pub(crate) fn tags_popover(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div()
            .id("tag-list")
            .flex()
            .flex_col()
            .max_h(px(420.0))
            .overflow_y_scroll();
        let tags = self.document.read(cx).all_tags();
        if tags.is_empty() {
            list = list.child(detail("No tags yet.").py_2());
        }
        for (tag, count) in tags {
            let gone = tag.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_1()
                    .child(div().flex_1().min_w_0().flex().child(self.field(
                        Field::TagName(tag.clone()),
                        &tag,
                        "Tag",
                        cx,
                    )))
                    .child(detail(format!("used {count}\u{00d7}")))
                    .child(self.delete_button(
                        format!("tag-delete-{tag}"),
                        "Take this tag off everything",
                        cx,
                        move |this, cx| {
                            this.document
                                .update(cx, |d, cx| d.replace_tag(&gone, None, cx));
                        },
                    )),
            );
        }
        crate::ui::float()
            .top(px(110.0))
            .right(px(200.0))
            .w(px(320.0))
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(heading("Tags"))
            .child(list)
    }

    fn presentation_side(
        &self,
        entry: lucerna_storage::library::Entry,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let path = entry.path.clone();
        let item = lucerna_storage::library::open(&path).ok();
        let thumb = size(px(130.0), px(130.0 / slide::ASPECT));
        let mut slides = div().flex().flex_wrap().gap_2();
        for s in item.iter().flat_map(|i| i.slides.iter()).take(24) {
            let backdrop = self.slide_backdrop(s, cx);
            slides = slides
                .child(slide::canvas_with_video(&s.elements, s.fill, backdrop, thumb).rounded_sm());
        }
        let used: Vec<String> = self
            .document
            .read(cx)
            .shows()
            .iter()
            .filter(|s| s.rows.iter().any(|(name, _)| *name == entry.name))
            .take(6)
            .map(|s| s.name.clone())
            .collect();
        let (edit, add, delete) = (path.clone(), path.clone(), path.clone());
        side("presentation-side", 330.0)
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(entry.name.clone()),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        push_button("pres-edit", Some("pencil"), "Edit", true).on_click(
                            cx.listener(move |this, _, _, cx| this.edit_library(&edit, cx)),
                        ),
                    )
                    .child(
                        push_button("pres-add", Some("plus"), "Add to run of show", false)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.add_from_library(&add, cx)),
                            ),
                    )
                    .child(self.delete_button(
                        "pres-delete",
                        "Delete from the library. Runs of show that use it keep their copy.",
                        cx,
                        move |this, cx| {
                            this.document
                                .update(cx, |d, cx| d.delete_from_library(&delete, cx));
                            this.ui.picked_show = None;
                        },
                    )),
            )
            .child(labeled(
                "Tags",
                self.field(
                    Field::LibraryTags(path),
                    &entry.tags.join(", "),
                    "Add tags",
                    cx,
                ),
            ))
            .children(
                self.usage
                    .read(cx)
                    .about(&entry.name)
                    .map(|when| labeled("Last shown", detail(when))),
            )
            .children((!used.is_empty()).then(|| labeled("Used in", detail(used.join(", ")))))
            .child(slides)
    }
}

fn calendar_entry(id: String, name: &'static str, label: &str) -> Stateful<Div> {
    let full = label.to_string();
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .items_center()
        .gap_1()
        .px_1()
        .rounded_sm()
        .text_size(px(11.0))
        .cursor_pointer()
        .hover(|s| s.bg(theme::line()))
        .tooltip(move |_, cx| crate::present::tooltip_view(full.clone(), cx))
        .child(icon(name, 12.0, theme::mist()))
        .child(div().truncate().child(label.to_string()))
}

/// A date as people type it ("12/27", "Dec 27", "2026-12-27"), as
/// "2026-12-27". Without a year it is the next such day, or one of the
/// last three months. `None` if it isn't a date.
pub(crate) fn parse_date(text: &str, today: jiff::civil::Date) -> Option<String> {
    use jiff::civil::Date;
    let text = text.trim().replace(',', " ");
    let words: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || c == '/' || c == '-' || c == '.')
        .filter(|w| !w.is_empty())
        .collect();
    let number = |w: &str| w.parse::<i16>().ok();
    let month = |w: &str| {
        const NAMES: [&str; 12] = [
            "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
        ];
        let w = w.to_lowercase();
        NAMES
            .iter()
            .position(|n| w.starts_with(n))
            .map(|i| i as i16 + 1)
    };
    // "Sun, Dec 27": the day of the week says nothing new.
    let words: Vec<&str> = words
        .into_iter()
        .filter(|w| number(w).is_some() || month(w).is_some())
        .collect();
    let (year, month, day) = match words.as_slice() {
        [y, m, d] if y.len() == 4 => (number(y), number(m)?, number(d)?),
        [a, b, rest @ ..] => {
            let (m, d) = match (month(a), month(b)) {
                (Some(m), _) => (m, number(b)?),
                (_, Some(m)) => (m, number(a)?),
                _ => (number(a)?, number(b)?),
            };
            let year = match rest {
                [y] => Some(number(y).map(|y| if y < 100 { y + 2000 } else { y })?),
                _ => None,
            };
            (year, m, d)
        }
        _ => return None,
    };
    let make = |year: i16| Date::new(year, i8::try_from(month).ok()?, i8::try_from(day).ok()?).ok();
    let date = match year {
        Some(year) => make(year)?,
        None => {
            let this = make(today.year())?;
            let ago = (today - this).get_days();
            if ago > 90 {
                make(today.year() + 1)?
            } else {
                this
            }
        }
    };
    Some(date.strftime("%Y-%m-%d").to_string())
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::parse_date;

    #[test]
    fn dates_read_as_people_type_them() {
        let today = date(2026, 12, 21);
        let read = |t: &str| parse_date(t, today);
        assert_eq!(read("12/27").as_deref(), Some("2026-12-27"));
        assert_eq!(read("Dec 27").as_deref(), Some("2026-12-27"));
        assert_eq!(read("27 December").as_deref(), Some("2026-12-27"));
        assert_eq!(read("Sun, Dec 27").as_deref(), Some("2026-12-27"));
        assert_eq!(read("2026-12-27").as_deref(), Some("2026-12-27"));
        assert_eq!(read("1/3").as_deref(), Some("2027-01-03"));
        assert_eq!(read("1/3/28").as_deref(), Some("2028-01-03"));
        assert_eq!(read("13/45"), None);
        assert_eq!(read("soon"), None);
    }
}
