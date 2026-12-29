//! Find media: pictures and videos from Pixabay and Pexels, and lessons
//! from Lessons.church. What is picked is downloaded into the operator's
//! own files, so it plays without the internet.

use crate::language::{t, tf};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use gpui::{
    Context, Div, ElementId, Focusable, FontWeight, ObjectFit, RenderImage, Stateful, Task, Window,
    div, img, prelude::*, px,
};
use lucerna_import::online::{self, Found, Place};

use crate::{
    fetch::{self, Progress},
    find_lessons::Lessons,
    folders,
    icons::icon,
    operator::OperatorWindow,
    scrollbar::Scrolls,
    text_edit::EditorEvent,
    theme,
    ui::{Field, Popover, detail, float, icon_button, pill, push_button, search_box},
};

/// How many finds come at a time.
const PAGE: usize = 30;

/// A find's width in the grid.
const TILE: f32 = 178.0;

/// The width of the side with what is picked.
pub(crate) const SIDE: f32 = 270.0;

/// Where to look.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum From {
    #[default]
    Pixabay,
    Pexels,
    Lessons,
}

impl From {
    const ALL: [From; 3] = [From::Pixabay, From::Pexels, From::Lessons];

    fn name(self) -> &'static str {
        match self {
            From::Pixabay => "Pixabay",
            From::Pexels => "Pexels",
            From::Lessons => "Lessons.church",
        }
    }

    fn place(self) -> Option<Place> {
        match self {
            From::Pixabay => Some(Place::Pixabay),
            From::Pexels => Some(Place::Pexels),
            From::Lessons => None,
        }
    }
}

/// What was looked for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    place: Place,
    videos: bool,
    words: String,
}

/// What came of it.
#[derive(Default)]
struct Finds {
    asked: Option<Asked>,
    found: Vec<Found>,
    /// How many pages of finds there are in `found`.
    pages: usize,
    /// There is nothing after these.
    all: bool,
    why_not: Option<String>,
    asking: Option<Task<()>>,
}

/// A download on its way.
pub(crate) struct Download {
    /// What to call it.
    pub(crate) name: String,
    pub(crate) progress: Arc<Progress>,
    /// Which file of how many, for a lesson.
    pub(crate) step: Option<(usize, usize)>,
    #[allow(dead_code, reason = "dropping it ends the wait")]
    pub(crate) task: Task<()>,
}

/// What the box shows. It stays when the box closes.
#[derive(Default)]
pub(crate) struct FindMedia {
    pub(crate) from: From,
    videos: bool,
    finds: Finds,
    picked: usize,
    /// Small pictures by address; `None` while they come or if they can't.
    pictures: HashMap<String, Option<Arc<RenderImage>>>,
    /// The pictures still to get. The last asked for come first: they are
    /// what is on screen.
    wanted: Vec<String>,
    coming: usize,
    pub(crate) lessons: Lessons,
    pub(crate) download: Option<Download>,
    /// What went wrong with the last download.
    pub(crate) failed: Option<String>,
    /// What the last download was, if it is here.
    pub(crate) done: Option<String>,
    /// The files here already, looked up when the box opens.
    here: HashSet<String>,
}

/// The folder for what is found.
pub(crate) fn folder() -> PathBuf {
    folders::presentations().join("Media")
}

/// Asks `asked.place` for its finds on `page`.
fn look(asked: &Asked, page: usize, key: &str) -> Result<Vec<Found>, String> {
    let words = asked.words.clone();
    let (address, query, header) = match (asked.place, asked.videos) {
        (Place::Pixabay, videos) => (
            if videos {
                "https://pixabay.com/api/videos/"
            } else {
                "https://pixabay.com/api/"
            },
            vec![
                ("q", words.chars().take(100).collect()),
                ("safesearch", "true".into()),
                ("per_page", PAGE.to_string()),
                ("page", page.to_string()),
            ],
            None,
        ),
        (Place::Pexels, videos) => (
            if videos {
                "https://api.pexels.com/videos/search"
            } else {
                "https://api.pexels.com/v1/search"
            },
            vec![
                ("query", words),
                ("orientation", "landscape".into()),
                ("per_page", PAGE.to_string()),
                ("page", page.to_string()),
            ],
            Some("Authorization"),
        ),
    };
    let mut query = query;
    if (asked.place, asked.videos) == (Place::Pixabay, false) {
        query.push(("orientation", "horizontal".into()));
    }
    let answer = fetch::ask(address, &query, header, Some(key))?;
    online::found(asked.place, asked.videos, &answer)
        .ok_or_else(|| t("The answer can\u{2019}t be read.").into())
}

impl OperatorWindow {
    pub(crate) fn open_find_media(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_pop(&Popover::FindMedia, cx) {
            return;
        }
        self.commit_typing(cx);
        cx.background_spawn(async { fetch::forget_old_answers() })
            .detach();
        self.look_what_is_here();
        self.drop_online_pictures(cx);
        self.ui.popover = Some(Popover::FindMedia);
        if self.ui.find_media.from == From::Lessons {
            self.load_lessons(cx);
        }
        let handle = self.online_search.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    fn look_what_is_here(&mut self) {
        self.ui.find_media.here = std::fs::read_dir(folder())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| f.file_name().into_string().ok())
            .collect();
    }

    pub(crate) fn find_media_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        if event == EditorEvent::Entered && self.ui.find_media.from != From::Lessons {
            self.look_for_media(cx);
        }
        cx.notify();
    }

    /// The operator's key for `place`.
    fn media_key(&self, place: Place, cx: &gpui::App) -> String {
        let settings = self.settings.read(cx).get();
        match place {
            Place::Pixabay => settings.pixabay_key.clone(),
            Place::Pexels => settings.pexels_key.clone(),
        }
    }

    pub(crate) fn media_key_typed(&mut self, place: Place, key: String, cx: &mut Context<Self>) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| match place {
                    Place::Pixabay => s.pixabay_key = key,
                    Place::Pexels => s.pexels_key = key,
                },
                cx,
            )
        });
        self.ui.find_media.finds = Finds::default();
        self.look_for_media(cx);
    }

    /// Looks for what is typed, in the place that is open.
    fn look_for_media(&mut self, cx: &mut Context<Self>) {
        let words = self.online_search.read(cx).text().trim().to_string();
        let Some(place) = self.ui.find_media.from.place() else {
            return;
        };
        if words.is_empty() || self.media_key(place, cx).is_empty() {
            return;
        }
        let asked = Asked {
            place,
            videos: self.ui.find_media.videos,
            words,
        };
        self.ui.find_media.picked = 0;
        self.ui.find_media.failed = None;
        self.ui.find_media.done = None;
        self.ui.find_media.finds = Finds {
            asked: Some(asked),
            ..Finds::default()
        };
        self.more_media(cx);
    }

    /// Asks for the next page of finds.
    fn more_media(&mut self, cx: &mut Context<Self>) {
        let Some(asked) = self.ui.find_media.finds.asked.clone() else {
            return;
        };
        let key = self.media_key(asked.place, cx);
        let page = self.ui.find_media.finds.pages + 1;
        let work = cx.background_spawn(async move { look(&asked, page, &key) });
        self.ui.find_media.finds.asking = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                let finds = &mut this.ui.find_media.finds;
                finds.asking = None;
                finds.why_not = None;
                match answer {
                    Ok(found) => {
                        finds.pages = page;
                        finds.all = found.len() < PAGE;
                        finds.found.extend(found);
                    }
                    Err(why) => finds.why_not = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The small picture at `address`, once it is here.
    pub(crate) fn online_picture(
        &mut self,
        address: &str,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        if address.is_empty() {
            return None;
        }
        let box_ = &mut self.ui.find_media;
        if let Some(picture) = box_.pictures.get(address) {
            return picture.clone();
        }
        box_.pictures.insert(address.to_string(), None);
        box_.wanted.push(address.to_string());
        self.fetch_pictures(cx);
        None
    }

    /// Gets the pictures that are wanted, a few at a time.
    fn fetch_pictures(&mut self, cx: &mut Context<Self>) {
        while self.ui.find_media.coming < 6
            && let Some(address) = self.ui.find_media.wanted.pop()
        {
            self.ui.find_media.coming += 1;
            let asked = address.clone();
            let work = cx.background_spawn(async move { fetch::preview(&asked) });
            cx.spawn(async move |this, cx| {
                let picture = work.await;
                let _ = this.update(cx, |this, cx| {
                    this.ui.find_media.coming -= 1;
                    this.ui.find_media.pictures.insert(address, picture);
                    this.fetch_pictures(cx);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Lets go of the small pictures once there are many.
    fn drop_online_pictures(&mut self, cx: &mut Context<Self>) {
        if self.ui.find_media.pictures.len() < 400 {
            return;
        }
        self.ui.find_media.wanted.clear();
        for (_, picture) in self.ui.find_media.pictures.drain() {
            if let Some(picture) = picture {
                cx.drop_image(picture, None);
            }
        }
    }

    /// Puts `folder` in the media library if it isn't there, and shows
    /// `file` in it.
    pub(crate) fn show_download(
        &mut self,
        folder: PathBuf,
        file: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            s.update(
                |s| {
                    if !s.media_folders.contains(&folder) {
                        s.media_folders.push(folder.clone());
                    }
                },
                cx,
            )
        });
        let folders = &self.settings.read(cx).get().media_folders;
        let place = folders.iter().position(|f| *f == folder);
        if let Some(place) = place {
            self.media_library
                .update(cx, |l, cx| l.show_new(place, file, cx));
        }
    }

    /// Keeps the box's words on a download current.
    pub(crate) fn watch_download(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let going = this.update(cx, |this, cx| {
                    cx.notify();
                    this.ui.find_media.download.is_some()
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Downloads the find that is picked.
    fn download_media(&mut self, cx: &mut Context<Self>) {
        let Some(found) = self
            .ui
            .find_media
            .finds
            .found
            .get(self.ui.find_media.picked)
            .cloned()
        else {
            return;
        };
        if self.ui.find_media.download.is_some() {
            return;
        }
        let progress = Arc::new(Progress::default());
        let file = folder().join(&found.file_name);
        let work = cx.background_spawn({
            let (progress, file, address) = (progress.clone(), file.clone(), found.file.clone());
            async move {
                std::fs::create_dir_all(folder())
                    .map_err(|e| tf("Could not make the folder: {e}", &[&e]))?;
                fetch::download(&address, &file, &progress)
            }
        });
        let stopped = progress.clone();
        let task = cx.spawn(async move |this, cx| {
            let done = work.await;
            let _ = this.update(cx, |this, cx| {
                this.ui.find_media.download = None;
                match done {
                    Ok(()) => {
                        this.look_what_is_here();
                        this.show_download(folder(), Some(file), cx);
                        this.ui.find_media.done = Some(
                            t("It is in your media, in the folder \u{201c}Media\u{201d}.").into(),
                        );
                    }
                    Err(_) if stopped.is_stopped() => {}
                    Err(why) => this.ui.find_media.failed = Some(why),
                }
                cx.notify();
            });
        });
        self.ui.find_media.failed = None;
        self.ui.find_media.done = None;
        self.ui.find_media.download = Some(Download {
            name: found.file_name,
            progress,
            step: None,
            task,
        });
        self.watch_download(cx);
        cx.notify();
    }

    /// How the download is going, with a button to stop it.
    fn download_line(&self, cx: &mut Context<Self>) -> Option<Div> {
        let box_ = &self.ui.find_media;
        if let Some(download) = &box_.download {
            let progress = download.progress.clone();
            let mut words = download.progress.words();
            if let Some((n, all)) = download.step {
                words = tf("file {n} of {all}, {words}", &[&n, &all, &words]);
            }
            return Some(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(icon("download", 16.0, theme::mist()))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(tf("{}: {words}", &[&download.name, &words])),
                    )
                    .child(
                        push_button("download-stop", None, t("Stop"), false)
                            .on_click(cx.listener(move |_, _, _, _| progress.stop())),
                    ),
            );
        }
        let (picture, color, words) = match (&box_.failed, &box_.done) {
            (Some(why), _) => ("triangle-alert", theme::alert(), why.clone()),
            (None, Some(done)) => ("check", theme::meter_green(), done.clone()),
            (None, None) => return None,
        };
        Some(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap_2()
                .child(icon(picture, 16.0, color))
                .child(div().min_w_0().truncate().child(words)),
        )
    }

    pub(crate) fn find_media_popover(&mut self, cx: &mut Context<Self>) -> Div {
        let width = (f32::from(self.viewport.width) - 48.0).min(1080.0);
        let height = (f32::from(self.viewport.height) - 230.0).clamp(240.0, 640.0);
        let from = self.ui.find_media.from;
        let mut places = div().flex().gap_2();
        for place in From::ALL {
            places = places.child(pill(place.name(), place.name(), place == from).on_click(
                cx.listener(move |this, _, _, cx| {
                    // The words for a lesson and for a picture differ.
                    let old = this.ui.find_media.from;
                    if (old == From::Lessons) != (place == From::Lessons) {
                        this.online_search.update(cx, |e, cx| e.set_text("", cx));
                    }
                    this.ui.find_media.from = place;
                    this.ui.find_media.failed = None;
                    this.ui.find_media.done = None;
                    match place {
                        From::Lessons => this.load_lessons(cx),
                        _ => this.look_for_media(cx),
                    }
                    cx.notify();
                }),
            ));
        }
        let videos = self.ui.find_media.videos;
        let mut kinds = div().flex().flex_none();
        for (id, picture, tip, on) in [
            ("find-pictures", "image", t("Pictures"), false),
            ("find-videos", "video", t("Videos"), true),
        ] {
            kinds = kinds.child(icon_button(id, picture, tip, videos == on, true).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.ui.find_media.videos = on;
                    this.look_for_media(cx);
                    cx.notify();
                }),
            ));
        }
        let stock = from.place();
        let body = match stock {
            Some(place) if self.media_key(place, cx).is_empty() => {
                self.key_wanted(place, height, cx)
            }
            Some(_) => self.media_finds(height, cx),
            None => self.lessons_view(height, cx),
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
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(places)
                    .child(search_box(&self.online_search))
                    .when(stock.is_some(), |d| {
                        d.child(kinds).child(
                            push_button("find-media-look", Some("search"), t("Search"), false)
                                .on_click(cx.listener(|this, _, _, cx| this.look_for_media(cx))),
                        )
                    }),
            )
            .child(body)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().min_w_0().children(self.download_line(cx)))
                    .child(
                        push_button("find-media-close", None, t("Close"), false).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.ui.popover = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
    }

    /// How to get a key, and the box to paste it in.
    fn key_wanted(&self, place: Place, height: f32, cx: &mut Context<Self>) -> Div {
        let (name, page) = match place {
            Place::Pixabay => ("Pixabay", "https://pixabay.com/api/docs/"),
            Place::Pexels => ("Pexels", "https://www.pexels.com/api/"),
        };
        div().h(px(height)).flex().flex_col().gap_3().py_4().child(
            div()
                .max_w(px(620.0))
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_size(px(18.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(tf("Connect {name}", &[&name])),
                )
                .when(place == Place::Pixabay, |d| {
                    d.child(tf(
                        "{name} has free pictures and videos. It wants to know who is asking, so \
                         it gives everyone a key of their own, which is free too.",
                        &[&name],
                    ))
                })
                .child(match place {
                    Place::Pixabay => t(
                        "1. Open the page and sign in, or make a free account.\n2. On the same \
                         page, look for \u{201c}Your API key\u{201d} in the first table and copy \
                         the key after it.\n3. Paste it here and press Enter.",
                    ),
                    Place::Pexels => t(
                        "Pexels gives out no new keys at the moment. If you got one earlier, \
                         paste it here and press Enter. If not, Pixabay has free pictures and \
                         videos too.",
                    ),
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            push_button(
                                "key-page",
                                Some("external-link"),
                                tf("Open {name}", &[&name]),
                                true,
                            )
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(page))),
                        )
                        .child(self.boxed_field(
                            Field::MediaKey(place),
                            "",
                            t("Paste the key here"),
                            cx,
                        )),
                ),
        )
    }

    /// The finds, and the one that is picked.
    fn media_finds(&mut self, height: f32, cx: &mut Context<Self>) -> Div {
        let from = self.ui.find_media.from;
        let picked = self.ui.find_media.picked;
        let found = self.ui.find_media.finds.found.clone();
        let mut grid = div().flex().flex_wrap().gap_2();
        for (n, one) in found.iter().enumerate() {
            let here = self.ui.find_media.here.contains(&one.file_name);
            let picture = self.online_picture(&one.preview, cx);
            grid = grid.child(
                tile(picture, px(TILE), n == picked)
                    .id(ElementId::Name(format!("found-media-{n}").into()))
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        this.ui.find_media.picked = n;
                        if e.click_count() == 2 {
                            this.download_media(cx);
                        }
                        cx.notify();
                    }))
                    .children(one.seconds.map(|s| badge(length(s)).left_1()))
                    .when(here, |d| d.child(badge(t("Downloaded").into()).right_1())),
            );
        }
        let finds = &self.ui.find_media.finds;
        let typed = self.online_search.read(cx).text().trim().to_string();
        let end = if finds.asking.is_some() {
            Some(detail(t("Looking\u{2026}")).into_any_element())
        } else if let Some(why) = &finds.why_not {
            let place = from.place();
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(detail(why.clone()))
                    .child(
                        push_button("find-media-again", None, t("Try again"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.more_media(cx))),
                    )
                    .child(
                        push_button("find-media-key", None, t("Use another key"), false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if let Some(place) = place {
                                    this.media_key_typed(place, String::new(), cx);
                                }
                                cx.notify();
                            }),
                        ),
                    )
                    .into_any_element(),
            )
        } else if finds.asked.is_none() {
            Some(
                detail(t(
                    "Type what you need, such as sunrise or cross, and press Enter.",
                ))
                .into_any_element(),
            )
        } else if found.is_empty() {
            Some(
                detail(tf("Nothing found for \u{201c}{typed}\u{201d}.", &[&typed]))
                    .into_any_element(),
            )
        } else if !finds.all {
            Some(
                push_button("find-media-more", Some("plus"), t("Show more"), false)
                    .on_click(cx.listener(|this, _, _, cx| this.more_media(cx)))
                    .into_any_element(),
            )
        } else {
            None
        };
        let list = div()
            .id("found-media")
            .flex_1()
            .min_w_0()
            .h(px(height))
            .flex()
            .flex_col()
            .gap_3()
            .scrolls_over("found-media")
            .child(grid)
            .children(end.map(|end| div().flex().child(end)));
        let side = found
            .get(picked)
            .cloned()
            .map(|one| self.found_side(&one, height, cx));
        div().flex().gap_3().child(list).children(side)
    }

    fn found_side(&mut self, found: &Found, height: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let from = self.ui.find_media.from;
        let here = self.ui.find_media.here.contains(&found.file_name);
        let busy = self.ui.find_media.download.is_some();
        let page = found.page.clone();
        let place = match from {
            From::Pexels => "https://www.pexels.com",
            _ => "https://pixabay.com",
        };
        let mut about = format!("{} \u{00d7} {}", found.size.0, found.size.1);
        if let Some(seconds) = found.seconds {
            about = tf("{}, {about}", &[&length(seconds), &about]);
        }
        let picture = self.online_picture(&found.preview, cx);
        side("found-media-side", height)
            .child(tile(picture, px(SIDE - 32.0), false))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(found.about.clone()),
            )
            .child(
                div()
                    .child(detail(tf("By {} on {}", &[&found.by, &from.name()])))
                    .child(detail(about)),
            )
            .child(if here {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon("check", 16.0, theme::meter_green()))
                    .child(t("In your media"))
                    .into_any_element()
            } else {
                push_button("found-media-get", Some("download"), t("Download"), !busy)
                    .when(busy, |d| d.opacity(0.5))
                    .on_click(cx.listener(|this, _, _, cx| this.download_media(cx)))
                    .into_any_element()
            })
            .child(
                push_button(
                    "found-media-page",
                    Some("external-link"),
                    t("Its web page"),
                    false,
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&page))),
            )
            .child(
                push_button(
                    "found-media-place",
                    None,
                    match from {
                        From::Pexels => t("Photos and videos provided by Pexels"),
                        _ => t("Pictures and videos from Pixabay"),
                    },
                    false,
                )
                .on_click(cx.listener(move |_, _, _, cx| cx.open_url(place))),
            )
    }
}

/// The right side of the box, with what is picked.
pub(crate) fn side(id: &'static str, height: f32) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(SIDE))
        .flex_none()
        .h(px(height))
        .flex()
        .flex_col()
        .items_start()
        .gap_3()
        .pl_4()
        .border_l_1()
        .border_color(theme::line_strong())
        .scrolls_over(id)
}

/// A picture from the internet, or an empty place until it is here.
pub(crate) fn tile(picture: Option<Arc<RenderImage>>, width: gpui::Pixels, on: bool) -> Div {
    let height = width * 9.0 / 16.0;
    div()
        .relative()
        .flex_none()
        .w(width)
        .h(height)
        .rounded_md()
        .overflow_hidden()
        .border_2()
        .border_color(if on {
            theme::preview_blue()
        } else {
            theme::line()
        })
        .bg(theme::output_black())
        .children(
            picture.map(|picture| img(picture).w(width).h(height).object_fit(ObjectFit::Cover)),
        )
}

/// A word or two on a picture, at its bottom.
fn badge(words: String) -> Div {
    div()
        .absolute()
        .bottom_1()
        .px_1()
        .rounded_sm()
        .bg(theme::output_black().opacity(0.75))
        .text_color(gpui::white())
        .text_size(px(11.0))
        .child(words)
}

/// "1:05".
pub(crate) fn length(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
