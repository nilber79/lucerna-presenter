//! The Library screen: everything Lucerna keeps, one section each, in the
//! list at the left. This file has the list, the runs of show (as a table
//! or a calendar) and the presentations; the other sections are in their
//! own files.

use crate::language::{t, tf, tr};
use gpui::{AnyElement, Context, Div, ElementId, FontWeight, Stateful, div, prelude::*, px, size};
use lucerna_storage::shows::ShowEntry;

use crate::{
    icons::icon,
    operator::{OperatorWindow, Screen},
    scrollbar::Scrolls,
    shell::{changed_on, show_date, today},
    slide, theme,
    ui::{
        Field, choice, context_row, detail, heading, icon_button, pill, push_button, search_box,
        tab, tab_row,
    },
};

/// The Library's sections, in order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Section {
    #[default]
    Shows,
    Calendar,
    Presentations,
    /// Find and replace.
    Replace,
    Bibles,
    Media,
    Playlists,
    Templates,
    /// The templates made for Bible passages.
    Verses,
    /// The templates messages can be shown in.
    MessageLooks,
    Layouts,
    Timers,
    Messages,
    Overlays,
    Actions,
    Variables,
    Commands,
    /// Stage lights and their scenes.
    Lights,
    /// Questions and polls from the people in the room.
    Audience,
    Usage,
    Shortcuts,
    /// Light or dark.
    Appearance,
    /// Who may change what.
    Profiles,
    /// What can be turned on besides.
    AddOns,
    Files,
    /// The displays and what Lucerna sends to each.
    Outputs,
    /// The parts of an output's picture, and how they blend.
    Slices,
    /// Every output's settings under one name.
    SavedLooks,
    Tvs,
    /// Phones and browsers that connect.
    Browsers,
}

/// The sections of the Library, Setup and Outputs under their headings.
type Groups = &'static [(&'static str, &'static [Section])];

const LIBRARY: Groups = &[
    (
        tr!("Runs of show"),
        &[Section::Shows, Section::Calendar, Section::Usage],
    ),
    (
        tr!("What you show"),
        &[
            Section::Presentations,
            Section::Bibles,
            Section::Media,
            Section::Playlists,
            Section::Replace,
        ],
    ),
    (tr!("How it looks"), &[Section::Templates]),
];

/// The kinds of templates, on tabs of one page.
const LOOKS: &[Section] = &[
    Section::Templates,
    Section::Verses,
    Section::MessageLooks,
    Section::Overlays,
];

const SETUP: Groups = &[
    (
        tr!("Tools"),
        &[
            Section::Timers,
            Section::Messages,
            Section::Actions,
            Section::Variables,
            Section::Commands,
            Section::Lights,
            Section::Audience,
        ],
    ),
    (
        "Lucerna",
        &[
            Section::Appearance,
            Section::Shortcuts,
            Section::Profiles,
            Section::AddOns,
            Section::Files,
        ],
    ),
];

const OUTPUTS: Groups = &[
    (
        tr!("Displays"),
        &[
            Section::Outputs,
            Section::Slices,
            Section::SavedLooks,
            Section::Layouts,
        ],
    ),
    (tr!("Equipment"), &[Section::Tvs, Section::Browsers]),
];

impl Section {
    /// The screen it is on.
    pub(crate) fn screen(self) -> Screen {
        let on = |groups: Groups| groups.iter().any(|(_, list)| list.contains(&self));
        if on(SETUP) {
            Screen::Setup
        } else if on(OUTPUTS) {
            Screen::Outputs
        } else {
            Screen::Library
        }
    }

    fn label(self) -> &'static str {
        match self {
            Section::Shows => t("All runs of show"),
            Section::Calendar => t("Calendar"),
            Section::Presentations => t("Presentations"),
            Section::Replace => t("Find and replace"),
            Section::Bibles => t("Bibles"),
            Section::Media => t("Media"),
            Section::Playlists => t("Playlists"),
            Section::Templates => t("Templates"),
            Section::Verses => t("Bible verses"),
            Section::Layouts => t("Layouts"),
            Section::Timers => t("Timers"),
            Section::Messages | Section::MessageLooks => t("Messages"),
            Section::Overlays => t("Overlays"),
            Section::Actions => t("Actions"),
            Section::Variables => t("Variables"),
            Section::Commands => t("Commands"),
            Section::Lights => t("Lights"),
            Section::Audience => t("Questions and polls"),
            Section::Usage => t("Song usage"),
            Section::Shortcuts => t("Shortcuts"),
            Section::Appearance => t("Appearance"),
            Section::Profiles => t("Profiles"),
            Section::AddOns => t("Add-ons"),
            Section::Files => t("Files"),
            Section::Outputs => t("Outputs"),
            Section::Slices => t("Slices and blending"),
            Section::SavedLooks => t("Looks"),
            Section::Tvs => t("TVs and projectors"),
            Section::Browsers => t("Phones and browsers"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Section::Shows => "list-ordered",
            Section::Calendar => "calendar",
            Section::Presentations => "file-text",
            Section::Replace => "search",
            Section::Bibles => "book-open",
            Section::Media => "image",
            Section::Playlists => "list-video",
            Section::Templates => "palette",
            Section::Verses => "book-open",
            Section::Layouts => "layout-dashboard",
            Section::Timers => "timer",
            Section::Messages | Section::MessageLooks => "message-square",
            Section::Overlays => "layers",
            Section::Actions => "zap",
            Section::Variables => "variable",
            Section::Commands => "send",
            Section::Lights => "lightbulb",
            Section::Audience => "messages-square",
            Section::Usage => "history",
            Section::Shortcuts => "keyboard",
            Section::Appearance => "sun",
            Section::Profiles => "user-round",
            Section::AddOns => "puzzle",
            Section::Files => "folder",
            Section::Outputs => "monitor",
            Section::Slices => "columns-2",
            Section::SavedLooks => "layers",
            Section::Tvs => "tv",
            Section::Browsers => "smartphone",
        }
    }
}

/// The frame of a section: its title and buttons, then what is in it.
pub(crate) fn page(title: &'static str, tip: &'static str) -> Div {
    div()
        .flex()
        .flex_none()
        // What has no room beside the title goes under it.
        .flex_wrap()
        .items_center()
        .gap_3()
        .min_h(px(crate::ui::HEAD))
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
        .scrolls(id)
}

/// Width of [`pick_side`].
pub(crate) const PICK_WIDTH: f32 = 290.0;

/// A column at the left of a section, for what its work is picked from.
/// Everywhere in Lucerna: pick at the left, work in the middle, settings at
/// the right.
pub(crate) fn pick_side(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(PICK_WIDTH))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .gap_3()
        .py_5()
        .border_r_1()
        .border_color(theme::line())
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

/// Whether `tag` is one of `tags`, in capitals or not.
pub(crate) fn has_tag(tags: &[String], tag: &str) -> bool {
    tags.iter().any(|t| t.to_lowercase() == tag.to_lowercase())
}

impl OperatorWindow {
    /// The two tabs over the left column of a section: the things it is
    /// about, and what goes into the open one.
    pub(crate) fn pick_tabs(
        &self,
        things: (&'static str, &'static str),
        parts: (&'static str, &'static str),
        cx: &mut Context<Self>,
    ) -> Div {
        let mut row = tab_row().mx_4();
        for (parts_tab, (icon, label)) in [(false, things), (true, parts)] {
            row = row.child(
                tab(
                    format!("from-{label}"),
                    Some(icon),
                    label,
                    self.ui.from_parts == parts_tab,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ui.from_parts = parts_tab;
                    this.show_search.update(cx, |e, cx| e.set_text("", cx));
                    cx.notify();
                })),
            );
        }
        row
    }

    /// The top of the Templates page: its name, the search, the button for a
    /// new one, and the kinds of templates as tabs.
    pub(crate) fn looks_head(
        &self,
        tip: &'static str,
        new: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut kinds = tab_row();
        for &section in LOOKS {
            let label = match section {
                Section::Templates => t("Slides"),
                other => other.label(),
            };
            kinds = kinds.child(
                tab(
                    format!("looks-{section:?}"),
                    Some(section.icon()),
                    label,
                    self.ui.section == section,
                )
                .on_click(cx.listener(move |this, _, _, cx| this.go_to(section, cx))),
            );
        }
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap_4()
            .child(
                page(t("Templates"), tip)
                    .child(search_box(&self.show_search))
                    .child(new),
            )
            .child(kinds.max_w(px(560.0)))
    }

    /// Opens a section of the Library.
    pub(crate) fn go_to(&mut self, section: Section, cx: &mut Context<Self>) {
        self.screen = section.screen();
        self.ui.section = section;
        if self.ui.files_work != Some(crate::files_page::Work::Copying) {
            self.ui.files_work = None;
        }
        if section == Section::Commands {
            self.equipment.update(cx, |e, cx| e.find_midi(cx));
        }
        self.ui.popover = None;
        self.ui.scripture = None;
        self.ui.picked_id = None;
        self.ui.picked_tvs.clear();
        self.ui.from_parts = false;
        self.ui.picked_day = None;
        self.ui.picked_name = None;
        self.ui.show_filter = None;
        self.ui.show_twins = false;
        self.ui.show_tag = None;
        let media = self.media_library.read(cx).selected.clone();
        if let (Section::Media, Some(path)) = (section, media) {
            self.pick_song_file(&path, cx);
        }
        self.ui.keys_note = None;
        self.stop_listening(cx);
        self.follow_midi(cx);
        self.show_search.update(cx, |e, cx| e.set_text("", cx));
        self.document.update(cx, |d, cx| {
            d.reload_shows(cx);
            d.reload_library(cx);
        });
        cx.notify();
    }

    /// Opens the Library, Setup or Outputs where it was last.
    pub(crate) fn open_sections(&mut self, screen: Screen, cx: &mut Context<Self>) {
        let last = self.ui.sections;
        let section = match screen {
            Screen::Setup => last.1.unwrap_or(Section::Timers),
            Screen::Outputs => last.2.unwrap_or(Section::Outputs),
            _ => last.0.unwrap_or(Section::Shows),
        };
        if self.ui.section == section {
            self.screen = screen;
            self.document.update(cx, |d, cx| {
                d.reload_shows(cx);
                d.reload_library(cx);
            });
        } else {
            self.go_to(section, cx);
        }
    }

    pub(crate) fn library_screen(&mut self, window: &gpui::Window, cx: &mut Context<Self>) -> Div {
        match self.screen {
            Screen::Setup => self.ui.sections.1 = Some(self.ui.section),
            Screen::Outputs => self.ui.sections.2 = Some(self.ui.section),
            _ => self.ui.sections.0 = Some(self.ui.section),
        }
        let body: AnyElement = match self.ui.section {
            Section::Shows => self.shows_section(cx).into_any_element(),
            Section::Calendar => self.calendar_section(cx).into_any_element(),
            Section::Presentations => self.presentations_section(cx).into_any_element(),
            Section::Replace => self.replace_section(cx).into_any_element(),
            Section::Bibles => self.bibles_section(cx).into_any_element(),
            Section::Media => self.media_screen(cx).into_any_element(),
            Section::Playlists => self.playlists_section(cx).into_any_element(),
            Section::Templates | Section::Verses | Section::MessageLooks => {
                self.templates_section(cx).into_any_element()
            }
            Section::Layouts => self.layouts_section(cx).into_any_element(),
            Section::Timers => self.timers_section(cx).into_any_element(),
            Section::Messages => self.messages_section(cx).into_any_element(),
            Section::Overlays => self.overlays_section(cx).into_any_element(),
            Section::Actions => self.actions_section(cx).into_any_element(),
            Section::Variables => self.variables_section(cx).into_any_element(),
            Section::Commands => self.commands_section(cx).into_any_element(),
            Section::Lights => self.lights_section(cx).into_any_element(),
            Section::Audience => self.audience_section(cx).into_any_element(),
            Section::Files => self.files_section(cx).into_any_element(),
            Section::Appearance => {
                self.read_fonts(cx);
                self.appearance_section(window, cx).into_any_element()
            }
            Section::Profiles => self.profiles_section(cx).into_any_element(),
            Section::AddOns => self.add_ons_section(cx).into_any_element(),
            Section::Usage => self.usage_section(cx).into_any_element(),
            Section::Shortcuts => self.shortcuts_section(cx).into_any_element(),
            Section::Outputs => self.outputs_section(cx).into_any_element(),
            Section::Slices => self.slices_section(cx).into_any_element(),
            Section::SavedLooks => self.saved_looks_section(cx).into_any_element(),
            Section::Tvs => self.tvs_section(cx).into_any_element(),
            Section::Browsers => self.browsers_section(cx).into_any_element(),
        };
        // What happened, such as where a deleted thing is now. Runs of show
        // has a place for that itself.
        let shows = self.ui.section == Section::Shows;
        let message = self.document.read(cx).message().filter(|_| !shows);
        let message = message.map(str::to_string);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(self.library_nav(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(div().flex_1().min_h_0().flex().child(body))
                    .children(message.map(|m| {
                        div()
                            .flex_none()
                            .px_5()
                            .py_2()
                            .border_t_1()
                            .border_color(theme::line())
                            .child(detail(m))
                    })),
            )
    }

    /// Whether the window is too small for the names in the list of pages.
    fn nav_must_fold(&self) -> bool {
        self.viewport.width < px(1160.0)
    }

    /// How wide the list of pages is: only its icons in a small window, or
    /// when the operator wants that.
    fn nav_width(&self, cx: &gpui::App) -> f32 {
        if self.nav_must_fold() || self.settings.read(cx).get().pages_folded {
            60.0
        } else {
            226.0
        }
    }

    /// How much room there is beside the list of pages, without the edges
    /// of the page.
    pub(crate) fn section_room(&self, cx: &gpui::App) -> f32 {
        f32::from(self.viewport.width) - self.nav_width(cx) - 40.0
    }

    fn library_nav(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let small = self.nav_width(cx) < 100.0;
        let mut nav = div()
            .id("section-nav")
            .w(px(self.nav_width(cx)))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .when(small, |d| d.px_2())
            .bg(theme::deep_navy())
            .border_r_1()
            .border_color(theme::line())
            .scrolls("section-nav");
        let groups = match self.screen {
            Screen::Setup => SETUP,
            Screen::Outputs => OUTPUTS,
            _ => LIBRARY,
        };
        let sections = groups
            .iter()
            .flat_map(|(name, list)| list.iter().enumerate().map(move |(n, s)| (name, n, *s)));
        let full = self.full_access(cx);
        let settings = self.settings.read(cx).get();
        let off = |section| match section {
            Section::Profiles => !full,
            Section::Lights => !settings.lights.on,
            Section::Audience => !settings.audience.on,
            _ => false,
        };
        let sections: Vec<_> = sections.filter(|(_, _, s)| !off(*s)).collect();
        let mut first = true;
        for (heading, n, section) in sections {
            if n == 0 && !small {
                nav = nav.child(crate::ui::heading(t(heading)).px_3().pt_3().pb_1());
            } else if n == 0 && !first {
                nav = nav.child(div().flex_none().h(px(1.0)).my_2().bg(theme::line()));
            }
            first = false;
            let looks = section == Section::Templates;
            let on = self.ui.section == section || looks && LOOKS.contains(&self.ui.section);
            let count = self.section_count(section, cx);
            nav = nav.child(
                div()
                    .id(ElementId::Name(format!("section-{section:?}").into()))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(small, |d| {
                        let name = section.label();
                        d.tooltip(move |_, cx| crate::present::tooltip_view(name.into(), cx))
                    })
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
                    .when(!small, |d| {
                        d.child(div().flex_1().child(section.label()))
                            .children(count.map(|n| detail(n.to_string())))
                    }),
            );
        }
        if self.nav_must_fold() {
            return nav;
        }
        let fold = icon_button(
            "fold-pages",
            if small {
                "panel-left-open"
            } else {
                "panel-left-close"
            },
            if small {
                t("Show the names of the pages")
            } else {
                t("Show only the icons")
            },
            false,
            true,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.settings.update(cx, |s, cx| {
                s.update(|s| s.pages_folded = !s.pages_folded, cx)
            });
            cx.notify();
        }));
        nav.child(div().flex_1())
            .child(div().flex().flex_none().pt_2().px_1().child(fold))
    }

    fn section_count(&self, section: Section, cx: &Context<Self>) -> Option<usize> {
        let document = self.document.read(cx);
        let settings = self.settings.read(cx).get();
        Some(match section {
            Section::Shows => document.shows().len(),
            Section::Calendar => settings.events.len(),
            Section::Presentations => document.library().len(),
            Section::Bibles => crate::scripture::list(cx).len(),
            Section::Media
            | Section::Replace
            | Section::Usage
            | Section::Shortcuts
            | Section::AddOns
            | Section::Appearance
            | Section::Files
            | Section::Slices
            | Section::Browsers => {
                return None;
            }
            Section::Playlists => settings.playlists.len(),
            Section::Profiles => settings.profiles.len(),
            Section::Templates | Section::Verses | Section::MessageLooks => {
                document.templates().len() + settings.overlays.len()
            }
            Section::Layouts => crate::layouts::all(cx).len(),
            Section::Timers => self.timers.read(cx).list().len(),
            Section::Messages => settings.messages.len(),
            Section::Overlays => settings.overlays.len(),
            Section::Actions => self.sequences.read(cx).list().len(),
            Section::Variables => settings.variables.len(),
            Section::Commands => settings.commands.len(),
            Section::Lights => settings.lights.scenes.len(),
            Section::Audience => settings.audience.polls.len(),
            Section::Outputs => self.outputs.read(cx).list().len(),
            Section::SavedLooks => settings.looks.len(),
            Section::Tvs => settings.tvs.len(),
        })
    }

    fn shows_section(&self, cx: &mut Context<Self>) -> Div {
        let query = self.show_search.read(cx).text().to_string();
        let document = self.document.read(cx);
        let all = document.shows().to_vec();
        let message = document.message().map(str::to_string);
        let today = today();
        let filter = self.ui.show_filter.clone();
        let tag = self.ui.show_tag.clone();
        let tags: Vec<String> = all.iter().flat_map(|s| s.tags.clone()).collect();

        let mut pills = div().flex().flex_wrap().gap_2();
        let choices = [
            (t("All").to_string(), None),
            (t("Upcoming").into(), Some(String::new())),
        ];
        for (label, value) in choices {
            let on = filter == value;
            pills = pills.child(pill(format!("show-filter-{label}"), label, on).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.ui.show_filter = value.clone();
                    cx.notify();
                }),
            ));
        }
        let pills = pills.children(self.tag_filter(tags, cx));
        let head = page(
            t("Runs of show"),
            t(
                "Every run of show in your Lucerna folder (Setup, Files), and others you opened. \
             Double-click one to open it.",
            ),
        )
        .child(search_box(&self.show_search))
        .child(
            icon_button(
                "shows-calendar",
                "calendar",
                t("On the calendar"),
                false,
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| this.go_to(Section::Calendar, cx))),
        )
        .child(
            push_button("shows-new", Some("plus"), t("New run of show"), true)
                .on_click(cx.listener(|this, _, window, cx| this.new_show(window, cx))),
        )
        .children(self.has_planning(cx).then(|| {
            push_button(
                "shows-planning",
                Some("download"),
                t("From Planning Center\u{2026}"),
                false,
            )
            .on_click(cx.listener(|this, _, _, cx| this.open_planning(cx)))
        }));
        let mut found: Vec<ShowEntry> = all
            .into_iter()
            .filter(|s| s.matches(&query))
            .filter(|s| filter.is_none() || s.date.as_deref().is_some_and(|d| d >= today.as_str()))
            .filter(|s| tag.as_ref().is_none_or(|t| has_tag(&s.tags, t)))
            .collect();
        if filter.is_some() {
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
        let list = self.show_table(&found, picked.as_deref(), cx);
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
        // The names need the room most.
        let room = self.section_room(cx) - 330.0;
        let (has_tags, has_size) = (room >= 640.0, room >= 480.0);
        let mut table = div()
            .id("shows")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .scrolls("shows")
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
                    .child(div().flex_1().child(t("Name")))
                    .child(cell(130.0).child(t("Date")))
                    .children(has_size.then(|| cell(60.0).child(t("Items"))))
                    .children(has_tags.then(|| cell(150.0).child(t("Tags")))),
            );
        if found.is_empty() {
            table = table.child(detail(t("No run of show matches.")).p_3());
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
                            .children(is_open.then(|| detail(t("open now")))),
                    )
                    .child(cell(130.0).child(match &show.date {
                        Some(date) => show_date(date),
                        None => String::new(),
                    }))
                    .children(has_size.then(|| cell(60.0).child(show.size().to_string())))
                    .children(has_tags.then(|| {
                        cell(150.0)
                            .text_color(theme::mist())
                            .child(show.tags.join(", "))
                    })),
            );
        }
        table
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
                                "Web page" => "globe",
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
            .child(crate::ui::big_name().child(show.name.clone()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child({
                        let path = path.clone();
                        push_button(
                            "side-open",
                            None,
                            if is_open {
                                t("Go to Present")
                            } else {
                                t("Open")
                            },
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.open_show(&path, cx);
                            this.screen = Screen::Present;
                        }))
                    })
                    .child({
                        let path = path.clone();
                        push_button("side-copy", Some("copy"), t("Make a copy"), false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let copy = this.document.update(cx, |d, cx| d.copy_show(&path, cx));
                                if copy.is_some() {
                                    this.ui.picked_show = copy;
                                }
                                cx.notify();
                            }),
                        )
                    })
                    .child(
                        icon_button(
                            "side-pdf",
                            "download",
                            t("Save as PDF, to print or send"),
                            false,
                            true,
                        )
                        .on_click(cx.listener({
                            let path = path.clone();
                            move |this, e: &gpui::ClickEvent, _, cx| {
                                let rows = [(t("The order"), false), (t("With all words"), true)]
                                    .map(|(label, words)| {
                                        let path = path.clone();
                                        context_row("file-text", label, move |this, _, cx| {
                                            this.print_show(&path, words, cx)
                                        })
                                    });
                                this.open_context(e.position(), t("Save as PDF"), rows.into(), cx);
                            }
                        })),
                    )
                    .child({
                        let path = path.clone();
                        icon_button(
                            "side-export",
                            "upload",
                            t("Export for another computer"),
                            false,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.open_export(&path, cx)))
                    })
                    .child({
                        let path = path.clone();
                        icon_button(
                            "side-delete",
                            "trash-2",
                            if is_open {
                                t("This one is open. Open another one before deleting it.")
                            } else {
                                t("Delete (it goes to Lucerna\u{2019}s Deleted folder)")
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
                t("Date"),
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .child(
                        icon_button(
                            "date-back",
                            "chevron-left",
                            t("A week earlier"),
                            false,
                            true,
                        )
                        .size(px(26.0))
                        .on_click(cx.listener(shift(-7, path.clone()))),
                    )
                    .child(self.field(Field::ShowDate(path.clone()), &date, t("Set a date"), cx))
                    .child(
                        icon_button("date-next", "chevron-right", t("A week later"), false, true)
                            .size(px(26.0))
                            .on_click(cx.listener(shift(7, path.clone()))),
                    ),
            ))
            .child(self.tags_line(Field::ShowTags(path.clone()), &show.tags.join(", "), cx))
            .child(labeled(t("Changed"), detail(changed_on(show.changed))))
            .child(heading(t("In this run of show")))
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
        let title = name.to_string();
        let name = name.to_string();
        let mut rows = vec![
            context_row("play", t("Open"), move |this, _, cx| {
                this.open_show(&open, cx);
                this.screen = Screen::Present;
            }),
            context_row("text-cursor-input", t("Rename"), move |this, window, cx| {
                this.edit_field(Field::ShowName(rename.clone()), &name, window, cx)
            }),
            context_row("copy", t("Make a copy"), move |this, _, cx| {
                let copy = this.document.update(cx, |d, cx| d.copy_show(&copy, cx));
                if copy.is_some() {
                    this.ui.picked_show = copy;
                }
            }),
        ];
        for (label, words) in [
            (t("Save as PDF: the order"), false),
            (t("Save as PDF: with all words"), true),
        ] {
            let path = path.to_path_buf();
            rows.push(context_row("download", label, move |this, _, cx| {
                this.print_show(&path, words, cx)
            }));
        }
        let export = path.to_path_buf();
        rows.push(context_row(
            "upload",
            t("Export for another computer"),
            move |this, _, cx| this.open_export(&export, cx),
        ));
        // The open one can't be deleted.
        if !is_open {
            rows.push(context_row("trash-2", t("Delete"), move |this, _, cx| {
                this.document.update(cx, |d, cx| d.delete_show(&delete, cx));
                this.ui.picked_show = None;
            }));
        }
        self.open_context(at, title, rows, cx);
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
        let print = path.to_path_buf();
        let (edit, rename, copy, add, delete) = (
            path.to_path_buf(),
            path.to_path_buf(),
            path.to_path_buf(),
            path.to_path_buf(),
            path.to_path_buf(),
        );
        let title = name.to_string();
        let name = name.to_string();
        // What Lucerna downloaded for it, such as a lesson's videos.
        let media: Vec<std::path::PathBuf> = lucerna_storage::library::open(path)
            .map(|item| lucerna_storage::media_of(&[item]))
            .unwrap_or_default()
            .into_iter()
            .map(std::path::PathBuf::from)
            .filter(|p| crate::media_library::is_own(p) && p.exists())
            .collect();
        let whole = path.to_path_buf();
        let mut rows = vec![
            context_row("pencil", t("Edit"), move |this, _, cx| {
                this.edit_library(&edit, cx)
            }),
            context_row("text-cursor-input", t("Rename"), move |this, window, cx| {
                this.edit_field(Field::LibraryName(rename.clone()), &name, window, cx)
            }),
            context_row("copy", t("Make a copy"), move |this, _, cx| {
                let copy = this
                    .document
                    .update(cx, |d, cx| d.copy_in_library(&copy, cx));
                if copy.is_some() {
                    this.ui.picked_show = copy;
                }
            }),
            context_row("plus", t("Add to run of show"), move |this, _, cx| {
                this.add_from_library(&add, cx)
            }),
            context_row("download", t("Save as PDF"), move |this, _, cx| {
                this.print_entry(&print, cx)
            }),
            context_row("trash-2", t("Delete"), move |this, _, cx| {
                this.document
                    .update(cx, |d, cx| d.delete_from_library(&delete, cx));
                this.ui.picked_show = None;
            }),
        ];
        if !media.is_empty() {
            rows.push(context_row(
                "trash-2",
                t("Delete with its videos and pictures"),
                move |this, _, cx| {
                    let done = this.document.update(cx, |d, cx| {
                        d.delete_from_library(&whole, cx);
                        d.delete_media(media.clone(), cx)
                    });
                    this.ui.picked_show = None;
                    this.look_again_after(done, cx);
                },
            ));
        }
        self.open_context(at, title, rows, cx);
    }

    fn add_from_library(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let after = self.after_selected(cx);
        self.add_library_row(path, after, cx);
        let name = self.document.read(cx).display_name();
        self.document
            .update(cx, |d, cx| d.tell(tf("Added to {name}", &[&name]), cx));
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

    /// The choice of a tag to list by, when anything has one. `tags` may
    /// name one more than once.
    pub(crate) fn tag_filter(&self, mut tags: Vec<String>, cx: &mut Context<Self>) -> Option<Div> {
        tags.sort_by_key(|t| (t.to_lowercase(), t.clone()));
        // One entry for "Hymn" and "hymn".
        tags.dedup_by_key(|t| t.to_lowercase());
        if tags.is_empty() && self.ui.show_tag.is_none() {
            return None;
        }
        let choices = std::iter::once(None)
            .chain(tags.into_iter().map(Some))
            .map(|tag| {
                let label = tag.clone().unwrap_or(t("Any tag").into());
                choice(label, move |this, _, cx| {
                    this.ui.show_tag = tag.clone();
                    cx.notify();
                })
            })
            .collect();
        let shown = self.ui.show_tag.clone().unwrap_or(t("Any tag").into());
        Some(self.dropdown("tag-filter", shown, 170.0, choices, cx))
    }

    fn presentations_section(&self, cx: &mut Context<Self>) -> Div {
        let query = self.show_search.read(cx).text().to_string();
        let filter = self.ui.show_filter.clone();
        let entries = self.document.read(cx).library().to_vec();
        let tag = self.ui.show_tag.clone();
        let tags: Vec<String> = entries.iter().flat_map(|e| e.tags.clone()).collect();
        let mut pills = div().flex().flex_wrap().items_center().gap_2();
        let choices = [
            (t("All").to_string(), None),
            (t("Songs").into(), Some("Song".to_string())),
            (t("Presentations").into(), Some("Presentation".into())),
        ];
        for (label, value) in choices {
            let on = filter == value;
            pills = pills.child(pill(format!("lib-filter-{label}"), label, on).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.ui.show_filter = value.clone();
                    cx.notify();
                }),
            ));
        }
        // What seems to be saved more than once, and which belong together.
        let twins: std::collections::HashMap<std::path::PathBuf, usize> =
            lucerna_storage::library::twins(&entries)
                .into_iter()
                .enumerate()
                .flat_map(|(group, all)| all.into_iter().map(move |i| (i, group)))
                .map(|(i, group)| (entries[i].path.clone(), group))
                .collect();
        let twice = self.ui.show_twins && !twins.is_empty();
        if !twins.is_empty() {
            pills = pills.child(
                pill("lib-twins", tf("Saved twice: {}", &[&twins.len()]), twice)
                    .tooltip(|_, cx| {
                        crate::present::tooltip_view(
                            t("Songs and presentations with the same name or the same words")
                                .into(),
                            cx,
                        )
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.ui.show_twins = !this.ui.show_twins;
                        cx.notify();
                    })),
            );
        }
        let pills = pills.children(self.tag_filter(tags, cx));
        let mut found: Vec<_> = entries
            .into_iter()
            .filter_map(|e| Some((e.rank(&query)?, e)))
            .filter(|(_, e)| filter.as_ref().is_none_or(|kind| e.kind == *kind))
            .filter(|(_, e)| tag.as_ref().is_none_or(|t| has_tag(&e.tags, t)))
            .filter(|(_, e)| !twice || twins.contains_key(&e.path))
            .collect();
        // Those with the words in their name come first.
        found.sort_by_key(|(rank, _)| *rank);
        if twice {
            found.sort_by_key(|(_, e)| twins.get(&e.path).copied());
        }
        let found: Vec<_> = found.into_iter().map(|(_, e)| e).collect();
        let picked = self.ui.picked_show.clone();
        let mut list = div()
            .id("presentations")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .scrolls("presentations");
        if found.is_empty() {
            list = list.child(
                detail(t(
                    "Nothing here yet. Songs and presentations you make are kept here, so you \
                     can use them again.",
                ))
                .p_3(),
            );
        }
        if twice {
            list = list.child(
                detail(t(
                    "These have the same name or the same words. Click each to compare, and \
                     delete the one you don\u{2019}t need. It goes to Lucerna\u{2019}s Deleted \
                     folder, and runs of show that use it keep their copy.",
                ))
                .p_3(),
            );
        }
        let mut group = None;
        for entry in &found {
            let now = twins.get(&entry.path).copied();
            if twice && group.is_some() && group != now {
                list = list.child(div().flex_none().h(px(14.0)));
            }
            group = now;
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
                    .child(detail(entry.tags.join(", ")).max_w(px(160.0)).truncate())
                    .children(twice.then(|| {
                        let path = entry.path.clone();
                        self.delete_button(
                            format!("twin-delete-{}", path.display()),
                            t("Delete this one from the library"),
                            cx,
                            move |this, cx| {
                                this.document
                                    .update(cx, |d, cx| d.delete_from_library(&path, cx));
                                this.ui.picked_show = None;
                            },
                        )
                    })),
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
                            t("Presentations"),
                            t(
                                "Songs and presentations, ready for any run of show. Double-click \
                             one to edit it.",
                            ),
                        )
                        .child(search_box(&self.show_search))
                        .child(
                            icon_button(
                                "manage-tags",
                                "tag",
                                t("Rename or delete a tag everywhere"),
                                false,
                                true,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_popover(crate::ui::Popover::Tags, cx)
                            })),
                        )
                        .child(self.menu_button(
                            "lib-new",
                            t("New"),
                            112.0,
                            true,
                            vec![
                                choice(t("Presentation"), |this: &mut Self, _, cx| {
                                    this.new_library_item(false, cx)
                                }),
                                choice(t("Song"), |this: &mut Self, _, cx| {
                                    this.new_library_item(true, cx)
                                }),
                                choice(
                                    t("Find a song online\u{2026}"),
                                    |this: &mut Self, window, cx| {
                                        this.open_find_song(false, window, cx)
                                    },
                                ),
                                choice(t("Import\u{2026}"), |this: &mut Self, _, cx| {
                                    this.open_import(cx)
                                }),
                            ],
                            cx,
                        )),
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
            .scrolls_over("tag-list");
        let tags = self.document.read(cx).all_tags();
        if tags.is_empty() {
            list = list.child(detail(t("No tags yet.")).py_2());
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
                        t("Tag"),
                        cx,
                    )))
                    .child(detail(tf("used {count}\u{00d7}", &[&count])))
                    .child(self.delete_button(
                        format!("tag-delete-{tag}"),
                        t("Take this tag off everything"),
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
            .child(heading(t("Tags")))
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
            .child(crate::ui::big_name().child(entry.name.clone()))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        push_button("pres-edit", Some("pencil"), t("Edit"), true).on_click(
                            cx.listener(move |this, _, _, cx| this.edit_library(&edit, cx)),
                        ),
                    )
                    .child(
                        push_button("pres-add", Some("plus"), t("Add to run of show"), false)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.add_from_library(&add, cx)),
                            ),
                    )
                    .child(self.delete_button(
                        "pres-delete",
                        t("Delete from the library. Runs of show that use it keep their copy."),
                        cx,
                        move |this, cx| {
                            this.document
                                .update(cx, |d, cx| d.delete_from_library(&delete, cx));
                            this.ui.picked_show = None;
                        },
                    )),
            )
            .child(self.tags_line(Field::LibraryTags(path), &entry.tags.join(", "), cx))
            .children(
                self.usage
                    .read(cx)
                    .about(&entry.name)
                    .map(|when| labeled(t("Last shown"), detail(when))),
            )
            .children(
                (!used.is_empty())
                    .then(|| labeled(t("Used in"), detail(used.join(", ")).flex_1().min_w_0())),
            )
            .child(slides)
    }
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
        crate::language::month(&w)
            .or_else(|| NAMES.iter().position(|n| w.starts_with(n)))
            .map(|i| i as i16 + 1)
    };
    // "Sun, Dec 27": the day of the week says nothing new. In Spanish it can
    // look like a month ("mar", for Tuesday), and then it comes first.
    let mut words: Vec<&str> = words
        .into_iter()
        .filter(|w| number(w).is_some() || month(w).is_some())
        .collect();
    if words.iter().filter(|w| month(w).is_some()).count() > 1 {
        words.remove(0);
    }
    let (year, month, day) = match words.as_slice() {
        [y, m, d] if y.len() == 4 => (number(y), number(m)?, number(d)?),
        [a, b, rest @ ..] => {
            let (m, d) = match (month(a), month(b)) {
                (Some(m), _) => (m, number(b)?),
                (_, Some(m)) => (m, number(a)?),
                // 27/12 is the same day as 12/27.
                _ if number(a)? > 12 => (number(b)?, number(a)?),
                _ if crate::language::day_first() => (number(b)?, number(a)?),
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
