//! The controls every screen is built from, so they look and work the same
//! everywhere: icon buttons, buttons, tabs, search boxes, menus, and names
//! that become a text box when clicked.

use crate::language::{t, tr};
use std::rc::Rc;

use gpui::{
    AnyElement, Context, Div, ElementId, Entity, Focusable, FontWeight, MouseButton, SharedString,
    Stateful, div, prelude::*, px,
};

use crate::{
    commands_page::boxed,
    icons::icon,
    library_screen::Section,
    operator::OperatorWindow,
    present::tooltip_view,
    scrollbar::Scrolls,
    text_edit::{EditorEvent, TextEditor},
    theme,
};

/// Takes the number typed or stepped to.
type SetNumber = Rc<dyn Fn(&mut OperatorWindow, f32, &mut Context<OperatorWindow>)>;

/// The words, the translation searched, and the verses found.
type BibleHits = (
    String,
    std::sync::Arc<lucerna_bible::Bible>,
    Vec<lucerna_bible::Hit>,
);

/// What is open over the window. One at a time; a click elsewhere or Esc
/// closes it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Popover {
    /// The run-of-show switcher.
    Switcher,
    /// The mixer over Present.
    Mixer,
    /// What to add to the run of show.
    AddRow,
    /// The playlists to play.
    Playlists,
    /// Every tag, to rename or delete.
    Tags,
    /// Bringing in files from other programs.
    Import,
    /// Finding a song's words, also to put it in the run of show.
    FindSong(bool),
    /// Finding pictures, videos and lessons on the internet.
    FindMedia,
    /// Exporting a run of show, or opening an exported one.
    Export,
    /// A plan from Planning Center, as a new run of show or to update one.
    Planning,
    /// Finding anything.
    Search,
    /// The outputs, when the top bar has no room for them.
    Outputs,
    /// TVs, projectors and commands.
    Equipment,
    /// The code for phones to scan: the remote, or else the stage screen.
    Code(crate::outputs_screen::Page),
    /// The cells of the selected table or chart.
    Cells,
    /// The place whose weather slides show.
    Weather,
    /// The profiles to change to.
    Profiles,
}

/// The tabs at the bottom right of Present.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SideTab {
    #[default]
    Timers,
    Actions,
    Messages,
    Overlays,
    Sounds,
}

/// A name or value typed in place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Field {
    /// The number of a stepper, by the stepper's id.
    Number(String),
    /// A run of show's name, by its file.
    ShowName(std::path::PathBuf),
    /// The open run of show's date.
    ShowDate(std::path::PathBuf),
    /// Its tags.
    ShowTags(std::path::PathBuf),
    /// A heading, action or playlist row's name.
    RowName(usize),
    TimerName(u32),
    TimerLength(u32),
    ActionName(u32),
    VariableName(String),
    VariableValue(String),
    /// The name on a sound button.
    SoundName(u32),
    /// The words to find in Find and replace, and the ones to put there.
    FindWords,
    ReplaceWords,
    /// What a QR code opens, in the designer.
    QrText,
    /// A cell of a table or chart, by its row and column, and the web
    /// address the cells come from.
    Cell(usize, usize),
    SheetAddress,
    /// The place to show the weather of.
    WeatherPlace,
    /// The operator's own key for a place with free media.
    MediaKey(lucerna_import::online::Place),
    MessageName(u32),
    MessageText(u32),
    OverlayName(u32),
    /// A library presentation's name, by its file.
    LibraryName(std::path::PathBuf),
    /// A library presentation's tags, by its file.
    LibraryTags(std::path::PathBuf),
    /// The tags of a template or layout (see [`design_key`]).
    DesignTags(String),
    /// A tag's name, everywhere.
    TagName(String),
    /// The address of a web page to add, and a page's name by its address.
    NewWebPage,
    WebPageName(String),
    /// A page's address, by the one it has now.
    WebPageAddress(String),
    PlaylistName(u32),
    /// One picture's own seconds in a playlist, by its place.
    PlaylistItemSeconds(u32, usize),
    /// A detail of a song, by its file and the detail's name.
    SongInfo(std::path::PathBuf, String),
    /// A detail to add to every song.
    NewSongDetail,
    /// A command's name, and its texts.
    CommandName(u32),
    CommandText(u32, CommandPart),
    /// A variable of Companion that a command sets, by its place there.
    CompanionName(u32, usize),
    /// The value it gets.
    CompanionValue(u32, usize),
    /// A TV's name, and its address and codes.
    TvName(u32),
    TvText(u32, TvPart),
    /// A step's words, by what the step belongs to and its place there.
    StepText(crate::actions_screen::Home, usize),
    /// A calendar event's name, time and first day.
    EventName(u32),
    EventTime(u32),
    EventDate(u32),
    /// How long a slide stays up: this one in Present, or the one in the
    /// designer.
    NextAfter(Option<lucerna_core::Cursor>),
    LookName(u32),
    /// When a slide comes on along with a recording: the item and the place
    /// of the time in its list.
    SlideTime(u64, usize),
    /// The time of a slide that has none: the item and the slide.
    SlideTimeNew(u64, usize),
    /// The timecode an item begins at.
    ItemTimecode(u64),
    LightName(u32),
    /// The heading of the page on the audience's phones.
    AudienceTitle,
    PollQuestion(u32),
    /// An answer of a poll, by its place.
    PollAnswer(u32, usize),
    LightSceneName(u32),
    /// Where the lights are sent to.
    LightsAddress,
    /// The timecode that runs an action, by its place among what runs it.
    TriggerTimecode(u32, usize),
    /// A slice of an output, by the output and its place there.
    SliceName(u32, usize),
    OutputName(u32),
    /// A mix on the Sound screen, by its place (0 is Main).
    MixName(usize),
    TemplateName(String),
    /// The name of a layer in the designer, by its place.
    LayerName(usize),
    /// The name of a profile.
    ProfileName(u32),
    /// The PIN to change to full access.
    ProfilePin,
    /// A new PIN for full access.
    FullAccessPin,
    /// The name of the selected text box, on the right.
    BoxName,
    /// What a box goes by to show.
    ShowValue,
    LayoutName(String),
    /// The name of what is being designed: a template, layout or overlay.
    DesignName,
    DisplayName(String),
    /// The name and tags of the item in Prepare.
    ItemName,
    ItemTags,
    /// A color by its code, in the designer.
    ColorCode(crate::slide_editor::HexTarget),
    /// Where the slide's video starts or (true) ends.
    MediaTime(bool),
    /// A song's author, copyright, CCLI number or key, by number.
    SongDetail(u8),
    /// A name to keep the song's arrangement under.
    ArrangementName,
}

/// What is typed for a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommandPart {
    Address,
    Extra,
    Text,
}

/// What is typed for a TV.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TvPart {
    Address,
    Mac,
    Code,
}

/// What the interface remembers that isn't the show.
#[derive(Default)]
pub(crate) struct UiState {
    pub popover: Option<Popover>,
    /// How new lines around the cells of a table look.
    pub pen: crate::table_edit::Pen,
    /// The screen the box for Bible passages is open on. It stays there while
    /// other things open and close over it.
    pub(crate) scripture: Option<crate::operator::Screen>,
    /// The right-click menu of a slide in Present.
    pub(crate) slide_menu: Option<crate::slide_menu::SlideMenu>,
    pub side_tab: SideTab,
    /// Whether Present shows the strip for the times of slides.
    pub timing_open: bool,
    /// Whether the operator view is being arranged.
    pub arranging: bool,
    /// How much larger than fitting the window the slide being designed
    /// is; `None` fits. And where its room and the strip are scrolled to.
    pub(crate) design_zoom: Option<f32>,
    /// The open tab of the designer's ribbon.
    pub(crate) ribbon: crate::ribbon::RibbonTab,
    /// The part of a zoom step the wheel has turned so far.
    pub(crate) zoom_turn: f32,
    pub(crate) design_scroll: gpui::ScrollHandle,
    /// What the list under the run of show's + has.
    pub(crate) add_kind: crate::run_list::AddKind,
    /// Where the slide lay in it when it was last drawn.
    pub(crate) design_place: std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>,
    /// The designer's guide being dragged.
    pub(crate) guide_drag: Option<crate::guides::GuideDrag>,
    pub(crate) strip_scroll: gpui::ScrollHandle,
    /// The Library screen's section and what is picked in it.
    pub section: Section,
    /// The sections the Library, Setup and Outputs were at last.
    pub(crate) sections: (Option<Section>, Option<Section>, Option<Section>),
    pub picked_show: Option<std::path::PathBuf>,
    pub show_filter: Option<String>,
    /// Whether Presentations shows only what seems to be saved twice.
    pub show_twins: bool,
    pub(crate) replace: crate::replace_page::Replace,
    /// Lists only what has this tag.
    pub show_tag: Option<String>,
    /// Whether the PIN for full access is being asked for.
    pub(crate) profile_asked: bool,
    /// Whether the one typed last was wrong.
    pub(crate) profile_wrong: bool,
    /// What came of a new PIN.
    pub(crate) pin_note: Option<String>,
    pub picked_id: Option<u32>,
    /// The light or scene on the lights' page.
    /// Whether the words box of a song shows its chords.
    pub chords_in_words: bool,
    pub picked_light: Option<crate::lights::Picked>,
    /// The poll on the audience's page, or `None` for its questions.
    pub picked_poll: Option<u32>,
    /// The TVs picked together with Ctrl or Shift.
    pub(crate) picked_tvs: Vec<u32>,
    pub picked_name: Option<String>,
    /// The open drop-down list, by its id, and the one just closed by a
    /// click elsewhere.
    pub menu: Option<String>,
    menu_closed: Option<(String, std::time::Instant)>,
    /// Since when the slide being designed plays how it comes in.
    pub(crate) trying: Option<std::time::Instant>,
    /// The delete button that was clicked once and asks to be sure.
    pub(crate) sure: Option<String>,
    /// The calendar's month, as months from this one, and the day picked.
    pub calendar: i32,
    pub picked_day: Option<String>,
    /// Whether a section's left column shows what goes into the open thing
    /// (media, steps) instead of the things.
    pub from_parts: bool,
    /// The book and chapter the passage box is at, and the verses picked.
    pub(crate) bible_at: Option<(usize, usize)>,
    pub(crate) bible_picked: Option<(usize, usize)>,
    pub(crate) bible_scroll: gpui::ScrollHandle,
    pub(crate) book_scroll: gpui::ScrollHandle,
    /// The song whose details are open.
    pub(crate) song: crate::song_details::OpenSong,
    /// What was searched for last in the Bible, and what that found.
    pub(crate) bible_hits: std::cell::RefCell<Option<BibleHits>>,
    /// A translation being fetched or read, or why that failed.
    pub(crate) bible_work: Option<Result<String, String>>,
    /// What was found in the box for finding a song.
    pub(crate) find_song: crate::find_song::FindSong,
    pub(crate) drawing: crate::draw_page::Drawing,
    /// What is picked and dragged in Slices and blending.
    pub(crate) slicing: crate::slices_page::Slicing,
    pub(crate) find_media: crate::find_media::FindMedia,
    /// What the import box shows.
    pub(crate) import: crate::imports::ImportState,
    /// What the box for the weather shows.
    pub(crate) weather: crate::weather::WeatherBox,
    /// The result Enter takes in the search box, and the media files to
    /// search, read when it opens.
    pub(crate) search_at: usize,
    pub(crate) search_media: Vec<std::path::PathBuf>,
    /// What the next keys pressed shall do, and what came of the last.
    pub(crate) keys_for: Option<String>,
    /// The MIDI message being put together by hand, and what for.
    pub(crate) midi_by_hand: Option<crate::midi_part::ByHand>,
    pub(crate) keys_note: Option<String>,
    /// The files being copied to another folder, or what came of it.
    pub(crate) files_work: Option<crate::files_page::Work>,
    /// What the box for exporting a run of show has.
    pub(crate) export: crate::export::ExportBox,
    /// What the box for Planning Center has.
    pub(crate) planning: crate::planning_box::PlanningBox,
    /// How far back the usage page looks, and whether at more than songs.
    pub(crate) usage_back: crate::usage::Back,
    pub(crate) usage_all: bool,
    /// The field being typed in.
    pub field: Option<Field>,
    /// Every field on screen with what is in it, in order, for the Tab key.
    pub(crate) fields: std::cell::RefCell<Vec<(Field, String)>>,
    /// What each stepper on screen does with a new number, by its id.
    pub(crate) numbers: std::cell::RefCell<std::collections::HashMap<String, SetNumber>>,
    /// The right-click menu: where it is and what is in it.
    pub(crate) context: Option<ContextMenu>,
}

/// A row of a right-click menu: its icon, its words and what it does.
pub(crate) type ContextRow = (&'static str, SharedString, Pick);

/// The open right-click menu.
#[derive(Clone)]
pub(crate) struct ContextMenu {
    at: gpui::Point<gpui::Pixels>,
    /// What it is about, above its rows.
    title: SharedString,
    rows: Rc<Vec<ContextRow>>,
    /// Whether the editor's tools are above the rows.
    pub(crate) tools: bool,
}

/// A line between two groups of a right-click menu.
pub(crate) fn context_line() -> ContextRow {
    ("", "".into(), Box::new(|_, _, _| {}))
}

/// Makes a [`ContextRow`].
pub(crate) fn context_row(
    icon_name: &'static str,
    label: impl Into<SharedString>,
    pick: impl Fn(&mut OperatorWindow, &mut gpui::Window, &mut Context<OperatorWindow>) + 'static,
) -> ContextRow {
    (icon_name, label.into(), Box::new(pick))
}

/// What a choice in a drop-down list does.
pub(crate) type Pick =
    Box<dyn Fn(&mut OperatorWindow, &mut gpui::Window, &mut Context<OperatorWindow>)>;

/// A choice in a drop-down list: its words and what it does.
pub(crate) type Choice = (String, Pick);

/// Makes a [`Choice`].
pub(crate) fn choice(
    label: impl Into<String>,
    pick: impl Fn(&mut OperatorWindow, &mut gpui::Window, &mut Context<OperatorWindow>) + 'static,
) -> Choice {
    (label.into(), Box::new(pick))
}

/// The first number in what was typed: "5", "-3.5 dB" or "HDMI 2".
/// The name of what a page or column is about, as its first line. As high
/// as a page's own title, so they line up side by side.
pub(crate) fn big_name() -> Div {
    div()
        .min_w_0()
        .min_h(px(HEAD))
        .flex()
        .items_center()
        .text_size(px(18.0))
        .font_weight(FontWeight::SEMIBOLD)
}

/// The height of the first line of a page, with or without buttons.
pub(crate) const HEAD: f32 = 40.0;

fn typed_number(text: &str) -> Option<f32> {
    let text = text.replace('\u{2212}', "-").replace(',', ".");
    let start = text.find(|c: char| c.is_ascii_digit() || c == '.')?;
    let rest = &text[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let number: f32 = rest[..end].trim_end_matches('.').parse().ok()?;
    Some(if text[..start].ends_with('-') {
        -number
    } else {
        number
    })
}

/// `value` moved by `by` steps, onto a whole number of steps.
fn stepped(value: f32, step: f32, by: i32) -> f32 {
    // Counted in steps, so that 0.1 + 0.1 + 0.1 is 0.3.
    let steps = (value / step).round() + by as f32;
    if step < 1.0 {
        steps / (1.0 / step).round()
    } else {
        steps * step
    }
}

/// A setting that is on or off, with its name.
pub(crate) fn switch(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .text_size(px(13.0))
        .child(
            div()
                .w(px(32.0))
                .h(px(18.0))
                .p(px(2.0))
                .rounded_full()
                .flex()
                .when(on, |d| d.bg(theme::preview_blue()).justify_end())
                .when(!on, |d| d.bg(theme::slate()))
                .child(div().size(px(14.0)).rounded_full().bg(gpui::white())),
        )
        .child(label.into())
}

/// `list` opened under the control it belongs to, over everything else and
/// kept inside the window. The control must be `relative`.
pub(crate) fn under(list: impl IntoElement) -> Div {
    div().absolute().left_0().top_full().child(
        gpui::deferred(
            gpui::anchored()
                .snap_to_window_with_margin(px(8.0))
                .child(list),
        )
        // Over the right-click menus, which have drop-downs too.
        .with_priority(4),
    )
}

/// A button that is only an icon, with its name as the tooltip.
pub(crate) fn icon_button(
    id: impl Into<SharedString>,
    name: &'static str,
    tip: impl Into<SharedString>,
    on: bool,
    enabled: bool,
) -> Stateful<Div> {
    let tip: SharedString = tip.into();
    div()
        .id(ElementId::Name(id.into()))
        .size(px(34.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .border_1()
        .border_color(if on {
            theme::preview_blue()
        } else {
            gpui::transparent_black()
        })
        .when(on, |d| d.bg(theme::selected()))
        .when(!tip.is_empty(), |d| {
            d.tooltip(move |_, cx| tooltip_view(tip.to_string(), cx))
        })
        .when(enabled, |d| {
            d.cursor_pointer().hover(|s| s.bg(theme::line()))
        })
        .child(icon(
            name,
            18.0,
            if enabled {
                theme::soft_white()
            } else {
                theme::slate()
            },
        ))
}

/// A button with words and, if given, an icon.
pub(crate) fn push_button(
    id: impl Into<SharedString>,
    icon_name: Option<&'static str>,
    label: impl Into<SharedString>,
    primary: bool,
) -> Stateful<Div> {
    let ink = if primary {
        theme::ink()
    } else {
        theme::soft_white()
    };
    div()
        .id(ElementId::Name(id.into()))
        .h(px(34.0))
        .px_3()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(if primary {
            theme::warm_gold()
        } else {
            theme::line_strong()
        })
        .bg(if primary {
            theme::warm_gold()
        } else {
            theme::raised()
        })
        .text_color(ink)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |s| {
            s.border_color(if primary {
                theme::soft_gold()
            } else {
                theme::mist()
            })
        })
        .children(icon_name.map(|n| icon(n, 16.0, ink)))
        .child(label.into())
}

/// One tab of a row of tabs.
pub(crate) fn tab(
    id: impl Into<SharedString>,
    icon_name: Option<&'static str>,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let color = if on {
        theme::soft_white()
    } else {
        theme::mist()
    };
    div()
        .id(ElementId::Name(id.into()))
        .flex_1()
        .h(px(34.0))
        .px_2()
        .flex()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded_md()
        .border_1()
        .border_color(if on {
            theme::preview_blue()
        } else {
            gpui::transparent_black()
        })
        .when(on, |d| d.bg(theme::selected()))
        .text_size(px(13.0))
        .text_color(color)
        .cursor_pointer()
        .hover(|s| s.text_color(theme::soft_white()))
        .children(icon_name.map(|n| icon(n, 16.0, color)))
        .child(label.into())
}

/// The row tabs sit in.
pub(crate) fn tab_row() -> Div {
    div()
        .flex()
        .flex_none()
        .gap_1()
        .p(px(3.0))
        .rounded_md()
        .bg(theme::deep_navy())
}

/// A filter that is on or off.
pub(crate) fn pill(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .px_3()
        .py_1()
        .rounded_full()
        .border_1()
        .border_color(if on {
            theme::preview_blue()
        } else {
            theme::line_strong()
        })
        .when(on, |d| d.bg(theme::selected()))
        .text_size(px(12.0))
        .cursor_pointer()
        .hover(|s| s.border_color(theme::mist()))
        .child(label.into())
}

/// How tags are typed.
const TAGS: &str = tr!(
    "Click to type tags. Put a comma between them: Christmas, choir, slow. The lists \
                    can then show only what has a tag."
);

/// A small heading over a list.
pub(crate) fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::mist())
        .child(text.into())
}

/// Small text beside or under something.
pub(crate) fn detail(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.0))
        .text_color(theme::mist())
        .child(text.into())
}

/// A search box with its magnifying glass.
pub(crate) fn search_box(editor: &Entity<TextEditor>) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w(px(140.0))
        .items_center()
        .gap_2()
        .child(icon("search", 16.0, theme::mist()))
        .child(div().flex_1().min_w_0().child(editor.clone()))
}

/// A box that floats over the window.
pub(crate) fn float() -> Div {
    div()
        .absolute()
        .rounded_lg()
        .bg(theme::raised())
        .border_1()
        .border_color(theme::line_strong())
        .shadow_lg()
        .occlude()
}

/// A row in a menu or a short list.
pub(crate) fn menu_row(
    id: impl Into<SharedString>,
    icon_name: &'static str,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .py_2()
        .rounded_md()
        .cursor_pointer()
        .hover(|s| s.bg(theme::line()))
        .child(icon(icon_name, 16.0, theme::mist()))
        .child(div().flex_1().min_w_0().truncate().child(label.into()))
}

impl OperatorWindow {
    /// Opens `popover`, or closes it if it is open.
    pub(crate) fn toggle_popover(&mut self, popover: Popover, cx: &mut Context<Self>) {
        if self.ui.popover.as_ref() != Some(&popover) && !self.may_pop(&popover, cx) {
            return;
        }
        if popover == Popover::AddRow {
            self.read_media_names(cx);
        }
        self.ui.popover = if self.ui.popover.as_ref() == Some(&popover) {
            None
        } else {
            Some(popover)
        };
        cx.notify();
    }

    /// Enter in a pop-up's search box takes its first result; Esc closes it.
    pub(crate) fn search_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        cx.notify();
        match (event, &self.ui.popover) {
            (EditorEvent::Changed, Some(Popover::Search)) => self.ui.search_at = 0,
            (EditorEvent::Up, Some(Popover::Search)) => {
                self.ui.search_at = self.ui.search_at.saturating_sub(1);
            }
            (EditorEvent::Down, Some(Popover::Search)) => {
                let last = self.search_results(cx).len().saturating_sub(1);
                self.ui.search_at = (self.ui.search_at + 1).min(last);
            }
            (EditorEvent::Entered, Some(Popover::Search)) => self.take_search(cx),
            (EditorEvent::Entered, Some(Popover::Switcher)) => {
                let first = self
                    .switcher_shows(cx)
                    .into_iter()
                    .flat_map(|(_, shows)| shows)
                    .next();
                if let Some(show) = first {
                    self.open_show(&show.path, cx);
                }
            }
            (EditorEvent::Entered, Some(Popover::AddRow)) => self.add_first_choice(cx),
            (EditorEvent::Done, Some(Popover::Switcher | Popover::AddRow | Popover::Search)) => {
                self.ui.popover = None;
            }
            _ => {}
        }
    }

    /// Opens a right-click menu at the pointer.
    pub(crate) fn open_context(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        title: impl Into<SharedString>,
        rows: Vec<ContextRow>,
        cx: &mut Context<Self>,
    ) {
        self.ui.context = Some(ContextMenu {
            at,
            title: title.into(),
            rows: Rc::new(rows),
            tools: false,
        });
        cx.notify();
    }

    /// Closes the right-click menu, and nothing else, if one is open.
    pub(crate) fn close_context(&mut self, cx: &mut Context<Self>) {
        if self.ui.context.take().is_some() {
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// The open right-click menu.
    pub(crate) fn context_layer(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ContextMenu {
            at,
            title,
            rows,
            tools,
        } = self.ui.context.clone()?;
        let mut list = div()
            .id("context-menu")
            .min_w(px(180.0))
            .p_1()
            .rounded_md()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::line_strong())
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.ui.context = None;
                cx.notify();
            }))
            .child(
                div()
                    .px_2()
                    .pt_1()
                    .pb(px(6.0))
                    .mb_1()
                    .max_w(px(260.0))
                    .truncate()
                    .border_b_1()
                    .border_color(theme::line_strong())
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::mist())
                    .child(title),
            )
            .children(if tools {
                self.editor_menu_tools(cx)
            } else {
                None
            });
        for (n, (icon_name, label, _)) in rows.iter().enumerate() {
            if label.is_empty() {
                list = list.child(div().h(px(1.0)).my_1().bg(theme::line_strong()));
                continue;
            }
            let rows = rows.clone();
            list = list.child(
                menu_row(format!("context-{n}"), icon_name, label.clone()).on_click(cx.listener(
                    move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.ui.context = None;
                        (rows[n].2)(this, window, cx);
                        cx.notify();
                    },
                )),
            );
        }
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position(at)
                    .snap_to_window_with_margin(px(8.0))
                    .child(list),
            )
            .with_priority(3)
            .into_any_element(),
        )
    }

    /// `field`'s text box while it is being typed in, else plain words: for
    /// lists, where a click selects the row and Rename is in its menu.
    pub(crate) fn name_in_list(&self, field: &Field, value: &str) -> Div {
        if self.ui.field.as_ref() == Some(field) {
            return div()
                .flex_1()
                .min_w(px(60.0))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(self.field_editor.clone());
        }
        div().truncate().child(value.to_string())
    }

    /// What is open over the window, on a sheet that closes it when clicked.
    pub(crate) fn popover_layer(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let content = match self.ui.popover.as_ref()? {
            Popover::Switcher => self.switcher(cx),
            Popover::Mixer => self.mixer_popover(cx),
            Popover::Outputs => self.outputs_popover(cx),
            Popover::Equipment => self.equipment_popover(cx),
            Popover::Code(page) => self.code_popover(*page, cx),
            Popover::AddRow => self.add_row_menu(cx),
            Popover::Playlists => self.playlists_popover(cx),
            Popover::Tags => self.tags_popover(cx),
            Popover::Import => self.import_popover(cx),
            Popover::FindSong(_) => self.find_song_popover(cx),
            Popover::FindMedia => self.find_media_popover(cx),
            Popover::Export => self.export_popover(cx),
            Popover::Planning => self.planning_popover(cx),
            Popover::Search => self.search_popover(cx),
            Popover::Cells => self.cells_popover(cx),
            Popover::Weather => self.weather_popover(cx),
            Popover::Profiles => self.profiles_popover(cx),
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(
                    div()
                        .id("popover-sheet")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.ui.popover = None;
                                cx.notify();
                            }),
                        ),
                )
                .child(content)
                .into_any_element(),
        )
    }

    /// Opens the list called `id`, unless this is the click that closed it.
    pub(crate) fn toggle_menu(&mut self, id: &str, cx: &mut Context<Self>) {
        let just_closed = self.ui.menu_closed.take().is_some_and(|(closed, at)| {
            closed == id && at.elapsed() < std::time::Duration::from_millis(400)
        });
        if !just_closed {
            self.ui.menu = Some(id.to_string());
        }
        cx.notify();
    }

    /// Closes the open list, remembering it for the click that did it.
    pub(crate) fn close_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.ui.menu.take() {
            self.ui.menu_closed = Some((id, std::time::Instant::now()));
        }
        cx.notify();
    }

    /// A button that deletes on the second click: the first one turns it
    /// into the question, and a click anywhere else takes that back.
    pub(crate) fn delete_button(
        &self,
        id: impl Into<String>,
        tip: &'static str,
        cx: &mut Context<Self>,
        delete: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        self.sure_button(id, ("trash-2", tip, t("Delete?")), cx, delete)
    }

    /// An icon that asks once before it does something: its picture, what
    /// it does, and the question.
    pub(crate) fn sure_button(
        &self,
        id: impl Into<String>,
        (icon, tip, question): (&'static str, &'static str, &'static str),
        cx: &mut Context<Self>,
        act: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let id: String = id.into();
        if self.ui.sure.as_ref() == Some(&id) {
            return push_button(format!("{id}-sure"), None, question, false)
                .border_color(theme::alert())
                .text_color(theme::alert())
                .tooltip(move |_, cx| tooltip_view(tip.into(), cx))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.ui.sure = None;
                    cx.notify();
                }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ui.sure = None;
                    act(this, cx);
                    cx.notify();
                }));
        }
        icon_button(id.clone(), icon, tip, false, true).on_click(cx.listener(
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.ui.sure = Some(id.clone());
                cx.notify();
            },
        ))
    }

    /// A box showing the choice made, that opens a list of the others.
    pub(crate) fn dropdown(
        &self,
        id: impl Into<String>,
        shown: impl Into<SharedString>,
        width: f32,
        choices: Vec<Choice>,
        cx: &mut Context<Self>,
    ) -> Div {
        self.menu_button(id, shown, width, false, choices, cx)
    }

    /// A [`dropdown`](Self::dropdown), in gold when it is what a page is
    /// for, such as making something new.
    pub(crate) fn menu_button(
        &self,
        id: impl Into<String>,
        shown: impl Into<SharedString>,
        width: f32,
        primary: bool,
        choices: Vec<Choice>,
        cx: &mut Context<Self>,
    ) -> Div {
        let id: String = id.into();
        let ink = if primary { theme::ink() } else { theme::mist() };
        let open = self.ui.menu.as_ref() == Some(&id);
        let click = id.clone();
        let button = div()
            .id(ElementId::Name(format!("drop-{id}").into()))
            .h(px(if primary { 34.0 } else { 32.0 }))
            .w(px(width))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .rounded_md()
            .border_1()
            .border_color(if open {
                theme::preview_blue()
            } else if primary {
                theme::warm_gold()
            } else {
                theme::line_strong()
            })
            .bg(if primary {
                theme::warm_gold()
            } else {
                theme::raised()
            })
            .when(!primary, |d| d.text_size(px(13.0)))
            .when(primary, |d| {
                d.text_color(ink)
                    .font_weight(FontWeight::MEDIUM)
                    .child(icon("plus", 16.0, ink))
            })
            .cursor_pointer()
            .hover(move |s| {
                s.border_color(if primary {
                    theme::soft_gold()
                } else {
                    theme::mist()
                })
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_menu(&click, cx);
            }))
            .child(div().flex_1().min_w_0().truncate().child(shown.into()))
            .child(icon("chevron-down", 14.0, ink));
        let mut holder = div().relative().flex().flex_col().flex_none().child(button);
        if open {
            let mut list = div()
                .id(ElementId::Name(format!("list-{id}").into()))
                .mt_1()
                .min_w(px(width))
                .max_w(px(420.0))
                .max_h(px(340.0))
                .scrolls_over(format!("list-{id}"))
                .p_1()
                .rounded_md()
                .bg(theme::raised())
                .border_1()
                .border_color(theme::line_strong())
                .shadow_lg()
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_menu(cx)));
            if choices.is_empty() {
                list = list.child(detail(t("Nothing to choose from yet.")).px_2().py_1());
            }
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
            holder = holder.child(under(list));
        }
        holder
    }

    /// A number with a minus and a plus beside it, which go by `step` or,
    /// with Shift, five times that. A click on the number types another.
    /// `set` gets the new value and keeps it within its limits.
    pub(crate) fn stepper(
        &self,
        id: impl Into<String>,
        (value, step): (f32, f32),
        shown: impl Into<String>,
        cx: &mut Context<Self>,
        set: impl Fn(&mut Self, f32, &mut Context<Self>) + 'static,
    ) -> Div {
        let id: String = id.into();
        let shown: String = shown.into();
        let set: SetNumber = Rc::new(set);
        let field = Field::Number(id.clone());
        self.on_screen(&field, &shown);
        self.ui.numbers.borrow_mut().insert(id.clone(), set.clone());
        let typing = self.ui.field.as_ref() == Some(&field);
        let button = |name: &'static str, by: i32, cx: &mut Context<Self>| {
            let set = set.clone();
            div()
                .id(ElementId::Name(format!("{id}-{name}").into()))
                .size(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(theme::line()))
                .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let by = if e.modifiers().shift { by * 5 } else { by };
                    set(this, stepped(value, step, by), cx);
                    cx.notify();
                }))
                .child(icon(name, 14.0, theme::mist()))
        };
        let less = button("minus", -1, cx);
        let more = button("plus", 1, cx);
        let middle = div()
            .id(ElementId::Name(format!("{id}-number").into()))
            .min_w(px(40.0))
            .h(px(28.0))
            .flex()
            .items_center()
            .justify_center()
            .whitespace_nowrap();
        let middle = if typing {
            middle.w(px(58.0)).child(self.field_editor.clone())
        } else {
            let value = shown.clone();
            middle
                .px_1()
                .cursor_text()
                .hover(|s| s.bg(theme::line()))
                .tooltip(|_, cx| tooltip_view(t("Click to type a number").into(), cx))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.edit_field(field.clone(), &value, window, cx);
                }))
                .child(shown)
        };
        div()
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
            .child(less)
            .child(middle)
            .child(more)
    }

    /// A number was typed into a stepper.
    pub(crate) fn number_typed(&mut self, id: &str, text: &str, cx: &mut Context<Self>) {
        let set = self.ui.numbers.borrow().get(id).cloned();
        if let (Some(set), Some(value)) = (set, typed_number(text)) {
            set(self, value, cx);
        }
    }

    /// `value` as words that turn into a text box when clicked. What is
    /// typed goes to [`OperatorWindow::field_typed`].
    pub(crate) fn field(
        &self,
        field: Field,
        value: &str,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.on_screen(&field, value);
        if self.ui.field.as_ref() == Some(&field) {
            return div()
                .flex_1()
                .min_w(px(60.0))
                .child(self.field_editor.clone())
                .into_any_element();
        }
        let shown = if value.is_empty() { empty } else { value }.to_string();
        let value_empty = value.is_empty();
        let value = value.to_string();
        let tip = match field {
            Field::ItemTags => t(TAGS),
            _ => t("Click to change"),
        };
        div()
            .id(ElementId::Name(format!("field-{field:?}").into()))
            .min_w(px(20.0))
            .px_1()
            .mx(px(-4.0))
            .rounded_sm()
            .truncate()
            .cursor_text()
            .when(value_empty, |d| d.text_color(theme::slate()))
            .hover(|s| s.bg(theme::line()))
            .tooltip(move |_, cx| tooltip_view(tip.into(), cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.edit_field(field.clone(), &value, window, cx);
            }))
            .child(shown)
            .into_any_element()
    }

    /// The tags of something, in a form.
    pub(crate) fn tags_line(&self, field: Field, tags: &str, cx: &mut Context<Self>) -> Div {
        crate::library_screen::labeled(
            t("Tags"),
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap_2()
                .child(self.boxed_field(field, tags, t("Add tags"), cx))
                .child(crate::present::info("tags-info", t(TAGS))),
        )
    }

    /// `field` in a box, for forms. A click anywhere in the box types in it.
    pub(crate) fn boxed_field(
        &self,
        field: Field,
        value: &str,
        empty: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.on_screen(&field, value);
        let id = ElementId::Name(format!("field-{field:?}").into());
        if self.ui.field.as_ref() == Some(&field) {
            // It draws its own box.
            return div()
                .id(id)
                .flex_1()
                .min_w_0()
                .max_w(px(520.0))
                .child(self.field_editor.clone());
        }
        let shown = if value.is_empty() { empty } else { value }.to_string();
        let value = value.to_string();
        boxed(div().truncate().child(shown))
            .id(id)
            .cursor_text()
            .when(value.is_empty(), |d| d.text_color(theme::slate()))
            .hover(|s| s.border_color(theme::mist()))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.edit_field(field.clone(), &value, window, cx);
            }))
    }

    /// Notes that `field` is on screen, for the Tab key.
    pub(crate) fn on_screen(&self, field: &Field, value: &str) {
        self.ui
            .fields
            .borrow_mut()
            .push((field.clone(), value.to_string()));
    }

    /// Ends typing in this field and goes to the one after or before it.
    pub(crate) fn tab_field(
        &mut self,
        forward: bool,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let next = {
            let fields = self.ui.fields.borrow();
            let here = fields
                .iter()
                .position(|(f, _)| Some(f) == self.ui.field.as_ref());
            here.and_then(|at| {
                let to = if forward { at + 1 } else { at.checked_sub(1)? };
                fields.get(to).cloned()
            })
        };
        self.field_event(EditorEvent::Done, cx);
        match next {
            Some((field, value)) => self.edit_field(field, &value, window, cx),
            None => window.focus(&self.focus, cx),
        }
    }

    /// Starts typing in `field`.
    pub(crate) fn edit_field(
        &mut self,
        field: Field,
        value: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let bare = matches!(field, Field::Number(_) | Field::Cell(..));
        let secret = matches!(field, Field::ProfilePin | Field::FullAccessPin);
        self.ui.field = Some(field);
        self.field_editor.update(cx, |e, cx| {
            e.bare = bare;
            e.secret = secret;
            e.set_text(value, cx);
            e.select_everything(cx);
        });
        let handle = self.field_editor.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// The typed text goes to its field when the operator is done.
    pub(crate) fn field_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        if !event.ends_typing() {
            return;
        }
        let Some(field) = self.ui.field.take() else {
            return;
        };
        let text = self.field_editor.read(cx).text().trim().to_string();
        self.field_typed(field, text, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{stepped, typed_number};

    #[test]
    fn typed_numbers_come_with_or_without_their_unit() {
        assert_eq!(typed_number("53%"), Some(53.0));
        assert_eq!(typed_number(" -3,5 dB"), Some(-3.5));
        assert_eq!(typed_number("HDMI 2"), Some(2.0));
        assert_eq!(typed_number(".5 s"), Some(0.5));
        assert_eq!(typed_number("Off"), None);
    }

    #[test]
    fn steps_are_even_from_any_value() {
        assert_eq!(stepped(52.9, 1.0, 1), 54.0);
        assert_eq!(stepped(0.3, 0.1, -1), 0.2);
        assert_eq!(stepped(100.0, 1.0, -5), 95.0);
        assert_eq!(stepped(90.0, 15.0, 1), 105.0);
    }
}
