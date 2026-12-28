//! The box for Planning Center: picking a plan to make a run of show from,
//! and bringing in what changed in a plan since. Its card in Setup, Add-ons
//! is here too.

use crate::language::{t, tf};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui::{Context, Div, ElementId, FontWeight, Stateful, Task, div, prelude::*, px};
use lucerna_core::{Item, ItemKind, PlanLink, plan};
use lucerna_import::planning::{self as plans, Entry, Kind, Plan, ServiceType};
use lucerna_storage::library;

use crate::{
    fetch::{self, Progress},
    find_media, folders,
    icons::icon,
    operator::OperatorWindow,
    planning::{self, Client, Stop},
    present::info,
    run_list::video_item,
    scrollbar::Scrolls,
    shell::show_date,
    theme,
    ui::{Popover, detail, float, heading, pill, push_button, switch},
};

/// How many plans come at a time.
const PAGE: &str = "25";

/// What the box shows and what is going on in it.
#[derive(Default)]
pub(crate) struct PlanningBox {
    client: Client,
    /// The kept permission has been looked for.
    looked: bool,
    church: Option<String>,
    /// Someone is signing in in the browser.
    signing_in: Option<(Stop, Task<()>)>,
    failed: Option<String>,
    note: Option<String>,
    types: Vec<ServiceType>,
    service: Option<String>,
    /// Plans of days gone by.
    past: bool,
    plans: Vec<Plan>,
    /// Where the next page of plans starts.
    more: Option<u64>,
    plan: Option<Plan>,
    content: Option<Content>,
    /// The videos and pictures of the plan are wanted too.
    files: bool,
    /// The box is for the open run of show and what changed in its plan.
    updating: bool,
    asking: Option<Task<()>>,
    making: Option<Making>,
}

/// What a plan has, as rows of a run of show.
#[derive(Clone)]
struct Content {
    entries: Vec<Entry>,
    rows: Vec<Item>,
}

/// The files of a plan being downloaded.
struct Making {
    progress: Arc<Progress>,
    _task: Task<()>,
}

/// Every page of the answers at `path`.
fn all_pages(client: &Client, path: &str, query: &[(&str, &str)]) -> Result<Vec<String>, String> {
    let mut answers = Vec::new();
    let mut offset = 0;
    loop {
        let from = offset.to_string();
        let mut asked = vec![("per_page", "100"), ("offset", from.as_str())];
        asked.extend(query);
        let answer = client.ask(path, &asked, false)?;
        let next = plans::next_page(&answer).filter(|next| *next > offset);
        answers.push(answer);
        match next {
            Some(next) => offset = next,
            None => return Ok(answers),
        }
    }
}

fn unread() -> String {
    t("The answer can\u{2019}t be read.").into()
}

fn service_types(client: &Client) -> Result<Vec<ServiceType>, String> {
    let folders = all_pages(client, "/services/v2/folders", &[]).unwrap_or_default();
    let mut names = serde_json::json!({ "data": [] });
    for page in &folders {
        let page: serde_json::Value = serde_json::from_str(page).unwrap_or_default();
        if let (Some(all), Some(more)) = (names["data"].as_array_mut(), page["data"].as_array()) {
            all.extend(more.iter().cloned());
        }
    }
    let names = names.to_string();
    let mut types = Vec::new();
    for page in all_pages(client, "/services/v2/service_types", &[])? {
        types.extend(plans::service_types(&page, &names).ok_or_else(unread)?);
    }
    types.sort_by_key(|s| (s.folder.to_lowercase(), s.name.to_lowercase()));
    Ok(types)
}

/// What is in a plan, matched with what the library has.
fn content(client: &Client, link: &PlanLink) -> Result<Content, String> {
    let path = format!(
        "/services/v2/service_types/{}/plans/{}/items",
        link.service, link.id
    );
    let mut entries = Vec::new();
    for page in all_pages(client, &path, &[("include", "song,arrangement,key")])? {
        entries.extend(plans::entries(&page).ok_or_else(unread)?);
    }
    let rows = match_library(&entries, &folders::library());
    Ok(Content { entries, rows })
}

/// The rows for `entries`, with the presentations in `folder` that are for
/// the same songs or have the same names.
fn match_library(entries: &[Entry], folder: &Path) -> Vec<Item> {
    let there: Vec<(library::Entry, String)> = library::list(folder)
        .into_iter()
        .map(|e| {
            let song = (e.kind == "Song").then(|| library::open(&e.path).ok());
            let number = song.flatten().and_then(|i| i.song);
            (e, number.map(|s| s.details.ccli).unwrap_or_default())
        })
        .collect();
    let same_name = |e: &library::Entry, name: &str| {
        !name.trim().is_empty() && e.name.trim().to_lowercase() == name.trim().to_lowercase()
    };
    plans::rows(entries, |entry| {
        let found = match &entry.kind {
            Kind::Song(song) => {
                let title = song.item.as_ref().map_or(&entry.name, |i| &i.name);
                let numbered = there
                    .iter()
                    .find(|(_, ccli)| !song.ccli.is_empty() && *ccli == song.ccli);
                // Two songs may share a title, but not a number.
                numbered.or_else(|| {
                    there.iter().find(|(e, ccli)| {
                        e.kind == "Song"
                            && (ccli.is_empty() || song.ccli.is_empty())
                            && (same_name(e, title) || same_name(e, &entry.name))
                    })
                })
            }
            Kind::Heading => None,
            Kind::Media | Kind::Other => there
                .iter()
                .find(|(e, _)| e.kind != "Song" && same_name(e, &entry.name)),
        };
        found.and_then(|(e, _)| library::open(&e.path).ok())
    })
}

/// What becomes of an entry of a plan.
fn becomes(entry: &Entry, row: &Item) -> &'static str {
    match &entry.kind {
        Kind::Heading => t("Heading"),
        _ if row.library_id.is_some() => t("In your library"),
        Kind::Song(_) if row.slides.is_empty() => t("No words in Planning Center"),
        Kind::Song(_) => t("New song, with its words"),
        Kind::Media => t("Video or picture"),
        Kind::Other => t("Row without slides"),
    }
}

/// A plan's name as people know it.
fn plan_name(plan: &Plan) -> String {
    let day = plan.day.as_deref().map(show_date);
    let day = day.unwrap_or_else(|| plan.dates.clone());
    match plan.title.as_str() {
        "" => day,
        title => format!("{title} ({day})"),
    }
}

/// The name of a run of show made from `plan`.
fn show_name(plan: &Plan, service: &str) -> String {
    let what = if plan.title.is_empty() {
        service
    } else {
        &plan.title
    };
    // Dates as they are written there read well in every language here.
    let day = plan.day.as_ref().map(|_| plan.dates.as_str());
    [Some(what), day]
        .into_iter()
        .flatten()
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A name for a downloaded file that no file in `folder` has.
fn free_name(folder: &Path, name: &str) -> PathBuf {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let clean = clean.trim_start_matches('.').trim().to_string();
    let (stem, kind) = clean.rsplit_once('.').unwrap_or((&clean, "file"));
    let mut path = folder.join(format!("{stem}.{kind}"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem} ({n}).{kind}"));
        n += 1;
    }
    path
}

/// Downloads what the rows without slides show in the plan `link`, and puts
/// it in them. Returns the names of files that wouldn't come. Leaves no file
/// behind if it is stopped.
fn get_files(
    client: &Client,
    link: &PlanLink,
    entries: &[Entry],
    rows: &mut [Item],
    progress: &Progress,
) -> Result<Vec<String>, String> {
    let folder = find_media::folder();
    std::fs::create_dir_all(&folder).map_err(|e| tf("Could not make the folder: {e}", &[&e]))?;
    let mut files: Vec<PathBuf> = Vec::new();
    let mut missed = Vec::new();
    for row in rows.iter_mut().filter(|r| r.slides.is_empty()) {
        let Some(planned) = &row.planned else {
            continue;
        };
        let shows = |e: &&Entry| e.id == planned.id && matches!(e.kind, Kind::Media | Kind::Other);
        let Some(entry) = entries.iter().find(shows) else {
            continue;
        };
        let path = format!(
            "/services/v2/service_types/{}/plans/{}/items/{}/attachments",
            link.service, link.id, entry.id
        );
        let Ok(answer) = client.ask(&path, &[("per_page", "100")], false) else {
            missed.push(entry.name.clone());
            continue;
        };
        for file in plans::attachments(&answer) {
            let to = free_name(&folder, &file.file_name);
            let got = client
                .ask(&format!("{}/open", file.address), &[], true)
                .and_then(|opened| plans::file_address(&opened).ok_or_else(unread))
                .and_then(|address| fetch::download(&address, &to, progress));
            if progress.is_stopped() {
                for file in files.iter().chain(got.is_ok().then_some(&to)) {
                    let _ = std::fs::remove_file(file);
                }
                return Err(t("Stopped.").into());
            }
            if got.is_err() {
                missed.push(file.file_name);
                continue;
            }
            for mut slide in video_item(&to).slides {
                slide.id.0 = row.slides.len() as u64 + 1;
                row.slides.push(slide);
            }
            files.push(to);
        }
    }
    Ok(missed)
}

/// Puts the songs in `rows` that are new into the library.
fn keep_songs(rows: &mut [Item], font: Option<&str>) -> Result<(), String> {
    for at in 0..rows.len() {
        if rows[at].song.is_none() || rows[at].library_id.is_some() {
            continue;
        }
        // The same song twice in a plan is one song in the library.
        let song = |i: &Item| i.planned.as_ref().map(|p| p.song.clone());
        let twin = rows[..at].iter().find(|i| song(i) == song(&rows[at]));
        if let Some(id) = twin.and_then(|i| i.library_id.clone()) {
            crate::new_font::on_item(&mut rows[at], font);
            rows[at].library_id = Some(id);
            continue;
        }
        crate::new_font::on_item(&mut rows[at], font);
        rows[at].library_id = Some(format!("{:016x}", crate::document::new_id()));
        library::save(&folders::library(), &rows[at])
            .map_err(|e| tf("Could not save to the library: {error}", &[&e]))?;
    }
    Ok(())
}

impl OperatorWindow {
    /// Whether plans can come from Planning Center: it is turned on, and
    /// this build knows how.
    pub(crate) fn has_planning(&self, cx: &gpui::App) -> bool {
        planning::is_ready() && self.settings.read(cx).get().planning_center
    }

    /// Whether the open run of show was made from a plan.
    pub(crate) fn has_plan(&self, cx: &gpui::App) -> bool {
        let document = self.document.read(cx);
        self.has_planning(cx) && !document.is_closed() && document.presentation().plan.is_some()
    }

    /// Opens the box to pick a plan for a new run of show.
    pub(crate) fn open_planning(&mut self, cx: &mut Context<Self>) {
        self.show_planning(false, cx);
    }

    /// Opens the box with what changed in the plan of the open run of show.
    pub(crate) fn open_plan_update(&mut self, cx: &mut Context<Self>) {
        self.show_planning(true, cx);
    }

    fn show_planning(&mut self, updating: bool, cx: &mut Context<Self>) {
        if !self.may_pop(&Popover::Planning, cx) {
            return;
        }
        self.commit_typing(cx);
        self.ui.popover = Some(Popover::Planning);
        let box_ = &mut self.ui.planning;
        if box_.making.is_none() {
            box_.updating = updating;
            box_.failed = None;
            box_.note = None;
            box_.content = None;
            box_.plan = None;
            box_.plans.clear();
        }
        self.look_for_plans(cx);
        cx.notify();
    }

    /// Asks for whatever the box needs next.
    fn look_for_plans(&mut self, cx: &mut Context<Self>) {
        self.look_for_access(cx);
        let box_ = &self.ui.planning;
        if !box_.looked || !box_.client.has_access() || box_.making.is_some() {
            return;
        }
        if box_.updating {
            let link = self.document.read(cx).presentation().plan.clone();
            if let Some(link) = link {
                self.load_content(link, cx);
            }
        } else if box_.types.is_empty() {
            self.load_services(cx);
        } else {
            self.load_plans(true, cx);
        }
    }

    /// Takes the permission from the computer's safe place, once.
    pub(crate) fn look_for_access(&mut self, cx: &mut Context<Self>) {
        if self.ui.planning.looked || self.ui.planning.asking.is_some() || !planning::is_ready() {
            return;
        }
        let kept = cx.read_credentials(planning::KEPT_AS);
        self.ui.planning.asking = Some(cx.spawn(async move |this, cx| {
            let kept = kept.await;
            let _ = this.update(cx, |this, cx| {
                let box_ = &mut this.ui.planning;
                box_.asking = None;
                box_.looked = true;
                if let Ok(Some((_, kept))) = kept {
                    box_.client.take(&kept);
                }
                if this.ui.popover == Some(Popover::Planning) {
                    this.look_for_plans(cx);
                } else {
                    this.ask_church(cx);
                }
                cx.notify();
            });
        }));
    }

    /// Keeps the permission if it is a new one.
    fn keep_access(&mut self, cx: &mut Context<Self>) {
        let Some(kept) = self.ui.planning.client.to_keep() else {
            return;
        };
        let work = match kept {
            Some(kept) => cx.write_credentials(planning::KEPT_AS, "Lucerna Presenter", &kept),
            None => cx.delete_credentials(planning::KEPT_AS),
        };
        let connected = self.ui.planning.client.has_access();
        cx.spawn(async move |this, cx| {
            if work.await.is_ok() || !connected {
                return;
            }
            let _ =
                this.update(cx, |this, cx| {
                    this.ui.planning.note = Some(
                    t("This computer has no safe place for passwords, so Lucerna asks again the \
                       next time it starts.")
                    .into(),
                );
                    cx.notify();
                });
        })
        .detach();
    }

    /// Does `work` in the background and hands its answer to `then`.
    fn ask_planning<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Client) -> Result<T, String> + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let client = self.ui.planning.client.clone();
        let work = cx.background_spawn(async move { work(&client) });
        self.ui.planning.failed = None;
        // A question asked before is let go of.
        self.ui.planning.asking = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.ui.planning.asking = None;
                this.keep_access(cx);
                match answer {
                    Ok(answer) => then(this, answer, cx),
                    Err(why) => this.ui.planning.failed = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn ask_church(&mut self, cx: &mut Context<Self>) {
        if self.ui.planning.client.has_access() && self.ui.planning.church.is_none() {
            let then = |this: &mut Self, name, _: &mut Context<Self>| {
                this.ui.planning.church = Some(name);
            };
            self.ask_planning(Client::church, then, cx);
        }
    }

    fn load_services(&mut self, cx: &mut Context<Self>) {
        self.ask_planning(
            service_types,
            |this, types, cx| {
                let box_ = &mut this.ui.planning;
                if box_.service.is_none() {
                    box_.service = types.first().map(|t| t.id.clone());
                }
                box_.types = types;
                this.load_plans(true, cx);
            },
            cx,
        );
    }

    /// Asks for the plans of the picked service type: the first page, or
    /// the next one.
    fn load_plans(&mut self, first: bool, cx: &mut Context<Self>) {
        let box_ = &mut self.ui.planning;
        let Some(service) = box_.service.clone() else {
            return;
        };
        if first {
            box_.plans.clear();
            box_.more = None;
            box_.plan = None;
            box_.content = None;
        }
        let from = box_.more.unwrap_or(0).to_string();
        let (filter, order) = if box_.past {
            ("past", "-sort_date")
        } else {
            ("future", "sort_date")
        };
        let path = format!("/services/v2/service_types/{service}/plans");
        self.ask_planning(
            move |client| {
                let query = [
                    ("filter", filter),
                    ("order", order),
                    ("per_page", PAGE),
                    ("offset", from.as_str()),
                ];
                let answer = client.ask(&path, &query, false)?;
                let found = plans::plans(&answer).ok_or_else(unread)?;
                Ok((found, plans::next_page(&answer)))
            },
            move |this, (found, more), cx| {
                let box_ = &mut this.ui.planning;
                box_.plans.extend(found);
                box_.more = more;
                if first && let Some(plan) = box_.plans.first().cloned() {
                    this.pick_plan(plan, cx);
                }
            },
            cx,
        );
    }

    fn pick_plan(&mut self, plan: Plan, cx: &mut Context<Self>) {
        let box_ = &mut self.ui.planning;
        let Some(service) = box_.service.clone() else {
            return;
        };
        let id = plan.id.clone();
        box_.plan = Some(plan);
        self.load_content(PlanLink { service, id }, cx);
    }

    fn load_content(&mut self, link: PlanLink, cx: &mut Context<Self>) {
        self.ui.planning.content = None;
        self.ask_planning(
            move |client| content(client, &link),
            |this, content, _| this.ui.planning.content = Some(content),
            cx,
        );
    }

    /// Opens the browser to sign in, and waits for it.
    fn connect_planning(&mut self, cx: &mut Context<Self>) {
        self.ui.planning.failed = None;
        self.ui.planning.note = None;
        let begun = match planning::begin() {
            Ok(begun) => begun,
            Err(why) => {
                self.ui.planning.failed = Some(why);
                return cx.notify();
            }
        };
        cx.open_url(&begun.page);
        let (stop, client) = (Stop::default(), self.ui.planning.client.clone());
        let (tell, told) = async_channel::bounded(1);
        // It may wait for minutes, so it gets a thread of its own.
        std::thread::spawn({
            let stop = stop.clone();
            move || {
                let _ = tell.send_blocking(begun.wait(&client, &stop));
            }
        });
        let task = cx.spawn(async move |this, cx| {
            let answer = told.recv().await.unwrap_or_else(|_| Err(String::new()));
            let _ = this.update(cx, |this, cx| {
                this.ui.planning.signing_in = None;
                this.keep_access(cx);
                match answer {
                    Ok(()) => {
                        this.ui.planning.church = None;
                        this.ui.planning.types.clear();
                        this.ui.planning.service = None;
                        if this.ui.popover == Some(Popover::Planning) {
                            this.look_for_plans(cx);
                        } else {
                            this.ask_church(cx);
                        }
                    }
                    Err(why) if why.is_empty() => {}
                    Err(why) => this.ui.planning.failed = Some(why),
                }
                cx.notify();
            });
        });
        self.ui.planning.signing_in = Some((stop, task));
        cx.notify();
    }

    fn disconnect_planning(&mut self, cx: &mut Context<Self>) {
        let client = self.ui.planning.client.clone();
        let work = cx.background_spawn(async move { client.sign_out() });
        self.ui.planning.asking = Some(cx.spawn(async move |this, cx| {
            work.await;
            let _ = this.update(cx, |this, cx| {
                this.keep_access(cx);
                let client = this.ui.planning.client.clone();
                this.ui.planning = PlanningBox {
                    client,
                    looked: true,
                    ..PlanningBox::default()
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Makes the run of show, or updates the open one, after its files are
    /// here if they are wanted.
    fn take_plan(&mut self, cx: &mut Context<Self>) {
        let (link, rows) = {
            let box_ = &self.ui.planning;
            let Some(content) = box_.content.as_ref().filter(|_| box_.making.is_none()) else {
                return;
            };
            let show = self.document.read(cx).presentation();
            if box_.updating {
                let Some(link) = show.plan.clone() else {
                    return;
                };
                // Only rows that are new need anything.
                let entry = |i: &Item| i.planned.as_ref().map(|p| (p.id.clone(), p.song.clone()));
                let there: Vec<_> = show.items.iter().filter_map(entry).collect();
                let rows = content.rows.iter();
                let rows = rows.filter(|r| entry(r).is_some_and(|e| !there.contains(&e)));
                let rows: Vec<Item> = rows.cloned().collect();
                (link, rows)
            } else {
                let (Some(service), Some(plan)) = (&box_.service, &box_.plan) else {
                    return;
                };
                let (service, id) = (service.clone(), plan.id.clone());
                (PlanLink { service, id }, content.rows.clone())
            }
        };
        let box_ = &self.ui.planning;
        let entries = box_.content.as_ref().map(|c| c.entries.clone());
        let entries = entries.unwrap_or_default();
        let (client, files) = (box_.client.clone(), box_.files);
        let font = crate::new_font::chosen(&self.settings, cx);
        let progress = Arc::new(Progress::default());
        let (going, whose) = (progress.clone(), link.clone());
        let work = cx.background_spawn(async move {
            let mut rows = rows;
            let missed = if files {
                get_files(&client, &whose, &entries, &mut rows, &going)?
            } else {
                Vec::new()
            };
            keep_songs(&mut rows, font.as_deref())?;
            Ok::<_, String>((rows, missed))
        });
        let stopped = progress.clone();
        let task = cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.ui.planning.making = None;
                this.keep_access(cx);
                match answer {
                    Ok((rows, missed)) => this.use_rows(link, rows, &missed, cx),
                    Err(_) if stopped.is_stopped() => {}
                    Err(why) => this.ui.planning.failed = Some(why),
                }
                cx.notify();
            });
        });
        self.ui.planning.failed = None;
        self.ui.planning.making = Some(Making {
            progress,
            _task: task,
        });
        self.watch_plan_files(cx);
        cx.notify();
    }

    /// Redraws while files come.
    fn watch_plan_files(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let timer = cx.background_executor().timer(Duration::from_millis(300));
                timer.await;
                let going = this.update(cx, |this, cx| {
                    cx.notify();
                    this.ui.planning.making.is_some()
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn use_rows(
        &mut self,
        link: PlanLink,
        rows: Vec<Item>,
        missed: &[String],
        cx: &mut Context<Self>,
    ) {
        let has_files = rows
            .iter()
            .any(|r| r.library_id.is_none() && !r.slides.is_empty());
        let box_ = &self.ui.planning;
        let done = if box_.updating {
            let show = self.document.read(cx).presentation();
            // Another run of show may have been opened meanwhile.
            if show.plan.as_ref() != Some(&link) {
                return;
            }
            let mut all = box_.content.as_ref().map(|c| c.rows.clone());
            let all = all.get_or_insert_default();
            for new in rows {
                if let Some(row) = all.iter_mut().find(|r| r.id == new.id) {
                    *row = new;
                }
            }
            let updated = plan::update(&show.items, all, plans::sing);
            self.document
                .update(cx, |d, cx| d.set_items(updated.items, cx))
        } else {
            let Some(plan) = box_.plan.clone() else {
                return;
            };
            let service = box_
                .types
                .iter()
                .find(|t| Some(&t.id) == box_.service.as_ref());
            let name = show_name(&plan, service.map_or("", |s| &s.name));
            self.design = None;
            self.selected_item = 0;
            let made = self.document.update(cx, |d, cx| {
                d.start_with(&name, plan.day.clone(), link, rows, cx)
            });
            if made {
                self.screen = crate::operator::Screen::Prepare;
            }
            made
        };
        if done {
            self.ui.popover = None;
            if has_files {
                self.show_download(find_media::folder(), None, cx);
            }
            if !missed.is_empty() {
                let said = tf(
                    "These files could not be downloaded from the plan: {}",
                    &[&missed.join(", ")],
                );
                self.document.update(cx, |d, cx| d.tell(said, cx));
            }
        }
    }

    /// The card for Planning Center in Setup, Add-ons.
    pub(crate) fn planning_card(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        if !planning::is_ready() {
            return None;
        }
        let on = self.settings.read(cx).get().planning_center;
        if on {
            self.look_for_access(cx);
        }
        let turn = switch("add-on-planning", if on { t("On") } else { t("Off") }, on).on_click(
            cx.listener(|this, _, _, cx| {
                if this.may_set_up(cx) {
                    this.settings.update(cx, |s, cx| {
                        s.update(|s| s.planning_center = !s.planning_center, cx)
                    });
                    cx.notify();
                }
            }),
        );
        let card = div()
            .max_w(px(620.0))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .rounded_md()
            .border_1()
            .border_color(theme::line())
            .bg(theme::deep_navy())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(icon("calendar", 24.0, theme::mist()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("Planning Center"),
                            )
                            .child(detail(t(
                                "Makes a run of show from a plan in Planning Center Services. It \
                                 adds a button to Runs of show in the Library.",
                            ))),
                    )
                    .child(turn),
            );
        Some(card.children(on.then(|| self.connection_line(cx))))
    }

    /// Whether Lucerna is connected, and the button to change that.
    fn connection_line(&self, cx: &mut Context<Self>) -> Div {
        let box_ = &self.ui.planning;
        let line = div().flex().items_center().gap_3();
        if let Some((stop, _)) = &box_.signing_in {
            let stop = stop.clone();
            return line
                .child(div().flex_1().min_w_0().child(t(
                    "Sign in on the page that opened in your browser, and allow Lucerna there.",
                )))
                .child(
                    push_button("planning-stop", None, t("Cancel"), false)
                        .on_click(cx.listener(move |_, _, _, _| stop.stop())),
                );
        }
        let trouble = box_.failed.as_ref();
        let words = |default: String| {
            let line = div().flex_1().min_w_0();
            match trouble {
                Some(trouble) => line.text_color(theme::soft_gold()).child(trouble.clone()),
                None => line.child(default),
            }
        };
        if box_.client.has_access() {
            let church = box_.church.as_ref();
            let church = church.map_or_else(
                || t("Connected").to_string(),
                |c| tf("Connected to {church}", &[c]),
            );
            return line
                .child(words(church).children(box_.note.clone().map(detail)))
                .child(
                    push_button("planning-disconnect", None, t("Disconnect"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.disconnect_planning(cx))),
                );
        }
        line.child(words(
            t(
                "Not connected. You sign in on Planning Center\u{2019}s own page, so Lucerna never \
               sees your password.",
            )
            .into(),
        ))
        .child(
            push_button(
                "planning-connect",
                Some("external-link"),
                t("Connect\u{2026}"),
                true,
            )
            .on_click(cx.listener(|this, _, _, cx| this.connect_planning(cx))),
        )
    }

    pub(crate) fn planning_popover(&mut self, cx: &mut Context<Self>) -> Div {
        let updating = self.ui.planning.updating;
        let wide = if updating { 620.0 } else { 1080.0 };
        let width = (f32::from(self.viewport.width) - 48.0).min(wide);
        let height = (f32::from(self.viewport.height) - 230.0)
            .clamp(240.0, if updating { 340.0 } else { 600.0 });
        let box_ = &self.ui.planning;
        let title = if updating {
            t("Update from Planning Center")
        } else {
            t("New run of show from Planning Center")
        };
        let body = if !box_.looked {
            div().child(detail(t("Asking Planning Center\u{2026}")))
        } else if !box_.client.has_access() {
            div()
                .max_w(px(620.0))
                .py_4()
                .child(self.connection_line(cx))
        } else if updating {
            self.plan_changes(cx)
        } else {
            self.plan_columns(cx)
        };
        float()
            .top(px(60.0))
            .left(px(
                ((f32::from(self.viewport.width) - width) / 2.0).max(12.0)
            ))
            .w(px(width))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(body.h(px(height)))
            .child(self.planning_buttons(cx))
    }

    /// Service types, their plans, and what the picked plan has.
    fn plan_columns(&self, cx: &mut Context<Self>) -> Div {
        let box_ = &self.ui.planning;
        let mut services = column("planning-services").w(px(210.0)).flex_none();
        let mut folder = None;
        for service in &box_.types {
            if folder != Some(&service.folder) {
                folder = Some(&service.folder);
                if !service.folder.is_empty() {
                    services = services.child(heading(service.folder.clone()).px_2().pt_2());
                }
            }
            let id = service.id.clone();
            let on = box_.service.as_ref() == Some(&id);
            services = services.child(
                line(format!("planning-service-{id}"), on)
                    .child(div().min_w_0().truncate().child(service.name.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui.planning.service = Some(id.clone());
                        this.load_plans(true, cx);
                    })),
            );
        }
        let mut list = column("planning-plans").w(px(290.0)).flex_none().child(
            div().flex().flex_none().gap_2().pb_2().children(
                [(t("Upcoming"), false), (t("Earlier"), true)].map(|(name, past)| {
                    pill(name, name, box_.past == past).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.ui.planning.past = past;
                            this.load_plans(true, cx);
                        },
                    ))
                }),
            ),
        );
        for plan in &box_.plans {
            let on = box_.plan.as_ref().is_some_and(|p| p.id == plan.id);
            let picked = plan.clone();
            list = list.child(
                line(format!("planning-plan-{}", plan.id), on)
                    .child(
                        div()
                            .min_w_0()
                            .child(div().truncate().child(plan_name(plan)))
                            .when(!plan.series.is_empty(), |d| {
                                d.child(detail(plan.series.clone()))
                            }),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.pick_plan(picked.clone(), cx)),
                    ),
            );
        }
        if box_.more.is_some() {
            list = list.child(
                push_button("planning-more", None, t("Show more"), false)
                    .on_click(cx.listener(|this, _, _, cx| this.load_plans(false, cx))),
            );
        }
        let asking = box_.asking.is_some();
        if box_.plans.is_empty() && !asking && box_.failed.is_none() {
            list = list.child(detail(if box_.past {
                t("No earlier plans.")
            } else {
                t("No upcoming plans.")
            }));
        }
        let mut rows = column("planning-content").flex_1().min_w_0();
        match &box_.content {
            Some(content) if content.rows.is_empty() => {
                rows = rows.child(detail(t("This plan is empty.")));
            }
            Some(content) => {
                for (entry, row) in content.entries.iter().zip(&content.rows) {
                    rows = rows.child(plan_row(entry, row));
                }
            }
            None if asking => {
                rows = rows.child(detail(t("Asking Planning Center\u{2026}")));
            }
            None => {}
        }
        div().flex().gap_4().child(services).child(list).child(rows)
    }

    /// What an update changes.
    fn plan_changes(&self, cx: &mut Context<Self>) -> Div {
        let box_ = &self.ui.planning;
        let body = column("planning-changes").size_full().gap_3();
        let Some(content) = &box_.content else {
            let words = box_.asking.is_some();
            let words = words.then(|| detail(t("Asking Planning Center\u{2026}")));
            return div().child(body.children(words));
        };
        let show = self.document.read(cx).presentation();
        let new = plan::update(&show.items, &content.rows, plans::sing);
        if new.is_same() {
            return div().child(body.child(t("Nothing changed in the plan.")));
        }
        let part = |title: &'static str, names: &[String]| {
            (!names.is_empty()).then(|| {
                div()
                    .child(heading(title))
                    .children(names.iter().map(|n| div().truncate().child(n.clone())))
            })
        };
        div().child(
            body.children(part(t("Added"), &new.added))
                .children(part(t("Taken out"), &new.gone))
                .children(part(t("Changed"), &new.changed))
                .children(
                    new.moved
                        .then(|| div().child(t("The rows are in another order."))),
                )
                .child(detail(t(
                    "What you changed on your slides stays, and so do the rows you added yourself.",
                ))),
        )
    }

    fn planning_buttons(&self, cx: &mut Context<Self>) -> Div {
        let box_ = &self.ui.planning;
        let row = div().flex().items_center().gap_3();
        if let Some(making) = &box_.making {
            let progress = making.progress.clone();
            return row
                .child(
                    div()
                        .flex_1()
                        .child(tf("Downloading: {}", &[&progress.words()])),
                )
                .child(
                    push_button("planning-stop-files", None, t("Stop"), false)
                        .on_click(cx.listener(move |_, _, _, _| progress.stop())),
                );
        }
        let connected = box_.looked && box_.client.has_access();
        let said = box_.failed.as_ref().filter(|_| connected);
        let same = box_.updating
            && box_.content.as_ref().is_some_and(|c| {
                let show = self.document.read(cx).presentation();
                plan::update(&show.items, &c.rows, plans::sing).is_same()
            });
        let ready = box_.content.is_some() && !same;
        let files = box_.files;
        row.child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .children(said.map(|why| {
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap_2()
                        .child(icon("triangle-alert", 16.0, theme::alert()))
                        .child(div().min_w_0().child(why.clone()))
                })),
        )
        .when(ready, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        switch("planning-files", t("Videos and pictures"), files).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.ui.planning.files = !this.ui.planning.files;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(info(
                        "planning-files-info",
                        t("Downloads the videos and pictures attached to the plan into your media \
                           and puts them on their rows."),
                    )),
            )
        })
        .child(
            push_button("planning-close", None, t("Close"), false).on_click(cx.listener(
                |this, _, _, cx| {
                    this.ui.popover = None;
                    cx.notify();
                },
            )),
        )
        .when(ready, |d| {
            let (words, picture) = if box_.updating {
                (t("Update"), "refresh-cw")
            } else {
                (t("Make the run of show"), "plus")
            };
            d.child(
                push_button("planning-take", Some(picture), words, true)
                    .on_click(cx.listener(|this, _, _, cx| this.take_plan(cx))),
            )
        })
    }
}

/// One of the lists beside each other.
fn column(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h_full()
        .flex()
        .flex_col()
        .gap_1()
        .scrolls_over(id)
}

/// A line of a list to pick from.
fn line(id: String, on: bool) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_none()
        .items_center()
        .px_2()
        .py_1()
        .rounded_md()
        .cursor_pointer()
        .when(on, |d| d.bg(theme::line_strong()))
        .hover(|s| s.bg(theme::line()))
}

/// A row of a plan, and what it becomes.
fn plan_row(entry: &Entry, row: &Item) -> Div {
    let line = div()
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .px_2()
        .py_1();
    if row.kind == ItemKind::Header {
        return line.child(heading(entry.name.clone()));
    }
    let picture = match &entry.kind {
        Kind::Song(_) => "music",
        Kind::Media => "video",
        _ => "file-text",
    };
    line.child(icon(picture, 16.0, theme::mist()))
        .child(div().flex_1().min_w_0().truncate().child(row.name.clone()))
        .child(detail(becomes(entry, row)).flex_none())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucerna_core::{Song, SongPart};

    fn plan(title: &str, day: Option<&str>) -> Plan {
        Plan {
            title: title.into(),
            dates: "27 December 2026".into(),
            day: day.map(str::to_string),
            ..Plan::default()
        }
    }

    #[test]
    fn a_run_of_show_is_named_after_its_plan() {
        let sunday = plan("", Some("2026-12-27"));
        assert_eq!(show_name(&sunday, "Sunday"), "Sunday 27 December 2026");
        let ideas = plan("Ideas", None);
        assert_eq!(show_name(&ideas, "Sunday"), "Ideas");
    }

    #[test]
    fn a_download_never_replaces_a_file() {
        let folder = std::env::temp_dir().join(format!("lucerna-plan-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(free_name(&folder, "a.mp4"), folder.join("a.mp4"));
        std::fs::write(folder.join("a.mp4"), "x").unwrap();
        assert_eq!(free_name(&folder, "a.mp4"), folder.join("a (2).mp4"));
        // Nothing gets out of the folder.
        assert_eq!(free_name(&folder, "../x.png"), folder.join("-x.png"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn songs_in_the_library_are_found_by_number_before_title() {
        let folder = std::env::temp_dir().join(format!("lucerna-match-{}", std::process::id()));
        let song = |id: &str, name: &str, ccli: &str| {
            let words = format!("Words of {id}");
            let mut item = Item::song(1, name, Song::new(vec![SongPart::new("Verse 1", words)]));
            item.library_id = Some(id.into());
            if let Some(song) = item.song.as_mut() {
                song.details.ccli = ccli.into();
            }
            library::save(&folder, &item).unwrap();
        };
        song("one", "Our song", "111");
        song("two", "Another name", "222");
        song("three", "By title", "");
        let entry = |name: &str, ccli: &str| Entry {
            id: name.into(),
            name: name.into(),
            kind: Kind::Song(Box::new(plans::PlanSong {
                ccli: ccli.into(),
                ..Default::default()
            })),
        };
        let rows = match_library(
            &[
                entry("Our song", "222"),
                entry("Our song", "999"),
                entry("by title", "333"),
            ],
            &folder,
        );
        let ids: Vec<_> = rows.iter().map(|r| r.library_id.as_deref()).collect();
        assert_eq!(ids, [Some("two"), None, Some("three")]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
