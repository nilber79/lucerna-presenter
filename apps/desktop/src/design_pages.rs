//! The Library's templates and stage layouts, and opening things of the
//! library in the designer without a run of show.

use crate::language::{t, tf};
use gpui::{Context, Div, ElementId, Entity, FontWeight, Stateful, div, prelude::*, px, size};
use lucerna_core::{Cursor, Item, Layout, Slide, Song, SongPart, Template};

use crate::{
    document::{Bench, Document},
    layout_view,
    library_screen::{Section, labeled, side},
    operator::{OperatorWindow, Screen},
    overlay_pages::BAR,
    scrollbar::Scrolls,
    slide, theme,
    ui::{Field, choice, context_line, context_row, detail, push_button, switch},
};

/// Width of a card in the galleries.
pub(crate) const CARD: f32 = 230.0;

/// Whether a template is made for Bible passages: it has a place for the
/// reference.
pub(crate) fn for_verses(template: &Template) -> bool {
    template.placeholders().contains(&lucerna_core::REFERENCE)
}

/// Whether a template is made for messages: it has a place for one.
pub(crate) fn for_messages(template: &Template) -> bool {
    template.placeholders().contains(&lucerna_core::MESSAGE)
}

/// The page of the Library a template is on.
fn page_of(template: &Template) -> Section {
    if for_messages(template) {
        Section::MessageLooks
    } else if for_verses(template) {
        Section::Verses
    } else {
        Section::Templates
    }
}

/// What a template's tags are kept under in the settings.
pub(crate) fn template_key(name: &str) -> String {
    format!("template:{name}")
}

/// What a layout's tags are kept under.
fn layout_key(id: &str) -> String {
    format!("layout:{id}")
}

impl OperatorWindow {
    /// The tags of a template or layout.
    pub(crate) fn design_tags(&self, key: &str, cx: &gpui::App) -> Vec<String> {
        let tags = &self.settings.read(cx).get().design_tags;
        tags.get(key).cloned().unwrap_or_default()
    }

    /// Whether a template or layout has the tag its page is filtered by.
    pub(crate) fn has_picked_tag(&self, key: &str, cx: &gpui::App) -> bool {
        let tag = self.ui.show_tag.as_ref();
        tag.is_none_or(|t| crate::library_screen::has_tag(&self.design_tags(key, cx), t))
    }

    /// Keeps the tags of a template or layout with its new name, or drops
    /// them when it is gone.
    pub(crate) fn move_design_tags(
        &mut self,
        from: &str,
        to: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        self.settings.update(cx, |s, cx| {
            if s.get().design_tags.contains_key(from) {
                s.update(
                    |s| {
                        if let (Some(tags), Some(to)) = (s.design_tags.remove(from), to) {
                            s.design_tags.insert(to.to_string(), tags);
                        }
                    },
                    cx,
                )
            }
        });
    }

    /// The tags in the settings of a template or layout, to type.
    pub(crate) fn design_tags_line(&self, key: String, cx: &mut Context<Self>) -> Div {
        let tags = self.design_tags(&key, cx).join(", ");
        self.tags_line(Field::DesignTags(key), &tags, cx)
    }

    fn delete_template(&mut self, name: &str, cx: &mut Context<Self>) {
        self.document
            .update(cx, |d, cx| d.remove_template(name, cx));
        self.move_design_tags(&template_key(name), None, cx);
        self.ui.picked_name = None;
    }

    fn delete_layout(&mut self, name: &str, cx: &mut Context<Self>) {
        let _ = crate::layouts::remove(name, cx);
        // One of Lucerna's is back as it was, with its tags.
        let id = crate::layouts::id_of(name);
        if !crate::layouts::all(cx).iter().any(|l| l.id == id) {
            self.move_design_tags(&layout_key(&id), None, cx);
        }
        self.ui.picked_name = None;
        cx.notify();
    }

    /// Makes one of Lucerna's layouts what it was before the operator
    /// changed it.
    fn put_layout_back(&mut self, name: &str, cx: &mut Context<Self>) {
        let said = if crate::layouts::changed(name, cx) {
            self.delete_layout(name, cx);
            tf("\u{201c}{name}\u{201d} is the original again.", &[&name])
        } else {
            tf(
                "\u{201c}{name}\u{201d} is the original. It hasn\u{2019}t been changed.",
                &[&name],
            )
        };
        self.document.update(cx, |d, cx| d.tell(said, cx));
    }

    /// The right-click menu of a template on its page.
    fn template_menu(
        &mut self,
        template: &Template,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let name = template.name.clone();
        self.ui.picked_name = Some(name.clone());
        let key = template_key(&name);
        let tags = self.design_tags(&key, cx).join(", ");
        let copy = template.clone();
        let (edit, rename, delete) = (name.clone(), name.clone(), name.clone());
        let rows = vec![
            context_row("pencil", t("Edit"), move |this, _, cx| {
                this.edit_template(&edit, cx)
            }),
            context_row("text-cursor-input", t("Rename"), move |this, window, cx| {
                this.edit_field(Field::TemplateName(rename.clone()), &rename, window, cx)
            }),
            context_row("copy", t("Make a copy"), move |this, _, cx| {
                this.new_template(&tf("{} copy", &[&copy.name]), Some(copy.slide.clone()), cx)
            }),
            context_row("tag", t("Edit tags"), move |this, window, cx| {
                this.edit_field(Field::DesignTags(key.clone()), &tags, window, cx)
            }),
            context_line(),
            context_row("trash-2", t("Delete"), move |this, _, cx| {
                this.delete_template(&delete, cx)
            }),
        ];
        self.open_context(at, name, rows, cx);
    }

    /// The right-click menu of a layout on its page.
    fn layout_menu(
        &mut self,
        layout: &Layout,
        at: gpui::Point<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.ui.picked_name = Some(layout.id.clone());
        let own = layout.design.is_some();
        let key = layout_key(&layout.id);
        let tags = self.design_tags(&key, cx).join(", ");
        let name = layout.name.clone();
        let (edit, copy) = (layout.clone(), layout.clone());
        let mut rows = vec![context_row("pencil", t("Edit"), move |this, _, cx| {
            this.edit_layout(&edit.name, cx)
        })];
        if own {
            let rename = name.clone();
            rows.push(context_row(
                "text-cursor-input",
                t("Rename"),
                move |this, window, cx| {
                    this.edit_field(Field::LayoutName(rename.clone()), &rename, window, cx)
                },
            ));
        }
        rows.push(context_row("copy", t("Make a copy"), move |this, _, cx| {
            this.copy_layout(&copy, cx)
        }));
        rows.push(context_row(
            "tag",
            t("Edit tags"),
            move |this, window, cx| {
                this.edit_field(Field::DesignTags(key.clone()), &tags, window, cx)
            },
        ));
        rows.push(context_line());
        for output in self.outputs.read(cx).list() {
            let (to, id) = (output.id, layout.id.clone());
            let on = output.layout == layout.id;
            rows.push(context_row(
                if on { "check" } else { "monitor" },
                tf("Show it on {}", &[&output.name]),
                move |this, _, cx| this.change_outputs(cx, |o, cx| o.set_layout(to, &id, cx)),
            ));
        }
        // The ones that come with Lucerna stay; they can only go back to
        // how they were.
        let delete = name.clone();
        rows.push(context_line());
        rows.push(if crate::layouts::is_builtin(&name) {
            context_row("undo-2", t("Put the original back"), move |this, _, cx| {
                this.put_layout_back(&delete, cx)
            })
        } else {
            context_row("trash-2", t("Delete"), move |this, _, cx| {
                this.delete_layout(&delete, cx)
            })
        });
        self.open_context(at, name, rows, cx);
    }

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
                d.tell(
                    tf("Could not open that presentation: {error}", &[&error]),
                    cx,
                )
            }),
        }
    }

    /// Starts a new song or presentation in the library and opens it.
    pub(crate) fn new_library_item(&mut self, song: bool, cx: &mut Context<Self>) {
        let mut item = if song {
            Item::song(
                1,
                t("New song"),
                Song::new(vec![SongPart::new(t("Verse 1"), "")]),
            )
        } else {
            Item::new(1, t("New presentation"), vec![Slide::text(1, "")])
        };
        let font = crate::new_font::chosen(&self.settings, cx);
        crate::new_font::on_item(&mut item, font.as_deref());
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
        let found = templates.iter().find(|t| t.name == name);
        found.map_or(Section::Templates, page_of)
    }

    pub(crate) fn edit_layout(&mut self, name: &str, cx: &mut Context<Self>) {
        if let Some(layout) = crate::layouts::design(name, cx) {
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
            let font = crate::new_font::chosen(&self.settings, cx);
            crate::new_font::on_element(&mut slide.elements[0], font.as_deref());
            slide
        });
        self.document.update(cx, |d, cx| {
            d.save_template(Template::from_slide(name.clone(), &slide), cx)
        });
        self.ui.picked_name = Some(name);
        cx.notify();
    }

    pub(crate) fn templates_section(&self, cx: &mut Context<Self>) -> Div {
        let page = self.ui.section;
        let verses = page == Section::Verses;
        let messages = page == Section::MessageLooks;
        let query = self.show_search.read(cx).text().to_lowercase();
        let templates: Vec<Template> = self
            .document
            .read(cx)
            .templates()
            .iter()
            .filter(|t| page_of(t) == page)
            .filter(|t| t.name.to_lowercase().contains(query.trim()))
            .filter(|t| self.has_picked_tag(&template_key(&t.name), cx))
            .cloned()
            .collect();
        let all = self.document.read(cx).templates();
        let tags = all
            .iter()
            .filter(|t| page_of(t) == page)
            .flat_map(|t| self.design_tags(&template_key(&t.name), cx))
            .collect();
        let filter = self.tag_filter(tags, cx);
        let named = templates
            .iter()
            .find(|t| Some(&t.name) == self.ui.picked_name.as_ref());
        // The bar every message has until it gets a template of its own.
        let bar =
            messages && self.ui.show_tag.is_none() && t(BAR).to_lowercase().contains(query.trim());
        let bar_picked = bar && named.is_none();
        let picked = named.or(templates.first().filter(|_| !bar_picked)).cloned();
        let thumb = size(px(CARD), px(CARD / slide::ASPECT));
        let mut grid = div().flex().flex_wrap().gap_4();
        if bar {
            let look = crate::messages::bar_template(BAR, false).slide;
            grid = grid.child(
                card("message-bar".into(), t(BAR), bar_picked)
                    .on_click(cx.listener(|this, e: &gpui::ClickEvent, _, cx| {
                        this.ui.picked_name = None;
                        if e.click_count() >= 2 {
                            this.new_message_look(false, cx);
                        }
                        cx.notify();
                    }))
                    .child(slide::canvas_with_video(
                        &look.elements,
                        look.fill,
                        None,
                        thumb,
                    )),
            );
        } else if templates.is_empty() {
            grid = grid.child(detail(
                if !query.trim().is_empty() || self.ui.show_tag.is_some() {
                    t("Nothing matches.")
                } else if verses {
                    t("None yet. A new one has a box for the verses and one for the reference.")
                } else {
                    t("No templates yet. Make one here, or save any slide as one while you design it.")
                },
            ));
        }
        for template in &templates {
            let name = template.name.clone();
            let on = picked.as_ref().is_some_and(|p| p.name == name);
            let backdrop = self.slide_backdrop(&template.slide, cx);
            let menu = template.clone();
            grid = grid.child(
                card(format!("template-{name}"), &name, on)
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                            this.template_menu(&menu, e.position, cx)
                        }),
                    )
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
                    .scrolls("templates")
                    .child(self.looks_head(
                        if verses {
                            t("How Bible passages look: a template with a box for the verses and \
                             one for the reference. Choose which one passages use here or in \
                             Bibles.")
                        } else if messages {
                            t("How messages look: a template with a box for the message. Choose \
                             which one a message uses under Look in Setup, Messages.")
                        } else {
                            t("A design for slides. A Placeholder is a box each slide fills with \
                             its own words or picture; everything else is the same on every \
                             slide. Change a template and all its slides change. An output shows \
                             slides in this look while its layout (Outputs, Layouts) is Slides.")
                        },
                        push_button("template-new", Some("plus"), t("New template"), true).on_click(
                            cx.listener(move |this, _, _, cx| {
                                if verses {
                                    this.new_passage_template(cx);
                                    return;
                                }
                                if messages {
                                    this.new_message_look(false, cx);
                                    return;
                                }
                                this.new_template(t("New template"), None, cx);
                                if let Some(name) = this.ui.picked_name.clone() {
                                    this.edit_template(&name, cx);
                                }
                            }),
                        ),
                        cx,
                    ))
                    .children(filter.map(|f| div().flex().child(f)))
                    .child(grid),
            )
            .children(picked.map(|t| self.template_side(t, cx)))
            .children(bar_picked.then(|| self.bar_side(cx)))
    }

    /// Makes a template for messages from the bar and opens it.
    fn new_message_look(&mut self, stage: bool, cx: &mut Context<Self>) {
        let look = crate::messages::bar_template("", stage);
        self.new_template(t("Message"), Some(look.slide), cx);
        if let Some(name) = self.ui.picked_name.clone() {
            self.edit_template(&name, cx);
        }
    }

    /// The built-in bar: its two colors, and a way to make one's own of it.
    fn bar_side(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let used = self.messages_in(None, cx);
        let looks = [
            (false, "bar-audience", t("On the audience\u{2019}s screens")),
            (true, "bar-stage", t("On the stage")),
        ];
        side("template-side", 330.0)
            .child(
                div()
                    .text_size(px(18.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t(BAR)),
            )
            .child(detail(t(
                "Comes with Lucerna. A message has this look until you choose another one for it.",
            )))
            .children(looks.map(|(stage, id, title)| {
                let look = crate::messages::bar_template(BAR, stage).slide;
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(slide::canvas_with_video(
                        &look.elements,
                        look.fill,
                        None,
                        size(px(290.0), px(290.0 / slide::ASPECT)),
                    ))
                    .child(detail(title))
                    .child(div().flex().child(
                        push_button(id, Some("copy"), t("Make your own from it"), false).on_click(
                            cx.listener(move |this, _, _, cx| this.new_message_look(stage, cx)),
                        ),
                    ))
            }))
            .child(labeled(t("Used by"), detail(used).flex_1().min_w_0()))
    }

    /// The names of the messages shown in a template, or in the built-in bar.
    fn messages_in(&self, template: Option<&str>, cx: &Context<Self>) -> String {
        let templates = self.document.read(cx).templates();
        let exists = |name: &&str| templates.iter().any(|t| t.name == *name);
        let messages = &self.settings.read(cx).get().messages;
        let names: Vec<&str> = messages
            .iter()
            .filter(|m| m.template.as_deref().filter(exists) == template)
            .map(|m| m.name.as_str())
            .collect();
        if names.is_empty() {
            t("No message yet").into()
        } else {
            names.join(", ")
        }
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
                Some(song) => [&song.template, &song.credits_template]
                    .into_iter()
                    .flatten()
                    .any(|t| t.name == name),
                None => i.slides.iter().any(|s| s.template.as_ref() == Some(&name)),
            })
            .count();
        // The words of a slide say nothing about a passage.
        let page = page_of(&template);
        let verses = page == Section::Verses;
        let messages = page == Section::MessageLooks;
        let own_words = verses || messages;
        let shown = match sample {
            _ if own_words => Some(template.slide.clone()),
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
                    .child(self.field(Field::TemplateName(name.clone()), &name, t("Name"), cx)),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        push_button("template-edit", Some("pencil"), t("Edit"), true).on_click(
                            cx.listener(move |this, _, _, cx| this.edit_template(&edit, cx)),
                        ),
                    )
                    .child(
                        push_button("template-copy", Some("copy"), t("Make a copy"), false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.new_template(
                                    &tf("{} copy", &[&copy.name]),
                                    Some(copy.slide.clone()),
                                    cx,
                                )
                            })),
                    )
                    .child(self.delete_button(
                        "template-delete",
                        t("Delete it. Slides made from it keep their look."),
                        cx,
                        move |this, cx| this.delete_template(&delete, cx),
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
                    .children((!own_words).then(|| detail(t("With the words of the selected row"))))
            }))
            .child(self.design_tags_line(template_key(&name), cx))
            .child(labeled(
                t("Placeholders"),
                detail(
                    match template
                        .placeholders()
                        .into_iter()
                        .map(crate::designer::placeholder_name)
                        .collect::<Vec<_>>()
                        .join(", ")
                    {
                        p if p.is_empty() => t("None").to_string(),
                        p => p,
                    },
                )
                .flex_1()
                .min_w_0(),
            ))
            .children(verses.then(|| {
                let chosen = self.settings.read(cx).get().scripture.template == name;
                let pick = name.clone();
                switch("template-passages", t("Bible passages use it"), chosen).on_click(
                    cx.listener(move |this, _, _, cx| {
                        let to = if chosen { String::new() } else { pick.clone() };
                        this.choose_passage_template(to, cx)
                    }),
                )
            }))
            .child(labeled(
                t("Used by"),
                detail(match used {
                    _ if messages => self.messages_in(Some(&name), cx),
                    0 => t("Nothing in this run of show").into(),
                    1 => t("1 item in this run of show").to_string(),
                    n => tf("{n} items in this run of show", &[&n]),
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
                marks: None,
                bare: false,
            },
            size(px(width), px(width / slide::ASPECT)),
        )
    }

    /// Makes a layout of the operator's own from another one and opens it.
    pub(crate) fn copy_layout(&mut self, from: &Layout, cx: &mut Context<Self>) {
        let name = if from.design.is_some() {
            tf("{} copy", &[&from.name])
        } else {
            tf("My {}", &[&from.name.to_lowercase()])
        };
        let name = crate::layouts::free_name(&name, cx);
        let made = Template {
            name: name.clone(),
            slide: from.to_design(),
        };
        if let Err(error) = crate::layouts::save(&made, cx) {
            self.document.update(cx, |d, cx| {
                d.tell(tf("Could not save the layout: {error}", &[&error]), cx)
            });
            return;
        }
        self.ui.picked_name = Some(name.clone());
        self.edit_layout(&name, cx);
    }

    pub(crate) fn layouts_section(&self, cx: &mut Context<Self>) -> Div {
        let query = self.show_search.read(cx).text().to_lowercase();
        let mut layouts = crate::layouts::all(cx);
        let tags = layouts
            .iter()
            .flat_map(|l| self.design_tags(&layout_key(&l.id), cx))
            .collect();
        let filter = self.tag_filter(tags, cx);
        layouts.retain(|l| {
            l.name.to_lowercase().contains(query.trim())
                && self.has_picked_tag(&layout_key(&l.id), cx)
        });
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
        if layouts.is_empty() {
            grid = grid.child(detail(t("Nothing matches.")));
        }
        for layout in &layouts {
            let id = layout.id.clone();
            let on = picked.as_ref().is_some_and(|p| p.id == id);
            let (open, menu) = (layout.clone(), layout.clone());
            grid = grid.child(
                card(format!("layout-{id}"), &layout.name, on)
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                            this.layout_menu(&menu, e.position, cx)
                        }),
                    )
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                        this.ui.picked_name = Some(id.clone());
                        if e.click_count() >= 2 {
                            this.edit_layout(&open.name, cx);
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
                    .scrolls("layouts")
                    .child(
                        crate::library_screen::page(
                            t("Layouts"),
                            t("What an output shows. \u{201c}Slides\u{201d} shows every slide just as it was \
                         designed, its template included, and is what an audience usually sees. \
                         The others show the words, notes, timers or clock in their own way, for \
                         a stage or a stream. Design one like a slide and choose it for an output."),
                        )
                        .child(crate::ui::search_box(&self.show_search))
                        .child(
                            push_button("layout-new", Some("plus"), t("New layout"), true).on_click(
                                cx.listener(|this, _, _, cx| {
                                    let empty = Layout::custom(
                                        t("New layout"),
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
                    .children(filter.map(|f| div().flex().child(f)))
                    .child(grid),
            )
            .children(picked.map(|l| self.layout_side(l, cx)))
    }

    fn layout_side(&self, layout: Layout, cx: &mut Context<Self>) -> Stateful<Div> {
        let own = layout.design.is_some();
        let back = crate::layouts::changed(&layout.name, cx);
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
                    this.change_outputs(cx, |o, cx| o.set_layout(output, &id, cx))
                })
            })
            .collect();
        let (edit, delete, copy) = (layout.clone(), name.clone(), layout.clone());
        let title = if own {
            div()
                .flex()
                .child(self.field(Field::LayoutName(name.clone()), &name, t("Name"), cx))
        } else {
            div().child(name.clone())
        };
        side("layout-side", 330.0)
            .child(title.text_size(px(18.0)).font_weight(FontWeight::SEMIBOLD))
            .children((!layout.purpose.is_empty()).then(|| detail(layout.purpose.clone())))
            .children(back.then(|| {
                detail(t(
                    "You changed this layout. Right-click it to put the original back.",
                ))
            }))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        push_button("layout-edit", Some("pencil"), t("Edit"), true).on_click(
                            cx.listener(move |this, _, _, cx| this.edit_layout(&edit.name, cx)),
                        ),
                    )
                    .child(
                        push_button("layout-copy", Some("copy"), t("Make a copy"), false).on_click(
                            cx.listener(move |this, _, _, cx| this.copy_layout(&copy, cx)),
                        ),
                    )
                    .children((own || back).then(|| {
                        let looks = if back {
                            ("undo-2", t("Put the original back"), t("Put it back?"))
                        } else {
                            ("trash-2", t("Delete it"), t("Delete?"))
                        };
                        self.sure_button("layout-delete", looks, cx, move |this, cx| {
                            this.delete_layout(&delete, cx)
                        })
                    })),
            )
            .child(self.layout_picture(&layout, 290.0, cx))
            .child(self.design_tags_line(layout_key(&layout.id), cx))
            .child(labeled(
                t("Used on"),
                detail(if used.is_empty() {
                    t("No output yet").into()
                } else {
                    used.join(", ")
                }),
            ))
            .child(self.dropdown("layout-use", t("Use it on\u{2026}"), 200.0, choices, cx))
    }

    /// Gives the template, layout or overlay that is being designed another
    /// name.
    pub(crate) fn rename_on_bench(&mut self, to: &str, cx: &mut Context<Self>) {
        let Some(bench) = self.bench.read(cx).bench().cloned() else {
            return;
        };
        // What was changed so far is saved under the old name first.
        self.commit_typing(cx);
        self.bench.update(cx, |b, cx| b.flush(cx));
        let named = match bench {
            Bench::Presentation => None,
            Bench::Template(from) => {
                let templates = self.bench.read(cx).templates().to_vec();
                self.document.update(cx, |d, _| d.set_templates(templates));
                self.ui.picked_name = Some(from.clone());
                self.rename_design(&Field::TemplateName(from), to, cx);
                self.ui.picked_name.clone()
            }
            Bench::Layout(from) => {
                let id = crate::layouts::id_of(&from);
                self.ui.picked_name = Some(id.clone());
                self.rename_design(&Field::LayoutName(from), to, cx);
                let id = self.ui.picked_name.clone().unwrap_or(id);
                let all = crate::layouts::all(cx);
                all.into_iter().find(|l| l.id == id).map(|l| l.name)
            }
            Bench::Overlay(from) => {
                let id = self.overlay_named(&from, cx);
                id.and_then(|id| {
                    self.rename_overlay(id, to, cx);
                    let all = &self.settings.read(cx).get().overlays;
                    all.iter().find(|o| o.id == id).map(|o| o.name.clone())
                })
            }
        };
        if let Some(name) = named {
            self.bench.update(cx, |b, cx| b.bench_renamed(&name, cx));
        }
    }

    fn overlay_named(&self, name: &str, cx: &gpui::App) -> Option<u32> {
        let all = &self.settings.read(cx).get().overlays;
        all.iter().find(|o| o.name == name).map(|o| o.id)
    }

    /// Gives a template or layout another name, everywhere it is used.
    pub(crate) fn rename_design(&mut self, field: &Field, to: &str, cx: &mut Context<Self>) {
        if to.is_empty() {
            return;
        }
        match field {
            Field::TemplateName(from) if from != to => {
                let templates = self.document.read(cx).templates();
                let others = templates.iter().map(|t| &t.name).filter(|n| *n != from);
                let to = &free(to, |n| {
                    others.clone().any(|other| other.eq_ignore_ascii_case(n))
                });
                self.document
                    .update(cx, |d, cx| d.rename_template(from, to, cx));
                self.move_design_tags(&template_key(from), Some(&template_key(to)), cx);
                self.settings.update(cx, |s, cx| {
                    s.update(
                        |s| {
                            if s.scripture.template == *from {
                                s.scripture.template = to.to_string();
                            }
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
                let to = crate::layouts::free_name_for(from, to, cx);
                let old_id = crate::layouts::id_of(from);
                if crate::layouts::rename(from, &to, cx).is_err() {
                    return;
                }
                let new_id = crate::layouts::id_of(&to);
                self.settings.update(cx, |s, cx| {
                    s.update(
                        |s| {
                            let used = s.looks.iter_mut().flat_map(|l| &mut l.outputs);
                            for output in used.filter(|o| o.layout == old_id) {
                                output.layout = new_id.clone();
                            }
                            s.renamed_layouts.retain(|(from, _)| *from != old_id);
                            s.renamed_layouts.push((old_id.clone(), new_id.clone()));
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
                self.move_design_tags(&layout_key(&old_id), Some(&layout_key(&new_id)), cx);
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
        .map(|n| tf("{name} {n}", &[&name, &n]))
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
            now.stage_notes = t("Notes for the stage").into();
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
