//! The custom variables of Bitfocus Companion that a command sets.

use crate::language::t;
use gpui::{Context, Div, FontWeight, div, prelude::*, px};
use lucerna_storage::settings::{CommandSetting, CompanionVariable};

use crate::{
    commands_page::told,
    operator::OperatorWindow,
    theme,
    ui::{Field, detail, icon_button},
};

impl OperatorWindow {
    /// The variables `command` sets: each with its name in Companion and
    /// the value it gets, which starts as the one Companion has now.
    pub(crate) fn companion_variables(
        &self,
        command: &CommandSetting,
        cx: &mut Context<Self>,
    ) -> Div {
        let id = command.id;
        let mut part = div().flex().flex_col().gap_2().pt_2().child(
            told(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("Variables")),
                "companion-variables",
                t(
                    "Custom variables of Companion that this command sets, before it presses the \
                 button. Add one by its name in Companion, and its value now comes over. Change \
                 it to what the command shall send. A Lucerna variable in braces, such as \
                 {Speaker}, sends its value.",
                ),
            )
            .max_w(px(630.0))
            .child(div().flex_1())
            .child(
                icon_button("companion-add", "plus", t("Add a variable"), false, true).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.finish_typing(cx);
                        let mut at = 0;
                        this.change_command(
                            id,
                            |c| {
                                c.variables.retain(|v| !v.name.is_empty());
                                at = c.variables.len();
                                c.variables.push(CompanionVariable::default());
                            },
                            cx,
                        );
                        this.edit_field(Field::CompanionName(id, at), "", window, cx);
                    }),
                ),
            ),
        );
        for (at, variable) in command.variables.iter().enumerate() {
            let name = variable.name.clone();
            let state = self.equipment.read(cx).variable(id, &name).cloned();
            part = part.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .max_w(px(630.0))
                    .child(
                        self.boxed_field(
                            Field::CompanionName(id, at),
                            &variable.name,
                            t("Its name in Companion"),
                            cx,
                        )
                        .max_w(px(200.0)),
                    )
                    .child(self.boxed_field(
                        Field::CompanionValue(id, at),
                        &variable.value,
                        t("Empty"),
                        cx,
                    ))
                    .child(
                        icon_button(
                            format!("companion-get-{at}"),
                            "refresh-cw",
                            t("Refresh value"),
                            false,
                            !name.is_empty(),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.finish_typing(cx);
                            let name = name.clone();
                            this.equipment
                                .update(cx, |e, cx| e.read_variable(id, &name, cx));
                        })),
                    )
                    .child(
                        icon_button(
                            format!("companion-remove-{at}"),
                            "x",
                            t("Leave it out of this command"),
                            false,
                            true,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.finish_typing(cx);
                            this.change_command(
                                id,
                                |c| {
                                    if at < c.variables.len() {
                                        c.variables.remove(at);
                                    }
                                },
                                cx,
                            );
                        })),
                    ),
            );
            if let Some(Err(problem)) = state {
                part = part.child(detail(problem).text_color(theme::alert()));
            }
        }
        part
    }

    /// The name of a variable was typed: Companion is asked for its value.
    pub(crate) fn companion_named(
        &mut self,
        id: u32,
        at: usize,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        let name = bare_name(text).to_string();
        let mut ask = false;
        self.change_command(
            id,
            |c| {
                if name.is_empty() {
                    if at < c.variables.len() {
                        c.variables.remove(at);
                    }
                } else if let Some(variable) = c.variables.get_mut(at) {
                    ask = variable.name != name;
                    variable.name = name.clone();
                }
            },
            cx,
        );
        if ask {
            self.equipment
                .update(cx, |e, cx| e.read_variable(id, &name, cx));
        }
    }

    /// Puts the values that came from Companion where they belong.
    pub(crate) fn take_companion_values(&mut self, cx: &mut Context<Self>) {
        if !self.equipment.read(cx).has_values() {
            return;
        }
        for (id, name, value) in self.equipment.update(cx, |e, _| e.take_values()) {
            let mut place = None;
            self.change_command(
                id,
                |c| {
                    place = c.variables.iter().position(|v| v.name == name);
                    if let Some(at) = place {
                        c.variables[at].value = value.clone();
                    }
                },
                cx,
            );
            // Someone who went on to the value right away sees it come.
            if place.is_some_and(|at| self.ui.field == Some(Field::CompanionValue(id, at)))
                && self.field_editor.read(cx).text().is_empty()
            {
                self.field_editor.update(cx, |e, cx| {
                    e.set_text(&value, cx);
                    e.select_everything(cx);
                });
            }
        }
    }
}

/// The name alone, also of one copied from Companion as `$(custom:name)`.
fn bare_name(text: &str) -> &str {
    let text = text.trim();
    let text = text
        .strip_prefix("$(")
        .and_then(|t| t.strip_suffix(')'))
        .unwrap_or(text);
    text.strip_prefix("custom:").unwrap_or(text).trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_copied_from_companion_loses_its_wrapping() {
        for text in ["speaker", " $(custom:speaker) ", "custom:speaker"] {
            assert_eq!(bare_name(text), "speaker");
        }
    }
}
