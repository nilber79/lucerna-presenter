//! Output windows: which display each role uses, opening and closing the
//! windows, and what happens when a display is unplugged or comes back.
//!
//! Lifecycle (TECHNICAL_PROPOSAL 3.4): Off → Opening → Live; a lost display
//! moves a live output to Lost and closes its window, so audience content can
//! never land on the operator's screen. When the display returns, the output
//! reopens on it.

use std::{collections::VecDeque, rc::Rc};

use gpui::{
    AnyWindowHandle, App, Bounds, Context, DisplayEvent, DisplayId, Entity, Pixels,
    PlatformDisplay, Subscription, TitlebarOptions, WeakEntity, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, prelude::*,
};

use crate::{audience::AudienceWindow, live::Live, media::Media, stage::StageWindow};

/// What an output shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The slides, for the room or the stream.
    Audience,
    /// Current, next, notes and clock, for the people on stage.
    Stage,
}

impl Role {
    /// Both roles, in display order.
    pub const ALL: [Role; 2] = [Role::Audience, Role::Stage];

    /// A name for the operator.
    pub fn label(self) -> &'static str {
        match self {
            Role::Audience => "Audience",
            Role::Stage => "Stage",
        }
    }
}

/// Where an output is in its lifecycle.
#[derive(Clone, Debug)]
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
    /// The platform's current id.
    pub id: DisplayId,
    /// Position and size in logical pixels.
    pub bounds: Bounds<Pixels>,
    /// Whether this is the main display.
    pub primary: bool,
    /// Name by position relative to the main display.
    pub name: String,
}

struct Output {
    target: Option<String>,
    status: Status,
}

/// All outputs, the display list and a log of display events.
pub struct Outputs {
    live: Entity<Live>,
    media: Entity<Media>,
    displays: Vec<DisplayInfo>,
    audience: Output,
    stage: Output,
    log: VecDeque<String>,
    _displays_observer: Subscription,
}

const LOG_LINES: usize = 12;

impl Outputs {
    /// Reads the displays and picks defaults: audience on the first display
    /// that isn't the primary one, stage on the next.
    pub fn new(live: Entity<Live>, media: Entity<Media>, cx: &mut Context<Self>) -> Self {
        let weak = cx.weak_entity();
        let observer = cx.observe_displays(move |event, cx| {
            weak.update(cx, |this, cx| this.display_event(event, cx))
                .ok();
        });
        let displays = read_displays(cx);
        let mut others = displays
            .iter()
            .filter(|d| !d.primary)
            .map(|d| d.key.clone());
        let audience_target = others.next();
        let stage_target = others.next();
        let mut this = Self {
            live,
            media,
            audience: Output {
                target: audience_target,
                status: Status::Off,
            },
            stage: Output {
                target: stage_target,
                status: Status::Off,
            },
            displays,
            log: VecDeque::new(),
            _displays_observer: observer,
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
        this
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

    /// The display chosen for a role.
    pub fn target(&self, role: Role) -> Option<&str> {
        self.output(role).target.as_deref()
    }

    /// The lifecycle state of a role's output.
    pub fn status(&self, role: Role) -> &Status {
        &self.output(role).status
    }

    /// Chooses the display for a role. A live output moves to it.
    pub fn set_target(&mut self, role: Role, key: String, cx: &mut Context<Self>) {
        if self.output(role).target.as_deref() == Some(key.as_str()) {
            return;
        }
        if self.displays.iter().any(|d| d.key == key && d.primary) {
            self.note(format!(
                "{}: the main display usually has this window; the output will cover it \
                 (Alt+Tab back, or Alt+F4 on the output to close it)",
                role.label()
            ));
        }
        self.output_mut(role).target = Some(key);
        if matches!(self.output(role).status, Status::Live(_)) {
            self.close(role, cx);
            self.open(role, cx);
        }
        cx.notify();
    }

    /// Opens a role's output if it is off, closes it otherwise.
    pub fn toggle(&mut self, role: Role, cx: &mut Context<Self>) {
        match self.output(role).status {
            Status::Off => self.open(role, cx),
            _ => self.close(role, cx),
        }
    }

    /// Opens a role's window full screen on its display.
    pub fn open(&mut self, role: Role, cx: &mut Context<Self>) {
        let Some(key) = self.output(role).target.clone() else {
            self.note(format!("{}: choose a display first", role.label()));
            cx.notify();
            return;
        };
        let Some(display) = self.displays.iter().find(|d| d.key == key).cloned() else {
            self.output_mut(role).status = Status::Lost;
            self.note(format!(
                "{}: display not connected; waiting for it",
                role.label()
            ));
            cx.notify();
            return;
        };

        self.output_mut(role).status = Status::Opening;
        self.note(format!("{}: opening on {}", role.label(), display.name));
        let options = output_window_options(role, &display);
        let live = self.live.clone();
        let media = self.media.clone();
        let outputs = cx.weak_entity();
        let task = match role {
            Role::Audience => {
                let task = cx.open_window(options, move |window, cx| {
                    prepare_output_window(window, outputs.clone(), role, cx);
                    cx.new(|cx| AudienceWindow::new(live, media, cx))
                });
                cx.spawn(async move |this, cx| {
                    let result = task.await.map(AnyWindowHandle::from);
                    this.update(cx, |this, cx| this.opened(role, result, cx))
                        .ok();
                })
            }
            Role::Stage => {
                let task = cx.open_window(options, move |window, cx| {
                    prepare_output_window(window, outputs.clone(), role, cx);
                    cx.new(|cx| StageWindow::new(live, window, cx))
                });
                cx.spawn(async move |this, cx| {
                    let result = task.await.map(AnyWindowHandle::from);
                    this.update(cx, |this, cx| this.opened(role, result, cx))
                        .ok();
                })
            }
        };
        task.detach();
        cx.notify();
    }

    /// Closes a role's window, if any, and turns the output off.
    pub fn close(&mut self, role: Role, cx: &mut Context<Self>) {
        let status = std::mem::replace(&mut self.output_mut(role).status, Status::Off);
        if let Status::Live(handle) = status {
            remove_window(handle, cx);
        }
        self.note(format!("{}: off", role.label()));
        cx.notify();
    }

    fn opened(
        &mut self,
        role: Role,
        result: anyhow::Result<AnyWindowHandle>,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(handle) => {
                if matches!(self.output(role).status, Status::Opening) {
                    self.output_mut(role).status = Status::Live(handle);
                    self.note(format!("{}: live", role.label()));
                } else {
                    // Closed or lost while opening: don't leave a stray window.
                    remove_window(handle, cx);
                }
            }
            Err(error) => {
                self.output_mut(role).status = Status::Off;
                self.note(format!("{}: could not open: {error:#}", role.label()));
            }
        }
        cx.notify();
    }

    fn window_closed_by_user(&mut self, role: Role, cx: &mut Context<Self>) {
        if matches!(self.output(role).status, Status::Live(_)) {
            self.output_mut(role).status = Status::Off;
            self.note(format!("{}: window closed", role.label()));
            cx.notify();
        }
    }

    fn display_event(&mut self, event: DisplayEvent, cx: &mut Context<Self>) {
        let before = self.displays.clone();
        self.displays = read_displays(cx);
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

        for role in Role::ALL {
            let connected = self
                .output(role)
                .target
                .as_ref()
                .is_some_and(|key| self.displays.iter().any(|d| &d.key == key));
            match (&self.output(role).status, connected) {
                (Status::Live(_), false) | (Status::Opening, false) => {
                    let status = std::mem::replace(&mut self.output_mut(role).status, Status::Lost);
                    if let Status::Live(handle) = status {
                        remove_window(handle, cx);
                    }
                    self.note(format!(
                        "{}: display lost; window closed, live show continues",
                        role.label()
                    ));
                }
                (Status::Lost, true) => {
                    self.note(format!("{}: display is back; reopening", role.label()));
                    self.output_mut(role).status = Status::Off;
                    self.open(role, cx);
                }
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

    fn output(&self, role: Role) -> &Output {
        match role {
            Role::Audience => &self.audience,
            Role::Stage => &self.stage,
        }
    }

    fn output_mut(&mut self, role: Role) -> &mut Output {
        match role {
            Role::Audience => &mut self.audience,
            Role::Stage => &mut self.stage,
        }
    }
}

/// One line describing a display.
pub fn describe(display: &DisplayInfo) -> String {
    let size = display.bounds.size;
    let origin = display.bounds.origin;
    format!(
        "{}: {}×{} at {},{}",
        display.name,
        f32::from(size.width).round(),
        f32::from(size.height).round(),
        f32::from(origin.x).round(),
        f32::from(origin.y).round(),
    )
}

/// Reads the displays, main display first, then the others from left to
/// right and top to bottom.
fn read_displays(cx: &App) -> Vec<DisplayInfo> {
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
    list
}

/// Names displays by where they sit, not by a number: the platform's order
/// doesn't match the numbers the operating system shows in its settings.
fn name_displays(list: &mut [DisplayInfo]) {
    let main = list.iter().find(|d| d.primary).map(|d| d.bounds);
    let names: Vec<String> = list
        .iter()
        .map(|display| match main {
            _ if display.primary => "Main display".to_string(),
            Some(main) => {
                let dx = f32::from(display.bounds.center().x) - f32::from(main.center().x);
                let dy = f32::from(display.bounds.center().y) - f32::from(main.center().y);
                let side = if dx.abs() >= dy.abs() {
                    if dx >= 0.0 { "right of" } else { "left of" }
                } else if dy >= 0.0 {
                    "below"
                } else {
                    "above"
                };
                format!("Display {side} main")
            }
            None => "Display".to_string(),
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
    DisplayInfo {
        key,
        id,
        bounds: display.bounds(),
        primary: primary == Some(id),
        name: String::new(),
    }
}

/// Output windows: full screen on their display, no title bar or border,
/// never take focus when opened, and never throttled when not focused (the
/// operator window always has focus, so the default 30 fps limit for
/// inactive windows would apply to every output).
fn output_window_options(role: Role, display: &DisplayInfo) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Fullscreen(display.bounds)),
        display_id: Some(display.id),
        titlebar: Some(TitlebarOptions {
            title: Some(format!("Lucerna Presenter: {} output", role.label()).into()),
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
    role: Role,
    cx: &mut App,
) {
    #[cfg(windows)]
    crate::platform_windows::exclude_from_peek(window);
    #[cfg(windows)]
    crate::platform_windows::keep_on_top(window);
    window.on_window_should_close(cx, move |_, cx| {
        outputs
            .update(cx, |this, cx| this.window_closed_by_user(role, cx))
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
            id: DisplayId::new(id),
            bounds: Bounds::new(point(px(x), px(y)), size(px(w), px(h))),
            primary,
            name: String::new(),
        }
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
