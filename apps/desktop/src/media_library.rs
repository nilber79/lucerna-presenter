//! The Library's media: the videos, pictures and sound files in the folders
//! the operator picks, with stills.

use crate::language::{t, tf, tr};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use gpui::{
    Context, Div, ElementId, FontWeight, ObjectFit, PathPromptOptions, RenderImage, Stateful, Task,
    div, img, prelude::*, px,
};
use image::{Frame, RgbaImage};
use lucerna_core::{MediaRef, PictureFilter};
use lucerna_storage::settings::{PlaylistItem, PlaylistSetting};

use crate::media_folders::{Inside, Tree, files_below, look_in, look_through, still_there};
use crate::web_pages::tags_key;
use crate::{
    icons::icon,
    operator::OperatorWindow,
    scrollbar::Scrolls,
    theme,
    ui::{Field, context_row, heading, icon_button, push_button, search_box},
};

/// File types the library lists besides sound: videos, then pictures.
const MEDIA_EXTENSIONS: [&str; 18] = [
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "ts", "jpg", "jpeg", "png",
    "gif", "bmp", "webp", "tif", "tiff",
];

/// Where media is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Place {
    /// The cameras and screens.
    Live,
    /// The web pages.
    Web,
    Folder(PathBuf),
}

/// How long the folders are left alone before they are read again.
const LOOK_AGAIN: Duration = Duration::from_secs(5);

/// How far a folder is to the right of the one it is in.
const INDENT: f32 = 14.0;

const STILL_WIDTH: u32 = 320;
const CARD_WIDTH: f32 = 200.0;
const FOLDER_WIDTH: f32 = 260.0;

/// A file's still, as far as it has got.
enum Still {
    Making,
    /// The picture, which sound has none of, and the length.
    Ready(Option<Arc<RenderImage>>, Option<Duration>),
    Failed,
}

/// A media file being dragged onto a slide.
#[derive(Clone)]
pub struct MediaDrag {
    pub path: PathBuf,
    image: Option<Arc<RenderImage>>,
}

/// What follows the pointer while a media file is dragged: its still.
struct MediaGhost(Option<Arc<RenderImage>>, String);

impl gpui::Render for MediaGhost {
    fn render(&mut self, _: &mut gpui::Window, _: &mut Context<Self>) -> impl IntoElement {
        let mut card = div()
            .w(px(GHOST_WIDTH))
            .h(px(GHOST_WIDTH * 9.0 / 16.0))
            .rounded_sm()
            .overflow_hidden()
            .border_2()
            .border_color(theme::preview_blue())
            .bg(theme::output_black())
            .opacity(0.9)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(11.0))
            .text_color(theme::soft_white())
            .font_family(theme::FONT);
        card = match &self.0 {
            Some(image) => card.child(
                img(image.clone())
                    .w(px(GHOST_WIDTH))
                    .h(px(GHOST_WIDTH * 9.0 / 16.0))
                    .object_fit(ObjectFit::Cover),
            ),
            None => card.child(self.1.clone()),
        };
        card
    }
}

/// What Find media is for.
const FIND_ONLINE: &str = tr!("Find pictures, videos and lessons online");

/// Width of the picture that follows the pointer while media is dragged.
const GHOST_WIDTH: f32 = 160.0;

/// The media library's state: which folder and file are chosen, and the
/// stills made so far.
pub struct MediaLibrary {
    /// What is chosen in Library, Media: the first folder until something
    /// else is.
    place: Option<Place>,
    /// What was open in Library, Media before, the last one at the end.
    been: Vec<Place>,
    /// What is open in Prepare's picker: the first folder until something
    /// is opened or closed.
    open: Option<HashSet<Place>>,
    /// The folders in Library, Media whose folders are listed below them.
    unfolded: HashSet<PathBuf>,
    pub(crate) selected: Option<PathBuf>,
    looping: bool,
    tree: Tree,
    /// The folders read last, when that was, and how long it took.
    looked: Option<(Vec<PathBuf>, Instant, Duration)>,
    looking: Option<Task<()>>,
    stills: HashMap<PathBuf, Still>,
    queue: VecDeque<PathBuf>,
    /// Stills with a filter on them.
    filtered: HashMap<(PathBuf, PictureFilter), Arc<RenderImage>>,
    /// The cameras, once listed, and the listing running now.
    cameras: Vec<String>,
    listing: Option<Task<()>>,
    working: bool,
}

impl MediaLibrary {
    pub fn new() -> Self {
        MediaLibrary {
            place: None,
            been: Vec::new(),
            open: None,
            unfolded: HashSet::new(),
            selected: None,
            looping: true,
            tree: Tree::new(),
            looked: None,
            looking: None,
            stills: HashMap::new(),
            queue: VecDeque::new(),
            filtered: HashMap::new(),
            cameras: Vec::new(),
            listing: None,
            working: false,
        }
    }

    /// What is in `folder`, read now if it hasn't been yet.
    fn inside(&mut self, folder: &Path) -> &Inside {
        self.tree
            .entry(folder.to_path_buf())
            .or_insert_with(|| look_in(folder))
    }

    /// Reads `folders` and everything inside them beside the show, unless
    /// that was just done. Called whenever they are shown, so new files and
    /// folders turn up by themselves.
    pub(crate) fn look(&mut self, folders: &[PathBuf], cx: &mut Context<Self>) {
        let fresh = self.looked.as_ref().is_some_and(|(of, at, took)| {
            // A slow drive gets more rest.
            of == folders && at.elapsed() < LOOK_AGAIN.max(*took * 20)
        });
        if fresh || self.looking.is_some() || folders.is_empty() {
            return;
        }
        let folders = folders.to_vec();
        let read = cx.background_spawn(async move {
            let start = Instant::now();
            let tree = look_through(&folders);
            (folders, tree, start.elapsed())
        });
        self.looking = Some(cx.spawn(async move |this, cx| {
            let (folders, tree, took) = read.await;
            let _ = this.update(cx, |this, cx| {
                this.looking = None;
                this.looked = Some((folders, Instant::now(), took));
                if this.tree != tree {
                    this.tree = tree;
                    cx.notify();
                }
            });
        }));
    }

    /// The files in `folders` and the folders inside them, as far as they
    /// have been read.
    pub(crate) fn all_files(&mut self, folders: &[PathBuf]) -> Vec<PathBuf> {
        for folder in folders {
            self.inside(folder);
        }
        files_below(&self.tree, folders)
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        self.looked = None;
        self.list_cameras(cx);
        cx.notify();
    }

    /// Opens `folder`, read again, with `file` chosen.
    pub(crate) fn show_new(
        &mut self,
        folder: PathBuf,
        file: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.tree.remove(&folder);
        self.looked = None;
        let place = Place::Folder(folder);
        self.open.get_or_insert_default().insert(place.clone());
        self.place = Some(place);
        self.selected = file;
        cx.notify();
    }

    /// The still for `path`, starting to make it if needed.
    fn still(&mut self, path: &Path, cx: &mut Context<Self>) -> Option<&Still> {
        if !self.stills.contains_key(path) {
            self.stills.insert(path.to_path_buf(), Still::Making);
            self.queue.push_back(path.to_path_buf());
            self.work(cx);
        }
        self.stills.get(path)
    }

    /// The still for `path` once it is made, starting to make it if needed.
    pub(crate) fn still_image(
        &mut self,
        path: &Path,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        match self.still(path, cx) {
            Some(Still::Ready(image, _)) => image.clone(),
            _ => None,
        }
    }

    /// The still for `path` with `filter` on it.
    pub(crate) fn still_with(
        &mut self,
        path: &Path,
        filter: PictureFilter,
        cx: &mut Context<Self>,
    ) -> Option<Arc<RenderImage>> {
        let still = self.still_image(path, cx)?;
        if filter.is_none() {
            return Some(still);
        }
        let key = (path.to_path_buf(), filter);
        if let Some(image) = self.filtered.get(&key) {
            return Some(image.clone());
        }
        // Trying filters makes many; the ones in use are quickly remade.
        if self.filtered.len() > 200 {
            for (_, image) in self.filtered.drain() {
                cx.drop_image(image, None);
            }
        }
        let size = still.size(0);
        let (width, height, pixels) = lucerna_media::filtered(
            i32::from(size.width) as u32,
            i32::from(size.height) as u32,
            still.as_bytes(0)?,
            &filter,
        );
        let image = Arc::new(RenderImage::new([Frame::new(RgbaImage::from_raw(
            width, height, pixels,
        )?)]));
        self.filtered.insert(key, image.clone());
        Some(image)
    }

    /// Looks for cameras, beside the show.
    fn list_cameras(&mut self, cx: &mut Context<Self>) {
        if self.listing.is_some() {
            return;
        }
        let list = cx.background_spawn(async { lucerna_media::cameras() });
        self.listing = Some(cx.spawn(async move |this, cx| {
            let found = list.await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(found) => this.cameras = found,
                    Err(error) => eprintln!("Could not list the cameras: {error}"),
                }
                this.listing = None;
                cx.notify();
            });
        }));
    }

    /// Opens `place` in Library, Media.
    fn open_place(&mut self, place: Place, cx: &mut Context<Self>) {
        self.selected = None;
        self.prepare(&place, cx);
        if let Place::Folder(folder) = &place {
            // What is in it, and where it is, shows in the list at the left.
            self.unfolded
                .extend(folder.ancestors().map(Path::to_path_buf));
        }
        self.place = Some(place);
        cx.notify();
    }

    /// Opens `place` from `here`, which the back button then goes to.
    fn go_to_place(&mut self, place: Place, here: Option<Place>, cx: &mut Context<Self>) {
        if here.as_ref() == Some(&place) {
            return;
        }
        self.been.extend(here);
        self.open_place(place, cx);
    }

    /// Opens what was open before.
    fn go_back(&mut self, cx: &mut Context<Self>) {
        if let Some(place) = self.been.pop() {
            self.open_place(place, cx);
        }
    }

    /// Finds out what `place` needs to be shown.
    fn prepare(&mut self, place: &Place, cx: &mut Context<Self>) {
        match place {
            Place::Live => self.list_cameras(cx),
            Place::Web if crate::web_pages::check_needed() => lucerna_media::check_account(),
            Place::Web | Place::Folder(_) => {}
        }
    }

    /// Opens `place` in Prepare's picker, or closes it.
    fn toggle_place(&mut self, place: Place, folders: &[PathBuf], cx: &mut Context<Self>) {
        let mut open = self.opened(folders);
        if !open.remove(&place) {
            self.prepare(&place, cx);
            open.insert(place);
        }
        self.open = Some(open);
        cx.notify();
    }

    /// What is open in Prepare's picker.
    fn opened(&self, folders: &[PathBuf]) -> HashSet<Place> {
        self.open.clone().unwrap_or_else(|| {
            folders
                .first()
                .cloned()
                .map(Place::Folder)
                .into_iter()
                .collect()
        })
    }

    /// Lists the folders inside `folder` in Library, Media, or stops that.
    fn toggle_unfolded(&mut self, folder: &Path, cx: &mut Context<Self>) {
        if !self.unfolded.remove(folder) {
            self.unfolded.insert(folder.to_path_buf());
        }
        cx.notify();
    }

    /// Forgets the chosen file.
    pub(crate) fn deselect(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        cx.notify();
    }

    /// Makes stills one at a time, off the UI thread.
    fn work(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        let Some(path) = self.queue.pop_front() else {
            return;
        };
        self.working = true;
        let task = cx.background_spawn({
            let path = path.clone();
            async move { make_still(&path) }
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                let still = match result {
                    Some((picture, duration)) => Still::Ready(
                        picture
                            .and_then(|(width, height, bgra)| {
                                RgbaImage::from_raw(width, height, bgra)
                            })
                            .map(|buffer| Arc::new(RenderImage::new([Frame::new(buffer)]))),
                        duration,
                    ),
                    None => Still::Failed,
                };
                this.stills.insert(path, still);
                this.working = false;
                this.work(cx);
                cx.notify();
            });
        })
        .detach();
    }
}

/// How media shows where it is listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    /// In Prepare: drag it onto a slide.
    Drag,
    /// In the Library: click it to choose what to do with it.
    Choose,
}

/// A row of Prepare's picker.
struct PickerRow {
    depth: usize,
    place: Place,
    what: RowIs,
}

enum RowIs {
    Name {
        name: String,
        count: usize,
        on: bool,
    },
    Files(Vec<PathBuf>),
}

impl PickerRow {
    fn new(depth: usize, place: Place, what: RowIs) -> Self {
        PickerRow { depth, place, what }
    }
}

/// What the picker still has to list.
enum ToList {
    Place(usize, Place, String),
    Row(PickerRow),
}

impl OperatorWindow {
    /// Prepare's media: the library's folders, each opening in place, with
    /// files to drag onto a slide.
    pub(crate) fn media_picker(&self, hint: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let folders = self.settings.read(cx).get().media_folders.clone();
        let query = self.show_search.read(cx).text().trim().to_lowercase();
        self.media_library.update(cx, |l, cx| l.look(&folders, cx));
        let rows = self.picker_rows(&folders, &query, cx);
        let mut list = div().flex().flex_col().gap(px(2.0));
        let found = !rows.is_empty();
        for (n, row) in rows.into_iter().enumerate() {
            let before = px(8.0 + INDENT * row.depth as f32);
            let place = row.place;
            list = match row.what {
                RowIs::Files(files) => {
                    let inside = if files.is_empty() {
                        crate::ui::detail(match place {
                            Place::Live => t(NO_LIVE),
                            Place::Web => t("No web pages yet. Add them in Library, Media."),
                            Place::Folder(_) => {
                                t("No videos, pictures or sound files in this folder.")
                            }
                        })
                    } else {
                        self.media_files(&files, &format!("pick-{n}"), Use::Drag, cx)
                    };
                    list.child(inside.pl(before + px(8.0)).pb_2())
                }
                RowIs::Name { name, count, on } => {
                    let picture = match place {
                        Place::Live => "camera",
                        Place::Web => "globe",
                        Place::Folder(_) if on => "folder-open",
                        Place::Folder(_) => "folder",
                    };
                    let folders = folders.clone();
                    list.child(
                        div()
                            .id(("pick-folder", n))
                            .flex()
                            .items_center()
                            .gap_2()
                            .pl(before)
                            .pr_2()
                            .h(px(36.0))
                            .rounded_md()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::raised()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.media_library.update(cx, |l, cx| {
                                    l.toggle_place(place.clone(), &folders, cx)
                                });
                            }))
                            .child(icon(
                                if on { "chevron-down" } else { "chevron-right" },
                                14.0,
                                theme::mist(),
                            ))
                            .child(icon(picture, 17.0, theme::mist()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(name),
                            )
                            .child(crate::ui::detail(format!("{count}")).flex_none()),
                    )
                }
            };
        }
        if folders.is_empty() && query.is_empty() {
            list = list.child(
                crate::ui::detail(t("No media folders yet. Add one in Library, Media.")).p_2(),
            );
        } else if !found {
            list = list.child(crate::ui::detail(t("Nothing matches.")).p_2());
        }
        div()
            .id("media-picker")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(search_box(&self.show_search).flex_1())
                    .child(self.media_look(cx))
                    .child(
                        icon_button("media-find-online", "globe", t(FIND_ONLINE), false, true)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_find_media(window, cx)),
                            ),
                    )
                    .child(crate::present::info("media-picker-info", hint)),
            )
            .child(
                div()
                    .id("media-picker-list")
                    .flex_1()
                    .min_h_0()
                    .px_2()
                    .scrolls("media-picker-list")
                    .child(list),
            )
    }

    /// The rows of Prepare's picker: the folders, and under an open one its
    /// folders and then its files. A search looks everywhere, and lists each
    /// folder that has a find.
    fn picker_rows(
        &self,
        folders: &[PathBuf],
        query: &str,
        cx: &mut Context<Self>,
    ) -> Vec<PickerRow> {
        let mut rows = Vec::new();
        let open = self.media_library.read(cx).opened(folders);
        let mut seen = HashSet::new();
        // What is still to come, the next one last.
        let mut next: Vec<ToList> = folders
            .iter()
            .map(|f| ToList::Place(0, Place::Folder(f.clone()), folder_name(f)))
            .chain([
                ToList::Place(0, Place::Live, t("Cameras and screens").to_string()),
                ToList::Place(0, Place::Web, t("Web pages").to_string()),
            ])
            .collect();
        next.reverse();
        while let Some(part) = next.pop() {
            let (depth, place, name) = match part {
                ToList::Place(depth, place, name) => (depth, place, name),
                ToList::Row(row) => {
                    rows.push(row);
                    continue;
                }
            };
            let files = self.found_in(self.media_in(&place, cx), query, cx);
            let inside = match &place {
                Place::Folder(f) => self
                    .media_library
                    .update(cx, |l, _| l.inside(f).folders.clone()),
                Place::Live | Place::Web => Vec::new(),
            };
            if !query.is_empty() {
                // A folder can be in the library twice: by itself and with
                // the one it is in.
                if let Place::Folder(f) = &place
                    && !seen.insert(f.clone())
                {
                    continue;
                }
                next.extend(inside.into_iter().rev().map(|f| {
                    let name = format!("{name} / {}", folder_name(&f));
                    ToList::Place(0, Place::Folder(f), name)
                }));
                if !files.is_empty() {
                    let what = RowIs::Name {
                        name,
                        count: files.len(),
                        on: true,
                    };
                    rows.push(PickerRow::new(0, place.clone(), what));
                    rows.push(PickerRow::new(0, place, RowIs::Files(files)));
                }
                continue;
            }
            let on = open.contains(&place);
            let count = match &place {
                Place::Folder(f) => {
                    files_below(&self.media_library.read(cx).tree, std::slice::from_ref(f)).len()
                }
                Place::Live | Place::Web => files.len(),
            };
            let what = RowIs::Name { name, count, on };
            rows.push(PickerRow::new(depth, place.clone(), what));
            if on {
                // Its files come after its folders. One with only folders in
                // it isn't empty.
                if !files.is_empty() || inside.is_empty() {
                    let files = PickerRow::new(depth, place, RowIs::Files(files));
                    next.push(ToList::Row(files));
                }
                next.extend(
                    inside
                        .into_iter()
                        .rev()
                        .map(|f| (folder_name(&f), f))
                        .map(|(name, f)| ToList::Place(depth + 1, Place::Folder(f), name)),
                );
            }
        }
        rows
    }

    /// Opens Find media.
    fn find_online(&self, cx: &mut Context<Self>) -> Div {
        div().flex().child(
            crate::ui::push_button("media-find", Some("search"), t("Find online"), false)
                .tooltip(|_, cx| crate::present::tooltip_view(t(FIND_ONLINE).into(), cx))
                .on_click(cx.listener(|this, _, window, cx| this.open_find_media(window, cx))),
        )
    }

    /// Tiles or a list, for media everywhere.
    fn media_look(&self, cx: &mut Context<Self>) -> Div {
        let as_list = self.settings.read(cx).get().media_as_list;
        let mut row = div().flex().flex_none();
        for (id, picture, tip, list) in [
            ("media-tiles", "layout-grid", t("Show pictures"), false),
            ("media-list", "list", t("Show a list with lengths"), true),
        ] {
            row = row.child(
                icon_button(id, picture, tip, as_list == list, true)
                    .size(px(30.0))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings
                            .update(cx, |s, cx| s.update(|s| s.media_as_list = list, cx));
                        cx.notify();
                    })),
            );
        }
        row
    }

    /// `files` as tiles or as a list.
    fn media_files(
        &self,
        files: &[PathBuf],
        id: &str,
        purpose: Use,
        cx: &mut Context<Self>,
    ) -> Div {
        let as_list = self.settings.read(cx).get().media_as_list;
        let library = self.media_library.clone();
        let selected = library.read(cx).selected.clone();
        let mut all = if as_list {
            div().flex().flex_col()
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap(px(if purpose == Use::Drag { 8.0 } else { 12.0 }))
        };
        if as_list && purpose == Use::Choose {
            all = all.child(
                div()
                    .flex()
                    .gap_3()
                    .px_2()
                    .pb_1()
                    .border_b_1()
                    .border_color(theme::line())
                    .child(div().w(px(56.0)).flex_none())
                    .child(heading(t("Name")).flex_1())
                    .child(heading(t("Kind")).w(px(90.0)).flex_none())
                    .child(heading(t("Length")).w(px(64.0)).flex_none().text_right()),
            );
        }
        for (n, path) in files.iter().enumerate() {
            let (image, duration, failed) = library.update(cx, |l, cx| match l.still(path, cx) {
                Some(Still::Ready(image, duration)) => (image.clone(), *duration, false),
                Some(Still::Failed) => (None, None, true),
                _ => (None, None, false),
            });
            let on = purpose == Use::Choose && selected.as_deref() == Some(path.as_path());
            let width = match (as_list, purpose) {
                (true, _) => 56.0,
                // Two beside each other in the dock.
                (false, Use::Drag) => {
                    let dock = if self.screen == crate::operator::Screen::Library {
                        crate::library_screen::PICK_WIDTH
                    } else {
                        self.dock_width(crate::docks::Dock::PrepareLeft, cx)
                    };
                    ((dock - 54.0) / 2.0 - 12.0).floor().max(100.0)
                }
                (false, Use::Choose) => CARD_WIDTH,
            };
            let height = width * 9.0 / 16.0;
            let drag = MediaDrag {
                path: path.clone(),
                image: image.clone(),
            };
            let still = div()
                .w(px(width))
                .h(px(height))
                .flex_none()
                .rounded_sm()
                .overflow_hidden()
                .bg(theme::output_black())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.0))
                .text_color(theme::slate())
                .map(|d| match image {
                    Some(image) => d.child(
                        img(image)
                            .w(px(width))
                            .h(px(height))
                            .object_fit(ObjectFit::Contain),
                    ),
                    None if failed && !is_live(path) && !is_web(path) && !is_sound(path) => {
                        d.child(if as_list { "" } else { t("No picture") })
                    }
                    None => d.child(waiting(path, if as_list { 18.0 } else { 28.0 })),
                });
            let name = self
                .name_in_list(
                    &Field::WebPageName(path.to_string_lossy().into_owned()),
                    &file_name(path),
                )
                .flex_1()
                .min_w_0();
            let time = duration.map(length).unwrap_or_default();
            let card = div()
                .id(ElementId::Name(format!("{id}-file-{n}").into()))
                .rounded_md()
                .text_size(px(12.0));
            let card = if as_list {
                card.w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py(px(3.0))
                    .when(on, |d| d.bg(theme::selected()))
                    .when(!on, |d| d.hover(|s| s.bg(theme::raised())))
                    .child(still)
                    .child(name)
                    .when(purpose == Use::Choose && is_web(path), |d| {
                        d.child(self.address_in_list(path, n, cx).flex_1().min_w_0())
                    })
                    .when(purpose == Use::Choose, |d| {
                        d.child(
                            div()
                                .w(px(90.0))
                                .flex_none()
                                .text_color(theme::mist())
                                .child(kind(path)),
                        )
                    })
                    .child(
                        div()
                            .when(purpose == Use::Choose, |d| d.w(px(64.0)))
                            .flex_none()
                            .text_right()
                            .text_color(theme::mist())
                            .child(time),
                    )
            } else {
                card.w(px(width + 12.0))
                    .p(px(5.0))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .border_1()
                    .border_color(if on {
                        theme::preview_blue()
                    } else if purpose == Use::Choose {
                        theme::line()
                    } else {
                        gpui::transparent_black()
                    })
                    .hover(|s| s.border_color(theme::mist()))
                    .bg(theme::deep_navy())
                    .child(still)
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_2()
                            .child(name)
                            .child(div().text_color(theme::mist()).child(time)),
                    )
                    .children(
                        (purpose == Use::Choose && is_web(path))
                            .then(|| self.address_in_list(path, n, cx)),
                    )
            };
            all = all.child(match purpose {
                Use::Drag => {
                    let full = file_name(path);
                    let add = path.clone();
                    let playlists = self.screen == crate::operator::Screen::Library;
                    card.cursor_grab()
                        .when(playlists, |d| {
                            d.on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                if e.click_count() == 2 {
                                    this.add_to_open_playlist(add.clone(), cx);
                                }
                            }))
                        })
                        .when(!playlists && crate::run_list::can_be_a_row(path), |d| {
                            let path = path.clone();
                            d.on_mouse_down(
                                gpui::MouseButton::Right,
                                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                    this.media_file_menu(&path, e.position, cx)
                                }),
                            )
                        })
                        .tooltip(move |_, cx| crate::present::tooltip_view(full.clone(), cx))
                        .on_drag(drag, |drag, _, _, cx| {
                            let name = file_name(&drag.path);
                            let image = drag.image.clone();
                            cx.new(|_| MediaGhost(image, name))
                        })
                }
                Use::Choose => {
                    let picked = path.clone();
                    card.cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let picked = picked.clone();
                            this.pick_song_file(&picked, cx);
                            this.media_library.update(cx, |l, cx| {
                                l.selected = Some(picked);
                                cx.notify();
                            });
                        }))
                        .when(is_web(path), |d| {
                            let path = path.to_string_lossy().into_owned();
                            d.on_mouse_down(
                                gpui::MouseButton::Right,
                                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                    this.web_page_menu(&path, e.position, cx)
                                }),
                            )
                        })
                        .when(!is_web(path) && crate::run_list::can_be_a_row(path), |d| {
                            let path = path.clone();
                            d.on_mouse_down(
                                gpui::MouseButton::Right,
                                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                    this.media_file_menu(&path, e.position, cx)
                                }),
                            )
                        })
                }
            });
        }
        all
    }
}

/// What kind of media `path` is, for the list.
pub(crate) fn kind(path: &Path) -> &'static str {
    let text = path.to_string_lossy();
    if text.starts_with(lucerna_media::CAMERA) {
        t("Camera")
    } else if is_live(path) {
        t("Screen")
    } else if lucerna_media::is_lyric_video(&text) {
        t("Lyric video")
    } else if is_web(path) {
        t("Web page")
    } else if is_sound(path) {
        t("Sound")
    } else if crate::media::is_image(&text) {
        t("Picture")
    } else {
        t("Video")
    }
}

/// What the cameras and screens page says with nothing on it.
const NO_LIVE: &str = tr!("No cameras found. Plug one in and click Look again.");

impl OperatorWindow {
    /// The files whose names have `query` in them. Web pages are found by
    /// their address and tags too.
    fn found_in(&self, files: Vec<PathBuf>, query: &str, cx: &Context<Self>) -> Vec<PathBuf> {
        files
            .into_iter()
            .filter(|f| self.media_fits(f, query, cx))
            .collect()
    }

    /// Whether `query`, in lower case, is in what a file is called.
    pub(crate) fn media_fits(&self, file: &Path, query: &str, cx: &gpui::App) -> bool {
        if query.is_empty() || file_name(file).to_lowercase().contains(query) {
            return true;
        }
        let address = file.to_string_lossy();
        crate::web_pages::is_web(&address)
            && (address.to_lowercase().contains(query)
                || self
                    .design_tags(&tags_key(&address), cx)
                    .iter()
                    .any(|t| t.to_lowercase().contains(query)))
    }

    /// What is open in Library, Media. None if no folder is there yet.
    fn open_media(&self, folders: &[PathBuf], cx: &Context<Self>) -> Option<Place> {
        let library = self.media_library.read(cx);
        match &library.place {
            Some(Place::Folder(chosen)) => still_there(&library.tree, folders, chosen),
            Some(place) => return Some(place.clone()),
            None => None,
        }
        .or_else(|| folders.first().cloned())
        .map(Place::Folder)
    }

    /// The media at `place`.
    fn media_in(&self, place: &Place, cx: &mut Context<Self>) -> Vec<PathBuf> {
        match place {
            Place::Live => {
                let cameras = self.media_library.read(cx).cameras.clone();
                let screens = self.outputs.read(cx).displays();
                cameras
                    .iter()
                    .map(|name| format!("{}{name}", lucerna_media::CAMERA))
                    .chain(
                        screens
                            .iter()
                            .map(|d| format!("{}{}#{}", crate::media::SCREEN, d.key, d.name)),
                    )
                    .map(PathBuf::from)
                    .collect()
            }
            Place::Web => self
                .web_addresses(cx)
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            Place::Folder(f) => self
                .media_library
                .update(cx, |l, _| l.inside(f).files.clone()),
        }
    }
}

/// A small picture's width, height and BGRA pixels, as GPUI wants them.
type StillPixels = (u32, u32, Vec<u8>);

/// A small picture of a video or image file, and the length of a video or
/// sound file.
fn make_still(path: &Path) -> Option<(Option<StillPixels>, Option<Duration>)> {
    if is_live(path) || is_web(path) {
        return None;
    }
    if is_sound(path) {
        return Some((None, lucerna_media::length(&path.to_string_lossy())));
    }
    if crate::media::is_image(&path.to_string_lossy()) {
        let picture = image::open(path).ok()?;
        let small = picture.thumbnail(STILL_WIDTH, STILL_WIDTH).to_rgba8();
        let (width, height) = small.dimensions();
        let mut bgra = small.into_raw();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        return Some((Some((width, height, bgra)), None));
    }
    let t = lucerna_media::thumbnail(&path.to_string_lossy(), STILL_WIDTH).ok()?;
    Some((Some((t.width, t.height, t.bgra)), t.duration))
}

/// The video, picture and sound files directly in `folder`, by name.
pub(crate) fn list_media(folder: &Path) -> Vec<PathBuf> {
    look_in(folder).files
}

/// Whether a file's name says it is a video, a picture or a sound.
pub(crate) fn is_media(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| MEDIA_EXTENSIONS.contains(&e.to_lowercase().as_str()))
        || crate::music::is_audio(&path.to_string_lossy())
}

fn is_sound(path: &Path) -> bool {
    crate::music::is_audio(&path.to_string_lossy())
}

/// What stands where a still will be, or what sound files show.
fn waiting(path: &Path, size: f32) -> gpui::AnyElement {
    if is_sound(path) || is_live(path) || is_web(path) {
        let name = crate::background_bar::file_icon(&path.to_string_lossy());
        icon(name, size, theme::mist()).into_any_element()
    } else {
        "\u{2026}".into_any_element()
    }
}

fn is_live(path: &Path) -> bool {
    lucerna_core::is_live(&path.to_string_lossy())
}

fn is_web(path: &Path) -> bool {
    crate::web_pages::is_web(&path.to_string_lossy())
}

fn file_name(path: &Path) -> String {
    if is_live(path) || is_web(path) {
        return crate::background_bar::media_name(&path.to_string_lossy());
    }
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Whether `path` is in the folder where Lucerna keeps what it downloads.
/// Only that can be deleted here; other folders are the operator's.
pub(crate) fn is_own(path: &Path) -> bool {
    let own = crate::find_media::folder();
    path != own && path.starts_with(&own)
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn length(duration: Duration) -> String {
    let secs = duration.as_secs();
    format!("{}:{:02}", secs / 60, secs % 60)
}

impl OperatorWindow {
    /// The Media screen.
    pub(crate) fn media_screen(&mut self, cx: &mut Context<Self>) -> Div {
        let folders = self.settings.read(cx).get().media_folders.clone();
        self.media_library.update(cx, |l, cx| l.look(&folders, cx));
        let place = self.open_media(&folders, cx);
        let side = self.media_side(cx);
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .child(self.media_folders(&folders, place.as_ref(), cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(self.media_grid(place.as_ref(), cx)),
            )
            .children(side)
    }

    fn media_folders(
        &self,
        folders: &[PathBuf],
        selected: Option<&Place>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut list = div().flex().flex_col().gap_1();
        // The folders, each with the ones inside it below it when those are
        // listed. The next one is last.
        let mut next: Vec<(usize, usize, PathBuf)> = folders
            .iter()
            .enumerate()
            .map(|(n, f)| (n, 0, f.clone()))
            .rev()
            .collect();
        let mut row = 0usize;
        while let Some((index, depth, folder)) = next.pop() {
            let on = selected == Some(&Place::Folder(folder.clone()));
            let (inside, unfolded) = self.media_library.update(cx, |l, _| {
                (
                    l.inside(&folder).folders.clone(),
                    l.unfolded.contains(&folder),
                )
            });
            let has_more = !inside.is_empty();
            if unfolded {
                next.extend(inside.into_iter().rev().map(|f| (index, depth + 1, f)));
            }
            row += 1;
            let (open, unfold, menu) = (folder.clone(), folder.clone(), folder.clone());
            let whole = folder.display().to_string();
            list = list.child(
                div()
                    .id(("media-folder", row))
                    .flex()
                    .items_center()
                    .gap_1()
                    .pl(px(4.0 + INDENT * depth as f32))
                    .pr_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::line()))
                    .hover(|s| s.bg(theme::raised()))
                    // Where it is, since folders can have the same name.
                    .tooltip(move |_, cx| crate::present::tooltip_view(whole.clone(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.visit(Place::Folder(open.clone()), cx)
                    }))
                    .when(is_own(&folder), |d| {
                        d.on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                this.media_folder_menu(&menu, e.position, cx)
                            }),
                        )
                    })
                    // Without folders inside there is only its room, so that
                    // the names stand in line.
                    .child(
                        div()
                            .id(("media-folder-more", row))
                            .size(px(20.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .when(has_more, |d| {
                                d.hover(|s| s.bg(theme::line_strong()))
                                    .tooltip(move |_, cx| {
                                        let tip = if unfolded {
                                            t("Hide the folders inside")
                                        } else {
                                            t("Show the folders inside")
                                        };
                                        crate::present::tooltip_view(tip.into(), cx)
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.media_library
                                            .update(cx, |l, cx| l.toggle_unfolded(&unfold, cx));
                                    }))
                                    .child(icon(
                                        if unfolded {
                                            "chevron-down"
                                        } else {
                                            "chevron-right"
                                        },
                                        14.0,
                                        theme::mist(),
                                    ))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(if on {
                                theme::soft_white()
                            } else {
                                theme::mist()
                            })
                            .child(folder_name(&folder)),
                    )
                    .children((depth == 0).then(|| {
                        div()
                            .id(("media-folder-remove", index))
                            .px_1()
                            .text_size(px(12.0))
                            .text_color(theme::slate())
                            .hover(|s| s.text_color(theme::soft_white()))
                            .tooltip(|_, cx| {
                                crate::present::tooltip_view(
                                    t("Take this folder out of the library. The files stay where \
                                     they are.")
                                    .into(),
                                    cx,
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.settings.update(cx, |s, cx| {
                                    s.update(
                                        |s| {
                                            if index < s.media_folders.len() {
                                                s.media_folders.remove(index);
                                            }
                                        },
                                        cx,
                                    )
                                });
                                this.media_library.update(cx, |l, _| l.place = None);
                            }))
                            .child("\u{00d7}")
                    })),
            );
        }
        let source = |id: &'static str, place: Place, picture, label: &'static str| {
            let on = selected == Some(&place);
            div()
                .id(id)
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded_md()
                .cursor_pointer()
                .when(on, |d| d.bg(theme::line()))
                .hover(|s| s.bg(theme::raised()))
                .text_color(if on {
                    theme::soft_white()
                } else {
                    theme::mist()
                })
                .on_click(cx.listener(move |this, _, _, cx| this.visit(place.clone(), cx)))
                .child(crate::icons::icon(picture, 16.0, theme::mist()))
                .child(label)
        };
        let sources = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(source(
                "media-live",
                Place::Live,
                "camera",
                t("Cameras and screens"),
            ))
            .child(source("media-web", Place::Web, "globe", t("Web pages")));
        let clips = crate::demo::clips_dir();
        let offer_clips = clips.is_dir()
            && !folders
                .iter()
                .any(|f| f.canonicalize().ok() == clips.canonicalize().ok());
        div()
            .id("media-folders")
            .w(px(FOLDER_WIDTH))
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .px_4()
            .py_5()
            .border_r_1()
            .border_color(theme::line())
            .scrolls("media-folders")
            .child(heading(t("Sources")))
            .child(sources)
            .child(self.find_online(cx))
            .child(div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading(t("Folders")))
                    .child(crate::present::info(
                        "media-folders-info",
                        t("Add the folders where you keep backgrounds and videos. Lucerna doesn't copy \
                         or move the files."),
                    )))
            .child(list)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        push_button("media-add-folder", Some("plus"), t("Add folder"), false)
                            .on_click(cx.listener(|this, _, _, cx| add_folder(this, cx)))
                    )
                    .children(offer_clips.then(|| {
                        push_button("media-add-clips", Some("plus"), t("Test clips"), false).on_click(cx.listener(move |this, _, _, cx| {
                            let clips = crate::demo::clips_dir();
                            let clips = clips.canonicalize().unwrap_or(clips);
                            this.settings
                                .update(cx, |s, cx| s.update(|s| s.media_folders.push(clips), cx));
                        }))
                    }))
                    .child(
                        push_button("media-rescan", Some("refresh-cw"), t("Look again"), false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.media_library.update(cx, |l, cx| l.rescan(cx));
                            }))
                    ),
            )
    }

    fn media_grid(&self, place: Option<&Place>, cx: &mut Context<Self>) -> Stateful<Div> {
        let (live, web) = (place == Some(&Place::Live), place == Some(&Place::Web));
        let folder = match place {
            Some(Place::Folder(f)) => Some(f.as_path()),
            _ => None,
        };
        let files = place.map(|p| self.media_in(p, cx)).unwrap_or_default();
        let inside = folder.map_or_else(Vec::new, |f| {
            self.media_library
                .update(cx, |l, _| l.inside(f).folders.clone())
        });
        let query = self.show_search.read(cx).text().trim().to_lowercase();
        // A search looks in the folders inside this one too.
        let searched = match folder {
            Some(f) if !query.is_empty() => {
                files_below(&self.media_library.read(cx).tree, &[f.to_path_buf()])
            }
            _ => files.clone(),
        };
        let mut shown = self.found_in(searched, &query, cx);
        let mut tags = None;
        if web {
            shown.retain(|p| self.has_picked_tag(&tags_key(&p.to_string_lossy()), cx));
            let all = files
                .iter()
                .flat_map(|p| self.design_tags(&tags_key(&p.to_string_lossy()), cx))
                .collect();
            tags = self.tag_filter(all, cx);
        }
        let only_folders = files.is_empty() && !inside.is_empty();
        let empty = files.is_empty() && inside.is_empty();
        let nothing_found = shown.is_empty() && !empty && (!query.is_empty() || web);
        let grid = self.media_files(&shown, "media", Use::Choose, cx);
        let header = match folder {
            Some(_) => String::new(),
            None if live => t("Cameras and screens").into(),
            None if web => t("Web pages and lyric videos").into(),
            None => t("No folders yet").into(),
        };
        div()
            .id("media-grid")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .scrolls("media-grid")
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.media_ways(folder, cx))
                    .child(match folder {
                        Some(folder) => self.media_trail(folder, files.len(), cx),
                        None => crate::ui::big_name()
                            .flex_1()
                            .min_w(px(160.0))
                            .truncate()
                            .child(header),
                    })
                    .child(
                        div()
                            .w(px(220.0))
                            .min_w(px(100.0))
                            .child(search_box(&self.show_search)),
                    )
                    .child(self.media_look(cx))
                    .children(folder.filter(|_| !files.is_empty()).map(|folder| {
                        let name = folder_name(folder);
                        let (play, list) = (files.to_vec(), files.to_vec());
                        let list_name = name.clone();
                        div()
                            .flex()
                            .flex_none()
                            .gap_1()
                            .child(
                                icon_button(
                                    "folder-play",
                                    "play",
                                    t("Play this folder"),
                                    false,
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.play_media_folder(name.clone(), play.clone(), cx)
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    "folder-playlist",
                                    "list-video",
                                    t("Make a playlist of this folder"),
                                    false,
                                    true,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.new_playlist(list_name.clone(), list.clone(), cx);
                                    },
                                )),
                            )
                    })),
            )
            .children((folder.is_some() && empty).then(|| {
                div()
                    .text_color(theme::mist())
                    .child(t("No videos, pictures or sound files in this folder."))
            }))
            .children((live && files.is_empty()).then(|| crate::ui::detail(t(NO_LIVE))))
            .children(web.then(|| {
                div()
                    .flex()
                    .gap_3()
                    .child(self.web_page_tools(cx).flex_1().min_w_0())
                    .children(tags)
            }))
            .children(nothing_found.then(|| crate::ui::detail(t("Nothing matches."))))
            .children((only_folders && query.is_empty()).then(|| {
                crate::ui::detail(t(
                    "No files right here. Pick one of the folders inside it at the left.",
                ))
            }))
            .child(grid)
            // How well videos play, for tests: F9 shows it.
            .children(self.media.read(cx).overlay().then(|| {
                div()
                    .mt_6()
                    .pt_4()
                    .border_t_1()
                    .border_color(theme::line())
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(heading(t("Playback tests")))
                    .child(self.video(cx))
            }))
    }

    /// Opens `place` in Library, Media; the back button comes back here.
    fn visit(&mut self, place: Place, cx: &mut Context<Self>) {
        let folders = self.settings.read(cx).get().media_folders.clone();
        let here = self.open_media(&folders, cx);
        self.media_library
            .update(cx, |l, cx| l.go_to_place(place, here, cx));
    }

    /// The buttons to what was open before, and to the folder that `folder`
    /// is in.
    fn media_ways(&self, folder: Option<&Path>, cx: &mut Context<Self>) -> Div {
        let can_go_back = !self.media_library.read(cx).been.is_empty();
        let up = folder
            .filter(|f| self.media_root(f, cx).as_deref() != Some(*f))
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        div()
            .flex()
            .flex_none()
            .child(
                icon_button("media-back", "arrow-left", t("Back"), false, can_go_back).when(
                    can_go_back,
                    |d| {
                        d.on_click(cx.listener(|this, _, _, cx| {
                            this.media_library.update(cx, |l, cx| l.go_back(cx))
                        }))
                    },
                ),
            )
            .child(
                icon_button(
                    "media-up",
                    "arrow-up",
                    t("Up to the folder this one is in"),
                    false,
                    up.is_some(),
                )
                .when_some(up, |d, up| {
                    d.on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.visit(Place::Folder(up.clone()), cx)
                        }),
                    )
                }),
            )
    }

    /// The folder of the library that `folder` is in: the one farthest up.
    fn media_root(&self, folder: &Path, cx: &Context<Self>) -> Option<PathBuf> {
        let folders = &self.settings.read(cx).get().media_folders;
        let above = folders.iter().filter(|f| folder.starts_with(f));
        above.min_by_key(|f| f.components().count()).cloned()
    }

    /// Where `folder` is, from the library's folder down. A click on a name
    /// opens that folder.
    fn media_trail(&self, folder: &Path, files: usize, cx: &mut Context<Self>) -> Div {
        let root = self
            .media_root(folder, cx)
            .unwrap_or_else(|| folder.to_path_buf());
        let mut way: Vec<PathBuf> = folder
            .ancestors()
            .take_while(|f| f.starts_with(&root))
            .map(Path::to_path_buf)
            .collect();
        way.reverse();
        let last = way.len().saturating_sub(1);
        // With little room only this folder's own name; Up leads the way.
        let first = if self.section_room(cx) < 1000.0 {
            last
        } else {
            0
        };
        let mut trail = crate::ui::big_name()
            .flex_1()
            .min_w(px(160.0))
            .flex()
            .items_center()
            .gap_1()
            .overflow_hidden();
        for (n, at) in way.into_iter().enumerate().skip(first) {
            let whole = at.display().to_string();
            if n > first {
                trail = trail.child(icon("chevron-right", 14.0, theme::mist()));
            }
            trail = trail.child(
                div()
                    .id(("media-trail", n))
                    .min_w(px(24.0))
                    .truncate()
                    .px_1()
                    .rounded_sm()
                    .tooltip(move |_, cx| crate::present::tooltip_view(whole.clone(), cx))
                    .when(n < last, |d| {
                        d.text_color(theme::mist())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::line()))
                    })
                    .child(folder_name(&at))
                    .when(n < last, |d| {
                        d.on_click(cx.listener(move |this, _, _, cx| {
                            this.visit(Place::Folder(at.clone()), cx)
                        }))
                    }),
            );
        }
        let count = if files == 1 {
            t("1 file").to_string()
        } else {
            tf("{files} files", &[&files])
        };
        trail.child(crate::ui::detail(count).flex_none().pl_2())
    }

    /// The right-click menu of a folder in Lucerna's own media folder.
    fn media_folder_menu(
        &mut self,
        folder: &Path,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let gone = folder.to_path_buf();
        let rows = vec![context_row(
            "trash-2",
            t("Delete this folder"),
            move |this, _, cx| this.delete_media(gone.clone(), cx),
        )];
        self.open_context(at, folder_name(folder), rows, cx);
    }

    /// Puts a file or folder of Lucerna's own media folder into its Deleted
    /// folder, unless something still uses it.
    fn delete_media(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let done = self
            .document
            .update(cx, |d, cx| d.delete_media(vec![path], cx));
        self.look_again_after(done, cx);
    }

    /// Reads the media folders again once `done` is.
    pub(crate) fn look_again_after(&mut self, done: Option<Task<()>>, cx: &mut Context<Self>) {
        let Some(done) = done else { return };
        let library = self.media_library.clone();
        cx.spawn(async move |_, cx| {
            done.await;
            library.update(cx, |l, cx| {
                l.selected = None;
                l.rescan(cx)
            });
        })
        .detach();
    }

    /// Selects a file's card and opens its right-click menu.
    fn media_file_menu(
        &mut self,
        path: &std::path::Path,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let (picked, add) = (path.to_path_buf(), path.to_path_buf());
        self.media_library.update(cx, |l, cx| {
            l.selected = Some(picked);
            cx.notify();
        });
        let play = path.to_path_buf();
        let mut rows = vec![
            context_row("play", t("Play now"), move |this, _, cx| {
                this.play_media_file(&play, cx)
            }),
            context_row("plus", t("Add to run of show"), move |this, _, cx| {
                let after = this.after_selected(cx);
                this.add_media_row(&add, after, cx)
            }),
        ];
        if is_own(path) {
            let gone = path.to_path_buf();
            rows.push(context_row("trash-2", t("Delete"), move |this, _, cx| {
                this.delete_media(gone.clone(), cx)
            }));
        }
        self.open_context(at, file_name(path), rows, cx);
    }

    /// A web page's address on its card. A click on it types in it at the
    /// right.
    fn address_in_list(&self, path: &Path, n: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let address = path.to_string_lossy().into_owned();
        let (tip, shown) = (address.clone(), address.clone());
        div()
            .id(("web-address", n))
            .truncate()
            .text_size(px(11.0))
            .text_color(theme::mist())
            .cursor_text()
            .hover(|s| s.text_color(theme::soft_white()))
            .tooltip(move |_, cx| crate::present::tooltip_view(tip.clone(), cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.media_library.update(cx, |l, cx| {
                    l.selected = Some(PathBuf::from(&address));
                    cx.notify();
                });
                let field = Field::WebPageAddress(address.clone());
                this.edit_field(field, &address, window, cx);
            }))
            .child(shown)
    }

    /// Selects a web page's card and opens its right-click menu.
    fn web_page_menu(
        &mut self,
        address: &str,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.media_library.update(cx, |l, cx| {
            l.selected = Some(PathBuf::from(address));
            cx.notify();
        });
        let (rename, copy, remove) = (
            address.to_string(),
            address.to_string(),
            address.to_string(),
        );
        let add = PathBuf::from(address);
        let key = tags_key(address);
        let tags = self.design_tags(&key, cx).join(", ");
        let rows = vec![
            context_row("plus", t("Add to run of show"), move |this, _, cx| {
                let after = this.after_selected(cx);
                this.add_media_row(&add, after, cx)
            }),
            context_row("text-cursor-input", t("Rename"), move |this, window, cx| {
                let name = crate::background_bar::media_name(&rename);
                this.edit_field(Field::WebPageName(rename.clone()), &name, window, cx)
            }),
            context_row("copy", t("Copy its address"), move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
            }),
            context_row("tag", t("Edit tags"), move |this, window, cx| {
                this.edit_field(Field::DesignTags(key.clone()), &tags, window, cx)
            }),
            context_row("trash-2", t("Remove"), move |this, _, cx| {
                this.forget_web_page(&remove, cx)
            }),
        ];
        let title = crate::background_bar::media_name(address);
        self.open_context(at, title, rows, cx);
    }

    /// Plays a folder in the background, or as music if it holds only
    /// sound files.
    fn play_media_folder(&mut self, name: String, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let (sound, pictures): (Vec<_>, Vec<_>) = files.into_iter().partition(|p| is_sound(p));
        if pictures.is_empty() {
            let playlist = PlaylistSetting {
                name,
                items: sound
                    .into_iter()
                    .map(|path| PlaylistItem {
                        path,
                        seconds: None,
                    })
                    .collect(),
                ..PlaylistSetting::default()
            };
            self.music.update(cx, |m, cx| m.play_list(&playlist, cx));
        } else {
            self.media
                .update(cx, |m, cx| m.play_folder(name, pictures, cx));
        }
        cx.notify();
    }

    /// Plays a sound, or shows a video or picture behind the live slides.
    fn play_media_file(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        if is_sound(path) {
            let path = path.to_string_lossy().into_owned();
            self.music.update(cx, |m, cx| m.play_file(&path, cx));
        } else {
            self.media
                .update(cx, |m, cx| m.replace_with(path.to_path_buf(), cx));
        }
    }

    /// The chosen file at the right: what it is, and what to do with it.
    fn media_side(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (path, looping) = {
            let l = self.media_library.read(cx);
            (l.selected.clone()?, l.looping)
        };
        let media = MediaRef {
            looping,
            ..MediaRef::once(path.to_string_lossy().into_owned())
        };
        let (web, sound, live) = (is_web(&path), is_sound(&path), media.is_live());
        let (image, time) = self
            .media_library
            .update(cx, |l, cx| match l.still(&path, cx) {
                Some(Still::Ready(image, time)) => (image.clone(), *time),
                _ => (None, None),
            });
        let (width, height) = (270.0, 270.0 * 9.0 / 16.0);
        let still = div()
            .w(px(width))
            .h(px(height))
            .flex_none()
            .rounded_sm()
            .overflow_hidden()
            .bg(theme::output_black())
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match image {
                Some(image) => d.child(
                    img(image)
                        .w(px(width))
                        .h(px(height))
                        .object_fit(ObjectFit::Contain),
                ),
                None => d.child(waiting(&path, 36.0)),
            });
        let mut about = kind(&path).to_string();
        if let Some(time) = time {
            about = tf("{about} \u{00b7} {}", &[&about, &length(time)]);
        }
        let play = path.clone();
        let mut side = crate::library_screen::side("media-side", 310.0)
            .child(crate::ui::big_name().child(div().min_w_0().child(file_name(&path))))
            .child(still)
            .children(web.then(|| self.web_address_line(&media.path, cx)))
            .children(web.then(|| self.design_tags_line(tags_key(&media.path), cx)))
            .child(crate::ui::detail(about))
            .child(
                push_button("media-play-now", Some("play"), t("Play now"), true)
                    .when(!sound, |d| {
                        d.tooltip(|_, cx| {
                            crate::present::tooltip_view(
                                t("Show it behind the live slides now, until a slide with its own \
                                 background goes live.")
                                    .into(),
                                cx,
                            )
                        })
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.play_media_file(&play, cx))),
            );
        if crate::run_list::can_be_a_row(&path) {
            let add = path.clone();
            side = side.child(
                push_button(
                    "media-add-row",
                    Some("plus"),
                    t("Add to run of show"),
                    false,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    let after = this.after_selected(cx);
                    this.add_media_row(&add, after, cx)
                })),
            );
        }
        let index = self.selected_item;
        let target = self
            .document
            .read(cx)
            .presentation()
            .items
            .get(index)
            .filter(|_| !sound)
            .map(|item| item.name.clone());
        if let Some(target) = target {
            let for_target = media.clone();
            side = side.child(
                push_button(
                    "media-use-background",
                    Some("image"),
                    t("Use as background"),
                    false,
                )
                .tooltip(move |_, cx| {
                    crate::present::tooltip_view(
                        tf(
                            "Put it behind every slide of \u{201c}{target}\u{201d}. Choose \
                                 the presentation in Prepare or Present.",
                            &[&target],
                        ),
                        cx,
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    let media = for_target.clone();
                    this.document
                        .update(cx, |d, cx| d.set_item_background(index, media, cx));
                    cx.notify();
                })),
            );
        }
        if !live && !web && !sound && !crate::media::is_image(&media.path) {
            side = side.child(
                crate::ui::switch("media-loop", t("Loop"), looping).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.media_library.update(cx, |l, cx| {
                            l.looping = !l.looping;
                            cx.notify();
                        });
                    },
                )),
            );
        }
        let playlists = self.settings.read(cx).get().playlists.clone();
        if !live && !web && !playlists.is_empty() {
            let choices = playlists
                .into_iter()
                .map(|p| {
                    let path = path.clone();
                    crate::ui::choice(p.name.clone(), move |this: &mut Self, _, cx| {
                        this.add_file_to_playlist(p.id, path.clone(), cx);
                        let said = tf("Added to {}", &[&p.name]);
                        this.document.update(cx, |d, cx| d.tell(said, cx));
                    })
                })
                .collect();
            side = side.child(self.dropdown(
                "media-to-playlist",
                t("Add to a playlist\u{2026}"),
                200.0,
                choices,
                cx,
            ));
        }
        if sound {
            side = side
                .child(heading(t("Details")).pt_2())
                .child(self.song_details(&path, cx));
        }
        if web {
            side = side.child(self.remove_web_page(media.path.clone(), cx));
        }
        Some(side)
    }
}

fn add_folder(this: &mut OperatorWindow, cx: &mut Context<OperatorWindow>) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(t("Add to the media library").into()),
    });
    let settings = this.settings.clone();
    cx.spawn(async move |_, cx| {
        if let Ok(Ok(Some(paths))) = paths.await
            && let Some(path) = paths.into_iter().next()
        {
            settings.update(cx, |s, cx| {
                s.update(
                    |s| {
                        if !s.media_folders.contains(&path) {
                            s.media_folders.push(path);
                        }
                    },
                    cx,
                )
            });
        }
    })
    .detach();
}
