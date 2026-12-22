//! The Library's media: the videos, pictures and sound files in the folders
//! the operator picks, with stills.

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use gpui::{
    Context, Div, ElementId, FontWeight, ObjectFit, PathPromptOptions, RenderImage, Stateful, Task,
    div, img, prelude::*, px,
};
use image::{Frame, RgbaImage};
use lucerna_core::{MediaRef, PictureFilter};
use lucerna_storage::settings::{PlaylistItem, PlaylistSetting};

use crate::{
    operator::OperatorWindow,
    theme,
    ui::{Field, context_row, heading, push_button},
};

/// File types the library lists besides sound: videos, then pictures.
const MEDIA_EXTENSIONS: [&str; 18] = [
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "ts", "jpg", "jpeg", "png",
    "gif", "bmp", "webp", "tif", "tiff",
];

/// The place of the cameras and screens among the folders.
const LIVE: usize = usize::MAX;
/// The place of the web pages among the folders.
const WEB: usize = usize::MAX - 1;

const STILL_WIDTH: u32 = 320;
const CARD_WIDTH: f32 = 200.0;
const FOLDER_WIDTH: f32 = 260.0;

/// A file's still, as far as it has got.
enum Still {
    Making,
    Ready(Arc<RenderImage>, Option<Duration>),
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
            .w(px(PICK_WIDTH))
            .h(px(PICK_WIDTH * 9.0 / 16.0))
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
                    .w(px(PICK_WIDTH))
                    .h(px(PICK_WIDTH * 9.0 / 16.0))
                    .object_fit(ObjectFit::Cover),
            ),
            None => card.child(self.1.clone()),
        };
        card
    }
}

/// Width of a card in Prepare's media picker.
const PICK_WIDTH: f32 = 160.0;

/// The media library's state: which folder and file are chosen, and the
/// stills made so far.
pub struct MediaLibrary {
    folder: usize,
    selected: Option<PathBuf>,
    looping: bool,
    files: HashMap<PathBuf, Vec<PathBuf>>,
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
            folder: 0,
            selected: None,
            looping: true,
            files: HashMap::new(),
            stills: HashMap::new(),
            queue: VecDeque::new(),
            filtered: HashMap::new(),
            cameras: Vec::new(),
            listing: None,
            working: false,
        }
    }

    /// The videos in `folder`, read once and then kept until
    /// [`MediaLibrary::rescan`].
    fn files(&mut self, folder: &Path) -> Vec<PathBuf> {
        self.files
            .entry(folder.to_path_buf())
            .or_insert_with(|| list_media(folder))
            .clone()
    }

    fn rescan(&mut self, cx: &mut Context<Self>) {
        self.files.clear();
        self.list_cameras(cx);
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
            Some(Still::Ready(image, _)) => Some(image.clone()),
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

    /// Opens the cameras and screens, or folder `index`.
    fn open_folder(&mut self, index: usize, cx: &mut Context<Self>) {
        self.folder = index;
        self.selected = None;
        if index == LIVE {
            self.list_cameras(cx);
        }
        if index == WEB && crate::web_pages::check_needed() {
            lucerna_media::check_account();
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
                    Some((width, height, bgra, duration)) => {
                        match RgbaImage::from_raw(width, height, bgra) {
                            Some(buffer) => Still::Ready(
                                Arc::new(RenderImage::new([Frame::new(buffer)])),
                                duration,
                            ),
                            None => Still::Failed,
                        }
                    }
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

impl OperatorWindow {
    /// Prepare's media picker: the library's folders and files, to drag
    /// onto a slide.
    pub(crate) fn media_picker(&self, hint: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let folders = self.settings.read(cx).get().media_folders.clone();
        let library = self.media_library.clone();
        let (folder_index, files) = self.open_media(&folders, cx);
        let (live, web) = (folder_index == LIVE, folder_index == WEB);
        let mut chips = div().flex().flex_wrap().gap_1();
        for (index, path) in folders.iter().enumerate() {
            let on = index == folder_index;
            chips = chips.child(
                div()
                    .id(ElementId::Name(format!("pick-folder-{index}").into()))
                    .px_2()
                    .py(px(3.0))
                    .rounded_md()
                    .border_1()
                    .border_color(if on {
                        theme::preview_blue()
                    } else {
                        theme::line_strong()
                    })
                    .text_size(px(12.0))
                    .text_color(if on {
                        theme::soft_white()
                    } else {
                        theme::mist()
                    })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.media_library.update(cx, |l, cx| {
                            l.open_folder(index, cx);
                        });
                    }))
                    .child(folder_name(path)),
            );
        }
        let mut grid = div().flex().flex_wrap().gap_2();
        for (index, path) in files.iter().enumerate() {
            let image = library.update(cx, |l, cx| l.still_image(path, cx));
            let name = file_name(path);
            let drag = MediaDrag {
                path: path.clone(),
                image: image.clone(),
            };
            let thumb = div()
                .w(px(PICK_WIDTH))
                .h(px(PICK_WIDTH * 9.0 / 16.0))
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
                            .w(px(PICK_WIDTH))
                            .h(px(PICK_WIDTH * 9.0 / 16.0))
                            .object_fit(ObjectFit::Contain),
                    ),
                    None => d.child(waiting(path)),
                });
            grid = grid.child(
                div()
                    .id(ElementId::Name(format!("pick-file-{index}").into()))
                    .w(px(PICK_WIDTH))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .cursor_grab()
                    .on_drag(drag, |drag, _, _, cx| {
                        let name = file_name(&drag.path);
                        let image = drag.image.clone();
                        cx.new(|_| MediaGhost(image, name))
                    })
                    .child(thumb)
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme::mist())
                            .truncate()
                            .child(name),
                    ),
            );
        }
        chips = chips.child({
            let library = library.clone();
            crate::ui::pill("pick-live", "Cameras and screens", live)
                .on_click(move |_, _, cx| library.update(cx, |l, cx| l.open_folder(LIVE, cx)))
        });
        chips = chips.child({
            let library = library.clone();
            crate::ui::pill("pick-web", "Web pages", web)
                .on_click(move |_, _, cx| library.update(cx, |l, cx| l.open_folder(WEB, cx)))
        });
        let body = if live && files.is_empty() {
            crate::ui::detail(NO_LIVE)
        } else if web && files.is_empty() {
            crate::ui::detail("No web pages yet. Add them in Library, Media.")
        } else if live || web {
            grid
        } else if folders.is_empty() {
            div()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child("No media folders yet. Add one in Library, Media.")
        } else if files.is_empty() {
            div()
                .text_size(px(12.0))
                .text_color(theme::mist())
                .child("No videos, pictures or sound files in this folder.")
        } else {
            grid
        };
        div()
            .id("media-picker")
            .flex()
            .flex_col()
            .gap_3()
            .child(chips.child(crate::present::info("media-picker-info", hint).my(px(4.0))))
            .child(body)
    }
}

/// What the cameras and screens page says with nothing on it.
const NO_LIVE: &str = "No cameras found. Plug one in and click Look again.";

impl OperatorWindow {
    /// The place of the open media folder, and what is in it.
    fn open_media(&self, folders: &[PathBuf], cx: &mut Context<Self>) -> (usize, Vec<PathBuf>) {
        let index = self.media_library.read(cx).folder;
        if index == LIVE {
            let cameras = self.media_library.read(cx).cameras.clone();
            let screens = self.outputs.read(cx).displays();
            let files = cameras
                .iter()
                .map(|name| format!("{}{name}", lucerna_media::CAMERA))
                .chain(
                    screens
                        .iter()
                        .map(|d| format!("{}{}#{}", crate::media::SCREEN, d.key, d.name)),
                )
                .map(PathBuf::from)
                .collect();
            return (LIVE, files);
        }
        if index == WEB {
            let pages = self.web_addresses(cx);
            return (WEB, pages.into_iter().map(PathBuf::from).collect());
        }
        let index = index.min(folders.len().saturating_sub(1));
        let files = folders
            .get(index)
            .map(|f| self.media_library.update(cx, |l, _| l.files(f)))
            .unwrap_or_default();
        (index, files)
    }
}

/// A small picture of a video or image file, as BGRA pixels for GPUI, with
/// the video's length.
type StillPixels = (u32, u32, Vec<u8>, Option<Duration>);

fn make_still(path: &Path) -> Option<StillPixels> {
    if is_sound(path) || is_live(path) || is_web(path) {
        return None;
    }
    if crate::media::is_image(&path.to_string_lossy()) {
        let picture = image::open(path).ok()?;
        let small = picture.thumbnail(STILL_WIDTH, STILL_WIDTH).to_rgba8();
        let (width, height) = small.dimensions();
        let mut bgra = small.into_raw();
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        return Some((width, height, bgra, None));
    }
    let t = lucerna_media::thumbnail(&path.to_string_lossy(), STILL_WIDTH).ok()?;
    Some((t.width, t.height, t.bgra, t.duration))
}

/// The video, picture and sound files directly in `folder`, by name.
pub(crate) fn list_media(folder: &Path) -> Vec<PathBuf> {
    let Ok(dir) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| MEDIA_EXTENSIONS.contains(&e.to_lowercase().as_str()))
                || crate::music::is_audio(&p.to_string_lossy())
        })
        .collect();
    files.sort_by_key(|p| file_name(p).to_lowercase());
    files
}

fn is_sound(path: &Path) -> bool {
    crate::music::is_audio(&path.to_string_lossy())
}

/// What stands where a still will be, or what sound files show.
fn waiting(path: &Path) -> gpui::AnyElement {
    if is_sound(path) || is_live(path) || is_web(path) {
        let name = crate::background_bar::file_icon(&path.to_string_lossy());
        crate::icons::icon(name, 28.0, theme::mist()).into_any_element()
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
        let (folder_index, files) = self.open_media(&folders, cx);
        let folder = folders.get(folder_index).cloned();
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .child(self.media_folders(&folders, folder_index, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(self.media_grid(folder.as_deref(), &files, cx))
                    .child(self.media_actions(cx)),
            )
    }

    fn media_folders(
        &self,
        folders: &[PathBuf],
        selected: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let mut list = div().flex().flex_col().gap_1();
        for (index, folder) in folders.iter().enumerate() {
            let on = index == selected;
            list = list.child(
                div()
                    .id(ElementId::Name(format!("media-folder-{index}").into()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(theme::line()))
                    .hover(|s| s.bg(theme::raised()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.media_library.update(cx, |l, cx| {
                            l.open_folder(index, cx);
                        });
                    }))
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
                            .child(folder_name(folder)),
                    )
                    .child(
                        div()
                            .id(ElementId::Name(
                                format!("media-folder-remove-{index}").into(),
                            ))
                            .px_1()
                            .text_size(px(12.0))
                            .text_color(theme::slate())
                            .hover(|s| s.text_color(theme::soft_white()))
                            .tooltip(|_, cx| {
                                crate::present::tooltip_view(
                                    "Take this folder out of the library. The files stay where \
                                     they are."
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
                                this.media_library.update(cx, |l, _| l.folder = 0);
                            }))
                            .child("\u{00d7}"),
                    ),
            );
        }
        let source = |id: &'static str, place, icon, label: &'static str| {
            let on = selected == place;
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
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.media_library
                        .update(cx, |l, cx| l.open_folder(place, cx));
                }))
                .child(crate::icons::icon(icon, 16.0, theme::mist()))
                .child(label)
        };
        let sources = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(source("media-live", LIVE, "camera", "Cameras and screens"))
            .child(source("media-web", WEB, "globe", "Web pages"));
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
            .p_4()
            .border_r_1()
            .border_color(theme::line())
            .overflow_y_scroll()
            .child(heading("Sources"))
            .child(sources)
            .child(div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(heading("Folders"))
                    .child(crate::present::info(
                        "media-folders-info",
                        "Add the folders where you keep backgrounds and videos. Lucerna doesn't copy \
                         or move the files.",
                    )))
            .child(list)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(small_action(
                        "media-add-folder",
                        "+ Add folder",
                        cx,
                        add_folder,
                    ))
                    .children(offer_clips.then(|| {
                        small_action("media-add-clips", "+ Test clips", cx, move |this, cx| {
                            let clips = crate::demo::clips_dir();
                            let clips = clips.canonicalize().unwrap_or(clips);
                            this.settings
                                .update(cx, |s, cx| s.update(|s| s.media_folders.push(clips), cx));
                        })
                    }))
                    .child(small_action(
                        "media-rescan",
                        "Look again",
                        cx,
                        |this, cx| {
                            this.media_library.update(cx, |l, cx| l.rescan(cx));
                        },
                    )),
            )
    }

    fn media_grid(
        &self,
        folder: Option<&Path>,
        files: &[PathBuf],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let library = self.media_library.clone();
        let selected = library.read(cx).selected.clone();
        let place = library.read(cx).folder;
        let (live, web) = (place == LIVE, place == WEB);
        let mut grid = div().flex().flex_wrap().gap_3();
        for (index, path) in files.iter().enumerate() {
            let (image, duration, failed) = library.update(cx, |l, cx| match l.still(path, cx) {
                Some(Still::Ready(image, duration)) => (Some(image.clone()), *duration, false),
                Some(Still::Failed) => (None, None, true),
                _ => (None, None, false),
            });
            let on = selected.as_deref() == Some(path.as_path());
            let picked = path.clone();
            let thumb = div()
                .w(px(CARD_WIDTH))
                .h(px(CARD_WIDTH * 9.0 / 16.0))
                .rounded_sm()
                .overflow_hidden()
                .bg(theme::output_black())
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(theme::slate())
                .map(|d| match image {
                    Some(image) => d.child(
                        img(image)
                            .w(px(CARD_WIDTH))
                            .h(px(CARD_WIDTH * 9.0 / 16.0))
                            .object_fit(ObjectFit::Contain),
                    ),
                    None if failed && !is_sound(path) && !is_live(path) && !is_web(path) => {
                        d.child("No picture")
                    }
                    None => d.child(waiting(path)),
                });
            grid = grid.child(
                div()
                    .id(ElementId::Name(format!("media-file-{index}").into()))
                    .w(px(CARD_WIDTH + 12.0))
                    .p(px(5.0))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .rounded_md()
                    .border_1()
                    .border_color(if on {
                        theme::preview_blue()
                    } else {
                        theme::line()
                    })
                    .bg(theme::deep_navy())
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let picked = picked.clone();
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
                    .child(thumb)
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_2()
                            .text_size(px(12.0))
                            .child(
                                self.name_in_list(
                                    &Field::WebPageName(path.to_string_lossy().into_owned()),
                                    &file_name(path),
                                )
                                .flex_1()
                                .min_w_0(),
                            )
                            .children(
                                duration.map(|d| div().text_color(theme::mist()).child(length(d))),
                            ),
                    ),
            );
        }
        let header = match folder {
            Some(folder) => format!(
                "{} \u{00b7} {} file{}",
                folder_name(folder),
                files.len(),
                if files.len() == 1 { "" } else { "s" }
            ),
            None if live => "Cameras and screens".into(),
            None if web => "Web pages and lyric videos".into(),
            None => "No folders yet".into(),
        };
        div()
            .id("media-grid")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(header),
                    )
                    .children(folder.filter(|_| !files.is_empty()).map(|folder| {
                        let name = folder_name(folder);
                        let (play, list) = (files.to_vec(), files.to_vec());
                        let list_name = name.clone();
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                push_button("folder-play", Some("play"), "Play this folder", false)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.play_media_folder(name.clone(), play.clone(), cx)
                                    })),
                            )
                            .child(
                                push_button(
                                    "folder-playlist",
                                    Some("list-video"),
                                    "New playlist from it",
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.new_playlist(list_name.clone(), list.clone(), cx);
                                    },
                                )),
                            )
                    })),
            )
            .children((folder.is_some() && files.is_empty()).then(|| {
                div()
                    .text_color(theme::mist())
                    .child("No videos, pictures or sound files in this folder.")
            }))
            .children((live && files.is_empty()).then(|| crate::ui::detail(NO_LIVE)))
            .children(web.then(|| self.web_page_tools(cx)))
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
                    .child(heading("Playback tests"))
                    .child(self.video(cx))
            }))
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
        let rows = vec![
            context_row("text-cursor-input", "Rename", move |this, window, cx| {
                let name = crate::background_bar::media_name(&rename);
                this.edit_field(Field::WebPageName(rename.clone()), &name, window, cx)
            }),
            context_row("copy", "Copy its address", move |_, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()))
            }),
            context_row("trash-2", "Remove", move |this, _, cx| {
                this.forget_web_page(&remove, cx)
            }),
        ];
        self.open_context(at, rows, cx);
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

    /// What to do with the chosen file: put it behind the selected
    /// presentation (the usual way, before the show), or play it now.
    fn media_actions(&self, cx: &mut Context<Self>) -> Div {
        let (selected, looping) = {
            let l = self.media_library.read(cx);
            (l.selected.clone(), l.looping)
        };
        let target = self
            .document
            .read(cx)
            .presentation()
            .items
            .get(self.selected_item)
            .map(|item| item.name.clone());
        let bar = div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_3()
            .px_5()
            .py_3()
            .border_t_1()
            .border_color(theme::line())
            .bg(theme::deep_navy());
        let Some(path) = selected else {
            return bar.child(
                div()
                    .text_color(theme::mist())
                    .child("Choose something to use it."),
            );
        };
        let media = MediaRef {
            looping,
            ..MediaRef::once(path.to_string_lossy().into_owned())
        };
        let name = file_name(&path);
        let web = is_web(&path);
        let mut bar = bar.child(
            div()
                .flex_1()
                .min_w(px(160.0))
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        );
        if web {
            bar = bar.child(self.remove_web_page(media.path.clone(), cx));
        }
        if is_sound(&path) {
            return bar.child(
                push_button("sound-play-now", Some("play"), "Play now", true).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let path = path.to_string_lossy().into_owned();
                        this.music.update(cx, |m, cx| m.play_file(&path, cx));
                    }),
                ),
            );
        }
        let live = media.is_live();
        bar = bar.children(
            (!live && !web && !crate::media::is_image(&media.path)).then(|| {
                div()
                    .id("media-loop")
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.media_library.update(cx, |l, cx| {
                            l.looping = !l.looping;
                            cx.notify();
                        });
                    }))
                    .child(
                        div()
                            .size(px(16.0))
                            .rounded_sm()
                            .border_1()
                            .border_color(theme::mist())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.0))
                            .when(looping, |d| {
                                d.bg(theme::soft_white()).text_color(theme::ink())
                            })
                            .child(if looping { "\u{2713}" } else { "" }),
                    )
                    .child("Loop")
            }),
        );
        if let Some(target) = target {
            let index = self.selected_item;
            let for_target = media.clone();
            bar = bar.child(
                div()
                    .id("media-use-background")
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(theme::preview_blue())
                    .text_color(theme::midnight_navy())
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .tooltip({
                        let target = target.clone();
                        move |_, cx| {
                            crate::present::tooltip_view(
                                format!(
                                    "Put it behind every slide of \u{201c}{target}\u{201d}. \
                                     Choose the presentation in Prepare or Present."
                                ),
                                cx,
                            )
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let media = for_target.clone();
                        this.document
                            .update(cx, |d, cx| d.set_item_background(index, media, cx));
                        cx.notify();
                    }))
                    .child(format!("Background for {target}")),
            );
        }
        bar.child(
            div()
                .id("media-play-now")
                .px_4()
                .py_2()
                .rounded_md()
                .border_1()
                .border_color(theme::warm_gold())
                .text_color(theme::warm_gold())
                .cursor_pointer()
                .tooltip(|_, cx| {
                    crate::present::tooltip_view(
                        "Show it behind the live slides now, until a slide with its own \
                         background goes live."
                            .into(),
                        cx,
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    let path = path.clone();
                    this.media.update(cx, |m, cx| m.replace_with(path, cx));
                }))
                .child("Play now"),
        )
    }
}

fn add_folder(this: &mut OperatorWindow, cx: &mut Context<OperatorWindow>) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Add to the media library".into()),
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

fn small_action(
    id: &'static str,
    label: &'static str,
    cx: &mut Context<OperatorWindow>,
    run: impl Fn(&mut OperatorWindow, &mut Context<OperatorWindow>) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .px_3()
        .py(px(6.0))
        .rounded_md()
        .bg(theme::raised())
        .border_1()
        .border_color(theme::line_strong())
        .text_size(px(12.0))
        .cursor_pointer()
        .hover(|s| s.border_color(theme::mist()))
        .on_click(cx.listener(move |this, _, _, cx| {
            run(this, cx);
            cx.notify();
        }))
        .child(label)
}
