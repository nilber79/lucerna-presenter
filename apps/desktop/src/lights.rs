//! Stage lights over DMX, while that add-on is on: the page in Setup with
//! the lights and their scenes, and the scenes in Present.

use std::{collections::BTreeMap, time::Duration};

use gpui::{Context, Div, ElementId, Entity, Stateful, div, prelude::*, px};
use lucerna_control::dmx::{DmxKind, DmxSender, DmxTo};
use lucerna_core::{
    Color,
    lights::{ALL_OFF, Channel, KINDS, Light, LightScene, Shine, values},
};
use lucerna_storage::settings::LightsSetting;

use crate::{
    arrange::{Arranged, hidden_note, listed_button},
    commands_page::told,
    icons::icon,
    language::{t, tf},
    library_screen::{labeled, page, pick_side},
    metronome::add_on,
    monitors::side_row,
    operator::OperatorWindow,
    present::info,
    scrollbar::Scrolls,
    settings::AppSettings,
    slide_editor::HexTarget,
    theme,
    ui::{Field, choice, detail, heading, icon_button, push_button, switch},
};

/// How long the lights take to go off.
const OFF_FADE: Duration = Duration::from_secs(2);
/// How long a light that is looked for shines.
const FLASH: Duration = Duration::from_millis(1500);

/// What is picked on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Picked {
    Scene(u32),
    Light(u32),
}

/// The lights as they shine now, and the thread that tells them.
pub struct Lights {
    settings: Entity<AppSettings>,
    sender: Option<DmxSender>,
    /// How each light shines, by its id. `None` while another desk has them.
    shines: Option<BTreeMap<u32, Shine>>,
    /// The scene that was last gone to.
    scene: Option<u32>,
    /// A light is being looked for: which one, a number for this time, and
    /// how the lights were before.
    flashing: Option<(u32, Option<BTreeMap<u32, Shine>>)>,
    flashes: u32,
    /// What the sender was told, to notice changes.
    told: Option<(DmxTo, Vec<Light>)>,
}

fn place(setting: &LightsSetting) -> DmxTo {
    DmxTo {
        kind: if setting.art_net {
            DmxKind::ArtNet
        } else {
            DmxKind::Sacn
        },
        address: setting.address.clone(),
    }
}

impl Lights {
    pub fn new(settings: Entity<AppSettings>, cx: &mut Context<Self>) -> Self {
        cx.observe(&settings, |this, _, cx| this.look(cx)).detach();
        Self {
            settings,
            sender: None,
            shines: None,
            scene: None,
            flashing: None,
            flashes: 0,
            told: None,
        }
    }

    fn setting<'a>(&self, cx: &'a gpui::App) -> &'a LightsSetting {
        &self.settings.read(cx).get().lights
    }

    /// The settings may have changed.
    fn look(&mut self, cx: &mut Context<Self>) {
        let setting = self.setting(cx);
        if !setting.on {
            // Dropped, it says goodbye.
            self.sender = None;
            self.shines = None;
            self.scene = None;
            self.flashing = None;
            self.told = None;
            return;
        }
        let now = (place(setting), setting.lights.clone());
        if self.sender.is_some() && self.told.as_ref() != Some(&now) {
            if let Some(sender) = &self.sender {
                sender.send_to(now.0);
            }
            self.send(Duration::ZERO, cx);
        }
    }

    /// The scene the lights are in.
    pub fn scene(&self) -> Option<u32> {
        self.scene
    }

    /// Whether Lucerna sends to the lights now.
    pub fn sends(&self) -> bool {
        self.shines.is_some()
    }

    pub fn problem(&self) -> Option<String> {
        self.sender.as_ref().and_then(DmxSender::problem)
    }

    fn send(&mut self, fade: Duration, cx: &mut Context<Self>) {
        let Some(shines) = &self.shines else { return };
        let setting = self.setting(cx).clone();
        let to = place(&setting);
        let sender = self
            .sender
            .get_or_insert_with(|| DmxSender::start(to.clone()));
        sender.go(values(&setting.lights, shines), fade);
        self.told = Some((to, setting.lights));
        // Whether it got out is known a moment later.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    /// Brings the lights to a scene. Says what is wrong, if anything.
    pub fn go(&mut self, id: u32, cx: &mut Context<Self>) -> Option<String> {
        let setting = self.setting(cx);
        if !setting.on {
            return Some(t("Lighting is turned off in Setup, Add-ons").into());
        }
        let fade = if id == ALL_OFF {
            self.end_flash();
            // They keep their colors, or a light would turn white on its way down.
            let shines = self.shines.get_or_insert_default();
            shines.values_mut().for_each(|shine| shine.level = 0);
            OFF_FADE
        } else {
            let Some(scene) = setting.scenes.iter().find(|s| s.id == id) else {
                return Some(t("That light scene was deleted").into());
            };
            let fade = Duration::from_millis(scene.fade_ms.into());
            let shines = scene.lights.clone();
            self.end_flash();
            self.shines.get_or_insert_default().extend(shines);
            fade
        };
        self.scene = Some(id);
        self.send(fade, cx);
        None
    }

    /// Leaves the lights to another desk.
    pub fn release(&mut self, cx: &mut Context<Self>) {
        if let Some(sender) = &self.sender {
            sender.release();
        }
        self.flashing = None;
        self.shines = None;
        self.scene = None;
        cx.notify();
    }

    /// The lights count again as they were before one was looked for.
    fn end_flash(&mut self) {
        if let Some((_, before)) = self.flashing.take() {
            self.shines = before;
        }
    }

    /// Turns one light up for a moment, to see which it is.
    fn flash(&mut self, id: u32, cx: &mut Context<Self>) {
        self.end_flash();
        self.flashes += 1;
        let this_time = self.flashes;
        self.flashing = Some((this_time, self.shines.clone()));
        self.shines.get_or_insert_default().insert(id, Shine::FULL);
        self.send(Duration::ZERO, cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLASH).await;
            let _ = this.update(cx, |this, cx| {
                // A scene or another light may have come in between.
                let Some((_, before)) = this.flashing.take_if(|(time, _)| *time == this_time)
                else {
                    return;
                };
                let was_dark = before.is_none();
                this.shines = Some(before.unwrap_or_default());
                this.send(Duration::ZERO, cx);
                if was_dark {
                    this.release(cx);
                }
            });
        })
        .detach();
    }
}

/// A channel in words.
fn channel_name(channel: Channel) -> &'static str {
    match channel {
        Channel::Brightness => t("Brightness"),
        Channel::Red => t("Red"),
        Channel::Green => t("Green"),
        Channel::Blue => t("Blue"),
        Channel::White => t("White"),
        Channel::Fixed(_) => t("Always the same"),
    }
}

/// A kind of light in words.
fn kind_name(channels: &[Channel]) -> String {
    let names = [
        t("Dimmer"),
        t("Red, green, blue"),
        t("Red, green, blue, white"),
        t("Brightness, red, green, blue"),
        t("Brightness, red, green, blue, white"),
        t("Red, green, blue, brightness"),
    ];
    KINDS
        .iter()
        .position(|k| *k == channels)
        .map_or_else(|| t("Your own").to_string(), |i| names[i].to_string())
}

/// The first channel after the last light of a universe.
fn free(lights: &[Light], universe: u16) -> u16 {
    let last = lights.iter().filter(|l| l.universe == universe);
    last.map(|l| l.last() + 1).max().unwrap_or(1).min(512)
}

/// A color the way the color picker has it.
fn color([r, g, b]: [u8; 3]) -> Color {
    Color { r, g, b, a: 255 }
}

impl OperatorWindow {
    fn change_lights(&mut self, change: impl FnOnce(&mut LightsSetting), cx: &mut Context<Self>) {
        self.settings
            .update(cx, |s, cx| s.update(|s| change(&mut s.lights), cx));
        cx.notify();
    }

    fn change_light(&mut self, id: u32, change: impl FnOnce(&mut Light), cx: &mut Context<Self>) {
        self.change_lights(
            |s| {
                if let Some(light) = s.lights.iter_mut().find(|l| l.id == id) {
                    change(light);
                }
            },
            cx,
        );
    }

    fn change_scene(
        &mut self,
        id: u32,
        change: impl FnOnce(&mut LightScene),
        cx: &mut Context<Self>,
    ) {
        self.change_lights(
            |s| {
                if let Some(scene) = s.scenes.iter_mut().find(|l| l.id == id) {
                    change(scene);
                }
            },
            cx,
        );
    }

    /// A color was picked for a light in a scene.
    pub(crate) fn light_color(
        &mut self,
        (scene, light): (u32, u32),
        picked: Option<Color>,
        cx: &mut Context<Self>,
    ) {
        let Some(c) = picked else { return };
        self.change_scene(
            scene,
            |s| {
                if let Some(shine) = s.lights.get_mut(&light) {
                    shine.color = [c.r, c.g, c.b];
                }
            },
            cx,
        );
    }

    pub(crate) fn light_named(&mut self, field: &Field, name: String, cx: &mut Context<Self>) {
        match field {
            Field::LightsAddress => self.change_lights(|s| s.address = name.trim().into(), cx),
            _ if name.trim().is_empty() => {}
            Field::LightName(id) => self.change_light(*id, |l| l.name = name, cx),
            Field::LightSceneName(id) => self.change_scene(*id, |s| s.name = name, cx),
            _ => {}
        }
    }

    fn add_light(&mut self, like: Option<&Light>, cx: &mut Context<Self>) -> u32 {
        let id = self.settings.update(cx, |s, _| s.fresh_id());
        let lights = &self.settings.read(cx).get().lights.lights;
        let like = like.or(lights.last()).cloned();
        let universe = like.as_ref().map_or(1, |l| l.universe);
        let light = Light {
            id,
            name: tf("Light {n}", &[&(lights.len() + 1)]),
            universe,
            first: free(lights, universe),
            channels: like.map_or(KINDS[0].to_vec(), |l| l.channels),
        };
        self.change_lights(|s| s.lights.push(light), cx);
        self.ui.picked_light = Some(Picked::Light(id));
        id
    }

    fn name_new_light(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let id = self.add_light(None, cx);
        let name = self.settings.read(cx).get().lights.lights.last();
        let name = name.map(|l| l.name.clone()).unwrap_or_default();
        self.edit_field(Field::LightName(id), &name, window, cx);
    }

    fn add_scene(&mut self, like: Option<LightScene>, cx: &mut Context<Self>) -> u32 {
        let id = self.settings.update(cx, |s, _| s.fresh_id());
        let setting = &self.settings.read(cx).get().lights;
        let scene = like.unwrap_or_else(|| LightScene {
            name: t("New scene").into(),
            fade_ms: 2000,
            lights: setting.lights.iter().map(|l| (l.id, Shine::FULL)).collect(),
            ..LightScene::default()
        });
        self.change_lights(|s| s.scenes.push(LightScene { id, ..scene }), cx);
        self.ui.picked_light = Some(Picked::Scene(id));
        id
    }

    /// The page of the lights in Setup.
    pub(crate) fn lights_section(&self, cx: &mut Context<Self>) -> Div {
        let setting = self.settings.read(cx).get().lights.clone();
        let there = |picked: &Picked| match picked {
            Picked::Scene(id) => setting.scenes.iter().any(|s| s.id == *id),
            Picked::Light(id) => setting.lights.iter().any(|l| l.id == *id),
        };
        let first = || {
            let scene = setting.scenes.first().map(|s| Picked::Scene(s.id));
            scene.or(setting.lights.first().map(|l| Picked::Light(l.id)))
        };
        let picked = self.ui.picked_light.filter(there).or_else(first);
        let row = |of: Picked, name: &str, hidden: bool, cx: &mut Context<Self>| {
            let on = picked == Some(of);
            let (key, picture) = match of {
                Picked::Scene(id) => (format!("light-scene-{id}"), "palette"),
                Picked::Light(id) => (format!("light-{id}"), "lightbulb"),
            };
            div().child(
                div()
                    .id(ElementId::Name(key.into()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .when(hidden, |d| d.text_color(theme::mist()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.picked_light = Some(of);
                        cx.notify();
                    }))
                    .child(icon(picture, 16.0, theme::mist()))
                    .child(div().flex_1().min_w_0().truncate().child(name.to_string()))
                    .children(hidden.then(|| icon("eye-off", 14.0, theme::mist()))),
            )
        };
        let add_scene = icon_button("light-scene-new", "plus", t("New scene"), false, true)
            .on_click(cx.listener(|this, _, window, cx| {
                let id = this.add_scene(None, cx);
                this.edit_field(Field::LightSceneName(id), t("New scene"), window, cx);
            }));
        let mut list = div()
            .id("light-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .px_4()
            .scrolls("light-list");
        let headed = |name: &'static str, add: Stateful<Div>| {
            div()
                .pt_2()
                .flex()
                .items_center()
                .child(heading(name))
                .child(div().flex_1())
                .child(add)
        };
        if !setting.lights.is_empty() {
            list = list.child(headed(t("Scenes"), add_scene));
            for (at, scene) in setting.scenes.iter().enumerate() {
                let row = row(Picked::Scene(scene.id), &scene.name, scene.hidden, cx);
                list = list.child(self.arranged(Arranged::Scenes, at, &scene.name, row, cx));
            }
            let add = icon_button("light-new", "plus", t("New light"), false, true);
            list = list.child(headed(
                t("Lights"),
                add.on_click(cx.listener(|this, _, window, cx| this.name_new_light(window, cx))),
            ));
        }
        for (at, light) in setting.lights.iter().enumerate() {
            let row = row(Picked::Light(light.id), &light.name, false, cx);
            list = list.child(self.arranged(Arranged::Lights, at, &light.name, row, cx));
        }
        let scene = |id| setting.scenes.iter().find(|s| s.id == id);
        let light = |id| setting.lights.iter().find(|l| l.id == id);
        let side = pick_side("lights-from")
            .child(
                page(
                    t("Lights"),
                    t(
                        "Name your lights and say which channels they listen to. Then make \
                         scenes: how bright each light is, and its color. Go to a scene from \
                         Actions in Present, or put it in an action, on a slide or on the \
                         calendar.",
                    ),
                )
                .px_4(),
            )
            .child(list);
        let editor = match picked {
            Some(Picked::Scene(id)) => scene(id).map(|s| self.scene_editor(s, &setting, cx)),
            Some(Picked::Light(id)) => light(id).map(|l| self.light_editor(l, &setting, cx)),
            None => None,
        };
        let nothing = |cx: &mut Context<Self>| {
            div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(detail(t("No lights yet.")))
                .child(
                    push_button("light-first", Some("plus"), t("New light"), true).on_click(
                        cx.listener(|this, _, window, cx| this.name_new_light(window, cx)),
                    ),
                )
                .into_any_element()
        };
        let editor = match editor {
            Some(editor) => editor.into_any_element(),
            None => nothing(cx),
        };
        div().size_full().flex().child(side).child(editor)
    }

    fn scene_editor(
        &self,
        scene: &LightScene,
        setting: &LightsSetting,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = scene.id;
        let hidden = scene.hidden;
        let copy = LightScene {
            name: tf("{} copy", &[&scene.name]),
            ..scene.clone()
        };
        let lights = self.lights.read(cx);
        let (on, sends) = (lights.scene() == Some(id), lights.sends());
        let head = head(self.field(Field::LightSceneName(id), &scene.name, t("Name"), cx))
            .children(on.then(|| detail(t("On now")).text_color(theme::warm_gold())))
            .children(sends.then(|| self.let_go(cx)))
            .child(
                push_button("light-scene-go", Some("play"), t("Go"), true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.finish_typing(cx);
                        this.lights.update(cx, |l, cx| {
                            l.go(id, cx);
                        });
                    },
                )),
            )
            .child(
                icon_button("light-scene-copy", "copy", t("Make a copy"), false, true).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.add_scene(Some(copy.clone()), cx);
                    }),
                ),
            )
            .child(listed_button("light-scene-listed", hidden).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.change_scene(id, |s| s.hidden = !hidden, cx)
                }),
            ))
            .child(self.delete_button(
                "light-scene-delete",
                t("Delete this scene"),
                cx,
                move |this, cx| {
                    this.change_lights(|s| s.scenes.retain(|s| s.id != id), cx);
                    this.ui.picked_light = None;
                },
            ));
        let seconds = scene.fade_ms as f32 / 1000.0;
        let fade = self.stepper(
            format!("light-fade-{id}"),
            (seconds, 0.5),
            tf("{seconds} s", &[&seconds]),
            cx,
            move |this, value, cx| {
                let ms = (value.clamp(0.0, 60.0) * 1000.0).round() as u32;
                this.change_scene(id, |s| s.fade_ms = ms, cx)
            },
        );
        let mut lights = div().flex().flex_col().gap_1();
        for light in &setting.lights {
            let of = light.id;
            let shine = scene.lights.get(&of).copied();
            let on = shine.is_some();
            let mut row = div().flex().items_center().gap_3().min_h(px(38.0)).child(
                switch(format!("light-in-{of}"), light.name.clone(), on)
                    .w(px(240.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_scene(
                            id,
                            |s| {
                                if on {
                                    s.lights.remove(&of);
                                } else {
                                    s.lights.insert(of, Shine::FULL);
                                }
                            },
                            cx,
                        )
                    })),
            );
            row = match shine {
                None => row.child(detail(t("Stays as it is"))),
                Some(shine) => row
                    .child(self.stepper(
                        format!("light-level-{id}-{of}"),
                        (shine.level.into(), 5.0),
                        format!("{}%", shine.level),
                        cx,
                        move |this, value, cx| {
                            let level = value.clamp(0.0, 100.0).round() as u8;
                            this.change_scene(
                                id,
                                |s| {
                                    if let Some(shine) = s.lights.get_mut(&of) {
                                        shine.level = level;
                                    }
                                },
                                cx,
                            )
                        },
                    ))
                    .children(light.has_color().then(|| {
                        self.color_button(
                            format!("light-color-{of}"),
                            HexTarget::Light(id, of),
                            Some(color(shine.color)),
                            cx,
                        )
                    })),
            };
            lights = lights.child(row);
        }
        let problem = self.lights.read(cx).problem();
        editor("light-scene-page").child(head).children(problem.map(alert)).child(labeled(
            t("Fades in"),
            told(
                fade,
                "light-fade-info",
                t("How long the lights take to get from where they are to this scene."),
            ),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(heading(t("Lights in this scene")))
                .child(info(
                    "lights-in-scene",
                    t(
                        "A light that is turned off here isn\u{2019}t changed by this scene: it \
                         stays as it was. Nothing on the stage changes while you edit; click Go \
                         to see it.",
                    ),
                )),
        )
        .child(lights)
    }

    fn light_editor(
        &self,
        light: &Light,
        setting: &LightsSetting,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = light.id;
        let like = light.clone();
        let head = head(self.field(Field::LightName(id), &light.name, t("Name"), cx))
            .child(
                push_button("light-flash", Some("zap"), t("Flash it"), true).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.finish_typing(cx);
                        this.lights.update(cx, |l, cx| l.flash(id, cx));
                    },
                )),
            )
            .child(
                icon_button(
                    "light-copy",
                    "copy",
                    t("Add another one like this, on the next free channels"),
                    false,
                    true,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.add_light(Some(&like), cx);
                })),
            )
            .child(self.delete_button(
                "light-delete",
                t("Delete this light"),
                cx,
                move |this, cx| {
                    this.change_lights(
                        |s| {
                            s.lights.retain(|l| l.id != id);
                            for scene in &mut s.scenes {
                                scene.lights.remove(&id);
                            }
                        },
                        cx,
                    );
                    this.ui.picked_light = None;
                },
            ));
        let universe = self.stepper(
            format!("light-universe-{id}"),
            (light.universe.into(), 1.0),
            light.universe.to_string(),
            cx,
            move |this, value, cx| {
                let art_net = this.settings.read(cx).get().lights.art_net;
                let (low, high) = if art_net {
                    (0.0, 32_767.0)
                } else {
                    (1.0, 63_999.0)
                };
                let to = value.clamp(low, high) as u16;
                this.change_light(id, |l| l.universe = to, cx)
            },
        );
        let first = self.stepper(
            format!("light-first-{id}"),
            (light.first.into(), 1.0),
            light.first.to_string(),
            cx,
            move |this, value, cx| {
                let to = value.clamp(1.0, 512.0) as u16;
                this.change_light(id, |l| l.first = to, cx)
            },
        );
        let kinds = KINDS
            .iter()
            .map(|kind| {
                choice(kind_name(kind), move |this: &mut Self, _, cx| {
                    this.change_light(id, |l| l.channels = kind.to_vec(), cx)
                })
            })
            .collect();
        let kind = self.dropdown("light-kind", kind_name(&light.channels), 280.0, kinds, cx);
        let shared = setting
            .lights
            .iter()
            .find(|l| l.id != id && l.overlaps(light))
            .map(|l| alert(tf("{} uses some of these channels too.", &[&l.name])));
        let past = (light.last() > 512).then(|| {
            alert(t("A universe ends at channel 512. Pick a lower first channel.").into())
        });
        let mut channels = div().flex().flex_col().gap_1();
        for (at, channel) in light.channels.iter().copied().enumerate() {
            let options = [
                Channel::Brightness,
                Channel::Red,
                Channel::Green,
                Channel::Blue,
                Channel::White,
                Channel::Fixed(0),
            ];
            let options = options
                .into_iter()
                .map(|to| {
                    choice(channel_name(to), move |this: &mut Self, _, cx| {
                        this.change_light(id, |l| l.channels[at] = to, cx)
                    })
                })
                .collect();
            let mut row = div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .w(px(36.0))
                        .text_size(px(13.0))
                        .text_color(theme::mist())
                        .child((usize::from(light.first) + at).to_string()),
                )
                .child(self.dropdown(
                    format!("light-channel-{at}"),
                    channel_name(channel),
                    200.0,
                    options,
                    cx,
                ));
            if let Channel::Fixed(value) = channel {
                row = row.child(self.stepper(
                    format!("light-fixed-{id}-{at}"),
                    (value.into(), 5.0),
                    value.to_string(),
                    cx,
                    move |this, value, cx| {
                        let to = Channel::Fixed(value.clamp(0.0, 255.0).round() as u8);
                        this.change_light(id, |l| l.channels[at] = to, cx)
                    },
                ));
            }
            if light.channels.len() > 1 {
                row = row.child(
                    icon_button(
                        format!("light-channel-remove-{at}"),
                        "x",
                        t("Take this channel out"),
                        false,
                        true,
                    )
                    .size(px(28.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_light(
                            id,
                            |l| {
                                l.channels.remove(at);
                            },
                            cx,
                        )
                    })),
                );
            }
            channels = channels.child(row);
        }
        let add = push_button("light-channel-add", Some("plus"), t("Add a channel"), false)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change_light(id, |l| l.channels.push(Channel::Fixed(0)), cx)
            }));
        editor("light-page")
            .child(head)
            .children(self.lights.read(cx).problem().map(alert))
            .child(labeled(
                t("Kind"),
                told(
                    kind,
                    "light-kind-info",
                    t(
                        "Which channels the light has, in order. The light\u{2019}s manual lists \
                         them for each of its modes. If none fits, change the channels below.",
                    ),
                ),
            ))
            .child(labeled(
                t("Universe"),
                told(
                    universe,
                    "light-universe-info",
                    t(
                        "The number your network node or lighting program gives this group of 512 \
                         channels. sACN counts from 1, Art-Net from 0.",
                    ),
                ),
            ))
            .child(labeled(
                t("First channel"),
                told(
                    first,
                    "light-first-info",
                    t("The address set on the light itself, from 1 to 512."),
                ),
            ))
            .children(shared)
            .children(past)
            .child(heading(t("Channels")))
            .child(channels)
            .child(div().flex().child(add))
    }

    /// Leaves the lights to another desk.
    fn let_go(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        push_button("lights-release", None, t("Let go"), false)
            .tooltip(|_, cx| {
                crate::present::tooltip_view(
                    t("Stop sending, so a lighting desk has the lights again").into(),
                    cx,
                )
            })
            .on_click(cx.listener(|this, _, _, cx| this.lights.update(cx, |l, cx| l.release(cx))))
    }

    /// The scenes under the actions in Present.
    pub(crate) fn scene_rows(&self, cx: &mut Context<Self>) -> Option<Div> {
        let setting = self.settings.read(cx).get().lights.clone();
        if !setting.on || setting.scenes.is_empty() {
            return None;
        }
        let lights = self.lights.read(cx);
        let (now, sends, problem) = (lights.scene(), lights.sends(), lights.problem());
        let go = |id: u32, cx: &mut Context<Self>| {
            icon_button(
                format!("light-go-{id}"),
                "play",
                t("Bring the lights to this scene"),
                false,
                true,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.lights.update(cx, |l, cx| {
                    l.go(id, cx);
                })
            }))
        };
        let mut list = div()
            .pt_3()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading(t("Lights")))
                    .child(div().flex_1())
                    .children(sends.then(|| self.let_go(cx).h(px(28.0)))),
            )
            .children(problem.map(alert));
        let state = |id| if now == Some(id) { t("On now") } else { "" };
        for (at, scene) in setting.scenes.iter().enumerate().filter(|(_, s)| !s.hidden) {
            let on = now == Some(scene.id);
            let row = side_row(scene.name.clone(), state(scene.id).into(), on, false)
                .child(go(scene.id, cx));
            list = list.child(self.arranged(Arranged::Scenes, at, &scene.name, row, cx));
        }
        let off = side_row(
            t("All lights off").into(),
            state(ALL_OFF).into(),
            now == Some(ALL_OFF),
            false,
        );
        let hidden = setting.scenes.iter().filter(|s| s.hidden).count();
        Some(
            list.child(off.pl(px(18.0)).child(go(ALL_OFF, cx)))
                .children(hidden_note(hidden)),
        )
    }

    /// The card of the lights in the add-ons.
    pub(crate) fn lights_card(&self, cx: &mut Context<Self>) -> Div {
        let setting = self.settings.read(cx).get().lights.clone();
        let on = setting.on;
        let turn = switch("add-on-lights", if on { t("On") } else { t("Off") }, on).on_click(
            cx.listener(move |this, _, _, cx| {
                if this.may_set_up(cx) {
                    this.change_lights(|s| s.on = !on, cx);
                }
            }),
        );
        let card = add_on(
            "lightbulb",
            t("Lighting (DMX)"),
            t(
                "Sends scenes to stage lights over the network. It adds Lights to Setup, and your \
                 scenes to Actions in Present.",
            ),
            turn,
        );
        if !on {
            return card;
        }
        let kinds = [("sACN (E1.31)", false), ("Art-Net", true)];
        let choices = kinds
            .into_iter()
            .map(|(name, art_net)| {
                choice(name, move |this: &mut Self, _, cx| {
                    this.change_lights(|s| s.art_net = art_net, cx)
                })
            })
            .collect();
        let kind = self.dropdown(
            "lights-kind",
            kinds[usize::from(setting.art_net)].0,
            180.0,
            choices,
            cx,
        );
        card.child(labeled(
            t("Sends as"),
            told(
                kind,
                "lights-kind-info",
                t(
                    "What your node, the box that the lights\u{2019} DMX cable is plugged into, \
                     understands. Many know both. Lighting programs such as QLC+ do too.",
                ),
            ),
        ))
        .child(labeled(
            t("To"),
            told(
                self.boxed_field(
                    Field::LightsAddress,
                    &setting.address,
                    t("Everyone on the network"),
                    cx,
                ),
                "lights-to",
                t(
                    "The IP address of the node. Left empty, it goes to every one on your network; \
                     some nodes and Wi-Fi do better with an address.",
                ),
            ),
        ))
        .child(
            div().flex().child(
                push_button(
                    "lights-open",
                    Some("lightbulb"),
                    t("Set up the lights"),
                    false,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.go_to(crate::library_screen::Section::Lights, cx)
                })),
            ),
        )
    }
}

pub(crate) fn alert(problem: String) -> Div {
    detail(problem).text_color(theme::alert())
}

/// The middle of the page.
pub(crate) fn editor(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h_full()
        .p_5()
        .flex()
        .flex_col()
        .gap_3()
        .scrolls(id)
}

/// Its first line: the name, and then what can be done.
pub(crate) fn head(name: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(crate::ui::big_name().flex_1().child(name))
}
