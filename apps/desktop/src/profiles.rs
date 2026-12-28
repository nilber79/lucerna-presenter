//! Profiles: who uses Lucerna on this computer and what each may change.
//! Running the show is open to everyone. The page in Setup makes profiles;
//! the button in the top bar changes between them. A PIN on full access
//! keeps volunteers from changing things by accident. It is no protection
//! against someone who edits Lucerna's files.

use crate::language::{t, tf, tr};
use gpui::{
    Context, Div, ElementId, FontWeight, SharedString, Stateful, Window, div, prelude::*, px,
};
use lucerna_storage::settings::{ProfileSetting, Right};
use sha2::{Digest, Sha256};

use crate::{
    document::Bench,
    icons::icon,
    library_lists::{listing, new_id},
    library_screen::{Section, page, pick_side},
    operator::{OperatorWindow, Screen},
    present::tooltip_view,
    theme,
    ui::{Field, Popover, detail, float, heading, icon_button, menu_row, push_button, switch},
};

/// The fewest characters of a PIN.
const PIN_LENGTH: usize = 4;

/// What full access is called.
pub(crate) const FULL: &str = tr!("Full access");

/// What a right allows, in words.
fn about(right: Right) -> (&'static str, &'static str) {
    match right {
        Right::Slides => (
            t("Change slides and the library"),
            t("The run of show, songs, presentations, templates and media: Prepare and Library."),
        ),
        Right::Sound => (t("Change the sound"), t("The mixer and the Sound screen.")),
        Right::SwitchOutputs => (
            t("Turn outputs on and off"),
            t("Also pick another layout for an output, from Present."),
        ),
        Right::Outputs => (
            t("Set up outputs"),
            t("Displays, layouts, looks, TVs and phones: the Outputs screen."),
        ),
        Right::Setup => (
            t("Set up Lucerna"),
            t(
                "Timers, messages, actions, sound buttons, shortcuts, files and updates: the Setup screen.",
            ),
        ),
    }
}

/// `pin` as it is kept: not to be read back.
fn kept_pin(pin: &str) -> String {
    let sum = Sha256::digest(format!("lucerna-profile:{pin}"));
    sum.iter().map(|b| format!("{b:02x}")).collect()
}

impl OperatorWindow {
    pub(crate) fn may(&self, right: Right, cx: &gpui::App) -> bool {
        self.settings.read(cx).get().may(right)
    }

    /// Whether the profile in use has full access.
    pub(crate) fn full_access(&self, cx: &gpui::App) -> bool {
        self.settings.read(cx).get().current_profile().is_none()
    }

    /// Whether the profile in use may open `screen`.
    pub(crate) fn may_open(&self, screen: Screen, cx: &gpui::App) -> bool {
        let right = match screen {
            Screen::Present => return true,
            // A layout is designed where slides are.
            Screen::Prepare if self.benching => match self.bench.read(cx).bench() {
                Some(Bench::Layout(_)) => Right::Outputs,
                _ => Right::Slides,
            },
            Screen::Prepare | Screen::Library => Right::Slides,
            Screen::Setup => Right::Setup,
            Screen::Sound => Right::Sound,
            Screen::Outputs => Right::Outputs,
        };
        self.may(right, cx)
    }

    /// Goes to Present from a screen that isn't for the profile in use,
    /// however it was opened.
    pub(crate) fn keep_to_rights(&mut self, cx: &mut Context<Self>) {
        let hidden = self.ui.section == Section::Profiles
            && self.screen == Screen::Setup
            && !self.full_access(cx);
        if hidden {
            self.ui.section = Section::Timers;
        }
        if self.may_open(self.screen, cx) {
            return;
        }
        let said = tf(
            "This profile can\u{2019}t open {}.",
            &[&self.screen.label()],
        );
        self.leave_bench(cx);
        self.screen = Screen::Present;
        self.document.update(cx, |d, cx| d.tell(said, cx));
    }

    /// Whether `popover` is for the profile in use. Says so if not.
    pub(crate) fn may_pop(&mut self, popover: &Popover, cx: &mut Context<Self>) -> bool {
        let (right, said) = match popover {
            Popover::Mixer => (
                Right::Sound,
                t("This profile can\u{2019}t change the sound."),
            ),
            Popover::AddRow
            | Popover::Import
            | Popover::FindSong(_)
            | Popover::FindMedia
            | Popover::Export
            | Popover::Planning => (
                Right::Slides,
                t("This profile can\u{2019}t change the run of show."),
            ),
            _ => return true,
        };
        let may = self.may(right, cx);
        if !may {
            self.document.update(cx, |d, cx| d.tell(said.into(), cx));
        }
        may
    }

    /// Whether the profile in use may change the sound buttons. Says so if
    /// not.
    pub(crate) fn may_set_up(&mut self, cx: &mut Context<Self>) -> bool {
        let may = self.may(Right::Setup, cx);
        if !may {
            let said = t("This profile can\u{2019}t set up Lucerna.");
            self.document.update(cx, |d, cx| d.tell(said.into(), cx));
        }
        may
    }

    /// The button in the top bar with the profile in use, once there are
    /// any.
    pub(crate) fn profile_button(
        &self,
        named: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let settings = self.settings.read(cx).get();
        if settings.profiles.is_empty() {
            return None;
        }
        let name = settings
            .current_profile()
            .map_or(t(FULL).to_string(), |p| p.name.clone());
        let tip = tf("Profile: {name}. Click to change to another.", &[&name]);
        let open = self.ui.popover == Some(Popover::Profiles);
        Some(
            div()
                .id("profile")
                .h(px(32.0))
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .px_2()
                .rounded_md()
                .cursor_pointer()
                .when(open, |d| d.bg(theme::selected()))
                .hover(|s| s.bg(theme::line()))
                .tooltip(move |_, cx| tooltip_view(tip.clone(), cx))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ui.profile_asked = false;
                    this.ui.profile_wrong = false;
                    this.toggle_popover(Popover::Profiles, cx);
                }))
                .child(icon("user-round", 18.0, theme::mist()))
                .children(named.then(|| {
                    div()
                        .max_w(px(110.0))
                        .truncate()
                        .text_size(px(12.0))
                        .child(name)
                })),
        )
    }

    /// The profiles to change to.
    pub(crate) fn profiles_popover(&self, cx: &mut Context<Self>) -> Div {
        let settings = self.settings.read(cx).get();
        let now = settings.current_profile().map_or(0, |p| p.id);
        let locked = !settings.full_access_pin.is_empty() && now != 0;
        let all = std::iter::once((0, t(FULL).to_string()))
            .chain(settings.profiles.iter().map(|p| (p.id, p.name.clone())))
            .collect::<Vec<_>>();
        let mut list = float()
            .top(px(crate::shell::BAR_HEIGHT + 4.0))
            .right(px(12.0))
            .w(px(280.0))
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .child(heading(t("Profile")).px_3().pb_1());
        for (id, name) in all {
            let on = id == now;
            let asks = id == 0 && locked;
            list = list.child(
                menu_row(
                    format!("profile-{id}"),
                    if on { "check" } else { "user-round" },
                    name,
                )
                .when(on, |d| d.bg(theme::selected()))
                .children(asks.then(|| icon("lock", 14.0, theme::mist())))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if asks {
                        this.ui.profile_asked = true;
                        this.ui.profile_wrong = false;
                        this.edit_field(Field::ProfilePin, "", window, cx);
                    } else {
                        this.use_profile(id, cx);
                    }
                })),
            );
            if asks && self.ui.profile_asked {
                list = list
                    .child(div().px_3().py_1().flex().child(self.boxed_field(
                        Field::ProfilePin,
                        "",
                        t("PIN, then Enter"),
                        cx,
                    )))
                    .children(self.ui.profile_wrong.then(|| {
                        detail(t("That isn\u{2019}t the PIN."))
                            .px_3()
                            .text_color(theme::alert())
                    }));
            }
        }
        list
    }

    /// Changes to the profile with this id; 0 is full access.
    fn use_profile(&mut self, id: u32, cx: &mut Context<Self>) {
        // What is being typed still belongs to the one before.
        self.finish_typing(cx);
        self.settings
            .update(cx, |s, cx| s.update(|s| s.profile = id, cx));
        if !self.may_open(self.screen, cx) {
            self.leave_bench(cx);
            self.screen = Screen::Present;
        }
        self.ui.popover = None;
        self.ui.profile_asked = false;
        cx.notify();
    }

    /// The PIN typed to get full access.
    pub(crate) fn profile_pin_typed(&mut self, typed: &str, cx: &mut Context<Self>) {
        if typed.is_empty() || self.ui.popover != Some(Popover::Profiles) {
            return;
        }
        if kept_pin(typed) == self.settings.read(cx).get().full_access_pin {
            self.use_profile(0, cx);
        } else {
            self.ui.profile_wrong = true;
        }
    }

    /// A new PIN for full access.
    pub(crate) fn full_access_pin_typed(&mut self, typed: &str, cx: &mut Context<Self>) {
        if typed.is_empty() || !self.full_access(cx) {
            return;
        }
        let said = if typed.chars().count() < PIN_LENGTH {
            tf(
                "A PIN needs at least {PIN_LENGTH} characters.",
                &[&PIN_LENGTH],
            )
        } else {
            let pin = kept_pin(typed);
            self.settings
                .update(cx, |s, cx| s.update(|s| s.full_access_pin = pin, cx));
            t("The PIN is set.").to_string()
        };
        self.ui.pin_note = Some(said);
    }

    pub(crate) fn change_profile(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut ProfileSetting),
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if let Some(p) = s.profiles.iter_mut().find(|p| p.id == id) {
                        change(p);
                    }
                },
                cx,
            )
        });
    }

    fn new_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profiles = &self.settings.read(cx).get().profiles;
        let id = new_id(profiles.iter().map(|p| p.id));
        let name =
            crate::design_pages::free(t("Volunteer"), |n| profiles.iter().any(|p| p.name == n));
        let profile = ProfileSetting {
            id,
            name: name.clone(),
            rights: vec![Right::SwitchOutputs],
        };
        self.settings
            .update(cx, |s, cx| s.update(|s| s.profiles.push(profile), cx));
        self.ui.picked_id = Some(id);
        self.edit_field(Field::ProfileName(id), &name, window, cx);
    }

    /// The page in Setup.
    pub(crate) fn profiles_section(&self, cx: &mut Context<Self>) -> Div {
        let profiles = self.settings.read(cx).get().profiles.clone();
        let picked = self
            .ui
            .picked_id
            .and_then(|id| profiles.iter().find(|p| p.id == id));
        let row = |id: u32, name: &str, on: bool| {
            div()
                .id(ElementId::Name(format!("profile-row-{id}").into()))
                .mx_4()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .when(on, |d| d.bg(theme::selected()))
                .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                .child(icon(
                    if id == 0 { "lock-open" } else { "user-round" },
                    16.0,
                    theme::mist(),
                ))
                .child(div().flex_1().min_w_0().truncate().child(name.to_string()))
        };
        let mut list =
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(row(0, t(FULL), picked.is_none()).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.ui.picked_id = None;
                        cx.notify();
                    },
                )));
        for p in &profiles {
            let id = p.id;
            let on = picked.is_some_and(|picked| picked.id == id);
            list = list.child(
                row(id, &p.name, on).on_click(cx.listener(move |this, _, _, cx| {
                    this.ui.picked_id = Some(id);
                    cx.notify();
                })),
            );
        }
        let side = pick_side("profiles")
            .child(
                page(
                    t("Profiles"),
                    t("Limit what each volunteer can change on this computer. Everyone can run the \
                     show in Present: slides, timers, messages, actions and scripture. Once there \
                     is a profile, a button at the top right changes between them. The one in use \
                     stays when Lucerna starts again."),
                )
                .px_4()
                .child(div().flex_1())
                .child(
                    icon_button("profile-new", "plus", t("New profile"), false, true)
                        .on_click(cx.listener(|this, _, window, cx| this.new_profile(window, cx))),
                ),
            )
            .child(list);
        let settings = match picked {
            Some(profile) => self.profile_editor(profile, cx),
            None => self.full_access_editor(!profiles.is_empty(), cx),
        };
        div().size_full().flex().child(side).child(settings)
    }

    fn profile_editor(&self, profile: &ProfileSetting, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = profile.id;
        let head = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.field(Field::ProfileName(id), &profile.name, t("Name"), cx)),
            )
            .child(
                push_button("profile-use", None, t("Use it now"), false)
                    .on_click(cx.listener(move |this, _, _, cx| this.use_profile(id, cx))),
            )
            .child(self.delete_button(
                "profile-delete",
                t("Delete this profile"),
                cx,
                move |this, cx| {
                    this.settings.update(cx, |s, cx| {
                        s.update(|s| s.profiles.retain(|p| p.id != id), cx)
                    });
                    this.ui.picked_id = None;
                },
            ));
        let mut rights = div().flex().flex_col().gap_4().max_w(px(560.0));
        for right in Right::ALL {
            let (name, more) = about(right);
            // Who sets the outputs up can turn them on, too.
            let implied = right == Right::SwitchOutputs && profile.rights.contains(&Right::Outputs);
            let on = implied || profile.rights.contains(&right);
            rights = rights.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        switch(SharedString::from(format!("right-{right:?}")), name, on).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if implied {
                                    return;
                                }
                                this.change_profile(
                                    id,
                                    |p| {
                                        if on {
                                            p.rights.retain(|r| *r != right);
                                        } else {
                                            p.rights.push(right);
                                        }
                                    },
                                    cx,
                                )
                            }),
                        ),
                    )
                    .child(detail(more).pl(px(40.0))),
            );
        }
        listing("profile-editor")
            .child(head)
            .child(heading(t("Besides running the show, this profile can")))
            .child(rights)
    }

    fn full_access_editor(&self, needed: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let has_pin = !self.settings.read(cx).get().full_access_pin.is_empty();
        let shown = if has_pin {
            t("A PIN is set. Click to change it.")
        } else {
            t("No PIN. Click to type one.")
        };
        listing("full-access-editor")
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(FULL)),
            )
            .child(detail(t("Can change everything, these profiles too.")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .max_w(px(420.0))
                    .child(t("PIN"))
                    .child(crate::present::info(
                        "full-access-pin",
                        t(
                            "Asked for when someone changes to full access. It keeps people from \
                         changing things by accident. If you forget it, close Lucerna and delete \
                         the line with \u{201c}full_access_pin\u{201d} from Lucerna\u{2019}s \
                         settings.json file.",
                        ),
                    ))
                    .child(self.boxed_field(Field::FullAccessPin, "", shown, cx))
                    .children(has_pin.then(|| {
                        icon_button("pin-remove", "x", t("Remove the PIN"), false, true).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.ui.pin_note = None;
                                this.settings.update(cx, |s, cx| {
                                    s.update(|s| s.full_access_pin.clear(), cx)
                                });
                            }),
                        )
                    })),
            )
            .children(self.ui.pin_note.clone().map(detail))
            .children((needed && !has_pin).then(|| {
                detail(t("Without a PIN, anyone can change to full access."))
                    .text_color(theme::soft_gold())
            }))
            .children((!needed).then(|| {
                div().flex().child(
                    push_button("profile-first", Some("plus"), t("New profile"), true)
                        .on_click(cx.listener(|this, _, window, cx| this.new_profile(window, cx))),
                )
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::kept_pin;

    #[test]
    fn a_pin_is_kept_unreadable() {
        let kept = kept_pin("test-pin");
        assert_eq!(kept.len(), 64);
        assert!(!kept.contains("test-pin"));
        assert_eq!(kept, kept_pin("test-pin"));
        assert_ne!(kept, kept_pin("test-pin2"));
    }
}
