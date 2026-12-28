//! The weather on slides: variables such as {Temperature} that follow the
//! weather at one place. It comes from Open-Meteo.com, which is free for
//! uses like Lucerna's and needs no key. Nothing is asked until a place is
//! picked, and it gets the place and nothing else.

use crate::language::{t, tr};
use std::time::{Duration, Instant};

use gpui::{App, Context, Div, ElementId, Entity, Window, div, prelude::*, px};
use lucerna_core::{Command, ElementKind, Rect, TextBox};
use lucerna_storage::settings::WeatherSetting;
use serde::Deserialize;

use crate::{
    live::Live,
    operator::OperatorWindow,
    scrollbar::Scrolls,
    settings::AppSettings,
    theme,
    ui::{Field, Popover, detail, float, heading, icon_button, push_button, switch},
};

/// The variables, and what they are.
pub(crate) const NAMES: [(&str, &str); 5] = [
    ("Weather", tr!("The weather now, such as Partly cloudy")),
    ("Temperature", tr!("The temperature outside now")),
    ("Weather high", tr!("The highest temperature today")),
    ("Weather low", tr!("The lowest temperature today")),
    ("Weather place", tr!("The place the weather is for")),
];

/// What a new weather box says.
const WORDS: &str =
    "{Weather place}\n{Temperature} {Weather}\nHigh {Weather high}, low {Weather low}";

/// How often the weather is asked for, and how soon again after no answer.
const EVERY: Duration = Duration::from_secs(15 * 60);
const AGAIN: Duration = Duration::from_secs(60);

/// Weather this old isn't shown anymore.
const OLD: Duration = Duration::from_secs(3 * 60 * 60);

/// A place with weather.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct Place {
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    admin1: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    country_code: String,
}

impl Place {
    /// Its state or region and country.
    fn around(&self) -> String {
        let parts = [&self.admin1, &self.country];
        let parts: Vec<&str> = parts
            .into_iter()
            .map(String::as_str)
            .filter(|p| !p.is_empty())
            .collect();
        parts.join(", ")
    }
}

/// What the weather box shows.
#[derive(Default)]
pub(crate) struct WeatherBox {
    /// The name that was looked for.
    typed: String,
    found: Vec<Place>,
    /// What to tell under the search.
    note: Option<String>,
}

/// Asks `address` with `query` and gives the answer's text.
fn ask(address: &str, query: &[(&str, &str)]) -> Result<String, &'static str> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into();
    let mut request = agent.get(address).header("User-Agent", "Lucerna-Presenter");
    for (key, value) in query {
        request = request.query(key, value);
    }
    let mut answer = request
        .call()
        .map_err(|_| t("No answer. Check the internet connection."))?;
    answer
        .body_mut()
        .read_to_string()
        .map_err(|_| t("The answer broke off. Try again."))
}

/// The places in an answer that fit `rest`, what was typed after a comma:
/// all of them when none do.
fn places(text: &str, rest: &str) -> Option<Vec<Place>> {
    #[derive(Deserialize)]
    struct Answer {
        #[serde(default)]
        results: Vec<Place>,
    }
    let all = serde_json::from_str::<Answer>(text).ok()?.results;
    let rest = rest.trim().to_lowercase();
    let fits = |p: &&Place| {
        [&p.admin1, &p.country, &p.country_code]
            .iter()
            .any(|of| of.to_lowercase().starts_with(&rest))
    };
    let some: Vec<Place> = all.iter().filter(fits).cloned().collect();
    Some(if some.is_empty() { all } else { some })
}

fn find_places(typed: &str) -> Result<Vec<Place>, &'static str> {
    let (name, rest) = typed.split_once(',').unwrap_or((typed, ""));
    let text = ask(
        "https://geocoding-api.open-meteo.com/v1/search",
        &[("name", name.trim()), ("count", "50"), ("language", "en")],
    )?;
    places(&text, rest).ok_or(t("The answer can\u{2019}t be read."))
}

/// The weather as words, by its number from the World Meteorological
/// Organization.
fn named(code: u32) -> &'static str {
    match code {
        0 => t("Clear"),
        1 => t("Mostly clear"),
        2 => t("Partly cloudy"),
        3 => t("Cloudy"),
        45 | 48 => t("Fog"),
        51 | 53 | 55 => t("Drizzle"),
        56 | 57 | 66 | 67 => t("Freezing rain"),
        61 => t("Light rain"),
        63 | 80 | 81 => t("Rain"),
        65 | 82 => t("Heavy rain"),
        71 => t("Light snow"),
        73 | 77 | 85 => t("Snow"),
        75 | 86 => t("Heavy snow"),
        95..=97 | 99 => t("Thunderstorms"),
        _ => "",
    }
}

/// The weather, temperature, high and low in an answer.
fn weather(text: &str) -> Option<[String; 4]> {
    #[derive(Deserialize)]
    struct Now {
        temperature_2m: f32,
        weather_code: u32,
    }
    #[derive(Deserialize)]
    struct Days {
        temperature_2m_max: Vec<f32>,
        temperature_2m_min: Vec<f32>,
    }
    #[derive(Deserialize)]
    struct Answer {
        current: Now,
        daily: Days,
    }
    let answer: Answer = serde_json::from_str(text).ok()?;
    // Never "-0".
    let degrees = |t: f32| format!("{}\u{b0}", t.round() as i32);
    Some([
        named(answer.current.weather_code).to_string(),
        degrees(answer.current.temperature_2m),
        degrees(*answer.daily.temperature_2m_max.first()?),
        degrees(*answer.daily.temperature_2m_min.first()?),
    ])
}

fn ask_weather(at: &WeatherSetting) -> Option<[String; 4]> {
    let text = ask(
        "https://api.open-meteo.com/v1/forecast",
        &[
            ("latitude", &format!("{:.4}", at.latitude)),
            ("longitude", &format!("{:.4}", at.longitude)),
            ("current", "temperature_2m,weather_code"),
            ("daily", "temperature_2m_max,temperature_2m_min"),
            (
                "temperature_unit",
                if at.celsius { "celsius" } else { "fahrenheit" },
            ),
            ("timezone", "auto"),
            ("forecast_days", "1"),
        ],
    );
    weather(&text.ok()?)
}

/// Gives the variables their values.
fn show(live: &Entity<Live>, values: &[String; 5], cx: &mut App) {
    let now = &live.read(cx).snapshot().variables;
    let changed: Vec<Command> = NAMES
        .iter()
        .zip(values)
        .filter(|((name, _), value)| now.get(*name) != Some(value))
        .map(|((name, _), value)| Command::SetVariable(name.to_string(), value.clone()))
        .collect();
    if !changed.is_empty() {
        live.update(cx, |l, cx| {
            for command in changed {
                l.apply(command, cx);
            }
        });
    }
}

/// Keeps the variables with the weather.
pub(crate) fn follow(live: &Entity<Live>, settings: &Entity<AppSettings>, cx: &mut App) {
    let (live, settings) = (live.downgrade(), settings.downgrade());
    cx.spawn(async move |cx| {
        // The place it was asked for, and when to ask again.
        let mut last: Option<(WeatherSetting, Instant)> = None;
        let mut got: Option<Instant> = None;
        loop {
            let place = cx.update(|cx| Some(settings.upgrade()?.read(cx).get().weather.clone()));
            let Some(place) = place else { break };
            let other = last.as_ref().is_none_or(|(of, _)| *of != place);
            let due = last.as_ref().is_none_or(|(_, at)| Instant::now() >= *at);
            if other || due {
                let asked = place.clone();
                let found = if place.place.is_empty() {
                    None
                } else {
                    cx.background_executor()
                        .spawn(async move { ask_weather(&asked) })
                        .await
                };
                let next = if found.is_some() || place.place.is_empty() {
                    EVERY
                } else {
                    AGAIN
                };
                let old = other || got.is_none_or(|at| at.elapsed() > OLD);
                let values = match found {
                    Some([weather, now, high, low]) => {
                        got = Some(Instant::now());
                        Some([weather, now, high, low, place.place.clone()])
                    }
                    None if old => {
                        let mut empty: [String; 5] = Default::default();
                        empty[4] = place.place.clone();
                        Some(empty)
                    }
                    None => None,
                };
                if let Some(values) = values
                    && let Some(live) = live.upgrade()
                {
                    cx.update(|cx| show(&live, &values, cx));
                }
                last = Some((place, Instant::now() + next));
            }
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
    })
    .detach();
}

impl OperatorWindow {
    pub(crate) fn open_weather(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_typing(cx);
        self.ui.weather = WeatherBox::default();
        self.ui.popover = Some(Popover::Weather);
        if self.settings.read(cx).get().weather.place.is_empty() {
            self.edit_field(Field::WeatherPlace, "", window, cx);
        }
        cx.notify();
    }

    /// Looks for the place that was typed.
    pub(crate) fn find_weather_place(&mut self, typed: String, cx: &mut Context<Self>) {
        let same = self.settings.read(cx).get().weather.place == typed;
        if typed.is_empty() || same {
            return;
        }
        self.ui.weather = WeatherBox {
            typed: typed.clone(),
            note: Some(t("Looking\u{2026}").into()),
            ..WeatherBox::default()
        };
        let work = cx.background_spawn(async move { find_places(&typed) });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                let (found, note) = match answer {
                    Ok(found) if found.is_empty() => (
                        found,
                        Some(t("No place with this name. Try the nearest town.").to_string()),
                    ),
                    Ok(found) => (found, None),
                    Err(why) => (Vec::new(), Some(why.to_string())),
                };
                this.ui.weather.found = found;
                this.ui.weather.note = note;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn weather_popover(&self, cx: &mut Context<Self>) -> Div {
        let now = self.settings.read(cx).get().weather.clone();
        let mut list = div()
            .id("weather-places")
            .max_h(px(260.0))
            .flex()
            .flex_col()
            .scrolls_over("weather-places");
        for (n, place) in self.ui.weather.found.iter().enumerate() {
            let picked = place.clone();
            list = list.child(
                div()
                    .id(ElementId::Name(format!("weather-place-{n}").into()))
                    .px_2()
                    .py(px(5.0))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let place = picked.clone();
                        this.ui.weather = WeatherBox::default();
                        this.settings.update(cx, |s, cx| {
                            s.update(
                                |s| {
                                    s.weather.place = place.name;
                                    s.weather.latitude = place.latitude;
                                    s.weather.longitude = place.longitude;
                                },
                                cx,
                            )
                        });
                        cx.notify();
                    }))
                    .child(place.name.clone())
                    .child(detail(place.around())),
            );
        }
        let variables = self.live.read(cx).snapshot().variables.clone();
        let said = lucerna_core::fill(WORDS, &variables);
        let known = variables.get("Temperature").is_some_and(|t| !t.is_empty());
        let celsius = now.celsius;
        float()
            .top(px(170.0))
            .left(px(420.0))
            .w(px(360.0))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(heading("Weather").flex_1())
                    .child(
                        icon_button("weather-close", "x", t("Close"), false, true)
                            .size(px(28.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.ui.popover = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(div().flex().child(self.boxed_field(
                Field::WeatherPlace,
                if self.ui.weather.typed.is_empty() {
                    &now.place
                } else {
                    &self.ui.weather.typed
                },
                t("Type a town, then press Enter"),
                cx,
            )))
            .when(
                now.place.is_empty() && self.ui.weather.typed.is_empty(),
                |d| {
                    d.child(detail(t(
                        "Type a town, then press Enter. Add the state if there are many.",
                    )))
                },
            )
            .children(self.ui.weather.note.clone().map(detail))
            .when(!self.ui.weather.found.is_empty(), |d| d.child(list))
            .when(!now.place.is_empty(), |d| {
                d.child(
                    switch("weather-celsius", t("Degrees Celsius"), celsius).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.settings
                                .update(cx, |s, cx| s.update(|s| s.weather.celsius = !celsius, cx))
                        },
                    )),
                )
                .child(
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(theme::deep_navy())
                        .child(if known {
                            said
                        } else {
                            t("No weather yet. It comes from the internet within a minute.").into()
                        }),
                )
                .child(
                    push_button("weather-add", None, t("Add to the slide"), true).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.ui.popover = None;
                            this.add_element(
                                ElementKind::Text(TextBox::plain(WORDS)),
                                Rect::new(0.25, 0.3, 0.5, 0.4),
                                cx,
                            );
                        }),
                    ),
                )
            })
            .child(detail(t("Weather data by Open-Meteo.com (CC BY 4.0)")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weather_is_said_in_words_and_whole_degrees() {
        let text = r#"{"latitude":38.0,"current":{"time":"2026-12-27T17:00","interval":900,
            "temperature_2m":-0.3,"weather_code":2},"daily":{"time":["2026-12-27"],
            "temperature_2m_max":[41.6],"temperature_2m_min":[28.4]}}"#;
        let said = weather(text).unwrap();
        assert_eq!(said, ["Partly cloudy", "0\u{b0}", "42\u{b0}", "28\u{b0}"]);
        assert_eq!(weather("{\"error\":true}"), None);
    }

    #[test]
    fn what_follows_a_comma_picks_among_places() {
        let text = r#"{"results":[
            {"name":"Springfield","latitude":37.2,"longitude":-93.3,"country_code":"US",
             "admin1":"Missouri","country":"United States"},
            {"name":"Springfield","latitude":39.8,"longitude":-89.6,"country_code":"US",
             "admin1":"Illinois","country":"United States"}]}"#;
        assert_eq!(places(text, " ill").unwrap()[0].admin1, "Illinois");
        assert_eq!(places(text, "").unwrap().len(), 2);
        assert_eq!(places(text, "Nowhere").unwrap().len(), 2);
        assert_eq!(places("{\"generationtime_ms\":1}", ""), Some(Vec::new()));
        assert_eq!(places("<html>", ""), None);
    }
}
