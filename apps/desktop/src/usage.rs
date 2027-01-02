//! The usage log: notes each presentation that was on an audience screen,
//! and the Library's page that adds the notes up.

use crate::language::{t, tf, tr};
use std::time::{Duration, Instant};

use gpui::{Context, Div, Entity, FontWeight, Task, div, prelude::*, px};
use lucerna_storage::usage::{self, Use};

use crate::{
    document::Document,
    folders,
    library_screen::page,
    live::Live,
    operator::OperatorWindow,
    outputs::{Outputs, Status},
    scrollbar::Scrolls,
    shell::show_date,
    theme,
    ui::{detail, heading, pill, push_button},
};

/// How often the screens are looked at.
const EVERY: Duration = Duration::from_secs(2);
/// How long a presentation must be up to count: clicking through a service
/// to check it doesn't.
const LONG_ENOUGH: Duration = Duration::from_secs(20);
/// The same presentation within this time is the same use.
const ONE_USE: Duration = Duration::from_secs(2 * 60 * 60);

/// Watches the screens and keeps the log.
pub struct Usage {
    uses: Vec<Use>,
    /// What is up now, and since when.
    up: Option<(String, Instant)>,
    /// What was noted, and when it was last up.
    noted: Vec<(String, Instant)>,
    _watch: Task<()>,
}

impl Usage {
    /// Reads the log and starts watching.
    pub fn new(
        live: Entity<Live>,
        outputs: Entity<Outputs>,
        document: Entity<Document>,
        cx: &mut Context<Self>,
    ) -> Self {
        let watch = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let looked = this.update(cx, |this, cx| this.look(&live, &outputs, &document, cx));
                if looked.is_err() {
                    break;
                }
            }
        });
        Self {
            uses: usage::read(&folders::usage_file()),
            up: None,
            noted: Vec::new(),
            _watch: watch,
        }
    }

    fn look(
        &mut self,
        live: &Entity<Live>,
        outputs: &Entity<Outputs>,
        document: &Entity<Document>,
        cx: &mut Context<Self>,
    ) {
        let snapshot = live.read(cx).snapshot();
        let seen = !snapshot.blanked
            && !snapshot.slide_cleared
            && outputs
                .read(cx)
                .list()
                .iter()
                .any(|o| matches!(o.status, Status::Live(_)) && o.shows_slides(cx));
        let item = snapshot
            .shown_cursor()
            .filter(|_| seen)
            .and_then(|c| snapshot.presentation.as_ref()?.items.get(c.item));
        let Some(item) = item else {
            self.up = None;
            return;
        };
        let since = match &self.up {
            Some((name, since)) if *name == item.name => *since,
            _ => Instant::now(),
        };
        self.up = Some((item.name.clone(), since));
        self.noted.retain(|(_, at)| at.elapsed() < ONE_USE);
        if let Some((_, at)) = self.noted.iter_mut().find(|(name, _)| *name == item.name) {
            *at = Instant::now();
            return;
        }
        if since.elapsed() < LONG_ENOUGH {
            return;
        }
        self.noted.push((item.name.clone(), Instant::now()));
        let now = jiff::Zoned::now();
        // Also noted before Lucerna was started again.
        let lately = now
            .checked_sub(jiff::SignedDuration::from_secs(ONE_USE.as_secs() as i64))
            .map(|t| t.strftime("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default();
        if self
            .uses
            .iter()
            .any(|u| u.name == item.name && format!("{} {}", u.date, u.time) >= lately)
        {
            return;
        }
        let details = item
            .song
            .as_ref()
            .map(|s| s.details.clone())
            .unwrap_or_default();
        let used = Use {
            date: now.strftime("%Y-%m-%d").to_string(),
            time: now.strftime("%H:%M").to_string(),
            show: document.read(cx).display_name(),
            name: item.name.clone(),
            song: item.song.is_some(),
            author: details.author,
            copyright: details.copyright,
            ccli: details.ccli,
        };
        if let Err(error) = usage::add(&folders::usage_file(), &used) {
            eprintln!("Could not write the usage log: {error}");
        }
        self.uses.push(used);
        cx.notify();
    }

    /// Every use, oldest first.
    pub fn uses(&self) -> &[Use] {
        &self.uses
    }

    /// When `name` was last shown and how often in the past year, in words.
    pub fn about(&self, name: &str) -> Option<String> {
        let year = months_ago(12);
        let uses = || self.uses.iter().filter(|u| u.name == name);
        let last = uses().next_back()?;
        let times = uses().filter(|u| u.date >= year).count();
        Some(match times {
            0 => show_date(&last.date),
            1 => tf("{}, once in the past year", &[&show_date(&last.date)]),
            n => tf(
                "{}, {n} times in the past year",
                &[&show_date(&last.date), &n],
            ),
        })
    }
}

/// The day `months` months before today, as the log writes days.
fn months_ago(months: i64) -> String {
    let today = jiff::Zoned::now().date();
    today
        .checked_sub(jiff::Span::new().months(months))
        .unwrap_or(today)
        .to_string()
}

/// How far back the page looks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Back {
    Month,
    #[default]
    HalfYear,
    Year,
    All,
}

impl Back {
    const ALL: [(Back, &'static str); 4] = [
        (Back::Month, tr!("Past month")),
        (Back::HalfYear, tr!("Past 6 months")),
        (Back::Year, tr!("Past year")),
        (Back::All, tr!("Since the start")),
    ];

    fn from(self) -> String {
        match self {
            Back::Month => months_ago(1),
            Back::HalfYear => months_ago(6),
            Back::Year => months_ago(12),
            Back::All => String::new(),
        }
    }
}

impl OperatorWindow {
    /// The Library's song usage page.
    pub(crate) fn usage_section(&self, cx: &mut Context<Self>) -> Div {
        let back = self.ui.usage_back;
        let songs_only = !self.ui.usage_all;
        let totals = usage::totals(self.usage.read(cx).uses(), &back.from(), songs_only);
        let mut pills = div().flex().items_center().gap_2();
        for (choice, label) in Back::ALL {
            pills = pills.child(
                pill(format!("usage-{label}"), t(label), back == choice).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.ui.usage_back = choice;
                        cx.notify();
                    },
                )),
            );
        }
        pills = pills.child(div().w(px(16.0)));
        for (all, label) in [(false, t("Songs")), (true, t("Everything"))] {
            pills = pills.child(
                pill(format!("usage-{label}"), t(label), self.ui.usage_all == all).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.ui.usage_all = all;
                        cx.notify();
                    }),
                ),
            );
        }
        let cells = |name: gpui::AnyElement,
                     ccli: String,
                     author: String,
                     times: gpui::AnyElement,
                     last: String| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_3()
                .px_3()
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(detail(ccli).w(px(90.0)).truncate())
                .child(detail(author).w(px(220.0)).truncate())
                .child(div().w(px(60.0)).flex_none().child(times))
                .child(detail(last).w(px(130.0)))
        };
        let head = cells(
            heading(t("Name")).into_any_element(),
            t("CCLI number").into(),
            t("Author").into(),
            detail(t("Times")).into_any_element(),
            t("Last shown").into(),
        )
        .py_2()
        .border_b_1()
        .border_color(theme::line_strong());
        let mut list = div()
            .id("usage-list")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .scrolls("usage-list");
        if totals.is_empty() {
            list = list.child(
                detail(t(
                    "Nothing yet. A song counts once it has been on an audience output for 20 \
                     seconds.",
                ))
                .p_3(),
            );
        }
        for total in &totals {
            let last = &total.last;
            list = list.child(
                cells(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(last.name.clone())
                        .into_any_element(),
                    last.ccli.clone(),
                    last.author.clone(),
                    total.times.to_string().into_any_element(),
                    show_date(&last.date),
                )
                .h(px(40.0))
                .border_b_1()
                .border_color(theme::line()),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .child(
                page(
                    t("Song usage"),
                    t(
                        "What was on the audience's screens, for your CCLI report. Each showing of \
                     at least 20 seconds counts once per service. Song numbers and authors \
                     come from the song's details in Prepare.",
                    ),
                )
                .child(div().flex_1())
                .child(
                    push_button(
                        "usage-export",
                        Some("download"),
                        t("Save as spreadsheet"),
                        false,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let csv = usage::to_csv(&usage::totals(
                            this.usage.read(cx).uses(),
                            &back.from(),
                            songs_only,
                        ));
                        this.save_text("Song usage.csv", csv, cx);
                    })),
                ),
            )
            .child(pills)
            .child(head)
            .child(list)
    }

    /// Asks where to save `text` and saves it there.
    pub(crate) fn save_text(&mut self, name: &str, text: String, cx: &mut Context<Self>) {
        let path = cx.prompt_for_new_path(&folders::presentations(), Some(name));
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = path.await {
                let said = match std::fs::write(&path, text) {
                    Ok(()) => tf("Saved {}", &[&path.display()]),
                    Err(error) => tf("Could not save it: {error}", &[&error]),
                };
                let _ = this.update(cx, |this, cx| {
                    this.document.update(cx, |d, cx| d.tell(said, cx));
                });
            }
        })
        .detach();
    }
}
