//! The Library's templates and stage layouts, and opening things of the
//! library in the designer without a run of show.

use gpui::{Context, Div, ElementId, Entity, FontWeight, Stateful, div, prelude::*, px, size};
use lucerna_core::{Cursor, Item, Layout, Slide, Song, SongPart, Template};

use crate::{
    document::{Bench, Document},
    layout_view,
    library_screen::{Section, labeled, side},
    operator::{OperatorWindow, Screen},
    slide, theme,
    ui::{Field, choice, detail, push_button, switch},
};

/// Width of a card in the galleries.
pub(crate) const CARD: f32 = 230.0;

/// Whether a template is made for Bible passages: it has a place for the
/// reference.
pub(crate) fn for_verses(template: &Template) -> bool {
    template.placeholders().contains(&lucerna_core::REFERENCE)
}

impl OperatorWindow {
    /// The document Prepare works on: the run of show, or the bench.
    pub(crate) fn work(&self) -> &Entity<Document> {
        if self.benching {
            &self.bench
        } else {
            &self.document
        }
    }

    /// The item Prepare works on.
    pub(crate) fn work_item(&self) -> usize {
        if self.benching { 0 } else { self.selected_item }
    }

    /// Opens one thing of the library in Prepare.
    pub(crate) fn put_on_bench(&mut self, item: Item, bench: Bench, cx: &mut Context<Self>) {
        self.leave_bench(cx);
        self.bench.update(cx, |b, cx| b.take_up(item, bench, cx));
        self.benching = true;
        self.design = None;
        self.editing_item = None;
        self.ui.popover = None;
        self.screen = Screen::Prepare;
        self.open_design(Cursor::new(0, 0), cx);
    }

    /// Saves what is on the bench and goes back to the run of show, which
    /// takes over what changed.
    pub(crate) fn leave_bench(&mut self, cx: &mut Context<Self>) {
        if !self.benching {
            return;
        }
        self.finish_typing(cx);
        self.bench.update(cx, |b, cx| b.flush(cx));
        self.benching = false;
        self.design = None;
        self.editing_item = None;
        let template = match self.bench.read(cx).bench() {
            Some(Bench::Template(name)) => Some(name.clone()),
            _ => None,
        };
        self.document
            .update(cx, |d, cx| d.follow_library(template.as_deref(), cx));
        cx.notify();
    }

    /// Opens a library song or presentation to edit it.
    pub(crate) fn edit_library(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        match lucerna_storage::library::open(path) {
            Ok(item) => self.put_on_bench(item, Bench::Presentation, cx),
            Err(error) => self.document.update(cx, |d, cx| {
                d.tell(format!("Could not open that presentation: {error}"), cx)
            }),
        }
    }

    /// Starts a new song or presentation in the library and opens it.
    pub(crate) fn new_library_item(&mut self, song: bool, cx: &mut Context<Self>) {
        let mut item = if song {
            Item::song(1, "New song", Song::new(vec![SongPart::new("Verse 1", "")]))
        } else {
            Item::new(1, "New presentation", vec![Slide::text(1, "")])
        };
        item.library_id = Some(format!("{:016x}", crate::media::seed()));
        self.put_on_bench(item, Bench::Presentation, cx);
        // A new song starts with its words.
        self.words_mode = song;
        self.bench.update(cx, |b, cx| b.touch(cx));
    }

    pub(crate) fn edit_template(&mut self, name: &str, cx: &mut Context<Self>) {
        let found = self
            .document
            .read(cx)
            .templates()
            .iter()
            .find(|t| t.name == name)
            .cloned();
        if let Some(template) = found {
            let item = Item::new(1, name, vec![template.slide]);
            self.put_on_bench(item, Bench::Template(name.to_string()), cx);
        }
    }

    /// The page a template is on.
    pub(crate) fn template_page(&self, name: &str, cx: &Context<Self>) -> Section {
        let templates = self.document.read(cx).templates();
        match templates.iter().find(|t| t.name == name) {
            Some(t) if for_verses(t) => Section::Verses,
            _ => Section::Templates,
        }
    }

    pub(crate) fn edit_layout(&mut self, name: &str, cx: &mut Context<Self>) {
        let found = crate::layouts::custom(cx)
            .iter()
            .find(|t| t.name == name)
            .cloned();
        if let Some(layout) = found {
            let item = Item::new(1, name, vec![layout.slide]);
            self.put_on_bench(item, Bench::Layout(name.to_string()), cx);
        }
    }

    /// Saves a new template (a copy of `slide`, or a plain one) and picks
    /// it.
    fn new_template(&mut self, name: &str, slide: Option<Slide>, cx: &mut Context<Self>) {
        let taken: Vec<String> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .map(|t| t.name.to_lowercase())
            .collect();
        let name = free(name, |n| taken.contains(&n.to_lowercase()));
        let slide = slide.unwrap_or_else(|| {
            let mut slide = Slide::text(1, "Words go here");
            slide.elements[0].slot =
                Some(lucerna_core::Slot::Placeholder(lucerna_core::WORDS.into()));
            slide
        });
        self.document.update(cx, |d, cx| {
            d.save_template(Template::from_slide(name.clone(), &slide), cx)
        });
        self.ui.picked_name = Some(name);
        cx.notify();
    }

    pub(crate) fn templates_section(&self, cx: &mut Context<Self>) -> Div {
        let verses = self.ui.section == Section::Verses;
        let query = self.show_search.read(cx).text().to_lowercase();
        let templates: Vec<Template> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .filter(|t| for_verses(t) == verses)
            .filter(|t| t.name.to_lowercase().contains(query.trim()))
            .cloned()
            .collect();
        let picked = templates
            .iter()
            .find(|t| Some(&t.name) == self.ui.picked_name.as_ref())
            .or(templates.first())
            .cloned();
        let thumb = size(px(CARD), px(CARD / slide::ASPECT));
        let mut grid = div().flex().flex_wrap().gap_4();
        if templates.is_empty() {
            grid = grid.child(detail(if !query.trim().is_empty() {
                "Nothing matches."
            } else if verses {
                "None yet. A new one has a box for the verses and one for the reference."
            } else {
                "No templates yet. Make one here, or save any slide as one while you design it."
            }));
        }
        for template in &templates {
            let name = template.name.clone();
            let on = picked.as_ref().is_some_and(|p| p.name == name);
            let backdrop = self.slide_backdrop(&template.slide, cx);
            grid = grid.child(
                card(format!("template-{name}"), &name, on)
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        this.ui.picked_name = Some(name.clone());
                        if e.click_count() >= 2 {
                            this.edit_template(&name, cx);
                        }
                        cx.notify();
                    }))
                    .child(slide::canvas_with_video(
                        &template.slide.elements,
                        template.slide.fill,
                        backdrop,
                        thumb,
                    )),
            );
        }
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .id("templates")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_5()
                    .overflow_y_scroll()
                    .child(self.looks_head(
                        if verses {
                            "How Bible passages look: a template with a box for the verses and \
                             one for the reference. Choose which one passages use here or in \
                             Bibles."
                        } else {
                            "A design for slides. A Placeholder is a box each slide fills with \
                             its own words or picture; everything else is the same on every \
                             slide. Change a template and all its slides change."
                        },
                        push_button("template-new", Some("plus"), "New template", true).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if verses {
                                    this.new_passage_template(cx);
                                    return;
                                }
                                this.new_template("New template", None, cx);
                                if let Some(name) = this.ui.picked_name.clone() {
                                    this.edit_template(&name, cx);
                                }
                            }),
                        ),
                        cx,
                    ))
                    .child(grid),
            )
            .children(picked.map(|t| self.template_side(t, cx)))
    }

    fn template_side(&self, template: Template, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = template.name.clone();
        let document = self.document.read(cx);
        let presentation = document.presentation();
        // The picked row's first slide shows the template with real words.
        let sample = presentation
            .items
            .get(self.selected_item)
            .and_then(|i| i.slides.first())
            .cloned();
        let used: usize = presentation
            .items
            .iter()
            .filter(|i| match &i.song {
                Some(song) => song.template.as_ref().is_some_and(|t| t.name == name),
                None => i.slides.iter().any(|s| s.template.as_ref() == Some(&name)),
            })
            .count();
        // The words of a slide say nothing about a passage.
        let verses = for_verses(&template);
        let shown = match sample {
            _ if verses => Some(template.slide.clone()),
            sample => sample.map(|s| template.apply(&s)),
        };
        let width = 290.0;
        let (edit, copy, delete) = (name.clone(), template.clone(), name.clone());
        side("template-side", 330.0)
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex()
                    .child(self.field(Field::TemplateName(name.clone()), &name, "Name", cx)),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        push_button("template-edit", Some("pencil"), "Edit", true).on_click(
                            cx.listener(move |this, _, _, cx| this.edit_template(&edit, cx)),
                        ),
                    )
                    .child(
                        push_button("template-copy", Some("copy"), "Make a copy", false).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.new_template(
                                    &format!("{} copy", copy.name),
                                    Some(copy.slide.clone()),
                                    cx,
                                )
                            }),
                        ),
                    )
                    .child(self.delete_button(
                        "template-delete",
                        "Delete it. Slides made from it keep their look.",
                        cx,
                        move |this, cx| {
                            this.document
                                .update(cx, |d, cx| d.remove_template(&delete, cx));
                            this.ui.picked_name = None;
                        },
                    )),
            )
            .children(shown.map(|s| {
                let backdrop = self.slide_backdrop(&s, cx);
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(slide::canvas_with_video(
                        &s.elements,
                        s.fill,
                        backdrop,
                        size(px(width), px(width / slide::ASPECT)),
                    ))
                    .children((!verses).then(|| detail("With the words of the selected row")))
            }))
            .child(labeled(
                "Placeholders",
                detail(
                    match template
                        .placeholders()
                        .into_iter()
                        .map(crate::designer::placeholder_name)
                        .collect::<Vec<_>>()
                        .join(", ")
                    {
                        p if p.is_empty() => "None".to_string(),
                        p => p,
                    },
                )
                .flex_1()
                .min_w_0(),
            ))
            .children(verses.then(|| {
                let chosen = self.settings.read(cx).get().scripture.template == name;
                let pick = name.clone();
                switch("template-passages", "Bible passages use it", chosen).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let to = if chosen { String::new() } else { pick.clone() };
                        this.choose_passage_template(to, cx)
                    },
                ))
            }))
            .child(labeled(
                "Used by",
                detail(match used {
                    0 => "Nothing in this run of show".into(),
                    1 => "1 item in this run of show".to_string(),
                    n => format!("{n} items in this run of show"),
                }),
            ))
    }

    /// `layout` as it looks now, at this width.
    pub(crate) fn layout_picture(
        &self,
        layout: &Layout,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let snapshot = self.live.read(cx).snapshot();
        let live = snapshot.is_live();
        // With nothing live, sample words show what goes where.
        let snapshot = if live { snapshot } else { sample() };
        let backdrop = live
            .then(|| self.media.update(cx, |m, cx| m.backdrop(cx)))
            .flatten();
        let timers = self.timers.read(cx).list();
        let outputs = self.outputs.read(cx).layouts(cx);
        layout_view::draw(
            layout,
            layout_view::Inputs {
                snapshot: &snapshot,
                backdrop,
                timers: &timers,
                outputs: &outputs,
                motion: None,
                output: None,
                moving: false,
            },
            size(px(width), px(width / slide::ASPECT)),
        )
    }

    /// Opens a layout to change it. One that comes with Lucerna opens as
    /// the operator's own version, which its outputs then show.
    fn edit_any_layout(&mut self, layout: &Layout, cx: &mut Context<Self>) {
        if layout.design.is_some() {
            self.edit_layout(&layout.name, cx);
            return;
        }
        self.copy_layout(layout, cx);
        let Some(name) = self.ui.picked_name.clone() else {
            return;
        };
        let mine = format!("{}{name}", lucerna_core::CUSTOM);
        self.outputs.update(cx, |o, cx| {
            for output in o.list() {
                if output.layout == layout.id {
                    o.set_layout(output.id, &mine, cx);
                }
            }
        });
    }

    /// Makes a layout of the operator's own from another one and opens it.
    pub(crate) fn copy_layout(&mut self, from: &Layout, cx: &mut Context<Self>) {
        let name = if from.design.is_some() {
            format!("{} copy", from.name)
        } else {
            format!("My {}", from.name.to_lowercase())
        };
        let name = crate::layouts::free_name(&name, cx);
        let made = Template {
            name: name.clone(),
            slide: from.to_design(),
        };
        if let Err(error) = crate::layouts::save(&made, cx) {
            self.document.update(cx, |d, cx| {
                d.tell(format!("Could not save the layout: {error}"), cx)
            });
            return;
        }
        self.ui.picked_name = Some(name.clone());
        self.edit_layout(&name, cx);
    }

    pub(crate) fn layouts_section(&self, cx: &mut Context<Self>) -> Div {
        let query = self.show_search.read(cx).text().to_lowercase();
        let mut layouts = crate::layouts::all(cx);
        layouts.retain(|l| l.name.to_lowercase().contains(query.trim()));
        let picked = layouts
            .iter()
            .find(|l| Some(&l.id) == self.ui.picked_name.as_ref())
            .or_else(|| {
                layouts
                    .iter()
                    .find(|l| l.design.is_some() && Some(&l.name) == self.ui.picked_name.as_ref())
            })
            .or(layouts.first())
            .cloned();
        let mut grid = div().flex().flex_wrap().gap_4();
        for layout in &layouts {
            let id = layout.id.clone();
            let on = picked.as_ref().is_some_and(|p| p.id == id);
            let open = layout.clone();
            grid = grid.child(
                card(format!("layout-{id}"), &layout.name, on)
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        this.ui.picked_name = Some(id.clone());
                        if e.click_count() >= 2 {
                            this.edit_any_layout(&open, cx);
                        }
                        cx.notify();
                    }))
                    .child(self.layout_picture(layout, CARD, cx)),
            );
        }
        div()
            .size_full()
            .flex()
            .child(
                div()
                    .id("layouts")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_5()
                    .overflow_y_scroll()
                    .child(
                        crate::library_screen::page(
                            "Layouts",
                            "What an output shows. Design one like a slide: each box can show the \
                         current or next words, a picture of a slide, another output, a timer, \
                         the clock, or your own words. Then choose it for an output.",
                        )
                        .child(crate::ui::search_box(&self.show_search))
                        .child(
                            push_button("layout-new", Some("plus"), "New layout", true).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let empty = Layout::custom(
                                        "New layout",
                                        &Layout::to_design(&lucerna_core::layout("stage-words")),
                                    );
                                    let mut start = empty;
                                    start.design = None;
                                    start.name = "layout".into();
                                    this.copy_layout(&start, cx);
                                }),
                            ),
                        ),
                    )
                    .child(grid),
            )
            .children(picked.map(|l| self.layout_side(l, cx)))
    }

    fn layout_side(&self, layout: Layout, cx: &mut Context<Self>) -> Stateful<Div> {
        let own = layout.design.is_some();
        let name = layout.name.clone();
        let outputs = self.outputs.read(cx).list();
        let used: Vec<String> = outputs
            .iter()
            .filter(|o| o.layout == layout.id)
            .map(|o| o.name.clone())
            .collect();
        let id = layout.id.clone();
        let choices = outputs
            .iter()
            .filter(|o| o.layout != layout.id)
            .map(|o| {
                let (output, id) = (o.id, id.clone());
                choice(o.name.clone(), move |this: &mut Self, _, cx| {
                    this.outputs
                        .update(cx, |o, cx| o.set_layout(output, &id, cx))
                })
            })
            .collect();
        let (edit, delete, copy) = (layout.clone(), name.clone(), layout.clone());
        let title = if own {
            div()
                .flex()
                .child(self.field(Field::LayoutName(name.clone()), &name, "Name", cx))
        } else {
            div().child(name.clone())
        };
        side("layout-side", 330.0)
            .child(title.text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD))
            .children((!own).then(|| detail(layout.purpose.clone())))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        push_button("layout-edit", Some("pencil"), "Edit", true)
                            .when(!own, |d| {
                                d.tooltip(|_, cx| {
                                    crate::present::tooltip_view(
                                        "Opens your own version of it, and the outputs that use \
                                         this layout change to yours. The original stays here."
                                            .into(),
                                        cx,
                                    )
                                })
                            })
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.edit_any_layout(&edit, cx)),
                            ),
                    )
                    .child(
                        push_button("layout-copy", Some("copy"), "Make a copy", false).on_click(
                            cx.listener(move |this, _, _, cx| this.copy_layout(&copy, cx)),
                        ),
                    )
                    .children(own.then(|| {
                        self.delete_button("layout-delete", "Delete it", cx, move |this, cx| {
                            let _ = crate::layouts::remove(&delete, cx);
                            this.ui.picked_name = None;
                            cx.notify();
                        })
                    })),
            )
            .child(self.layout_picture(&layout, 290.0, cx))
            .child(labeled(
                "Used on",
                detail(if used.is_empty() {
                    "No output yet".into()
                } else {
                    used.join(", ")
                }),
            ))
            .child(self.dropdown("layout-use", "Use it on\u{2026}", 200.0, choices, cx))
    }

    /// Gives a template or layout another name, everywhere it is used.
    pub(crate) fn rename_design(&mut self, field: &Field, to: &str, cx: &mut Context<Self>) {
        if to.is_empty() {
            return;
        }
        match field {
            Field::TemplateName(from) if from != to => {
                self.document
                    .update(cx, |d, cx| d.rename_template(from, to, cx));
                self.settings.update(cx, |s, cx| {
                    s.update(
                        |s| {
                            for m in &mut s.messages {
                                if m.template.as_ref() == Some(from) {
                                    m.template = Some(to.to_string());
                                }
                            }
                        },
                        cx,
                    )
                });
                self.ui.picked_name = Some(to.to_string());
            }
            Field::LayoutName(from) if from != to => {
                let to = crate::layouts::free_name(to, cx);
                let old_id = format!("{}{from}", lucerna_core::CUSTOM);
                if crate::layouts::rename(from, &to, cx).is_err() {
                    return;
                }
                let new_id = format!("{}{to}", lucerna_core::CUSTOM);
                self.settings.update(cx, |s, cx| {
                    s.update(
                        |s| {
                            let used = s.looks.iter_mut().flat_map(|l| &mut l.outputs);
                            for output in used.filter(|o| o.layout == old_id) {
                                output.layout = new_id.clone();
                            }
                            let steps = s.events.iter_mut().flat_map(|e| &mut e.steps);
                            for step in steps {
                                if step.kind == "set_layout" && step.text == old_id {
                                    step.text = new_id.clone();
                                }
                            }
                        },
                        cx,
                    )
                });
                self.sequences
                    .update(cx, |s, cx| s.layout_renamed(&old_id, &new_id, cx));
                self.outputs.update(cx, |o, cx| {
                    for output in o.list() {
                        if output.layout == old_id {
                            o.follow_name(output.id, &new_id, cx);
                        }
                    }
                });
                self.ui.picked_name = Some(new_id);
            }
            _ => {}
        }
        cx.notify();
    }
}

pub(crate) fn free(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_string();
    }
    (2..)
        .map(|n| format!("{name} {n}"))
        .find(|n| !taken(n))
        .unwrap_or_default()
}

/// A card in a gallery, with room for its picture above its name.
pub(crate) fn card(id: String, name: &str, on: bool) -> Stateful<Div> {
    div()
        .id(ElementId::Name(id.into()))
        .flex()
        .flex_col_reverse()
        .gap_2()
        .p_2()
        .rounded_md()
        .border_1()
        .border_color(if on {
            theme::preview_blue()
        } else {
            theme::line()
        })
        .bg(theme::deep_navy())
        .cursor_pointer()
        .hover(|s| s.border_color(theme::mist()))
        .child(
            div()
                .w(px(CARD))
                .truncate()
                .text_size(px(13.0))
                .child(name.to_string()),
        )
}

/// What the pictures of layouts show while nothing is live.
fn sample() -> std::sync::Arc<lucerna_core::LiveSnapshot> {
    static SAMPLE: std::sync::OnceLock<std::sync::Arc<lucerna_core::LiveSnapshot>> =
        std::sync::OnceLock::new();
    SAMPLE
        .get_or_init(|| {
            let mut now = Slide::text(1, "The words on\nthe screens now");
            now.stage_notes = "Notes for the stage".into();
            let next = Slide::text(2, "The words that\ncome next");
            let mut engine = lucerna_core::Engine::new();
            let show = lucerna_core::Presentation::new(
                u64::MAX,
                "Sample",
                vec![Item::new(1, "Sample", vec![now, next])],
            );
            let _ = engine.apply(lucerna_core::Command::Load(show));
            let _ = engine.apply(lucerna_core::Command::GoLive(None));
            engine.snapshot()
        })
        .clone()
}
