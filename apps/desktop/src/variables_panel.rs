//! The Variables box for the Present screen's right panel: each variable's
//! name and value, both changed by clicking them.

use gpui::{Context, Div, ElementId, FontWeight, div, prelude::*, px};

use crate::{operator::OperatorWindow, present::tooltip_view, text_edit::EditorEvent, theme};

/// Which part of a variable is being typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VariableEdit {
    /// The variable's name (the one it has now).
    Name(String),
    /// The value of the variable with this name.
    Value(String),
}

impl OperatorWindow {
    /// The variables and a button to add one.
    pub(crate) fn variables_panel(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let variables = self.live.read(cx).snapshot().variables.clone();
        let mut col = div()
            .w(px(width))
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_md()
            .bg(theme::deep_navy());
        if variables.is_empty() {
            col = col.child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme::mist())
                    .child("No variables yet. Type {name} in a slide's words to show one."),
            );
        }
        for (index, (name, value)) in variables.into_iter().enumerate() {
            let editing_name = self.editing_variable == Some(VariableEdit::Name(name.clone()));
            let editing_value = self.editing_variable == Some(VariableEdit::Value(name.clone()));
            let name_cell: gpui::AnyElement = if editing_name {
                div()
                    .w(px(120.0))
                    .child(self.variable_editor.clone())
                    .into_any_element()
            } else {
                let n = name.clone();
                div()
                    .id(ElementId::Name(format!("var-name-{index}").into()))
                    .w(px(120.0))
                    .flex_none()
                    .truncate()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .tooltip(move |_, cx| {
                        tooltip_view(
                            format!("Slides show the value wherever their words say {{{n}}}. Click to rename."),
                            cx,
                        )
                    })
                    .on_click(cx.listener({
                        let name = name.clone();
                        move |this, _, window, cx| {
                            this.edit_variable(VariableEdit::Name(name.clone()), &name, window, cx)
                        }
                    }))
                    .child(format!("{{{name}}}"))
                    .into_any_element()
            };
            let value_cell: gpui::AnyElement = if editing_value {
                div()
                    .flex_1()
                    .child(self.variable_editor.clone())
                    .into_any_element()
            } else {
                div()
                    .id(ElementId::Name(format!("var-value-{index}").into()))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .px_1()
                    .rounded_sm()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(theme::line()))
                    .tooltip(|_, cx| tooltip_view("Click to change the value".into(), cx))
                    .on_click(cx.listener({
                        let name = name.clone();
                        let value = value.clone();
                        move |this, _, window, cx| {
                            this.edit_variable(
                                VariableEdit::Value(name.clone()),
                                &value,
                                window,
                                cx,
                            )
                        }
                    }))
                    .child(if value.is_empty() {
                        "(empty)".to_string()
                    } else {
                        value.clone()
                    })
                    .into_any_element()
            };
            col = col.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(name_cell)
                    .child(value_cell)
                    .child(
                        div()
                            .id(ElementId::Name(format!("var-remove-{index}").into()))
                            .px_1()
                            .text_color(theme::slate())
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme::soft_white()))
                            .tooltip(|_, cx| tooltip_view("Remove this variable".into(), cx))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                crate::variables::remove(&this.live, &this.settings, &name, cx);
                            }))
                            .child("\u{00d7}"),
                    ),
            );
        }
        col.child(
            div()
                .id("var-add")
                .mt_1()
                .px(px(6.0))
                .py(px(2.0))
                .rounded_sm()
                .border_1()
                .border_color(theme::slate())
                .text_size(px(12.0))
                .cursor_pointer()
                .hover(|s| s.border_color(theme::gold_light()))
                .on_click(cx.listener(|this, _, window, cx| {
                    let taken = this.live.read(cx).snapshot().variables.clone();
                    let mut n = taken.len() + 1;
                    while taken.contains_key(&format!("Variable{n}")) {
                        n += 1;
                    }
                    let name = format!("Variable{n}");
                    crate::variables::set(&this.live, &this.settings, &name, "", cx);
                    this.edit_variable(VariableEdit::Name(name.clone()), &name, window, cx);
                }))
                .child("+ Variable"),
        )
    }

    fn edit_variable(
        &mut self,
        edit: VariableEdit,
        text: &str,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        self.editing_variable = Some(edit);
        let text = text.to_string();
        self.variable_editor
            .update(cx, |e, cx| e.set_text(&text, cx));
        let handle = gpui::Focusable::focus_handle(self.variable_editor.read(cx), cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    pub(crate) fn variable_event(&mut self, event: EditorEvent, cx: &mut Context<Self>) {
        let Some(edit) = self.editing_variable.clone() else {
            return;
        };
        let text = self.variable_editor.read(cx).text().to_string();
        match (&edit, event) {
            // Values reach the screen as they are typed.
            (VariableEdit::Value(name), EditorEvent::Changed) => {
                crate::variables::set(&self.live, &self.settings, name, &text, cx);
            }
            // A rename happens once, when the box is left, so the name
            // isn't changed letter by letter.
            (VariableEdit::Name(from), EditorEvent::Done | EditorEvent::Left) => {
                let to: String = text.chars().filter(|c| *c != '{' && *c != '}').collect();
                crate::variables::rename(&self.live, &self.settings, from, &to, cx);
            }
            _ => {}
        }
        if matches!(event, EditorEvent::Done | EditorEvent::Left) {
            self.editing_variable = None;
        }
        cx.notify();
    }
}
