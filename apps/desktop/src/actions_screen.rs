//! The Library's actions: lists of steps run with one click, by a slide,
//! or by themselves at a time or when something ends.

use crate::language::{t, tf, tr};
use gpui::{Context, Div, ElementId, Stateful, div, prelude::*, px};
use lucerna_core::{
    ALL_TVS, Cursor, Sequence, Step, Timecode, Trigger, audience::CLOSE_VOTING, lights::ALL_OFF,
    may_run_alone,
};

use crate::{
    arrange::Arranged,
    background_bar::media_name,
    icons::icon,
    library_screen::{page, pick_side, side},
    operator::OperatorWindow,
    run_list::Ghost,
    scrollbar::Scrolls,
    sequences::{to_step, to_step_setting},
    theme,
    ui::{Choice, Field, choice, detail, heading, icon_button, push_button, switch},
};

/// A step being dragged to a new place.
#[derive(Debug, Clone, Copy)]
pub struct StepDrag {
    from: usize,
}

/// A step the catalog offers: its name, its icon and what it starts as.
struct Offer {
    name: &'static str,
    icon: &'static str,
    step: Step,
}

/// The mixer strips by the name steps keep, with the name shown.
const STRIPS: [(&str, &str); 5] = [
    ("video", tr!("Video")),
    ("music", tr!("Music")),
    ("web", tr!("Web")),
    ("click", tr!("Metronome")),
    ("main", tr!("Main")),
];

/// Everything a step can do, in groups.
fn catalog() -> [(&'static str, Vec<Offer>); 7] {
    let offer = |name, icon, step| Offer { name, icon, step };
    [
        (
            t("Slides"),
            vec![
                offer(
                    t("Show a slide"),
                    "square-play",
                    Step::ShowRow {
                        row: String::new(),
                        slide: 0,
                    },
                ),
                offer(t("Next slide"), "skip-forward", Step::Next),
                offer(t("Back a slide"), "skip-back", Step::Previous),
                offer(t("Clear the slide"), "type", Step::ClearSlide),
                offer(t("Clear everything"), "x", Step::ClearAll),
                offer(t("Black on or off"), "monitor-off", Step::Black(true)),
                offer(
                    t("Open a run of show"),
                    "calendar",
                    Step::OpenShow(String::new()),
                ),
                offer(
                    t("Start a run of show"),
                    "calendar",
                    Step::StartShow(String::new()),
                ),
                offer(
                    t("Show a presentation"),
                    "file-text",
                    Step::ShowPresentation(String::new()),
                ),
                offer(
                    t("Show a Bible passage"),
                    "book-open",
                    Step::ShowPassage("John 3:16".into()),
                ),
            ],
        ),
        (
            t("Media"),
            vec![
                offer(t("Play a playlist"), "list-video", Step::PlayPlaylist(0)),
                offer(
                    t("Play a video or picture"),
                    "video",
                    Step::PlayBackground(String::new()),
                ),
                offer(
                    t("Pause or play the background"),
                    "pause",
                    Step::PauseBackground,
                ),
                offer(t("Clear the background"), "image", Step::ClearBackground),
            ],
        ),
        (
            t("Sound"),
            vec![
                offer(
                    t("Play a sound"),
                    "volume-2",
                    Step::PlaySound(String::new()),
                ),
                offer(t("Pause or play the music"), "pause", Step::PauseMusic),
                offer(t("Next song"), "skip-forward", Step::NextSong),
                offer(t("Fade out the music"), "music", Step::StopMusic),
                offer(
                    t("Set a fader"),
                    "sliders-horizontal",
                    Step::SetFader("music".into(), -10),
                ),
                offer(
                    t("Mute or unmute"),
                    "volume-x",
                    Step::Mute("music".into(), true),
                ),
                offer(
                    t("Start or stop the metronome"),
                    "metronome",
                    Step::Metronome(true),
                ),
            ],
        ),
        (
            t("Timers"),
            vec![
                offer(t("Start a timer"), "play", Step::StartTimer(0)),
                offer(
                    t("Pause or go on with a timer"),
                    "pause",
                    Step::PauseTimer(0),
                ),
                offer(t("Reset a timer"), "timer", Step::ResetTimer(0)),
                offer(
                    t("Show a timer to the audience"),
                    "monitor",
                    Step::TimerOnScreen(0, true),
                ),
            ],
        ),
        (
            t("Screens"),
            vec![
                offer(t("Show a message"), "message-square", Step::ShowMessage(0)),
                offer(t("Take messages off"), "eye-off", Step::HideMessages),
                offer(
                    t("Show or take off an overlay"),
                    "layers",
                    Step::OverlayOn(0, true),
                ),
                offer(t("Take overlays off"), "eye-off", Step::HideOverlays),
                offer(
                    t("Turn an output on or off"),
                    "monitor",
                    Step::OutputOn(0, true),
                ),
                offer(t("Change the look"), "layers", Step::UseLook(0)),
                offer(
                    t("Change an output\u{2019}s layout"),
                    "layout-dashboard",
                    Step::SetLayout(0, lucerna_core::DEFAULT_LAYOUT.into()),
                ),
            ],
        ),
        (
            t("Equipment"),
            vec![
                offer(t("Send a command"), "send", Step::SendCommand(0)),
                offer(t("Turn a TV on or off"), "tv", Step::TvOn(0, true)),
                offer(t("Set a TV\u{2019}s input"), "tv", Step::TvInput(0, 1)),
                offer(t("Change the lights"), "lightbulb", Step::Lights(0)),
                offer(
                    t("Start or stop live captions"),
                    "captions",
                    Step::Captions(true),
                ),
                offer(t("Open a poll"), "messages-square", Step::Poll(0)),
            ],
        ),
        (
            t("Other"),
            vec![
                offer(t("Wait"), "clock", Step::Wait(5)),
                offer(t("Wait for me to go on"), "circle", Step::WaitForGo),
                offer(
                    t("Set a variable"),
                    "variable",
                    Step::SetVariable(String::new(), String::new()),
                ),
                offer(t("Run another action"), "zap", Step::RunAction(0)),
            ],
        ),
    ]
}

pub(crate) const DAYS: [&str; 7] = [
    tr!("Mon"),
    tr!("Tue"),
    tr!("Wed"),
    tr!("Thu"),
    tr!("Fri"),
    tr!("Sat"),
    tr!("Sun"),
];

pub(crate) fn step_icon(step: &Step) -> &'static str {
    catalog()
        .into_iter()
        .flat_map(|(_, offers)| offers)
        .find(|o| std::mem::discriminant(&o.step) == std::mem::discriminant(step))
        .map_or("zap", |o| o.icon)
}

/// What steps can do with the add-ons that are on.
fn catalog_for(
    settings: &lucerna_storage::settings::Settings,
) -> impl Iterator<Item = (&'static str, Vec<Offer>)> {
    let (metronome, lights) = (settings.metronome.on, settings.lights.on);
    let (audience, captions) = (settings.audience.on, settings.captions.on);
    catalog().into_iter().map(move |(group, mut offers)| {
        offers.retain(|o| match o.step {
            Step::Metronome(_) => metronome,
            Step::Lights(_) => lights,
            Step::Poll(_) => audience,
            Step::Captions(_) => captions,
            _ => true,
        });
        (group, offers)
    })
}

/// The strips to choose from.
fn strips(
    settings: &lucerna_storage::settings::Settings,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let metronome = settings.metronome.on;
    STRIPS
        .into_iter()
        .filter(move |(key, _)| metronome || *key != "click")
}

fn strip_name(id: &str) -> &'static str {
    STRIPS
        .iter()
        .find(|(k, _)| *k == id)
        .map_or(t("Main"), |(_, name)| t(name))
}

/// What a list of steps belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Home {
    /// An action, by id.
    Action(u32),
    /// A calendar event, by id.
    Event(u32),
    /// A slide of the open run of show.
    Slide(Cursor),
    /// The slide in the designer.
    Designed,
}

/// "Clear everything", for a slide: it stays up itself.
const ELSE: &str = tr!("Clear everything else");

/// The list of steps to add to a slide, as the menu that is open.
pub(crate) const ADD_STEP: &str = "slide-step-add";

/// Whether there is anything to choose for a step.
fn has_controls(step: &Step) -> bool {
    !matches!(
        step,
        Step::Next
            | Step::Previous
            | Step::ClearSlide
            | Step::ClearBackground
            | Step::ClearAll
            | Step::StartLoop(_)
            | Step::StopLoop
            | Step::PauseBackground
            | Step::PauseMusic
            | Step::NextSong
            | Step::StopMusic
            | Step::HideMessages
            | Step::HideOverlays
            | Step::WaitForGo
    )
}

/// What a calendar event can do: anything that starts something.
pub(crate) fn event_steps() -> Vec<(&'static str, Step)> {
    vec![
        (t("Run an action"), Step::RunAction(0)),
        (
            t("Show a presentation"),
            Step::ShowPresentation(String::new()),
        ),
        (t("Start a run of show"), Step::StartShow(String::new())),
        (
            t("Open a run of show, showing nothing yet"),
            Step::OpenShow(String::new()),
        ),
        (t("Play a playlist"), Step::PlayPlaylist(0)),
        (t("Show an overlay"), Step::OverlayOn(0, true)),
        (t("Show a message"), Step::ShowMessage(0)),
        (t("Change the look"), Step::UseLook(0)),
        (
            t("Change an output\u{2019}s layout"),
            Step::SetLayout(0, lucerna_core::DEFAULT_LAYOUT.into()),
        ),
        (t("Turn an output on or off"), Step::OutputOn(0, true)),
        (t("Turn a TV on or off"), Step::TvOn(0, true)),
        (t("Set a TV\u{2019}s input"), Step::TvInput(0, 1)),
        (t("Send a command"), Step::SendCommand(0)),
        (t("Change the lights"), Step::Lights(0)),
        (t("Fade out the music"), Step::StopMusic),
        (t("Clear everything"), Step::ClearAll),
    ]
}

impl OperatorWindow {
    fn name_of(&self, step: &Step, cx: &Context<Self>) -> Option<String> {
        let settings = self.settings.read(cx).get();
        Some(
            match step {
                Step::PlayPlaylist(id) => settings
                    .playlists
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.name.clone()),
                Step::StartTimer(id)
                | Step::PauseTimer(id)
                | Step::ResetTimer(id)
                | Step::TimerOnScreen(id, _) => self
                    .timers
                    .read(cx)
                    .list()
                    .into_iter()
                    .find(|t| t.id == *id)
                    .map(|t| t.name),
                Step::OverlayOn(id, _) => settings
                    .overlays
                    .iter()
                    .find(|o| o.id == *id)
                    .map(|o| o.name.clone()),
                Step::ShowMessage(id) => settings
                    .messages
                    .iter()
                    .find(|m| m.id == *id)
                    .map(|m| m.name.clone()),
                Step::OutputOn(id, _) | Step::SetLayout(id, _) => self
                    .outputs
                    .read(cx)
                    .list()
                    .into_iter()
                    .find(|o| o.id == *id)
                    .map(|o| o.name),
                Step::UseLook(id) => settings
                    .looks
                    .iter()
                    .find(|l| l.id == *id)
                    .map(|l| l.name.clone()),
                Step::SendCommand(id) => settings
                    .commands
                    .iter()
                    .find(|c| c.id == *id)
                    .map(|c| c.name.clone()),
                Step::Poll(CLOSE_VOTING) => Some(t("Close the voting").into()),
                Step::Poll(id) => settings
                    .audience
                    .polls
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.question.clone()),
                Step::Lights(ALL_OFF) => Some(t("All lights off").into()),
                Step::Lights(id) => settings
                    .lights
                    .scenes
                    .iter()
                    .find(|s| s.id == *id)
                    .map(|s| s.name.clone()),
                Step::TvOn(ALL_TVS, _) | Step::TvInput(ALL_TVS, _) => Some(t("all TVs").into()),
                Step::TvOn(id, _) | Step::TvInput(id, _) => settings
                    .tvs
                    .iter()
                    .map(|t| (t.id, &t.name))
                    .chain(settings.tv_groups.iter().map(|g| (g.id, &g.name)))
                    .find(|(i, _)| i == id)
                    .map(|(_, name)| name.clone()),
                Step::RunAction(id) => self
                    .sequences
                    .read(cx)
                    .list()
                    .iter()
                    .find(|s| s.id == *id)
                    .map(|s| s.name.clone()),
                Step::ShowRow { row, .. } => (!row.is_empty()).then(|| row.clone()),
                Step::SetVariable(name, _) => (!name.is_empty()).then(|| name.clone()),
                Step::ShowPresentation(path) => self
                    .document
                    .read(cx)
                    .library()
                    .iter()
                    .find(|e| e.path == std::path::Path::new(path))
                    .map(|e| e.name.clone()),
                Step::OpenShow(path)
                | Step::StartShow(path)
                | Step::PlayBackground(path)
                | Step::PlaySound(path) => (!path.is_empty()).then(|| media_name(path)),
                _ => return None,
            }
            .unwrap_or_else(|| t("(choose)").into()),
        )
    }

    /// The name of a step's layout, also when it was renamed since.
    fn layout_name(&self, id: &str, cx: &Context<Self>) -> String {
        let renamed = &self.settings.read(cx).get().renamed_layouts;
        crate::layouts::find(&crate::layouts::current_id(id, renamed, cx), cx).name
    }

    /// What a slide's own step does: clearing leaves the slide itself up.
    pub(crate) fn slide_step_label(&self, step: &Step, cx: &Context<Self>) -> String {
        match step {
            Step::ClearAll => t(ELSE).into(),
            step => self.step_label(step, cx),
        }
    }

    /// What a step does, in words.
    pub(crate) fn step_label(&self, step: &Step, cx: &Context<Self>) -> String {
        let name = self.name_of(step, cx).unwrap_or_default();
        match step {
            Step::ShowSlide { item, slide } => {
                let presentation = self.document.read(cx).presentation();
                match presentation.items.get(*item) {
                    Some(i) => tf("Show {}, slide {}", &[&i.name, &(slide + 1)]),
                    None => tf("Show slide {} of row {}", &[&(slide + 1), &(item + 1)]),
                }
            }
            Step::ShowRow { slide, .. } => tf("Show {name}, slide {}", &[&name, &(slide + 1)]),
            Step::OpenShow(_) => tf("Open {name}", &[&name]),
            Step::StartShow(_) => tf("Start the run of show {name}", &[&name]),
            Step::ShowPresentation(_) => tf("Show {name}", &[&name]),
            Step::ShowPassage(reference) => tf("Show {reference}", &[&reference]),
            Step::Next => t("Next slide").into(),
            Step::Previous => t("Back a slide").into(),
            Step::ClearSlide => t("Clear the slide").into(),
            Step::ClearBackground | Step::StopLoop => t("Clear the background").into(),
            Step::ClearAll => t("Clear everything").into(),
            Step::Black(true) => t("Black on").into(),
            Step::Black(false) => t("Black off").into(),
            Step::StartLoop(folder) => tf("Play the folder {}", &[&media_name(folder)]),
            Step::PlayBackground(_) | Step::PlayPlaylist(_) | Step::PlaySound(_) => {
                tf("Play {name}", &[&name])
            }
            Step::PauseBackground => t("Pause or play the background").into(),
            Step::PauseMusic => t("Pause or play the music").into(),
            Step::NextSong => t("Next song").into(),
            Step::StopMusic => t("Fade out the music").into(),
            Step::SetFader(strip, db) if *db <= -60 => {
                tf("Turn {} all the way down", &[&strip_name(strip)])
            }
            Step::SetFader(strip, db) => tf("Set {} to {db} dB", &[&strip_name(strip), &db]),
            Step::Captions(true) => t("Start live captions").into(),
            Step::Captions(false) => t("Stop live captions").into(),
            Step::Metronome(true) => t("Start the metronome").into(),
            Step::Metronome(false) => t("Stop the metronome").into(),
            Step::Mute(strip, true) => tf("Mute {}", &[&strip_name(strip)]),
            Step::Mute(strip, false) => tf("Unmute {}", &[&strip_name(strip)]),
            Step::StartTimer(_) => tf("Start {name}", &[&name]),
            Step::PauseTimer(_) => tf("Pause or go on with {name}", &[&name]),
            Step::ResetTimer(_) => tf("Reset {name}", &[&name]),
            Step::TimerOnScreen(_, true) => tf("Show {name} to the audience", &[&name]),
            Step::TimerOnScreen(_, false) => tf("Take {name} off the screens", &[&name]),
            Step::ShowMessage(_) => tf("Show the message {name}", &[&name]),
            Step::HideMessages => t("Take messages off").into(),
            Step::OverlayOn(_, true) => tf("Show the overlay {name}", &[&name]),
            Step::OverlayOn(_, false) => tf("Take the overlay {name} off", &[&name]),
            Step::HideOverlays => t("Take overlays off").into(),
            Step::OutputOn(_, true) => tf("Turn {name} on", &[&name]),
            Step::OutputOn(_, false) => tf("Turn {name} off", &[&name]),
            Step::SetLayout(_, layout) => tf(
                "Give {name} the layout {}",
                &[&name, &self.layout_name(layout, cx)],
            ),
            Step::UseLook(_) => tf("Change to the look {name}", &[&name]),
            Step::SendCommand(_) => tf("Send {name}", &[&name]),
            Step::Lights(_) => tf("Change the lights to {name}", &[&name]),
            Step::Poll(CLOSE_VOTING) => name,
            Step::Poll(_) => tf("Open the poll \u{201c}{}\u{201d}", &[&name]),
            Step::TvOn(_, true) => tf("Turn {name} on", &[&name]),
            Step::TvOn(_, false) => tf("Turn {name} off", &[&name]),
            Step::TvInput(_, hdmi) => tf("Put {name} on HDMI {hdmi}", &[&name, &hdmi]),
            Step::RunAction(_) => tf("Run {name}", &[&name]),
            Step::SetVariable(_, value) => tf(
                "Set {{{name}}} to \u{201c}{value}\u{201d}",
                &[&name, &value],
            ),
            Step::Wait(1) => t("Wait 1 second").into(),
            Step::Wait(seconds) => tf("Wait {seconds} seconds", &[&seconds]),
            Step::WaitForGo => t("Wait for me to go on").into(),
        }
    }

    fn set_step(&mut self, home: Home, index: usize, step: Step, cx: &mut Context<Self>) {
        self.change_step(home, index, |at| *at = step, cx);
    }

    fn change_step(
        &mut self,
        home: Home,
        index: usize,
        change: impl FnOnce(&mut Step),
        cx: &mut Context<Self>,
    ) {
        self.change_steps(
            home,
            |steps| {
                if let Some(step) = steps.get_mut(index) {
                    change(step);
                }
            },
            cx,
        );
    }

    /// Changes the steps of an action, an event or a slide.
    fn change_steps(
        &mut self,
        home: Home,
        change: impl FnOnce(&mut Vec<Step>),
        cx: &mut Context<Self>,
    ) {
        match home {
            Home::Action(id) => self
                .sequences
                .update(cx, |s, cx| s.edit(id, |q| change(&mut q.steps), cx)),
            Home::Event(id) => self.change_event(
                id,
                |e| {
                    let mut steps = e.steps.iter().filter_map(to_step).collect();
                    change(&mut steps);
                    e.steps = steps.iter().map(to_step_setting).collect();
                },
                cx,
            ),
            Home::Slide(cursor) => {
                self.change_show_slide(cursor, cx, |s| change(&mut s.cue.steps));
            }
            Home::Designed => self.design_edit(cx, |s, _| change(&mut s.cue.steps)),
        }
        cx.notify();
    }

    /// What a slide does when it comes on: its steps, each with what it
    /// acts on, and a list to add more from.
    pub(crate) fn slide_steps(&self, home: Home, steps: &[Step], cx: &mut Context<Self>) -> Div {
        let mut all = div().flex().flex_col().gap_1().min_w_0();
        for (index, step) in steps.iter().enumerate() {
            let label = self.slide_step_label(step, cx);
            let controls = self.step_controls(home, index, step, cx);
            let plain = !has_controls(step);
            all = all.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(theme::line_strong())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(icon(step_icon(step), 15.0, theme::warm_gold()))
                            .child(div().flex_1().min_w_0().child(label))
                            .child(
                                icon_button(
                                    format!("slide-step-remove-{index}"),
                                    "x",
                                    t("Remove this"),
                                    false,
                                    true,
                                )
                                .size(px(24.0))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.change_steps(
                                            home,
                                            |steps| {
                                                if index < steps.len() {
                                                    steps.remove(index);
                                                }
                                            },
                                            cx,
                                        )
                                    },
                                )),
                            ),
                    )
                    .children((!plain).then_some(controls)),
            );
        }
        let open = self.ui.menu.as_deref() == Some(ADD_STEP);
        all = all.child(
            div()
                .id("slide-step-add")
                .flex()
                .items_center()
                .gap_2()
                .h(px(30.0))
                .px_1()
                .rounded_sm()
                .cursor_pointer()
                .hover(|s| s.bg(theme::line()))
                .when(!open, |d| {
                    d.tooltip(|_, cx| {
                        crate::present::tooltip_view(
                            t("Done from the top each time the slide comes on").into(),
                            cx,
                        )
                    })
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ui.menu = (!open).then(|| ADD_STEP.to_string());
                    cx.notify();
                }))
                .child(icon("plus", 15.0, theme::mist()))
                .child(div().flex_1().child(if steps.is_empty() {
                    t("Add a step")
                } else {
                    t("Add another step")
                }))
                .child(icon("chevron-down", 14.0, theme::mist())),
        );
        if !open {
            return all;
        }
        let mut list = div()
            .id("slide-step-list")
            .max_h(px(230.0))
            .scrolls_over("slide-step-list")
            .p_1()
            .rounded_sm()
            .bg(theme::deep_navy());
        for (group, offers) in self.slide_offers(cx) {
            list = list.child(heading(group).px_2().pt_2().pb_1());
            for (n, (name, step)) in offers.into_iter().enumerate() {
                list = list.child(
                    crate::ui::menu_row(format!("slide-offer-{group}-{n}"), step_icon(&step), name)
                        .py(px(4.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.ui.menu = None;
                            let step = this.with_first_choice(step.clone(), cx);
                            this.change_steps(home, |steps| steps.push(step), cx);
                        })),
                );
            }
        }
        all.child(list)
    }

    /// The steps a slide can do by itself, in groups: what gets the screens
    /// ready for it first.
    fn slide_offers(&self, cx: &Context<Self>) -> Vec<(&'static str, Vec<(String, Step)>)> {
        let mut groups: Vec<(&'static str, Vec<(String, Step)>)> = Vec::new();
        let actions: Vec<_> = self
            .sequences
            .read(cx)
            .list()
            .iter()
            .map(|a| (a.name.clone(), Step::RunAction(a.id)))
            .collect();
        for (group, offers) in catalog_for(self.settings.read(cx).get()) {
            let offers = offers
                .into_iter()
                // Its own slide stays up, and nobody is asked to go on.
                .filter(|o| {
                    !matches!(
                        o.step,
                        Step::ClearSlide | Step::ClearAll | Step::WaitForGo | Step::RunAction(_)
                    )
                })
                .map(|o| (o.name.to_string(), o.step))
                .collect();
            groups.push((group, offers));
        }
        // The screens come first, with clearing what was there before.
        if let Some(at) = groups.iter().position(|(name, _)| *name == t("Screens")) {
            let mut screens = groups.remove(at);
            let layout = |(_, step): &(String, Step)| matches!(step, Step::SetLayout(..));
            if let Some(at) = screens.1.iter().position(layout) {
                let offer = screens.1.remove(at);
                screens.1.insert(0, offer);
            }
            screens.1.insert(0, (t(ELSE).into(), Step::ClearAll));
            groups.insert(0, screens);
        }
        if !actions.is_empty() {
            groups.insert(1.min(groups.len()), (t("Your actions"), actions));
        }
        groups
    }

    /// What a step can act on: the choices for its drop-down list.
    fn step_choices(
        &self,
        home: Home,
        index: usize,
        step: &Step,
        cx: &Context<Self>,
    ) -> Option<Vec<Choice>> {
        let pick = |label: String, step: Step| {
            choice(label, move |this, _, cx| {
                this.set_step(home, index, step.clone(), cx)
            })
        };
        let settings = self.settings.read(cx).get();
        let timers = || {
            self.timers
                .read(cx)
                .list()
                .into_iter()
                .map(|t| (t.id, t.name))
        };
        Some(match step {
            Step::ShowRow { .. } | Step::ShowSlide { .. } => self
                .document
                .read(cx)
                .presentation()
                .items
                .iter()
                .filter(|i| !i.slides.is_empty())
                .map(|i| {
                    pick(
                        i.name.clone(),
                        Step::ShowRow {
                            row: i.name.clone(),
                            slide: 0,
                        },
                    )
                })
                .collect(),
            Step::OpenShow(_) | Step::StartShow(_) => self
                .document
                .read(cx)
                .shows()
                .iter()
                .map(|s| {
                    let path = s.path.to_string_lossy().into_owned();
                    let step = match step {
                        Step::StartShow(_) => Step::StartShow(path),
                        _ => Step::OpenShow(path),
                    };
                    pick(s.name.clone(), step)
                })
                .collect(),
            Step::ShowPresentation(_) => self
                .document
                .read(cx)
                .library()
                .iter()
                .map(|e| {
                    let path = e.path.to_string_lossy().into_owned();
                    pick(e.name.clone(), Step::ShowPresentation(path))
                })
                .collect(),
            Step::PlayPlaylist(_) => settings
                .playlists
                .iter()
                .map(|p| pick(p.name.clone(), Step::PlayPlaylist(p.id)))
                .collect(),
            Step::StartTimer(_) => timers()
                .map(|(t, name)| pick(name, Step::StartTimer(t)))
                .collect(),
            Step::PauseTimer(_) => timers()
                .map(|(t, name)| pick(name, Step::PauseTimer(t)))
                .collect(),
            Step::ResetTimer(_) => timers()
                .map(|(t, name)| pick(name, Step::ResetTimer(t)))
                .collect(),
            Step::TimerOnScreen(_, on) => timers()
                .map(|(t, name)| pick(name, Step::TimerOnScreen(t, *on)))
                .collect(),
            Step::OverlayOn(_, on) => settings
                .overlays
                .iter()
                .map(|o| pick(o.name.clone(), Step::OverlayOn(o.id, *on)))
                .collect(),
            Step::ShowMessage(_) => settings
                .messages
                .iter()
                .map(|m| pick(m.name.clone(), Step::ShowMessage(m.id)))
                .collect(),
            Step::OutputOn(_, on) => self
                .outputs
                .read(cx)
                .list()
                .into_iter()
                .map(|o| pick(o.name, Step::OutputOn(o.id, *on)))
                .collect(),
            Step::SetLayout(_, layout) => self
                .outputs
                .read(cx)
                .list()
                .into_iter()
                .map(|o| pick(o.name, Step::SetLayout(o.id, layout.clone())))
                .collect(),
            Step::UseLook(_) => settings
                .looks
                .iter()
                .map(|l| pick(l.name.clone(), Step::UseLook(l.id)))
                .collect(),
            Step::SendCommand(_) => settings
                .commands
                .iter()
                .map(|c| pick(c.name.clone(), Step::SendCommand(c.id)))
                .collect(),
            Step::Poll(_) => settings
                .audience
                .polls
                .iter()
                .map(|p| pick(p.question.clone(), Step::Poll(p.id)))
                .chain([pick(t("Close the voting").into(), Step::Poll(CLOSE_VOTING))])
                .collect(),
            Step::Lights(_) => settings
                .lights
                .scenes
                .iter()
                .map(|s| pick(s.name.clone(), Step::Lights(s.id)))
                .chain([pick(t("All lights off").into(), Step::Lights(ALL_OFF))])
                .collect(),
            Step::TvOn(..) | Step::TvInput(..) => {
                let step = |id: u32| match step {
                    Step::TvInput(_, hdmi) => Step::TvInput(id, *hdmi),
                    Step::TvOn(_, on) => Step::TvOn(id, *on),
                    _ => Step::TvOn(id, true),
                };
                settings
                    .tvs
                    .iter()
                    .map(|t| pick(t.name.clone(), step(t.id)))
                    .chain(
                        settings
                            .tv_groups
                            .iter()
                            .map(|g| pick(g.name.clone(), step(g.id))),
                    )
                    .chain([pick(t("All TVs").into(), step(ALL_TVS))])
                    .collect()
            }
            Step::RunAction(_) => self
                .sequences
                .read(cx)
                .list()
                .iter()
                .filter(|s| home != Home::Action(s.id))
                .map(|s| pick(s.name.clone(), Step::RunAction(s.id)))
                .collect(),
            Step::SetVariable(_, value) => self
                .live
                .read(cx)
                .snapshot()
                .variables
                .keys()
                .map(|n| pick(n.clone(), Step::SetVariable(n.clone(), value.clone())))
                .collect(),
            Step::SetFader(_, db) => strips(settings)
                .map(|(k, name)| pick(name.to_string(), Step::SetFader(k.to_string(), *db)))
                .collect(),
            Step::Mute(_, on) => strips(settings)
                .map(|(k, name)| pick(name.to_string(), Step::Mute(k.to_string(), *on)))
                .collect(),
            _ => return None,
        })
    }

    /// Asks for the file a step plays.
    fn choose_step_file(&mut self, home: Home, index: usize, sound: bool, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Play").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let path = path.to_string_lossy().into_owned();
                let _ = this.update(cx, |this, cx| {
                    let step = if sound {
                        Step::PlaySound(path)
                    } else {
                        Step::PlayBackground(path)
                    };
                    this.set_step(home, index, step, cx);
                });
            }
        })
        .detach();
    }

    /// The controls that change what a step does.
    pub(crate) fn step_controls(
        &self,
        home: Home,
        index: usize,
        step: &Step,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut controls = div().flex().flex_wrap().max_w_full().items_center().gap_2();
        if let Some(choices) = self.step_choices(home, index, step, cx) {
            let shown = match step {
                Step::SetFader(strip, _) | Step::Mute(strip, _) => strip_name(strip).to_string(),
                _ => self
                    .name_of(step, cx)
                    .unwrap_or_else(|| t("(choose)").into()),
            };
            controls =
                controls.child(self.dropdown(format!("step-{index}"), shown, 126.0, choices, cx));
        }
        let toggled = match step {
            Step::Black(on) => Some((*on, Step::Black(!on))),
            Step::Captions(on) => Some((*on, Step::Captions(!on))),
            Step::Metronome(on) => Some((*on, Step::Metronome(!on))),
            Step::Mute(s, on) => Some((*on, Step::Mute(s.clone(), !on))),
            Step::TimerOnScreen(t, on) => Some((*on, Step::TimerOnScreen(*t, !on))),
            Step::OverlayOn(o, on) => Some((*on, Step::OverlayOn(*o, !on))),
            Step::OutputOn(o, on) => Some((*on, Step::OutputOn(*o, !on))),
            Step::TvOn(t, on) => Some((*on, Step::TvOn(*t, !on))),
            _ => None,
        };
        if let Some((on, other)) = toggled {
            controls =
                controls.child(
                    switch(
                        format!("step-on-{index}"),
                        if on { t("On") } else { t("Off") },
                        on,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_step(home, index, other.clone(), cx)
                    })),
                );
        }
        match step {
            Step::Wait(seconds) => {
                let seconds = *seconds;
                controls.child(self.stepper(
                    format!("step-n-{index}"),
                    (seconds as f32, 1.0),
                    tf("{seconds} s", &[&seconds]),
                    cx,
                    move |this, to, cx| {
                        let n = to.round().max(1.0) as u32;
                        this.set_step(home, index, Step::Wait(n), cx)
                    },
                ))
            }
            Step::SetLayout(output, layout) => {
                let output = *output;
                let choices = crate::layouts::all(cx)
                    .into_iter()
                    .map(|l| {
                        choice(l.name, move |this: &mut Self, _, cx| {
                            this.set_step(home, index, Step::SetLayout(output, l.id.clone()), cx)
                        })
                    })
                    .collect();
                let shown = self.layout_name(layout, cx);
                controls.child(self.dropdown(
                    format!("step-layout-{index}"),
                    shown,
                    150.0,
                    choices,
                    cx,
                ))
            }
            Step::TvInput(tv, hdmi) => {
                let (tv, hdmi) = (*tv, *hdmi);
                controls.child(self.stepper(
                    format!("step-n-{index}"),
                    (f32::from(hdmi), 1.0),
                    tf("HDMI {hdmi}", &[&hdmi]),
                    cx,
                    move |this, to, cx| {
                        let hdmi = to.round().clamp(1.0, 9.0) as u8;
                        this.set_step(home, index, Step::TvInput(tv, hdmi), cx)
                    },
                ))
            }
            Step::ShowRow { row, slide } => {
                let (row, slide) = (row.clone(), *slide);
                controls.child(self.stepper(
                    format!("step-n-{index}"),
                    (slide as f32 + 1.0, 1.0),
                    tf("Slide {}", &[&(slide + 1)]),
                    cx,
                    move |this, to, cx| {
                        let slide = to.round().max(1.0) as usize - 1;
                        let row = row.clone();
                        this.set_step(home, index, Step::ShowRow { row, slide }, cx)
                    },
                ))
            }
            Step::SetFader(strip, db) => {
                let (strip, db) = (strip.clone(), *db);
                controls.child(self.stepper(
                    format!("step-n-{index}"),
                    (db as f32, 1.0),
                    if db <= -60 {
                        t("Off").to_string()
                    } else {
                        tf("{db} dB", &[&db])
                    },
                    cx,
                    move |this, to, cx| {
                        let db = (to.round() as i32).clamp(-60, 10);
                        this.set_step(home, index, Step::SetFader(strip.clone(), db), cx)
                    },
                ))
            }
            Step::ShowPassage(reference) => {
                controls.child(self.field(Field::StepText(home, index), reference, "John 3:16", cx))
            }
            Step::SetVariable(_, value) => {
                controls.child(self.field(Field::StepText(home, index), value, t("Value"), cx))
            }
            Step::PlayBackground(_) | Step::PlaySound(_) => {
                let sound = matches!(step, Step::PlaySound(_));
                controls.child(
                    push_button(
                        format!("step-file-{index}"),
                        Some("folder-open"),
                        t("Choose\u{2026}"),
                        false,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.choose_step_file(home, index, sound, cx)
                    })),
                )
            }
            _ => controls,
        }
    }

    pub(crate) fn actions_section(&self, cx: &mut Context<Self>) -> Div {
        let actions = self.sequences.read(cx).list().to_vec();
        let picked = actions
            .iter()
            .find(|a| Some(a.id) == self.ui.picked_id)
            .or(actions.first())
            .cloned();
        let mut list = div()
            .id("action-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .scrolls("action-list");
        for (index, action) in actions.iter().enumerate() {
            let id = action.id;
            let on = picked.as_ref().is_some_and(|p| p.id == id);
            let timed = !action.triggers.is_empty();
            let hidden = action.hidden;
            let row = div().child(
                div()
                    .id(ElementId::Name(format!("action-{id}").into()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.picked_id = Some(id);
                        cx.notify();
                    }))
                    .child(icon("zap", 16.0, theme::mist()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(action.name.clone()),
                    )
                    .when(hidden, |d| d.text_color(theme::mist()))
                    .children(timed.then(|| icon("clock", 14.0, theme::mist())))
                    .children(hidden.then(|| icon("eye-off", 14.0, theme::mist()))),
            );
            list = list.child(self.arranged(Arranged::Actions, index, &action.name, row, cx));
        }
        div()
            .size_full()
            .flex()
            .child(
                pick_side("action-from")
                    .when(self.section_room(cx) < 1000.0, |d| d.w(px(240.0)))
                    .child(
                        page(
                            t("Actions"),
                            t(
                                "Several things done with one click. Run an action from Present, \
                             put it in the run of show, have a slide run it, or give it a time.",
                            ),
                        )
                        .px_4()
                        .child(div().flex_1())
                        .child(
                            icon_button("action-new", "plus", t("New action"), false, true)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.name_new_action(window, cx)
                                })),
                        ),
                    )
                    .child(self.pick_tabs(("zap", t("Actions")), ("plus", t("Steps")), cx))
                    .child(if self.ui.from_parts {
                        self.step_catalog(picked.as_ref().map(|a| a.id), cx)
                    } else {
                        list
                    }),
            )
            .children(picked.clone().map(|a| self.action_editor(a, cx)))
            .children(picked.map(|a| self.action_side(&a, cx)))
            .when(actions.is_empty(), |d| {
                d.child(
                    div()
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .child(detail(t("No actions yet.")))
                        .child(
                            push_button("action-first", Some("plus"), t("New action"), true)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.name_new_action(window, cx)
                                })),
                        ),
                )
            })
    }

    /// Makes an action with its name ready to type, and the steps beside it.
    fn name_new_action(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let id = self.sequences.update(cx, |s, cx| s.add(cx));
        self.ui.picked_id = Some(id);
        self.ui.from_parts = true;
        self.edit_field(Field::ActionName(id), t("New action"), window, cx);
    }

    /// What runs an action, and how.
    fn action_side(&self, action: &Sequence, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, in_order) = (action.id, action.in_order);
        // In a small window the steps in the middle need the room.
        let width = if self.section_room(cx) < 1000.0 {
            270.0
        } else {
            310.0
        };
        side("action-side", width)
            .child(heading(t("This action")))
            .child(
                switch("action-in-order", t("Only run in order"), in_order)
                    .tooltip(|_, cx| {
                        crate::present::tooltip_view(
                            t("The steps only run from the top, one after another. No step can be \
                             run by itself.")
                                .into(),
                            cx,
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sequences
                            .update(cx, |s, cx| s.edit(id, |q| q.in_order = !in_order, cx));
                    })),
            )
            .child(self.action_triggers(action, cx))
    }

    /// The steps there are, to click into the open action.
    fn step_catalog(&self, action: Option<u32>, cx: &mut Context<Self>) -> Stateful<Div> {
        let query = self.show_search.read(cx).text().to_lowercase();
        let mut list = div()
            .id("step-catalog")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .scrolls("step-catalog")
            .child(
                div()
                    .pb_1()
                    .flex()
                    .child(crate::ui::search_box(&self.show_search)),
            );
        for (group, offers) in catalog_for(self.settings.read(cx).get()) {
            let offers: Vec<Offer> = offers
                .into_iter()
                .filter(|o| {
                    query
                        .split_whitespace()
                        .all(|w| o.name.to_lowercase().contains(w))
                })
                .collect();
            if offers.is_empty() {
                continue;
            }
            list = list.child(heading(group).pt_3().pb_1());
            for offer in offers {
                let step = offer.step;
                list = list.child(
                    crate::ui::menu_row(format!("offer-{}", offer.name), offer.icon, offer.name)
                        .py(px(6.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let Some(id) = action else { return };
                            let step = this.with_first_choice(step.clone(), cx);
                            this.sequences
                                .update(cx, |s, cx| s.edit(id, |q| q.steps.push(step), cx));
                            cx.notify();
                        })),
                );
            }
        }
        list
    }

    /// A new step already pointing at the first timer, playlist and so on,
    /// when there is one.
    pub(crate) fn with_first_choice(&self, step: Step, cx: &Context<Self>) -> Step {
        let settings = self.settings.read(cx).get();
        let timer = self.timers.read(cx).list().first().map_or(0, |t| t.id);
        let output = || self.outputs.read(cx).list().first().map_or(0, |o| o.id);
        match step {
            Step::PlayPlaylist(0) => {
                Step::PlayPlaylist(settings.playlists.first().map_or(0, |p| p.id))
            }
            Step::StartTimer(0) => Step::StartTimer(timer),
            Step::PauseTimer(0) => Step::PauseTimer(timer),
            Step::ResetTimer(0) => Step::ResetTimer(timer),
            Step::TimerOnScreen(0, on) => Step::TimerOnScreen(timer, on),
            Step::OverlayOn(0, on) => {
                Step::OverlayOn(settings.overlays.first().map_or(0, |o| o.id), on)
            }
            Step::ShowMessage(0) => {
                Step::ShowMessage(settings.messages.first().map_or(0, |m| m.id))
            }
            Step::SendCommand(0) => {
                Step::SendCommand(settings.commands.first().map_or(0, |c| c.id))
            }
            Step::Poll(0) => Step::Poll(
                settings
                    .audience
                    .polls
                    .first()
                    .map_or(CLOSE_VOTING, |p| p.id),
            ),
            Step::Lights(0) => {
                Step::Lights(settings.lights.scenes.first().map_or(ALL_OFF, |s| s.id))
            }
            Step::TvOn(0, on) => Step::TvOn(settings.tvs.first().map_or(0, |t| t.id), on),
            Step::TvInput(0, hdmi) => Step::TvInput(settings.tvs.first().map_or(0, |t| t.id), hdmi),
            Step::UseLook(0) => Step::UseLook(settings.looks.first().map_or(0, |l| l.id)),
            Step::OutputOn(0, on) => Step::OutputOn(output(), on),
            // Most likely the stage: an output that has a layout already.
            Step::SetLayout(0, layout) => {
                let outputs = self.outputs.read(cx).list();
                let stage = outputs
                    .iter()
                    .find(|o| o.layout != lucerna_core::DEFAULT_LAYOUT)
                    .or(outputs.first());
                match stage {
                    Some(o) => Step::SetLayout(o.id, o.layout.clone()),
                    None => Step::SetLayout(0, layout),
                }
            }
            other => other,
        }
    }

    fn action_editor(&self, action: Sequence, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = action.id;
        let sequences = self.sequences.read(cx);
        let at = sequences.run_of(id).map(|r| r.next_step());
        let running = at.is_some();
        let outcome = sequences.outcome(id).map(str::to_string);
        let mut steps = div().flex().flex_col();
        for (index, step) in action.steps.iter().enumerate() {
            let now = at.is_some_and(|n| n == index + 1);
            let label = self.step_label(step, cx);
            let ghost = label.clone();
            let alone = may_run_alone(&action, index);
            steps = steps.child(
                div()
                    .id(ElementId::Name(format!("step-{id}-{index}").into()))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .min_h(px(46.0))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .on_drag(StepDrag { from: index }, move |_, _, _, cx| {
                        let label = ghost.clone();
                        cx.new(|_| Ghost(label))
                    })
                    .drag_over::<StepDrag>(|s, _, _, _| s.border_color(theme::preview_blue()))
                    .on_drop(cx.listener(move |this, drag: &StepDrag, _, cx| {
                        let from = drag.from;
                        this.sequences.update(cx, |s, cx| {
                            s.edit(
                                id,
                                |q| {
                                    if from < q.steps.len() && index < q.steps.len() {
                                        let step = q.steps.remove(from);
                                        q.steps.insert(index, step);
                                    }
                                },
                                cx,
                            )
                        });
                    }))
                    .child(
                        div()
                            .cursor_grab()
                            .child(icon("grip-vertical", 14.0, theme::slate())),
                    )
                    .child(
                        div()
                            .w(px(18.0))
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .child(format!("{}", index + 1)),
                    )
                    .child(icon(step_icon(step), 16.0, theme::mist()))
                    // In a narrow window the controls go below the words.
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x_3()
                            .gap_y_1()
                            .py_1()
                            .child(
                                div()
                                    .flex_grow(1.)
                                    .flex_basis(px(150.0))
                                    .min_w_0()
                                    .truncate()
                                    .when(now, |d| d.text_color(theme::warm_gold()))
                                    .child(label),
                            )
                            .child(self.step_controls(Home::Action(id), index, step, cx)),
                    )
                    .child(
                        icon_button(
                            format!("step-try-{index}"),
                            "play",
                            if step.is_wait() {
                                t("A wait does nothing on its own")
                            } else if alone {
                                t("Try this step now")
                            } else {
                                t("This action runs its steps in order only")
                            },
                            false,
                            alone,
                        )
                        .size(px(28.0))
                        .when(alone, |d| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                this.sequences.update(cx, |s, cx| s.run_step(id, index, cx))
                            }))
                        }),
                    )
                    .child(
                        icon_button(
                            format!("step-remove-{index}"),
                            "x",
                            t("Remove this step"),
                            false,
                            true,
                        )
                        .size(px(28.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sequences.update(cx, |s, cx| {
                                s.edit(
                                    id,
                                    |q| {
                                        if index < q.steps.len() {
                                            q.steps.remove(index);
                                        }
                                    },
                                    cx,
                                )
                            });
                        })),
                    ),
            );
        }
        if action.steps.is_empty() {
            steps =
                steps.child(detail(t("Click steps under Steps at the left to add them.")).p_3());
        }
        div()
            .id("action-editor")
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .scrolls("action-editor")
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        crate::ui::big_name()
                            .flex_grow(1.)
                            .flex_basis(px(110.0))
                            .child(self.field(Field::ActionName(id), &action.name, t("Name"), cx)),
                    )
                    .child(
                        push_button(
                            "action-run",
                            Some(if running { "square" } else { "play" }),
                            if running { t("Stop") } else { t("Run") },
                            !running,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sequences.update(cx, |s, cx| {
                                if running {
                                    s.stop(id, cx)
                                } else {
                                    s.run(id, cx)
                                }
                            })
                        })),
                    )
                    .child(
                        icon_button("action-copy", "copy", t("Make a copy"), false, true).on_click(
                            cx.listener(move |this, _, _, cx| {
                                let copy = this.sequences.update(cx, |s, cx| s.copy(id, cx));
                                this.ui.picked_id = copy;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        crate::arrange::listed_button("action-listed", action.hidden).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.sequences
                                    .update(cx, |s, cx| s.edit(id, |q| q.hidden = !q.hidden, cx));
                                cx.notify();
                            }),
                        ),
                    )
                    .child(self.delete_button(
                        "action-delete",
                        t("Delete this action"),
                        cx,
                        move |this, cx| {
                            this.sequences.update(cx, |s, cx| s.remove(id, cx));
                            this.ui.picked_id = None;
                            cx.notify();
                        },
                    )),
            )
            .children(outcome.map(detail))
            .child(steps)
    }

    fn edit_triggers(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut Vec<Trigger>),
        cx: &mut Context<Self>,
    ) {
        self.sequences
            .update(cx, |s, cx| s.edit(id, |q| change(&mut q.triggers), cx));
        cx.notify();
    }

    /// What runs the action besides a click.
    fn action_triggers(&self, action: &Sequence, cx: &mut Context<Self>) -> Div {
        let id = action.id;
        let mut list = div().flex().flex_col().gap_2();
        for (index, trigger) in action.triggers.iter().enumerate() {
            let set = move |trigger: Trigger| {
                move |this: &mut Self, _: &mut gpui::Window, cx: &mut Context<Self>| {
                    let trigger = trigger.clone();
                    this.edit_triggers(id, |t| t[index] = trigger, cx)
                }
            };
            let row = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .min_h(px(38.0));
            let row = match trigger {
                Trigger::TimerEnds(timer) => {
                    let list = self.timers.read(cx).list();
                    let name = list
                        .iter()
                        .find(|t| t.id == *timer)
                        .map_or(t("(choose)").into(), |t| t.name.clone());
                    let choices = list
                        .into_iter()
                        .map(|t| choice(t.name, set(Trigger::TimerEnds(t.id))))
                        .collect();
                    row.child(icon("timer", 16.0, theme::mist()))
                        .child(t("When this timer reaches zero:"))
                        .child(self.dropdown(format!("trigger-{index}"), name, 180.0, choices, cx))
                }
                Trigger::PlaylistEnds(playlist) => {
                    let list = self.settings.read(cx).get().playlists.clone();
                    let name = list
                        .iter()
                        .find(|p| p.id == *playlist)
                        .map_or(t("(choose)").into(), |p| p.name.clone());
                    let choices = list
                        .into_iter()
                        .map(|p| choice(p.name, set(Trigger::PlaylistEnds(p.id))))
                        .collect();
                    row.child(icon("list-video", 16.0, theme::mist()))
                        .child(t("When this playlist ends:"))
                        .child(self.dropdown(format!("trigger-{index}"), name, 180.0, choices, cx))
                }
                Trigger::VideoEnds(path) => row
                    .child(icon("video", 16.0, theme::mist()))
                    .child(t("When this video ends:"))
                    .child(detail(if path.is_empty() {
                        t("(choose)").into()
                    } else {
                        media_name(path)
                    }))
                    .child(
                        push_button(
                            format!("trigger-file-{index}"),
                            Some("folder-open"),
                            t("Choose\u{2026}"),
                            false,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choose_trigger_file(id, index, cx)
                        })),
                    ),
                Trigger::AppStarts => row
                    .child(icon("sun", 16.0, theme::mist()))
                    .child(t("When Lucerna starts")),
                Trigger::Timecode(ms) => row
                    .child(icon("clock", 16.0, theme::mist()))
                    .child(t("At this timecode:"))
                    .child(self.field(
                        Field::TriggerTimecode(id, index),
                        &Timecode::at(*ms, self.timecode.read(cx).setting(cx).rate).to_string(),
                        t("Timecode"),
                        cx,
                    )),
            };
            list = list.child(
                div().flex().gap_2().child(row.flex_1().min_w_0()).child(
                    icon_button(
                        format!("trigger-remove-{index}"),
                        "x",
                        t("Stop running it this way"),
                        false,
                        true,
                    )
                    .size(px(28.0))
                    .mt(px(5.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.edit_triggers(
                            id,
                            |t| {
                                t.remove(index);
                            },
                            cx,
                        )
                    })),
                ),
            );
        }
        let add = |label: &'static str, trigger: Trigger| {
            choice(label, move |this: &mut Self, _, cx| {
                let trigger = trigger.clone();
                this.edit_triggers(id, |t| t.push(trigger), cx)
            })
        };
        let timer = self.timers.read(cx).list().first().map_or(0, |t| t.id);
        let playlist = self
            .settings
            .read(cx)
            .get()
            .playlists
            .first()
            .map_or(0, |p| p.id);
        let by_code = self.timecode.read(cx).setting(cx).on;
        let mut choices = vec![
            add(t("When a timer reaches zero"), Trigger::TimerEnds(timer)),
            add(t("When a playlist ends"), Trigger::PlaylistEnds(playlist)),
            add(t("When a video ends"), Trigger::VideoEnds(String::new())),
            add(t("When Lucerna starts"), Trigger::AppStarts),
        ];
        if by_code {
            choices.push(add(t("At a timecode"), Trigger::Timecode(3_600_000)));
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading(t("Runs by itself")))
            .children(action.triggers.is_empty().then(|| {
                detail(t(
                    "Only when you run it, or when a slide or another action does.",
                ))
            }))
            .child(list)
            .child(self.dropdown(
                "trigger-add",
                t("Add something that runs it"),
                230.0,
                choices,
                cx,
            ))
    }

    /// The timecode at which an action runs was typed.
    pub(crate) fn trigger_timecode_typed(
        &mut self,
        id: u32,
        index: usize,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(ms) = self.read_timecode(text, cx) else {
            return;
        };
        self.edit_triggers(
            id,
            |t| {
                if let Some(at) = t.get_mut(index) {
                    *at = Trigger::Timecode(ms);
                }
            },
            cx,
        );
    }

    fn choose_trigger_file(&mut self, id: u32, index: usize, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Choose").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let path = path.to_string_lossy().into_owned();
                let _ = this.update(cx, |this, cx| {
                    this.edit_triggers(
                        id,
                        |t| {
                            if let Some(at) = t.get_mut(index) {
                                *at = Trigger::VideoEnds(path);
                            }
                        },
                        cx,
                    )
                });
            }
        })
        .detach();
    }

    /// Puts what was typed for an action where it belongs.
    pub(crate) fn action_field_typed(
        &mut self,
        field: Field,
        text: String,
        cx: &mut Context<Self>,
    ) {
        if let Field::StepText(home, index) = field {
            self.change_step(
                home,
                index,
                |step| {
                    if let Step::SetVariable(_, value) | Step::ShowPassage(value) = step {
                        *value = text;
                    }
                },
                cx,
            );
        }
    }
}
