//! Lessons.church in Find media: the free lessons there by program, study
//! and lesson. A lesson becomes a presentation, with its videos and
//! pictures downloaded and its words as stage notes.

use crate::language::{t, tf};
use std::sync::Arc;

use gpui::{Context, Div, ElementId, FontWeight, Task, div, prelude::*, px};
use lucerna_import::online::{self, Branch, Lesson};
use lucerna_storage::library;

use crate::{
    fetch::{self, Progress},
    find_media::{Download, folder, length, side, tile},
    folders,
    icons::icon,
    operator::OperatorWindow,
    scrollbar::Scrolls,
    theme,
    ui::{detail, push_button},
};

/// How many lessons a search shows at most.
const MOST: usize = 60;

const ALL: &str = "https://api.lessons.church/lessons/public/tree";
const PLAN: &str = "https://api.lessons.church/venues/public/feed/";

/// Where the operator is in the lessons.
#[derive(Default)]
pub(crate) struct Lessons {
    all: Option<Arc<Branch>>,
    asking: Option<Task<()>>,
    why_not: Option<String>,
    /// The way to what is open: the place of each branch in the one above.
    way: Vec<usize>,
    /// The plan that is open, with what it shows.
    plan: Option<(String, Lesson)>,
}

/// The branches along `way`.
fn along<'a>(all: &'a Branch, way: &[usize]) -> Vec<&'a Branch> {
    let mut at = all;
    let mut branches = Vec::new();
    for place in way {
        let Some(next) = at.inside.get(*place) else {
            break;
        };
        branches.push(next);
        at = next;
    }
    branches
}

/// The ways to the studies and lessons with all of `words` in their names
/// or what they are about.
fn matching(all: &Branch, words: &str) -> Vec<Vec<usize>> {
    let words: Vec<String> = words
        .to_lowercase()
        .split_whitespace()
        .map(Into::into)
        .collect();
    let mut ways = Vec::new();
    for (p, program) in all.inside.iter().enumerate() {
        for (s, study) in program.inside.iter().enumerate() {
            let fits = |branch: &Branch| {
                let text = format!("{} {}", branch.name, branch.description).to_lowercase();
                words.iter().all(|w| text.contains(w))
            };
            if fits(study) {
                ways.push(vec![p, s]);
            }
            for (l, lesson) in study.inside.iter().enumerate() {
                if fits(lesson) {
                    ways.push(vec![p, s, l]);
                }
            }
        }
    }
    ways
}

impl OperatorWindow {
    /// Gets the list of lessons, if it isn't here yet.
    pub(crate) fn load_lessons(&mut self, cx: &mut Context<Self>) {
        let lessons = &mut self.ui.find_media.lessons;
        if lessons.all.is_some() || lessons.asking.is_some() {
            return;
        }
        let work = cx.background_spawn(async {
            let answer = fetch::ask(ALL, &[], None, None)?;
            online::lessons(&answer)
                .ok_or_else(|| t("The answer can\u{2019}t be read.").to_string())
        });
        lessons.why_not = None;
        lessons.asking = Some(cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                let lessons = &mut this.ui.find_media.lessons;
                lessons.asking = None;
                match answer {
                    Ok(all) => lessons.all = Some(Arc::new(all)),
                    Err(why) => lessons.why_not = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Goes to `way`. A plan's words are asked for; a lesson with one plan
    /// opens it at once.
    fn go_to_lesson(&mut self, mut way: Vec<usize>, cx: &mut Context<Self>) {
        let lessons = &mut self.ui.find_media.lessons;
        let Some(all) = lessons.all.clone() else {
            return;
        };
        if way.len() == 3
            && along(&all, &way)
                .last()
                .is_some_and(|l| l.inside.len() == 1)
        {
            way.push(0);
        }
        lessons.plan = None;
        lessons.why_not = None;
        lessons.asking = None;
        self.ui.find_media.failed = None;
        self.ui.find_media.done = None;
        let plan = along(&all, &way).get(3).map(|plan| plan.id.clone());
        self.ui.find_media.lessons.way = way;
        self.online_search.update(cx, |e, cx| e.set_text("", cx));
        if let Some(id) = plan {
            let asked = id.clone();
            let work = cx.background_spawn(async move {
                let answer = fetch::ask(&format!("{PLAN}{asked}"), &[], None, None)?;
                online::lesson(&answer).ok_or_else(|| t("This lesson can\u{2019}t be read.").into())
            });
            self.ui.find_media.lessons.asking = Some(cx.spawn(async move |this, cx| {
                let answer: Result<Lesson, String> = work.await;
                let _ = this.update(cx, |this, cx| {
                    let lessons = &mut this.ui.find_media.lessons;
                    lessons.asking = None;
                    match answer {
                        Ok(lesson) => lessons.plan = Some((id, lesson)),
                        Err(why) => lessons.why_not = Some(why),
                    }
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    /// Downloads what the open plan shows and puts it in the library.
    fn keep_lesson(&mut self, cx: &mut Context<Self>) {
        let Some((id, lesson)) = self.ui.find_media.lessons.plan.clone() else {
            return;
        };
        if self.ui.find_media.download.is_some() || lesson.shown.is_empty() {
            return;
        }
        let to = folder().join(online::for_a_file(&lesson.name));
        let progress = Arc::new(Progress::default());
        let all = lesson.shown.len();
        let watched = progress.clone();
        let name = lesson.name.clone();
        let task = cx.spawn(async move |this, cx| {
            let mut files = Vec::new();
            let mut fresh = None;
            let mut why_not = None;
            for (n, shown) in lesson.shown.iter().enumerate() {
                let file = to.join(&shown.file_name);
                let _ = this.update(cx, |this, cx| {
                    if let Some(download) = &mut this.ui.find_media.download {
                        download.step = Some((n + 1, all));
                    }
                    cx.notify();
                });
                let (id, progress, to, mut address) =
                    (id.clone(), watched.clone(), to.clone(), shown.file.clone());
                // The addresses are for a day at most, and an answer can be
                // that old.
                if fresh.is_none() && !file.exists() {
                    let asked = cx.background_spawn(async move {
                        fetch::ask_now(&format!("{PLAN}{id}")).and_then(|a| online::lesson(&a))
                    });
                    fresh = Some(asked.await);
                }
                if let Some(Some(fresh)) = &fresh
                    && let Some(same) = fresh.shown.get(n)
                    && same.file_name == shown.file_name
                {
                    address = same.file.clone();
                }
                let path = file.clone();
                let done = cx
                    .background_spawn(async move {
                        if path.exists() {
                            return Ok(());
                        }
                        std::fs::create_dir_all(&to)
                            .map_err(|e| tf("Could not make the folder: {e}", &[&e]))?;
                        fetch::download(&address, &path, &progress)
                    })
                    .await;
                if let Err(why) = done {
                    why_not = Some(why);
                    break;
                }
                files.push(file.to_string_lossy().into_owned());
            }
            let _ = this.update(cx, |this, cx| {
                this.ui.find_media.download = None;
                match why_not {
                    None => this.add_lesson(&lesson, &files, cx),
                    Some(_) if watched.is_stopped() => {}
                    Some(why) => this.ui.find_media.failed = Some(why),
                }
                cx.notify();
            });
        });
        self.ui.find_media.failed = None;
        self.ui.find_media.done = None;
        self.ui.find_media.download = Some(Download {
            name,
            progress,
            step: Some((1, all)),
            task,
        });
        self.watch_download(cx);
        cx.notify();
    }

    fn add_lesson(&mut self, lesson: &Lesson, files: &[String], cx: &mut Context<Self>) {
        let mut item = lesson.item(files);
        item.tags = vec![t("Lesson").into()];
        item.library_id = Some(format!("{:016x}", crate::document::new_id()));
        let name = &lesson.name;
        let told = match library::add_new(&folders::library(), &[item]) {
            Ok((added, _)) if added.is_empty() => tf(
                "\u{201c}{name}\u{201d} was in your library already.",
                &[&name],
            ),
            Ok(_) => tf(
                "\u{201c}{name}\u{201d} is in your library, under Presentations.",
                &[&name],
            ),
            Err(why) => tf("Could not write to the library: {why}", &[&why]),
        };
        self.ui.find_media.done = Some(told);
        self.document.update(cx, |d, cx| d.reload_library(cx));
    }

    pub(crate) fn lessons_view(&mut self, height: f32, cx: &mut Context<Self>) -> Div {
        let lessons = &self.ui.find_media.lessons;
        let typed = self.online_search.read(cx).text().trim().to_string();
        let way = lessons.way.clone();
        let waiting = lessons.asking.is_some();
        let why_not = lessons.why_not.clone();
        let Some(all) = lessons.all.clone() else {
            let failed = why_not.is_some();
            return div()
                .h(px(height))
                .flex()
                .flex_col()
                .items_start()
                .gap_3()
                .child(detail(
                    why_not.unwrap_or_else(|| t("Looking\u{2026}").into()),
                ))
                .when(failed, |d| {
                    d.child(
                        push_button("lessons-again", None, t("Try again"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.load_lessons(cx))),
                    )
                });
        };
        let trail = along(&all, &way);
        let mut list = div()
            .id("lessons")
            .flex_1()
            .min_w_0()
            .h(px(height))
            .flex()
            .flex_col()
            .gap_1()
            .scrolls_over("lessons");
        let mut ways: Vec<Vec<usize>> = Vec::new();
        let open = trail.last().copied();
        if !typed.is_empty() {
            ways = matching(&all, &typed);
            list = list.child(detail(match ways.len() {
                0 => tf("No lesson is about \u{201c}{typed}\u{201d}.", &[&typed]),
                n if n > MOST => tf("The first {MOST} of {n}", &[&MOST, &n]),
                1 => t("1 found").into(),
                n => tf("{n} found", &[&n]),
            }));
            ways.truncate(MOST);
        } else if way.len() < 4 {
            let inside = open.map_or(&all.inside, |b| &b.inside);
            ways = (0..inside.len())
                .map(|n| way.iter().copied().chain([n]).collect())
                .collect();
        }
        if typed.is_empty() && !way.is_empty() {
            list = list.child(self.lesson_trail(&trail, cx));
        }
        for to in ways {
            let branches = along(&all, &to);
            let Some(branch) = branches.last() else {
                continue;
            };
            // Plans have no picture; found ones say where they are from.
            let picture = (to.len() < 4).then(|| {
                let picture = self.online_picture(&branch.image, cx);
                tile(picture, px(96.0), false)
            });
            let under = if typed.is_empty() {
                branch.description.clone()
            } else {
                branches[..branches.len() - 1]
                    .iter()
                    .map(|b| b.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            list = list.child(
                div()
                    .id(ElementId::Name(format!("lesson-{to:?}").into()))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .px_2()
                    .py(px(5.0))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, _, cx| this.go_to_lesson(to.clone(), cx)))
                    .children(picture)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(branch.name.clone()),
                            )
                            .when(!under.is_empty(), |d| d.child(detail(under).line_clamp(2))),
                    )
                    .child(icon("chevron-right", 16.0, theme::mist())),
            );
        }
        let planned = typed.is_empty() && way.len() == 4;
        let mut beside = None;
        if planned {
            if waiting {
                list = list.child(detail(t("Looking\u{2026}")));
            }
            list = list.children(why_not.map(detail));
            if let Some((_, lesson)) = self.ui.find_media.lessons.plan.clone() {
                let mut part = String::new();
                for shown in &lesson.shown {
                    if shown.part != part {
                        part.clone_from(&shown.part);
                        list = list.child(crate::ui::heading(part.clone()).pt_2());
                    }
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(icon(
                                if shown.seconds.is_some() {
                                    "video"
                                } else {
                                    "image"
                                },
                                16.0,
                                theme::mist(),
                            ))
                            .child(div().min_w_0().truncate().child(shown.name.clone()))
                            .children(shown.seconds.filter(|s| *s > 0).map(|s| detail(length(s)))),
                    );
                    if !shown.notes.is_empty() {
                        list = list.child(detail(shown.notes.clone()).pl_6().line_clamp(3));
                    }
                }
                if lesson.shown.is_empty() {
                    list = list.child(detail(t("This one has no videos or pictures.")));
                }
                let image = along(&all, &way[..3]).last().map(|l| l.image.clone());
                beside = Some(self.lesson_side(&lesson, &image.unwrap_or_default(), height, cx));
            }
        }
        div().flex().gap_3().child(list).children(beside)
    }

    /// Where the operator is, each step a click back.
    fn lesson_trail(&self, trail: &[&Branch], cx: &mut Context<Self>) -> Div {
        let mut line = div().flex().flex_none().flex_wrap().items_center().gap_1();
        let names = [t("All programs")]
            .into_iter()
            .chain(trail.iter().map(|b| b.name.as_str()));
        for (n, name) in names.enumerate() {
            if n > 0 {
                line = line.child(icon("chevron-right", 14.0, theme::mist()));
            }
            let here = n == trail.len();
            line = line.child(
                div()
                    .id(ElementId::Name(format!("lesson-back-{n}").into()))
                    .px_1()
                    .rounded_sm()
                    .when(here, |d| d.font_weight(FontWeight::MEDIUM))
                    .when(!here, |d| {
                        d.text_color(theme::mist())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::line()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let lessons = &mut this.ui.find_media.lessons;
                                lessons.way.truncate(n);
                                lessons.plan = None;
                                lessons.asking = None;
                                lessons.why_not = None;
                                cx.notify();
                            }))
                    })
                    .child(name.to_string()),
            );
        }
        line
    }

    fn lesson_side(
        &mut self,
        lesson: &Lesson,
        image: &str,
        height: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let busy = self.ui.find_media.download.is_some();
        let picture = self.online_picture(image, cx);
        let seconds: u32 = lesson.shown.iter().filter_map(|s| s.seconds).sum();
        let count = lesson.shown.len();
        side("lesson-side", height)
            .child(tile(picture, px(crate::find_media::SIDE - 32.0), false))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(lesson.name.clone()),
            )
            .child(detail(tf(
                "{count} slide{}, {} of video",
                &[
                    &count,
                    &(if count == 1 { "" } else { "s" }),
                    &length(seconds),
                ],
            )))
            .when(count > 0, |d| {
                d.child(
                    push_button("lesson-get", Some("download"), t("Add to library"), !busy)
                        .when(busy, |d| d.opacity(0.5))
                        .on_click(cx.listener(|this, _, _, cx| this.keep_lesson(cx))),
                )
                .child(detail(t(
                    "Downloads the videos and pictures and makes a presentation of them.",
                )))
                .child(detail(match lesson.with_notes() {
                    0 => t(
                        "This plan has no words for the leaders, only what is shown. Another plan \
                         of the same lesson may have them.",
                    )
                    .to_string(),
                    notes => tf(
                        "What the leaders say and do comes with {} of the slides, as stage notes. \
                         Read them in Prepare, or on the stage screen.",
                        &[&notes],
                    ),
                }))
            })
            .when(!lesson.about.is_empty(), |d| {
                d.child(detail(lesson.about.clone()))
            })
            .child(detail(t("From Lessons.church, by ChurchApps.")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str, inside: Vec<Branch>) -> Branch {
        Branch {
            name: name.into(),
            inside,
            ..Branch::default()
        }
    }

    #[test]
    fn lessons_are_found_by_their_words() {
        let all = branch(
            "",
            vec![branch(
                "Kids",
                vec![branch(
                    "The Helper",
                    vec![branch("Week 1", vec![]), branch("Week 2: Help", vec![])],
                )],
            )],
        );
        assert_eq!(matching(&all, "help"), [vec![0, 0], vec![0, 0, 1]]);
        assert_eq!(matching(&all, "WEEK 1"), [vec![0, 0, 0]]);
        assert_eq!(along(&all, &[0, 0, 1])[2].name, "Week 2: Help");
        assert_eq!(along(&all, &[0, 9]).len(), 1);
    }
}
