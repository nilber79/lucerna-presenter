//! The list of variables that opens when `{` is typed in a text box on the
//! slide. What is typed after it narrows the list. The arrows choose, Enter
//! or Tab puts the variable in, and Escape leaves the brace as it is.

use crate::language::t;
use gpui::{Context, IntoElement, MouseButton, div, prelude::*, px};

use crate::{
    operator::OperatorWindow, scrollbar::Scrolls, text_edit::EditorEvent, theme, ui::detail,
};

/// What the list is called where it scrolls.
const LIST: &str = "variable-list-rows";

/// The open list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VariableList {
    /// Where its `{` is, in bytes.
    from: usize,
    /// Which of the variables that match is chosen.
    at: usize,
}

/// What was typed since the `{` at `from`, while the cursor is still behind
/// it and the braces aren't closed.
fn typed_after(text: &str, from: usize, cursor: usize) -> Option<&str> {
    let typed = text.get(from..cursor)?.strip_prefix('{')?;
    (!typed.contains(['{', '}', '\n'])).then_some(typed)
}

/// The names that `typed` can become: those starting with it first.
fn matching(names: Vec<String>, typed: &str) -> Vec<String> {
    let typed = typed.trim().to_lowercase();
    let (mut first, other): (Vec<_>, Vec<_>) = names
        .into_iter()
        .filter(|n| n.to_lowercase().contains(&typed))
        .partition(|n| n.to_lowercase().starts_with(&typed));
    first.extend(other);
    first
}

impl OperatorWindow {
    /// The variables to choose from now.
    fn variables_offered(&self, list: VariableList, cx: &gpui::App) -> Vec<String> {
        let editor = self.design_words.read(cx);
        match typed_after(editor.text(), list.from, editor.cursor_offset()) {
            Some(typed) => matching(self.variable_names(cx), typed),
            None => Vec::new(),
        }
    }

    /// Opens, moves or closes the list for what happened in the text box.
    /// True when that was all.
    pub(crate) fn variable_list_event(
        &mut self,
        event: EditorEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let open = self.design.as_ref().and_then(|d| d.variables);
        let (next, done) = match (event, open) {
            (EditorEvent::Changed, None) => (self.brace_typed(cx), false),
            (EditorEvent::Changed, Some(list)) => {
                let list = VariableList { at: 0, ..list };
                let any = !self.variables_offered(list, cx).is_empty();
                (any.then_some(list), false)
            }
            (EditorEvent::Up | EditorEvent::Down, Some(list)) => {
                let many = self.variables_offered(list, cx).len().max(1);
                let by = if event == EditorEvent::Down {
                    1
                } else {
                    many - 1
                };
                let at = (list.at + by) % many;
                (Some(VariableList { at, ..list }), true)
            }
            (EditorEvent::Entered, Some(list)) => {
                if let Some(name) = self.variables_offered(list, cx).get(list.at).cloned() {
                    self.put_variable(list.from, &name, cx);
                }
                (None, true)
            }
            (EditorEvent::Back, Some(_)) => (None, true),
            (EditorEvent::Left | EditorEvent::Done, _) => (None, false),
            _ => (open, false),
        };
        if let Some(list) = next.filter(|l| open != Some(*l)) {
            // The bar is the list's first part.
            crate::scrollbar::show(LIST, list.at + 1);
        }
        self.set_variable_list(next, cx);
        done
    }

    fn set_variable_list(&mut self, list: Option<VariableList>, cx: &mut Context<Self>) {
        if let Some(design) = self.design.as_mut() {
            design.variables = list;
        }
        self.design_words
            .update(cx, |e, _| e.choosing = list.is_some());
        cx.notify();
    }

    /// The list for a `{` that was typed just now, in a box with words of
    /// its own.
    fn brace_typed(&self, cx: &mut Context<Self>) -> Option<VariableList> {
        let design = self.design.as_ref()?;
        let index = design.editing_words?;
        let slide = self.design_slide(cx)?;
        let element = slide.elements.get(index)?;
        if element.slot.is_some() || element.source.is_some() {
            return None;
        }
        let editor = self.design_words.read(cx);
        let cursor = editor.cursor_offset();
        let from = cursor.checked_sub(1)?;
        // Not when words were taken away up to an older brace, or pasted.
        let typed = editor.text().len() == design.typed_long + 1;
        if !typed || editor.text().get(from..cursor) != Some("{") {
            return None;
        }
        // The list's place is known once the brace has been drawn.
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(40))
                .await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        Some(VariableList { from, at: 0 })
    }

    fn put_variable(&mut self, from: usize, name: &str, cx: &mut Context<Self>) {
        self.design_words.update(cx, |e, cx| {
            let mut to = e.cursor_offset();
            if e.text()[to..].starts_with('}') {
                to += 1;
            }
            e.type_over(from..to, &format!("{{{name}}}"), cx);
        });
    }

    /// The open list, under its brace.
    pub(crate) fn variable_list_layer(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let list = self.design.as_ref()?.variables?;
        let at = self.design_words.read(cx).seen_at(list.from)?;
        let offered = self.variables_offered(list, cx);
        let snapshot = self.live.read(cx).snapshot();
        let mut rows = div()
            .id("variable-rows")
            .max_h(px(320.0))
            .scrolls_over(LIST)
            .flex()
            .flex_col();
        for (n, name) in offered.iter().enumerate() {
            let now = snapshot.variables.get(name).cloned().unwrap_or_default();
            let pick = name.clone();
            rows = rows.child(
                div()
                    .id(n)
                    .flex()
                    .items_center()
                    .flex_none()
                    .gap_3()
                    .px_2()
                    .py(px(5.0))
                    .rounded_sm()
                    .text_size(px(13.0))
                    .cursor_pointer()
                    .when(n == list.at, |d| d.bg(theme::selected()))
                    .hover(|s| s.bg(theme::line()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.put_variable(list.from, &pick, cx);
                        this.set_variable_list(None, cx);
                    }))
                    .child(div().flex_none().child(name.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_right()
                            .text_color(theme::mist())
                            .child(now),
                    ),
            );
        }
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position(at)
                    .snap_to_window_with_margin(px(8.0))
                    .child(
                        div()
                            .id("variable-list")
                            .mt_1()
                            .w(px(300.0))
                            .p_1()
                            .rounded_md()
                            .bg(theme::raised())
                            .border_1()
                            .border_color(theme::line_strong())
                            .shadow_lg()
                            .occlude()
                            // The keyboard stays with the words.
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .child(rows)
                            .child(
                                detail(t("Enter puts it in. Esc keeps just the brace."))
                                    .px_2()
                                    .pt_1(),
                            ),
                    ),
            )
            .with_priority(4),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_follows_what_is_typed_after_the_brace() {
        assert_eq!(typed_after("Hi {son", 3, 7), Some("son"));
        assert_eq!(typed_after("Hi {", 3, 4), Some(""));
        // Closed, on another line, or the cursor went away.
        assert_eq!(typed_after("Hi {x} y", 3, 8), None);
        assert_eq!(typed_after("Hi {\nx", 3, 6), None);
        assert_eq!(typed_after("Hi {x", 3, 2), None);
        assert_eq!(typed_after("Hi x", 3, 4), None);
    }

    #[test]
    fn names_that_start_with_it_come_first() {
        let names = ["Music title", "Title", "Artist"]
            .map(String::from)
            .to_vec();
        assert_eq!(
            matching(names.clone(), "ti"),
            ["Title", "Music title", "Artist"]
        );
        assert_eq!(matching(names, " TITLE"), ["Title", "Music title"]);
    }
}
