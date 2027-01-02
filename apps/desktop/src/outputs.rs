//! Output windows: the operator's list of outputs (each with a name, a role
//! and a display), opening and closing their windows, and what happens when
//! a display is unplugged or comes back. The list is kept in the settings.
//!
//! Lifecycle (TECHNICAL_PROPOSAL 3.4): Off → Opening → Live; a lost display
//! moves a live output to Lost and closes its window, so audience content can
//! never land on the operator's screen. When the display returns, the output
//! reopens on it.

use crate::language::{t, tf};
use std::{
    collections::{HashMap, VecDeque},
    rc::Rc,
};

use gpui::{
    AnyWindowHandle, App, Bounds, Context, DisplayEvent, DisplayId, Entity, Pixels,
    PlatformDisplay, Subscription, TitlebarOptions, WeakEntity, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, prelude::*,
};

use lucerna_storage::settings::{
    BlendSetting, DeckLinkSetting, DisplaySetting, KeySetting, LookOutput, LookSetting,
    NetworkSetting, OutputSetting, Settings, SliceSetting,
};

use crate::{
    feed::{self, Format, State, To, Way},
    live::Live,
    media::Media,
    output_window::OutputWindow,
    pointer_guard::{Area, Rules},
    settings::AppSettings,
    slices,
    timers::Timers,
};

/// Identifies an output; kept in the settings, so monitor boxes can name
/// it.
pub type OutputId = u32;

/// Where an output is in its lifecycle.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not showing.
    Off,
    /// The window has been asked for.
    Opening,
    /// Showing on its display.
    Live(AnyWindowHandle),
    /// Its display went away; it reopens when the display returns.
    Lost,
}

/// A connected display, as the operator sees it.
#[derive(Clone, Debug)]
pub struct DisplayInfo {
    /// Stable identity used to find the display again after it is replugged.
    pub key: String,
    /// The key that versions before 0.2.0 test 5 gave it, if different.
    pub old_key: Option<String>,
    /// The platform's current id.
    pub id: DisplayId,
    /// Position and size in logical pixels.
    pub bounds: Bounds<Pixels>,
    /// Whether this is the main display.
    pub primary: bool,
    /// The operator's name for it, or one by its position relative to the
    /// main display.
    pub name: String,
    /// The number the operating system gives it, or its place in the list.
    pub number: u32,
    /// Its size in real pixels.
    pub pixels: (u32, u32),
    /// Where it is, in the units the system moves the mouse in.
    pub place: Area,
}

impl DisplayInfo {
    /// Its number and name for lists, the number first, since a long name is
    /// cut at its end and two displays can have names that start the same.
    pub fn listed(&self) -> String {
        format!("{} \u{b7} {}", self.number, self.name)
    }
}

struct Output {
    id: OutputId,
    name: String,
    layout: String,
    resolution: Option<(u32, u32)>,
    target: Option<String>,
    fade_ms: u32,
    slices: Vec<SliceSetting>,
    blend: BlendSetting,
    key: Option<KeySetting>,
    ndi: Option<NetworkSetting>,
    omt: Option<NetworkSetting>,
    decklink: Option<DeckLinkSetting>,
    /// Its window on each display it is on, by the display's key; empty
    /// while it is off.
    screens: Vec<(String, Status)>,
}

impl Output {
    /// The displays it goes on.
    fn displays(&self) -> Vec<String> {
        if self.slices.is_empty() {
            let key = self.key.as_ref().and_then(|k| k.display.as_ref());
            // On the display of the picture itself it would hide that.
            let key = key.filter(|k| Some(*k) != self.target.as_ref());
            self.target.iter().chain(key).cloned().collect()
        } else {
            slices::displays(&self.slices)
        }
    }

    /// The displays it goes on, and what else it is sent to.
    fn places(&self) -> Vec<String> {
        let ndi = self.ndi.as_ref().map(|_| Way::Ndi);
        let omt = self.omt.as_ref().map(|_| Way::Omt);
        let card = self.decklink.as_ref().map(|_| Way::DeckLink);
        let ways = [ndi, omt, card]
            .into_iter()
            .flatten()
            .map(|w| w.key().into());
        self.displays().into_iter().chain(ways).collect()
    }

    /// Where it is in its lifecycle: on if it is on anywhere.
    fn status(&self) -> Status {
        let find = |wanted: fn(&Status) -> bool| {
            let mut all = self.screens.iter().map(|(_, s)| s);
            all.find(|s| wanted(s)).cloned()
        };
        find(|s| matches!(s, Status::Live(_)))
            .or_else(|| find(|s| *s == Status::Opening))
            .or_else(|| find(|s| *s == Status::Lost))
            .unwrap_or(Status::Off)
    }

    fn screen(&self, key: &str) -> Option<&Status> {
        self.screens.iter().find(|(k, _)| k == key).map(|(_, s)| s)
    }

    fn set_screen(&mut self, key: &str, status: Status) {
        self.screens.retain(|(k, _)| k != key);
        if status != Status::Off {
            self.screens.push((key.to_string(), status));
        }
    }
}

/// Screen shapes and sizes an output can use; `None` is the display's own.
pub const RESOLUTIONS: [Option<(u32, u32)>; 4] = [
    None,
    Some((1920, 1080)),
    Some((1280, 720)),
    Some((3840, 2160)),
];

/// A name for a resolution choice.
pub fn resolution_label(resolution: Option<(u32, u32)>) -> String {
    match resolution {
        None => t("Match the display").into(),
        Some((1920, 1080)) => "1920 \u{00d7} 1080".into(),
        Some((1280, 720)) => "1280 \u{00d7} 720".into(),
        Some((3840, 2160)) => "3840 \u{00d7} 2160".into(),
        Some((w, h)) => format!("{w}\u{00d7}{h}"),
    }
}

/// An output as the operator window lists it.
#[derive(Clone, Debug)]
pub struct OutputInfo {
    /// Its id.
    pub id: OutputId,
    /// The operator's name for it.
    pub name: String,
    /// The id of the layout it shows.
    pub layout: String,
    /// The size it draws at, or `None` for the display's own.
    pub resolution: Option<(u32, u32)>,
    /// The display it opens on.
    pub target: Option<String>,
    /// How long slides fade into each other, in milliseconds; 0 to cut.
    pub fade_ms: u32,
    /// The parts of its picture with places of their own; empty when the
    /// whole picture is on one display.
    pub slices: Vec<SliceSetting>,
    /// How slices that overlap are blended.
    pub blend: BlendSetting,
    /// Its key for a video switcher, if it has one.
    pub key: Option<KeySetting>,
    /// How it goes over the network with NDI, if it does.
    pub ndi: Option<NetworkSetting>,
    /// How it goes over the network with OMT, if it does.
    pub omt: Option<NetworkSetting>,
    /// The Blackmagic card or box it goes to, if any.
    pub decklink: Option<DeckLinkSetting>,
    /// How many watch it over the network, each way.
    pub watchers: Vec<(Way, u32)>,
    /// What went wrong with sending it somewhere.
    pub troubles: Vec<(Way, String)>,
    /// The displays it goes on.
    pub displays: Vec<String>,
    /// Where it is in its lifecycle.
    pub status: Status,
}

impl OutputInfo {
    /// Whether what `display` gets is the key.
    pub fn is_key_on(&self, display: &str) -> bool {
        let key = self.key.as_ref().and_then(|k| k.display.as_deref());
        self.slices.is_empty() && key == Some(display) && self.target.as_deref() != key
    }

    /// Whether it has somewhere to go: a display or the network.
    pub fn has_place(&self) -> bool {
        self.target.is_some() || self.ndi.is_some() || self.omt.is_some() || self.decklink.is_some()
    }

    /// How it goes over the network one way, if it does.
    pub fn network(&self, way: Way) -> Option<&NetworkSetting> {
        match way {
            Way::Ndi => self.ndi.as_ref(),
            Way::Omt => self.omt.as_ref(),
            Way::DeckLink => None,
        }
    }

    /// How many watch it one way over the network.
    pub fn watchers(&self, way: Way) -> u32 {
        let way = self.watchers.iter().find(|(w, _)| *w == way);
        way.map_or(0, |(_, n)| *n)
    }

    /// What went wrong with sending it one way.
    pub fn trouble(&self, way: Way) -> Option<&String> {
        self.troubles
            .iter()
            .find(|(w, _)| *w == way)
            .map(|(_, t)| t)
    }

    /// Whether the picture that goes a way leaves out what is behind the
    /// slides.
    pub fn is_clear(&self, way: Way) -> bool {
        match way {
            Way::Ndi | Way::Omt => self.network(way).is_some_and(|n| n.clear),
            Way::DeckLink => self.decklink.as_ref().is_some_and(|d| d.key),
        }
    }

    /// Whether its slides show without what is behind them.
    pub fn is_bare(&self) -> bool {
        let key = self.key.as_ref().filter(|_| self.slices.is_empty());
        key.is_some_and(|k| !k.backgrounds)
    }

    /// Whether its layout shows the slides with their backgrounds.
    pub fn shows_slides(&self, cx: &App) -> bool {
        crate::layouts::find(&self.layout, cx)
            .boxes
            .iter()
            .any(|b| b.content == lucerna_core::BoxContent::Slide)
    }
}

/// All outputs, the display list and a log of display events.
pub struct Outputs {
    live: Entity<Live>,
    media: Entity<Media>,
    settings: Entity<AppSettings>,
    timers: Entity<Timers>,
    displays: Vec<DisplayInfo>,
    outputs: Vec<Output>,
    /// The output that shows a test grid instead of its picture.
    grid: Option<OutputId>,
    /// How sending the outputs somewhere goes.
    feeds: HashMap<(OutputId, Way), State>,
    /// The names of the Blackmagic cards and boxes.
    cards: Vec<String>,
    log: VecDeque<String>,
    _displays_observer: Subscription,
    _layouts_observer: Subscription,
}

const LOG_LINES: usize = 12;

impl Outputs {
    /// Reads the displays and the outputs from the settings. The first time,
    /// makes an output showing slides on the first display that isn't the
    /// main one and one showing words for the stage on the next. Both start
    /// off: having a display doesn't mean using it yet.
    pub fn new(
        live: Entity<Live>,
        media: Entity<Media>,
        settings: Entity<AppSettings>,
        timers: Entity<Timers>,
        cx: &mut Context<Self>,
    ) -> Self {
        let weak = cx.weak_entity();
        let observer = cx.observe_displays(move |event, cx| {
            weak.update(cx, |this, cx| this.display_event(event, cx))
                .ok();
        });
        let layouts = cx.observe_global::<crate::layouts::Custom>(|this: &mut Self, cx| {
            this.release_layouts(cx);
            cx.notify();
        });
        let displays = known_displays(&settings, cx);
        let saved = settings.read(cx).get().outputs.clone();
        let outputs: Vec<Output> = if saved.is_empty() {
            let mut others = displays
                .iter()
                .filter(|d| !d.primary)
                .map(|d| d.key.clone());
            vec![
                Output {
                    id: 1,
                    name: "Audience".into(),
                    layout: "slides".into(),
                    resolution: None,
                    target: others.next(),
                    fade_ms: 0,
                    slices: Vec::new(),
                    blend: BlendSetting::default(),
                    key: None,
                    ndi: None,
                    omt: None,
                    decklink: None,
                    screens: Vec::new(),
                },
                Output {
                    id: 2,
                    name: "Stage".into(),
                    layout: "stage-words".into(),
                    resolution: None,
                    target: others.next(),
                    fade_ms: 0,
                    slices: Vec::new(),
                    blend: BlendSetting::default(),
                    key: None,
                    ndi: None,
                    omt: None,
                    decklink: None,
                    screens: Vec::new(),
                },
            ]
        } else {
            saved
                .into_iter()
                .map(|o| Output {
                    id: o.id,
                    name: o.name,
                    // Older settings named a role instead of a layout.
                    layout: o.layout.unwrap_or_else(|| {
                        if o.role == "stage" {
                            "stage-slides".into()
                        } else {
                            "slides".into()
                        }
                    }),
                    resolution: o.resolution.map(|[w, h]| (w, h)),
                    target: o.display,
                    fade_ms: o.fade_ms,
                    slices: o.slices,
                    blend: o.blend,
                    key: o.key,
                    ndi: o.ndi,
                    omt: o.omt,
                    decklink: o.decklink,
                    screens: Vec::new(),
                })
                .collect()
        };
        let mut this = Self {
            live,
            media,
            settings,
            timers,
            outputs,
            grid: None,
            feeds: HashMap::new(),
            cards: Vec::new(),
            displays,
            log: VecDeque::new(),
            _displays_observer: observer,
            _layouts_observer: layouts,
        };
        let summary = this
            .displays
            .iter()
            .map(describe)
            .collect::<Vec<_>>()
            .join("; ");
        this.note(format!(
            "Found {} display(s): {summary}",
            this.displays.len()
        ));
        if this.settings.read(cx).get().decklink {
            this.look_for_cards(cx);
        }
        this
    }

    /// Where the mouse can't go: the displays with an output that is on,
    /// except `home`, the one with Lucerna's own window.
    pub fn mouse_rules(&self, home: DisplayId) -> Option<Rules> {
        let own = self.displays.iter().find(|d| d.id == home)?;
        let on = |d: &&DisplayInfo| {
            d.id != home
                && self
                    .outputs
                    .iter()
                    .any(|o| matches!(o.screen(&d.key), Some(Status::Live(_))))
        };
        Some(Rules {
            off: self.displays.iter().filter(on).map(|d| d.place).collect(),
            displays: self.displays.iter().map(|d| d.place).collect(),
            home: own.place,
        })
    }

    /// Connected displays.
    pub fn displays(&self) -> &[DisplayInfo] {
        &self.displays
    }

    /// The display list and event log as plain text, for copying.
    pub fn report(&self) -> String {
        let mut text = String::from("Displays (sizes in scaled pixels)\n");
        for display in &self.displays {
            text.push_str(&describe(display));
            text.push('\n');
        }
        text.push_str("Event log\n");
        for line in &self.log {
            text.push_str(line);
            text.push('\n');
        }
        text
    }

    /// Recent display and output events, newest last.
    pub fn log(&self) -> impl Iterator<Item = &String> {
        self.log.iter()
    }

    /// The outputs, in the operator's order.
    pub fn list(&self) -> Vec<OutputInfo> {
        self.outputs
            .iter()
            .map(|o| OutputInfo {
                id: o.id,
                name: o.name.clone(),
                layout: o.layout.clone(),
                resolution: o.resolution,
                target: o.target.clone(),
                fade_ms: o.fade_ms,
                slices: o.slices.clone(),
                blend: o.blend.clone(),
                key: o.key.clone(),
                ndi: o.ndi.clone(),
                omt: o.omt.clone(),
                decklink: o.decklink.clone(),
                watchers: Way::ALL
                    .into_iter()
                    .filter_map(|way| Some((way, self.feeds.get(&(o.id, way))?.watchers)))
                    .collect(),
                troubles: Way::ALL
                    .into_iter()
                    .filter_map(|way| Some((way, self.feeds.get(&(o.id, way))?.trouble.clone()?)))
                    .collect(),
                displays: o.displays(),
                status: o.status(),
            })
            .collect()
    }

    /// Chooses the display for an output. A live output moves to it.
    pub fn set_target(&mut self, id: OutputId, key: String, cx: &mut Context<Self>) {
        let Some(output) = self.find(id) else {
            return;
        };
        if output.target.as_deref() == Some(key.as_str()) {
            return;
        }
        let name = output.name.clone();
        if self.displays.iter().any(|d| d.key == key && d.primary) {
            self.note(tf(
                "{name}: the main display usually has this window; the output will cover it \
                 (Alt+Tab back, or Alt+F4 on the output to close it)",
                &[&name],
            ));
        }
        if let Some(output) = self.find_mut(id) {
            output.target = Some(key);
        }
        self.save(cx);
        self.settle(id, cx);
        cx.notify();
    }

    /// Changes the slices of an output and how they blend. `keep` writes
    /// them to disk, which a drag does only once it ends.
    pub fn change_slices(
        &mut self,
        id: OutputId,
        keep: bool,
        change: impl FnOnce(&mut Vec<SliceSetting>, &mut BlendSetting),
        cx: &mut Context<Self>,
    ) {
        if let Some(output) = self.find_mut(id) {
            change(&mut output.slices, &mut output.blend);
            // What asks for the display of an output gets its first one.
            if let Some(first) = output.displays().into_iter().next() {
                output.target = Some(first);
            }
        }
        if keep {
            self.save(cx);
            self.settle(id, cx);
        }
        cx.notify();
    }

    /// Gives an output a key for a video switcher, changes it, or takes it
    /// away.
    pub fn set_key(&mut self, id: OutputId, key: Option<KeySetting>, cx: &mut Context<Self>) {
        if let Some(output) = self.find_mut(id) {
            output.key = key;
        }
        self.save(cx);
        self.settle(id, cx);
        cx.notify();
    }

    /// Sends an output one way over the network, changes how, or stops.
    pub fn set_network(
        &mut self,
        id: OutputId,
        way: Way,
        how: Option<NetworkSetting>,
        cx: &mut Context<Self>,
    ) {
        if let Some(output) = self.find_mut(id) {
            match way {
                Way::Ndi => output.ndi = how,
                Way::Omt => output.omt = how,
                Way::DeckLink => {}
            }
        }
        self.save(cx);
        self.settle(id, cx);
        cx.notify();
    }

    /// Sends an output to a Blackmagic card, changes how, or stops.
    pub fn set_decklink(
        &mut self,
        id: OutputId,
        decklink: Option<DeckLinkSetting>,
        cx: &mut Context<Self>,
    ) {
        if let Some(output) = self.find_mut(id) {
            output.decklink = decklink;
        }
        self.save(cx);
        self.settle(id, cx);
        cx.notify();
    }

    /// The names of the Blackmagic cards and boxes found last.
    pub fn cards(&self) -> &[String] {
        &self.cards
    }

    /// Looks for Blackmagic cards and boxes.
    pub fn look_for_cards(&mut self, cx: &mut Context<Self>) {
        let look = cx
            .background_executor()
            .spawn(async { lucerna_media::decklink::decklinks() });
        cx.spawn(async move |this, cx| {
            let found = look.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.cards = found;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// How an output goes one way, or `None` if it doesn't.
    pub fn feed_format(&self, id: OutputId, way: Way) -> Option<Format> {
        let output = self.list().into_iter().find(|o| o.id == id)?;
        let name = format!("Lucerna {}", output.name);
        let clear = output.is_clear(way);
        Some(match way {
            Way::Ndi | Way::Omt => {
                let how = output.network(way)?;
                let (width, height) = self.picture(&output);
                Format {
                    name,
                    // Video on the network keeps the colors of two pixels
                    // together.
                    size: (width.max(2) & !1, height.max(2) & !1),
                    rate: (how.fps, 1),
                    clear,
                    to: if way == Way::Ndi { To::Ndi } else { To::Omt },
                }
            }
            Way::DeckLink => {
                let set = output.decklink.as_ref()?;
                let signal = lucerna_media::decklink::signal_called(&set.signal);
                Format {
                    name,
                    size: signal.size,
                    rate: signal.rate,
                    clear,
                    to: To::DeckLink(set.card.clone(), signal),
                }
            }
        })
    }

    /// Remembers how sending an output one way goes.
    pub fn set_feed_state(&mut self, id: OutputId, way: Way, state: State, cx: &mut Context<Self>) {
        if let Some(trouble) = &state.trouble
            && let Some(output) = self.find(id)
        {
            let name = output.name.clone();
            self.note(format!("{name}: {trouble}"));
        }
        self.feeds.insert((id, way), state);
        cx.notify();
    }

    /// The size of an output's picture in pixels: as it is set, or that of
    /// its display.
    pub fn picture(&self, output: &OutputInfo) -> (u32, u32) {
        output.resolution.unwrap_or_else(|| {
            let on = |d: &&DisplayInfo| output.target.as_ref() == Some(&d.key);
            let display = self.displays.iter().find(on);
            display.map_or((1920, 1080), |d| d.pixels)
        })
    }

    /// The output that shows a test grid.
    pub fn grid(&self) -> Option<OutputId> {
        self.grid
    }

    /// Shows a test grid on an output, or takes it away.
    pub fn set_grid(&mut self, id: Option<OutputId>, cx: &mut Context<Self>) {
        if self.grid != id {
            self.grid = id;
            cx.notify();
        }
    }

    /// Gives an output that is on a window on each of its displays, and
    /// closes those on others.
    fn settle(&mut self, id: OutputId, cx: &mut Context<Self>) {
        let Some(output) = self.find_mut(id) else {
            return;
        };
        if output.screens.is_empty() {
            return;
        }
        let wanted = output.places();
        let old: Vec<(String, Status)> = output
            .screens
            .extract_if(.., |(key, _)| !wanted.contains(key))
            .collect();
        let new: Vec<String> = wanted
            .into_iter()
            .filter(|key| output.screen(key).is_none())
            .collect();
        for (_, status) in old {
            if let Status::Live(handle) = status {
                remove_window(handle, cx);
            }
        }
        for key in new {
            self.open_on(id, key, cx);
        }
    }

    /// Adds an output showing slides, off and not yet on a display.
    /// Returns its id.
    pub fn add(&mut self, cx: &mut Context<Self>) -> OutputId {
        let id = self.outputs.iter().map(|o| o.id).max().unwrap_or(0) + 1;
        let mut number = self.outputs.len() + 1;
        while self
            .outputs
            .iter()
            .any(|o| o.name == format!("Output {number}"))
        {
            number += 1;
        }
        self.outputs.push(Output {
            id,
            name: tf("Output {number}", &[&number]),
            layout: lucerna_core::DEFAULT_LAYOUT.into(),
            resolution: None,
            target: None,
            fade_ms: 0,
            slices: Vec::new(),
            blend: BlendSetting::default(),
            key: None,
            ndi: None,
            omt: None,
            decklink: None,
            screens: Vec::new(),
        });
        self.save(cx);
        cx.notify();
        id
    }

    /// Closes and removes an output.
    pub fn remove(&mut self, id: OutputId, cx: &mut Context<Self>) {
        self.close(id, cx);
        self.outputs.retain(|o| o.id != id);
        self.save(cx);
        cx.notify();
    }

    /// Renames an output. Empty names are refused.
    pub fn rename(&mut self, id: OutputId, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(output) = self.find_mut(id) {
            output.name = name.to_string();
        }
        self.save(cx);
        cx.notify();
    }

    /// Changes an output's layout; an open output redraws with it at once.
    pub fn set_layout(&mut self, id: OutputId, layout: &str, cx: &mut Context<Self>) {
        crate::layouts::show_latest(|l| l == layout, cx);
        self.follow_name(id, layout, cx);
    }

    /// The layouts that outputs showing something use, by id, with those of
    /// the outputs they copy.
    fn layouts_on(&self, cx: &App) -> Vec<String> {
        let mut ids: Vec<OutputId> = self
            .outputs
            .iter()
            .filter(|o| !o.screens.is_empty())
            .map(|o| o.id)
            .collect();
        let mut layouts = Vec::new();
        let mut at = 0;
        while let Some(output) = ids.get(at).and_then(|id| self.find(*id)) {
            at += 1;
            for b in crate::layouts::find(&output.layout, cx).boxes {
                if let lucerna_core::BoxContent::OutputCopy(id) = b.content
                    && !ids.contains(&id)
                    && self.find(id).is_some()
                {
                    ids.push(id);
                }
            }
            layouts.push(output.layout.clone());
        }
        layouts
    }

    /// Layouts that no output shows need no old version.
    fn release_layouts(&self, cx: &mut App) {
        let on = self.layouts_on(cx);
        crate::layouts::show_latest(|l| !on.iter().any(|o| o == l), cx);
    }

    /// Whether an output shows a layout that was changed since.
    pub fn layouts_waiting(&self, cx: &App) -> bool {
        let on = self.layouts_on(cx);
        crate::layouts::waiting(cx).iter().any(|id| on.contains(id))
    }

    /// Sets the id of an output's layout, for one that got another name.
    pub fn follow_name(&mut self, id: OutputId, layout: &str, cx: &mut Context<Self>) {
        if let Some(output) = self.find_mut(id) {
            output.layout = layout.to_string();
        }
        self.save(cx);
        cx.notify();
    }

    /// Changes the size an output draws at; `None` is the display's own.
    pub fn set_resolution(
        &mut self,
        id: OutputId,
        resolution: Option<(u32, u32)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(output) = self.find_mut(id) {
            output.resolution = resolution;
        }
        self.save(cx);
        cx.notify();
    }

    /// Changes how long slides fade into each other on an output.
    pub fn set_fade(&mut self, id: OutputId, ms: u32, cx: &mut Context<Self>) {
        if let Some(output) = self.find_mut(id) {
            output.fade_ms = ms;
        }
        self.save(cx);
        cx.notify();
    }

    /// Gives a display the operator's name; an empty one goes back to its
    /// name by position.
    pub fn name_display(&mut self, key: &str, name: &str, cx: &mut Context<Self>) {
        let name = name.trim().to_string();
        let key = key.to_string();
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    s.displays.retain(|d| d.key != key);
                    if !name.is_empty() {
                        s.displays.push(DisplaySetting { key, name });
                    }
                },
                cx,
            )
        });
        self.displays = read_displays(&self.settings.read(cx).get().displays, cx);
        cx.notify();
    }

    /// Shows each display's number and name on it for a few seconds.
    pub fn show_numbers(&mut self, cx: &mut Context<Self>) {
        for display in &self.displays {
            let center = display.bounds.center();
            let area = gpui::size(gpui::px(420.0), gpui::px(260.0));
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    gpui::point(center.x - area.width / 2.0, center.y - area.height / 2.0),
                    area,
                ))),
                display_id: Some(display.id),
                titlebar: None,
                focus: false,
                kind: WindowKind::PopUp,
                is_movable: false,
                is_resizable: false,
                ..Default::default()
            };
            let (number, name) = (display.number, display.name.clone());
            let task = cx.open_window(options, move |window, cx| {
                #[cfg(windows)]
                crate::platform_windows::keep_on_top(window);
                let _ = window;
                cx.new(|_| DisplayNumber { number, name })
            });
            cx.spawn(async move |_, cx| {
                if let Ok(window) = task.await {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(4))
                        .await;
                    window
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                }
            })
            .detach();
        }
    }

    /// The outputs as they are kept in the settings. The settings have none
    /// until one is changed for the first time.
    pub(crate) fn to_keep(&self) -> Vec<OutputSetting> {
        self.outputs
            .iter()
            .map(|o| OutputSetting {
                id: o.id,
                name: o.name.clone(),
                role: if o.layout == lucerna_core::DEFAULT_LAYOUT {
                    "audience".into()
                } else {
                    "stage".into()
                },
                display: o.target.clone(),
                layout: Some(o.layout.clone()),
                resolution: o.resolution.map(|(w, h)| [w, h]),
                fade_ms: o.fade_ms,
                slices: o.slices.clone(),
                blend: o.blend.clone(),
                key: o.key.clone(),
                ndi: o.ndi.clone(),
                omt: o.omt.clone(),
                decklink: o.decklink.clone(),
            })
            .collect()
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let list = self.to_keep();
        self.settings
            .update(cx, |s, cx| s.update(|s| s.outputs = list, cx));
    }

    fn find(&self, id: OutputId) -> Option<&Output> {
        self.outputs.iter().find(|o| o.id == id)
    }

    fn find_mut(&mut self, id: OutputId) -> Option<&mut Output> {
        self.outputs.iter_mut().find(|o| o.id == id)
    }

    /// Every output's id and layout, for boxes that copy another output.
    pub fn layouts(&self, cx: &App) -> Vec<(OutputId, lucerna_core::Layout)> {
        self.outputs
            .iter()
            .map(|o| (o.id, crate::layouts::find(&o.layout, cx)))
            .collect()
    }

    /// How the outputs are set now, to keep as a look.
    pub fn current_look(&self) -> Vec<LookOutput> {
        self.list()
            .into_iter()
            .map(|o| LookOutput {
                id: o.id,
                on: o.status != Status::Off,
                layout: o.layout,
                display: o.target,
                resolution: o.resolution.map(|(w, h)| [w, h]),
                fade_ms: Some(o.fade_ms),
            })
            .collect()
    }

    /// Whether the outputs are set as in `look`.
    pub fn is_look(&self, look: &LookSetting) -> bool {
        let now = self.current_look();
        look.outputs.iter().all(|wanted| {
            now.iter().find(|o| o.id == wanted.id).is_none_or(|o| {
                if wanted.fade_ms.is_none() {
                    o.on == wanted.on && o.layout == wanted.layout
                } else {
                    o == wanted
                }
            })
        })
    }

    /// Puts the outputs in a saved look.
    pub fn use_look(&mut self, look: &LookSetting, cx: &mut Context<Self>) {
        for wanted in &look.outputs {
            let Some(now) = self.list().into_iter().find(|o| o.id == wanted.id) else {
                continue;
            };
            if now.layout != wanted.layout {
                self.set_layout(wanted.id, &wanted.layout, cx);
            }
            let mut target = now.target.clone();
            if let Some(fade) = wanted.fade_ms {
                if now.fade_ms != fade {
                    self.set_fade(wanted.id, fade, cx);
                }
                let resolution = wanted.resolution.map(|[w, h]| (w, h));
                if now.resolution != resolution {
                    self.set_resolution(wanted.id, resolution, cx);
                }
                if let Some(display) = &wanted.display
                    && target.as_ref() != Some(display)
                {
                    // One that is on and stays on moves to it.
                    if !wanted.on {
                        self.close(wanted.id, cx);
                    }
                    self.set_target(wanted.id, display.clone(), cx);
                    target = Some(display.clone());
                }
            }
            let on = self.find(wanted.id).is_some_and(|o| !o.screens.is_empty());
            let elsewhere = now.ndi.is_some() || now.omt.is_some() || now.decklink.is_some();
            if on != wanted.on && (target.is_some() || elsewhere) {
                self.toggle(wanted.id, cx);
            }
        }
    }

    /// Opens an output if it is off, closes it otherwise.
    pub fn toggle(&mut self, id: OutputId, cx: &mut Context<Self>) {
        match self.find(id).map(|o| o.screens.is_empty()) {
            Some(true) => self.open(id, cx),
            Some(false) => self.close(id, cx),
            None => {}
        }
    }

    /// Opens an output full screen on each of its displays.
    pub fn open(&mut self, id: OutputId, cx: &mut Context<Self>) {
        let Some(output) = self.find(id) else {
            return;
        };
        let keys = output.places();
        if keys.is_empty() {
            let name = output.name.clone();
            self.note(format!("{name}: choose a display first"));
            cx.notify();
        }
        for key in keys {
            self.open_on(id, key, cx);
        }
    }

    /// Opens an output's window full screen on one display.
    fn open_on(&mut self, id: OutputId, key: String, cx: &mut Context<Self>) {
        let Some(output) = self.find(id) else {
            return;
        };
        let name = output.name.clone();
        if let Some(way) = Way::of(&key) {
            self.open_feed(id, way, cx);
            return;
        }
        let Some(display) = self.displays.iter().find(|d| d.key == key).cloned() else {
            if let Some(o) = self.find_mut(id) {
                o.set_screen(&key, Status::Lost);
            }
            self.note(format!("{name}: display not connected; waiting for it"));
            cx.notify();
            return;
        };

        if let Some(o) = self.find_mut(id) {
            o.set_screen(&key, Status::Opening);
        }
        self.note(format!("{name}: opening on {}", display.name));
        let options = output_window_options(&name, &display);
        let live = self.live.clone();
        let media = self.media.clone();
        let outputs = cx.weak_entity();
        let this = cx.entity();
        let timers = self.timers.clone();
        let place = (id, key.clone());
        let task = cx.open_window(options, move |window, cx| {
            prepare_output_window(window, outputs.clone(), place.clone(), cx);
            cx.new(|cx| OutputWindow::new(place, live, media, this, timers, window, cx))
        });
        let task = cx.spawn(async move |this, cx| {
            let result = task.await.map(AnyWindowHandle::from);
            this.update(cx, |this, cx| this.opened(id, &key, result, cx))
                .ok();
        });
        task.detach();
        cx.notify();
    }

    /// Opens the window nobody sees whose pictures are sent somewhere.
    fn open_feed(&mut self, id: OutputId, way: Way, cx: &mut Context<Self>) {
        let Some(output) = self.find_mut(id) else {
            return;
        };
        output.set_screen(way.key(), Status::Opening);
        let name = output.name.clone();
        self.feeds.remove(&(id, way));
        self.note(format!("{name}: starting to send ({})", way.key()));
        let (live, media) = (self.live.clone(), self.media.clone());
        let (outputs, timers) = (cx.entity(), self.timers.clone());
        let options = feed::window_options(cx);
        let task = cx.open_window(options, move |window, cx| {
            let place = (id, way.key().to_string());
            cx.new(|cx| OutputWindow::new(place, live, media, outputs, timers, window, cx))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await.map(AnyWindowHandle::from);
            let window = result.as_ref().ok().copied();
            this.update(cx, |this, cx| this.opened(id, way.key(), result, cx))
                .ok();
            if let Some(window) = window {
                feed::run(id, way, window, this, cx).await;
            }
        })
        .detach();
        cx.notify();
    }

    /// Closes an output's windows, if any, and turns it off.
    pub fn close(&mut self, id: OutputId, cx: &mut Context<Self>) {
        let Some(output) = self.find_mut(id) else {
            return;
        };
        let screens = std::mem::take(&mut output.screens);
        let name = output.name.clone();
        for (_, status) in screens {
            if let Status::Live(handle) = status {
                remove_window(handle, cx);
            }
        }
        self.note(format!("{name}: off"));
        self.release_layouts(cx);
        cx.notify();
    }

    fn opened(
        &mut self,
        id: OutputId,
        key: &str,
        result: anyhow::Result<AnyWindowHandle>,
        cx: &mut Context<Self>,
    ) {
        let Some(output) = self.find_mut(id) else {
            if let Ok(handle) = result {
                remove_window(handle, cx);
            }
            return;
        };
        let name = output.name.clone();
        match result {
            Ok(handle) => {
                if matches!(output.screen(key), Some(Status::Opening)) {
                    output.set_screen(key, Status::Live(handle));
                    self.note(format!("{name}: live"));
                    self.keep_in_place(id, key, cx);
                } else {
                    // Closed or lost while opening: don't leave a stray window.
                    remove_window(handle, cx);
                }
            }
            Err(error) => {
                output.set_screen(key, Status::Off);
                self.note(format!("{name}: could not open: {error:#}"));
            }
        }
        cx.notify();
    }

    /// Puts an output's window exactly over its display, and looks again a
    /// few times: with displays of different scales, Windows can open it on
    /// another display, or in another one's size, and move it afterwards.
    #[cfg(windows)]
    fn keep_in_place(&self, id: OutputId, key: &str, cx: &mut Context<Self>) {
        let key = key.to_string();
        cx.spawn(async move |this, cx| {
            for wait in [0u64, 60, 200, 500, 1000, 2000] {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(wait))
                    .await;
                let place = this.read_with(cx, |this, _| {
                    let output = this.find(id)?;
                    let Some(Status::Live(handle)) = output.screen(&key) else {
                        return None;
                    };
                    let display = this.displays.iter().find(|d| d.key == key)?;
                    Some((*handle, display.id))
                });
                let Ok(Some((handle, display))) = place else {
                    return;
                };
                let Ok(Some(window)) =
                    handle.update(cx, |_, window, _| crate::platform_windows::handle(window))
                else {
                    return;
                };
                // Moving it calls back into GPUI, so nothing of GPUI may be
                // in use here.
                if crate::platform_windows::fill_display(window, display) {
                    this.update(cx, |this, cx| {
                        if let Some(name) = this.find(id).map(|o| o.name.clone()) {
                            this.note(format!("{name}: moved onto its display"));
                        }
                        cx.notify();
                    })
                    .ok();
                }
            }
        })
        .detach();
    }

    #[cfg(not(windows))]
    fn keep_in_place(&self, _: OutputId, _: &str, _: &mut Context<Self>) {}

    fn window_closed_by_user(&mut self, id: OutputId, key: &str, cx: &mut Context<Self>) {
        if let Some(output) = self.find_mut(id)
            && matches!(output.screen(key), Some(Status::Live(_)))
        {
            output.set_screen(key, Status::Off);
            let name = output.name.clone();
            self.note(format!("{name}: window closed"));
            cx.notify();
        }
    }

    fn display_event(&mut self, event: DisplayEvent, cx: &mut Context<Self>) {
        let before = self.displays.clone();
        self.displays = known_displays(&self.settings, cx);
        for output in &mut self.outputs {
            renew(&mut output.target, &self.displays);
        }
        let name_of = |id: DisplayId, list: &[DisplayInfo]| {
            list.iter()
                .find(|d| d.id == id)
                .map(describe)
                .unwrap_or_else(|| format!("display {id:?}"))
        };
        match event {
            DisplayEvent::Added(id) => {
                self.note(format!("Display added: {}", name_of(id, &self.displays)));
            }
            DisplayEvent::Removed(id) => {
                self.note(format!("Display removed: {}", name_of(id, &before)));
            }
            DisplayEvent::Changed { id, changes } => {
                self.note(format!(
                    "Display changed ({changes:?}): {}",
                    name_of(id, &self.displays)
                ));
            }
            _ => self.note(format!("Display event: {event:?}")),
        }

        let mut on = Vec::new();
        for output in &self.outputs {
            let screens = output.screens.iter();
            on.extend(screens.map(|(key, s)| (output.id, key.clone(), s.clone())));
        }
        for (id, key, status) in on {
            let Some(output) = self.find(id) else {
                continue;
            };
            let name = output.name.clone();
            if Way::of(&key).is_some() {
                continue;
            }
            let connected = self.displays.iter().any(|d| d.key == key);
            match (&status, connected) {
                (Status::Live(_), false) | (Status::Opening, false) => {
                    if let Some(output) = self.find_mut(id) {
                        output.set_screen(&key, Status::Lost);
                    }
                    if let Status::Live(handle) = status {
                        remove_window(handle, cx);
                    }
                    self.note(format!(
                        "{name}: display lost; window closed, live show continues"
                    ));
                }
                (Status::Lost, true) => {
                    self.note(format!("{name}: display is back; reopening"));
                    self.open_on(id, key, cx);
                }
                (Status::Live(_), true) => self.keep_in_place(id, &key, cx),
                _ => {}
            }
        }
        cx.notify();
    }

    fn note(&mut self, line: String) {
        let time = jiff::Zoned::now().strftime("%H:%M:%S").to_string();
        self.log.push_back(format!("{time}  {line}"));
        while self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
    }
}

/// The number of a display, shown on it for a moment.
struct DisplayNumber {
    number: u32,
    name: String,
}

impl Render for DisplayNumber {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .bg(crate::theme::deep_navy())
            .border_4()
            .border_color(crate::theme::warm_gold())
            .font_family(crate::theme::FONT)
            .text_color(crate::theme::soft_white())
            .child(
                gpui::div()
                    .text_size(gpui::px(120.0))
                    .line_height(gpui::px(130.0))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(self.number.to_string()),
            )
            .child(
                gpui::div()
                    .text_size(gpui::px(24.0))
                    .child(self.name.clone()),
            )
    }
}

/// Where a display is, in real pixels, for filming it.
pub fn area(display: &DisplayInfo, cx: &App) -> lucerna_media::ScreenArea {
    // GPUI's places are in scaled pixels; the display's own scale turns
    // them back.
    let scale = display.pixels.0 as f32 / f32::from(display.bounds.size.width).max(1.0);
    let place = |v: Pixels| (f32::from(v) * scale).round() as i32;
    lucerna_media::ScreenArea {
        handle: if cfg!(windows) {
            u64::from(display.id)
        } else {
            0
        },
        index: cx
            .displays()
            .iter()
            .position(|d| d.id() == display.id)
            .unwrap_or(0) as u32,
        x: place(display.bounds.origin.x),
        y: place(display.bounds.origin.y),
        width: display.pixels.0,
        height: display.pixels.1,
    }
}

/// One line describing a display.
pub fn describe(display: &DisplayInfo) -> String {
    let size = display.bounds.size;
    let origin = display.bounds.origin;
    format!(
        "{} {}: {}×{} at {},{}",
        display.number,
        display.name,
        f32::from(size.width).round(),
        f32::from(size.height).round(),
        f32::from(origin.x).round(),
        f32::from(origin.y).round(),
    )
}

/// Reads the displays, after giving what the settings say about them the keys
/// of today.
fn known_displays(settings: &Entity<AppSettings>, cx: &mut App) -> Vec<DisplayInfo> {
    let displays = read_displays(&settings.read(cx).get().displays, cx);
    let mut renewed = settings.read(cx).get().clone();
    if !renew_keys(&mut renewed, &displays) {
        return displays;
    }
    settings.update(cx, |s, cx| s.update(|s| *s = renewed, cx));
    read_displays(&settings.read(cx).get().displays, cx)
}

/// Replaces an old key by the one its display has now.
fn renew(key: &mut Option<String>, displays: &[DisplayInfo]) -> bool {
    let now = displays
        .iter()
        .find(|d| key.is_some() && d.old_key == *key)
        .map(|d| d.key.clone());
    let found = now.is_some();
    if found {
        *key = now;
    }
    found
}

/// Moves names, outputs and looks from the old keys of the connected
/// displays to their keys of today. Returns whether there were any.
fn renew_keys(settings: &mut Settings, displays: &[DisplayInfo]) -> bool {
    let mut changed = false;
    for display in displays {
        let Some(old) = &display.old_key else {
            continue;
        };
        let Some(at) = settings.displays.iter().position(|d| d.key == *old) else {
            continue;
        };
        changed = true;
        if settings.displays.iter().any(|d| d.key == display.key) {
            settings.displays.remove(at);
        } else {
            settings.displays[at].key = display.key.clone();
        }
    }
    for output in &mut settings.outputs {
        changed |= renew(&mut output.display, displays);
    }
    for output in settings.looks.iter_mut().flat_map(|l| &mut l.outputs) {
        changed |= renew(&mut output.display, displays);
    }
    changed
}

/// Reads the displays, main display first, then the others from left to
/// right and top to bottom.
pub fn read_displays(named: &[DisplaySetting], cx: &App) -> Vec<DisplayInfo> {
    let primary = cx.primary_display().map(|d| d.id());
    let displays = cx.displays();
    let uuids: Vec<Option<String>> = displays
        .iter()
        .map(|display| display.uuid().ok().map(|uuid| uuid.to_string()))
        .collect();
    let mut list: Vec<DisplayInfo> = displays
        .iter()
        .zip(&uuids)
        .map(|(display, uuid)| {
            // Some platforms give every display the same UUID (X11 does);
            // then fall back to the platform id, which may change on replug.
            let unique = uuid
                .as_ref()
                .is_some_and(|u| uuids.iter().filter(|o| o.as_ref() == Some(u)).count() == 1);
            info(display, primary, uuid.as_deref().filter(|_| unique))
        })
        .collect();
    list.sort_by(|a, b| {
        b.primary.cmp(&a.primary).then_with(|| {
            let (ax, ay) = (f32::from(a.bounds.origin.x), f32::from(a.bounds.origin.y));
            let (bx, by) = (f32::from(b.bounds.origin.x), f32::from(b.bounds.origin.y));
            ax.total_cmp(&bx).then(ay.total_cmp(&by))
        })
    });
    name_displays(&mut list);
    for (at, display) in list.iter_mut().enumerate() {
        if display.number == 0 {
            display.number = at as u32 + 1;
        }
        if let Some(given) = named.iter().find(|d| d.key == display.key) {
            display.name = given.name.clone();
        }
    }
    list
}

/// Names displays by where they sit, not by a number: the platform's order
/// doesn't match the numbers the operating system shows in its settings.
fn name_displays(list: &mut [DisplayInfo]) {
    let main = list.iter().find(|d| d.primary).map(|d| d.bounds);
    let names: Vec<String> = list
        .iter()
        .map(|display| match main {
            _ if display.primary => t("Main display").to_string(),
            Some(main) => {
                let dx = f32::from(display.bounds.center().x) - f32::from(main.center().x);
                let dy = f32::from(display.bounds.center().y) - f32::from(main.center().y);
                let side = if dx.abs() >= dy.abs() {
                    if dx >= 0.0 {
                        t("right of")
                    } else {
                        t("left of")
                    }
                } else if dy >= 0.0 {
                    t("below")
                } else {
                    t("above")
                };
                tf("Display {side} main", &[&side])
            }
            None => t("Display").to_string(),
        })
        .collect();
    for (index, display) in list.iter_mut().enumerate() {
        let clashes = names.iter().filter(|n| **n == names[index]).count() > 1;
        display.name = if clashes {
            let size = display.bounds.size;
            format!(
                "{} ({}×{})",
                names[index],
                f32::from(size.width).round(),
                f32::from(size.height).round()
            )
        } else {
            names[index].clone()
        };
    }
}

fn info(
    display: &Rc<dyn PlatformDisplay>,
    primary: Option<DisplayId>,
    uuid: Option<&str>,
) -> DisplayInfo {
    let id = display.id();
    let key = match uuid {
        Some(uuid) => uuid.to_string(),
        None => format!("id-{id:?}"),
    };
    let size = display.bounds().size;
    let scaled = (
        f32::from(size.width).round() as u32,
        f32::from(size.height).round() as u32,
    );
    // On Windows, GPUI's UUID comes from the display's number, which Windows
    // can hand to another display when it starts.
    #[cfg(windows)]
    let (number, pixels, place, path) = crate::platform_windows::display(id)
        .map_or((0, scaled, Area::default(), None), |m| {
            (m.number, m.pixels, m.place, m.path)
        });
    #[cfg(not(windows))]
    let (number, pixels, place, path) = {
        let place = crate::pointer_guard::place(display.as_ref());
        (0, scaled, place, None)
    };
    let (key, old_key) = match path {
        Some(path) => (path, Some(key)),
        None => (key, None),
    };
    DisplayInfo {
        key,
        old_key,
        id,
        bounds: display.bounds(),
        primary: primary == Some(id),
        name: String::new(),
        number,
        pixels,
        place,
    }
}

/// Output windows: full screen on their display, no title bar or border,
/// never take focus when opened, and never throttled when not focused (the
/// operator window always has focus, so the default 30 fps limit for
/// inactive windows would apply to every output).
fn output_window_options(name: &str, display: &DisplayInfo) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Fullscreen(display.bounds)),
        display_id: Some(display.id),
        titlebar: Some(TitlebarOptions {
            title: Some(format!("Lucerna Presenter: {name} output").into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        focus: false,
        show: true,
        kind: WindowKind::Normal,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        inactive_frame_interval: None,
        low_power_frame_interval: None,
        window_background: WindowBackgroundAppearance::Opaque,
        app_id: Some("lucerna-presenter".into()),
        ..Default::default()
    }
}

fn prepare_output_window(
    window: &mut gpui::Window,
    outputs: WeakEntity<Outputs>,
    (id, key): (OutputId, String),
    cx: &mut App,
) {
    #[cfg(windows)]
    crate::platform_windows::exclude_from_peek(window);
    #[cfg(windows)]
    crate::platform_windows::keep_on_top(window);
    window.on_window_should_close(cx, move |_, cx| {
        outputs
            .update(cx, |this, cx| this.window_closed_by_user(id, &key, cx))
            .ok();
        true
    });
}

fn remove_window(handle: AnyWindowHandle, cx: &mut App) {
    handle
        .update(cx, |_, window, _| window.remove_window())
        .ok();
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size};

    use super::*;

    fn display(id: u64, x: f32, y: f32, w: f32, h: f32, primary: bool) -> DisplayInfo {
        DisplayInfo {
            key: format!("k{id}"),
            old_key: Some(format!("old{id}")),
            id: DisplayId::new(id),
            bounds: Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
            primary,
            name: String::new(),
            number: 0,
            pixels: (w as u32, h as u32),
            place: Area::default(),
        }
    }

    #[test]
    fn names_outputs_and_looks_move_to_the_new_keys_once() {
        let displays = [
            display(1, 0.0, 0.0, 1280.0, 800.0, true),
            display(2, 1280.0, 0.0, 1920.0, 1080.0, false),
        ];
        let output = |on: &str| OutputSetting {
            id: 1,
            name: "Audience".into(),
            role: String::new(),
            display: Some(on.into()),
            layout: None,
            resolution: None,
            fade_ms: 0,
            slices: Vec::new(),
            blend: BlendSetting::default(),
            key: None,
            ndi: None,
            omt: None,
            decklink: None,
        };
        let mut settings = Settings {
            displays: vec![DisplaySetting {
                key: "old2".into(),
                name: "FOH".into(),
            }],
            outputs: vec![output("old2"), output("not connected")],
            looks: vec![LookSetting {
                outputs: vec![LookOutput {
                    display: Some("old1".into()),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(renew_keys(&mut settings, &displays));
        assert_eq!(settings.displays[0].key, "k2");
        assert_eq!(settings.outputs[0].display.as_deref(), Some("k2"));
        assert_eq!(
            settings.outputs[1].display.as_deref(),
            Some("not connected")
        );
        assert_eq!(settings.looks[0].outputs[0].display.as_deref(), Some("k1"));
        assert!(!renew_keys(&mut settings, &displays));
    }

    #[test]
    fn names_follow_position_not_platform_order() {
        // A laptop as the main display and a TV to its upper right, listed
        // TV first, as Windows did on the developer's PC.
        let mut list = vec![
            display(1, 1280.0, -639.0, 2560.0, 1440.0, false),
            display(2, 0.0, 0.0, 1280.0, 800.0, true),
        ];
        name_displays(&mut list);
        assert_eq!(list[0].name, "Display right of main");
        assert_eq!(list[1].name, "Main display");
    }

    #[test]
    fn clashing_names_get_sizes() {
        let mut list = vec![
            display(1, 0.0, 0.0, 1920.0, 1080.0, true),
            display(2, 1920.0, 0.0, 1920.0, 1080.0, false),
            display(3, 3840.0, 0.0, 1280.0, 720.0, false),
        ];
        name_displays(&mut list);
        assert_eq!(list[1].name, "Display right of main (1920×1080)");
        assert_eq!(list[2].name, "Display right of main (1280×720)");
    }
}
