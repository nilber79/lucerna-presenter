//! The operator window's frame: the top bar with the presentation menu,
//! the screen tabs, output status and clock, and the screen shown when no
//! presentation is open.

use gpui::{
    AnyElement, Context, Div, ElementId, FontWeight, MouseButton, SharedString, Window, div, img,
    prelude::*, px,
};

use crate::{
    CloseFile, NewFile, OpenFile, SaveFile, SaveFileAs, file_actions,
    operator::{OperatorWindow, Screen},
    outputs::{Role, Status},
    theme,
};

/// Height of the top bar.
const BAR_HEIGHT: f32 = 52.0;

impl OperatorWindow {
    pub(crate) fn top_bar(&self, cx: &mut Context<Self>) -> Div {
        let document = self.document.read(cx);
        let closed = document.is_closed();
        let (name, state, state_color) = if closed {
            (
                "Nothing open".to_string(),
                "Open or start one".to_string(),
                theme::mist(),
            )
        } else if document.dirty() {
            (
                document.display_name(),
                "Unsaved changes".to_string(),
                theme::gold_light(),
            )
        } else if document.path().is_some() {
            (document.display_name(), "Saved".to_string(), theme::mist())
        } else {
            (
                document.display_name(),
                "Not saved yet".to_string(),
                theme::mist(),
            )
        };
        let menu_open = self.menu_open;
        let name_button = div()
            .id("presentation-menu")
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .when(menu_open, |d| d.bg(theme::line()))
            .hover(|s| s.bg(theme::line()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.menu_open = !this.menu_open;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(state_color)
                            .child(state),
                    ),
            )
            .child(div().text_color(theme::mist()).child("\u{25be}"));

        let mut tabs = div().flex().gap_1().ml_3();
        for screen in Screen::ALL {
            let active = self.screen == screen && !closed;
            tabs = tabs.child(
                div()
                    .id(ElementId::Name(format!("tab-{}", screen.label()).into()))
                    .px_3()
                    .py(px(7.0))
                    .rounded_md()
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(theme::line())
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::soft_white())
                    })
                    .when(!active, |d| {
                        d.text_color(theme::mist())
                            .hover(|s| s.text_color(theme::soft_white()))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.screen = screen;
                        this.menu_open = false;
                        cx.notify();
                    }))
                    .child(screen.label()),
            );
        }

        let outputs = self.outputs.read(cx);
        let mut pills = div().flex().items_center().gap_2();
        for role in Role::ALL {
            let has_display = outputs.target(role).is_some();
            let tip = match (outputs.status(role), has_display) {
                (_, false) => format!(
                    "{0} output: no display chosen yet. Click to choose one in Outputs.",
                    role.label()
                ),
                (Status::Off, true) => format!(
                    "Click to turn the {0} output on. Right-click for output settings.",
                    role.label()
                ),
                _ => format!(
                    "Click to turn the {0} output off. Right-click for output settings.",
                    role.label()
                ),
            };
            let (on, text) = match outputs.status(role) {
                Status::Off => (false, format!("{} off", role.label())),
                Status::Opening => (false, format!("{} opening", role.label())),
                Status::Live(_) => (true, role.label().to_string()),
                Status::Lost => (false, format!("{} lost", role.label())),
            };
            pills = pills.child(
                div()
                    .id(ElementId::Name(format!("pill-{}", role.label()).into()))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .py_1()
                    .rounded_full()
                    .border_1()
                    .border_color(theme::line_strong())
                    .cursor_pointer()
                    .text_size(px(12.0))
                    .text_color(if on {
                        theme::soft_white()
                    } else {
                        theme::mist()
                    })
                    .tooltip(move |_, cx| crate::present::tooltip_view(tip.clone(), cx))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if has_display {
                            this.outputs.update(cx, |o, cx| o.toggle(role, cx));
                        } else {
                            this.screen = Screen::Outputs;
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, _, cx| {
                            this.screen = Screen::Outputs;
                            cx.notify();
                        }),
                    )
                    .child(
                        div()
                            .size(px(8.0))
                            .rounded_full()
                            .when(on, |d| d.bg(theme::warm_gold()))
                            .when(!on, |d| d.border_1().border_color(theme::mist())),
                    )
                    .child(text),
            );
        }

        let snapshot = self.live.read(cx).snapshot();
        let (state, color) = if !snapshot.is_live() {
            ("Not live", theme::mist())
        } else if snapshot.blanked {
            ("Live \u{00b7} black", theme::gold_light())
        } else if snapshot.slide_cleared {
            ("Live \u{00b7} text cleared", theme::gold_light())
        } else {
            ("Live", theme::warm_gold())
        };
        let clock = jiff::Zoned::now().strftime("%-I:%M").to_string();

        div()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .bg(theme::deep_navy())
            .border_b_1()
            .border_color(theme::line())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(img(self.logo.clone()).size(px(22.0)))
                    .child(
                        div()
                            .text_size(px(16.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Lucerna"),
                    ),
            )
            .child(name_button)
            .children((!closed).then_some(tabs))
            .child(div().flex_1())
            .child(pills)
            .child(
                div()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(color)
                    .text_color(color)
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(state),
            )
            .child(
                div()
                    .text_size(px(16.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(clock),
            )
    }

    /// The presentation menu, drawn over the window with a backdrop that
    /// closes it when clicked.
    pub(crate) fn presentation_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let closed = self.document.read(cx).is_closed();
        let shortcut = |key: &'static str| -> String {
            if cfg!(target_os = "macos") {
                format!("\u{2318}{key}")
            } else {
                format!("Ctrl+{key}")
            }
        };
        let item =
            |id: &'static str,
             label: &'static str,
             keys: String,
             enabled: bool,
             run: fn(&mut OperatorWindow, &mut Window, &mut Context<OperatorWindow>)| {
                div()
                    .id(id)
                    .flex()
                    .justify_between()
                    .gap_6()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .when(enabled, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(theme::line()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.menu_open = false;
                                run(this, window, cx);
                                cx.notify();
                            }))
                    })
                    .when(!enabled, |d| d.text_color(theme::slate()))
                    .child(label)
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .child(keys),
                    )
            };
        let mut menu = div()
            .absolute()
            .top(px(BAR_HEIGHT - 4.0))
            .left(px(120.0))
            .w(px(280.0))
            .p_1()
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(theme::raised())
            .border_1()
            .border_color(theme::line_strong())
            .shadow_lg()
            .occlude()
            .child(item(
                "menu-new",
                "New run of show",
                shortcut("N"),
                true,
                |_, w, cx| w.dispatch_action(Box::new(NewFile), cx),
            ))
            .child(item(
                "menu-open",
                "Open\u{2026}",
                shortcut("O"),
                true,
                |_, w, cx| w.dispatch_action(Box::new(OpenFile), cx),
            ));
        let recent: Vec<_> = self
            .settings
            .read(cx)
            .get()
            .recent
            .iter()
            .take(5)
            .cloned()
            .collect();
        if !recent.is_empty() {
            menu = menu.child(menu_label("Open recent"));
            for (index, path) in recent.into_iter().enumerate() {
                let label = file_label(&path);
                let doc = self.document.clone();
                menu = menu.child(
                    div()
                        .id(ElementId::Name(format!("menu-recent-{index}").into()))
                        .px_3()
                        .py(px(6.0))
                        .rounded_md()
                        .cursor_pointer()
                        .text_color(theme::mist())
                        .hover(|s| s.bg(theme::line()).text_color(theme::soft_white()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.menu_open = false;
                            file_actions::open_recent(doc.clone(), path.clone(), window, cx);
                        }))
                        .child(label),
                );
            }
        }
        menu = menu
            .child(rule())
            .child(item(
                "menu-save",
                "Save",
                shortcut("S"),
                !closed,
                |_, w, cx| w.dispatch_action(Box::new(SaveFile), cx),
            ))
            .child(item(
                "menu-save-as",
                "Save as\u{2026}",
                shortcut("Shift+S"),
                !closed,
                |_, w, cx| w.dispatch_action(Box::new(SaveFileAs), cx),
            ))
            .child(rule())
            .child(item(
                "menu-close",
                "Close run of show",
                shortcut("W"),
                !closed,
                |_, w, cx| w.dispatch_action(Box::new(CloseFile), cx),
            ));
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(
                div()
                    .id("menu-backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.menu_open = false;
                            cx.notify();
                        }),
                    ),
            )
            .child(menu)
            .into_any_element()
    }

    /// What the window shows with no presentation open.
    pub(crate) fn start_screen(&self, cx: &mut Context<Self>) -> Div {
        let recent: Vec<_> = self
            .settings
            .read(cx)
            .get()
            .recent
            .iter()
            .take(8)
            .cloned()
            .collect();
        let message = self.document.read(cx).message().map(str::to_string);
        let mut list = div().flex().flex_col().gap_1();
        for (index, path) in recent.iter().enumerate() {
            let doc = self.document.clone();
            let path = path.clone();
            let label = file_label(&path);
            let folder = path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            list = list.child(
                div()
                    .id(ElementId::Name(format!("start-recent-{index}").into()))
                    .flex()
                    .justify_between()
                    .gap_4()
                    .p_3()
                    .rounded_md()
                    .bg(theme::deep_navy())
                    .border_1()
                    .border_color(theme::line())
                    .cursor_pointer()
                    .hover(|s| s.border_color(theme::preview_blue()))
                    .on_click(cx.listener(move |_, _, window, cx| {
                        file_actions::open_recent(doc.clone(), path.clone(), window, cx);
                    }))
                    .child(div().font_weight(FontWeight::MEDIUM).child(label))
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(theme::mist())
                            .child(folder),
                    ),
            );
        }
        div().flex_1().flex().items_center().justify_center().p_10().child(
            div()
                .w(px(560.0))
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .text_size(px(24.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("No run of show open"),
                )
                .child(div().text_color(theme::mist()).child(
                    "The audience and stage screens are black. Open a run of show or start a new one.",
                ))
                .children(message.map(|m| {
                    div()
                        .text_size(px(12.0))
                        .text_color(theme::mist())
                        .child(m)
                }))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(big_button("start-new", "New run of show", true, cx, |_, w, cx| {
                            w.dispatch_action(Box::new(NewFile), cx)
                        }))
                        .child(big_button("start-open", "Open\u{2026}", false, cx, |_, w, cx| {
                            w.dispatch_action(Box::new(OpenFile), cx)
                        })),
                )
                .children((!recent.is_empty()).then(|| menu_label("Recent")))
                .child(list),
        )
    }
}

/// A large button for the start screen and the Present screen.
pub(crate) fn big_button(
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
    cx: &mut Context<OperatorWindow>,
    run: fn(&mut OperatorWindow, &mut Window, &mut Context<OperatorWindow>),
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .h(px(44.0))
        .px_5()
        .flex()
        .items_center()
        .justify_center()
        .rounded_md()
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .when(primary, |d| {
            d.bg(theme::soft_white())
                .text_color(theme::midnight_navy())
                .hover(|s| s.bg(theme::mist()))
        })
        .when(!primary, |d| {
            d.bg(theme::raised())
                .border_1()
                .border_color(theme::line_strong())
                .hover(|s| s.border_color(theme::mist()))
        })
        .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
        .child(label.into())
}

fn menu_label(text: &'static str) -> Div {
    div()
        .px_3()
        .pt_2()
        .pb_1()
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::mist())
        .child(text.to_uppercase())
}

fn rule() -> Div {
    div().h(px(1.0)).my_1().bg(theme::line_strong())
}

fn file_label(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}
