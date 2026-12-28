//! Lists the operator puts in their own order: a handle to drag each row
//! by, and an eye that leaves a row out of Present.

use crate::language::{t, tf};
use gpui::{Context, Div, ElementId, Stateful, div, prelude::*, px};

use crate::{
    icons::icon, operator::OperatorWindow, present::tooltip_view, run_list::Ghost, theme,
    ui::icon_button,
};

/// Which list a row is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arranged {
    Timers,
    Actions,
    Messages,
    Overlays,
    Commands,
    Tvs,
    Lights,
    Scenes,
    Polls,
}

/// A row being dragged to a new place.
#[derive(Debug, Clone, Copy)]
struct RowDrag {
    list: Arranged,
    from: usize,
}

/// Moves an entry of a list to another place in it.
pub(crate) fn reorder<T>(list: &mut Vec<T>, from: usize, to: usize) {
    if from < list.len() && to < list.len() {
        let moved = list.remove(from);
        list.insert(to, moved);
    }
}

impl OperatorWindow {
    /// Lets `row` be dragged to another place in its list, with a handle in
    /// front. `index` is its place in the whole list.
    pub(crate) fn arranged(
        &self,
        list: Arranged,
        index: usize,
        name: &str,
        row: Div,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let ghost = name.to_string();
        div()
            .id(ElementId::Name(format!("row-{list:?}-{index}").into()))
            .flex()
            .flex_none()
            .items_center()
            .border_t_2()
            .border_color(gpui::transparent_black())
            .drag_over::<RowDrag>(move |s, drag, _, _| {
                if drag.list == list {
                    s.border_color(theme::preview_blue())
                } else {
                    s
                }
            })
            .on_drop(cx.listener(move |this, drag: &RowDrag, _, cx| {
                if drag.list == list {
                    this.move_listed(list, drag.from, index, cx);
                }
            }))
            .child(
                div()
                    .id("grip")
                    .flex_none()
                    .py_2()
                    .pr_1()
                    .cursor_grab()
                    .tooltip(|_, cx| tooltip_view(t("Drag to change the order").into(), cx))
                    .on_drag(RowDrag { list, from: index }, move |_, _, _, cx| {
                        let name = ghost.clone();
                        cx.new(|_| Ghost(name))
                    })
                    .child(icon("grip-vertical", 14.0, theme::slate())),
            )
            .child(row.flex_1().min_w_0())
    }

    fn move_listed(&mut self, list: Arranged, from: usize, to: usize, cx: &mut Context<Self>) {
        match list {
            Arranged::Timers => self.timers.update(cx, |t, cx| t.move_to(from, to, cx)),
            Arranged::Actions => self.sequences.update(cx, |s, cx| s.move_to(from, to, cx)),
            Arranged::Messages => self.settings.update(cx, |s, cx| {
                s.update(|s| reorder(&mut s.messages, from, to), cx)
            }),
            Arranged::Overlays => self.settings.update(cx, |s, cx| {
                s.update(|s| reorder(&mut s.overlays, from, to), cx)
            }),
            Arranged::Commands => self.settings.update(cx, |s, cx| {
                s.update(|s| reorder(&mut s.commands, from, to), cx)
            }),
            Arranged::Lights => self.settings.update(cx, |s, cx| {
                s.update(|s| reorder(&mut s.lights.lights, from, to), cx)
            }),
            Arranged::Scenes => self.settings.update(cx, |s, cx| {
                s.update(|s| reorder(&mut s.lights.scenes, from, to), cx)
            }),
            Arranged::Polls => self.settings.update(cx, |s, cx| {
                s.update(|s| reorder(&mut s.audience.polls, from, to), cx)
            }),
            Arranged::Tvs => self
                .settings
                .update(cx, |s, cx| s.update(|s| reorder(&mut s.tvs, from, to), cx)),
        }
        cx.notify();
    }
}

/// The eye of a row in the Library: whether Present lists it.
pub(crate) fn listed_button(id: impl Into<gpui::SharedString>, hidden: bool) -> Stateful<Div> {
    icon_button(
        id,
        if hidden { "eye-off" } else { "eye" },
        if hidden {
            t("Left out of Present. Click to list it there.")
        } else {
            t("Listed in Present. Click to leave it out.")
        },
        false,
        true,
    )
    .when(hidden, |d| d.opacity(0.6))
}

/// A line under a list in Present that leaves some rows out.
pub(crate) fn hidden_note(hidden: usize) -> Option<Div> {
    (hidden > 0).then(|| {
        div()
            .pt_2()
            .text_size(px(12.0))
            .text_color(theme::slate())
            .child(tf("{hidden} hidden", &[&hidden]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_row_lands_where_it_was_dropped() {
        let mut list = vec![1, 2, 3, 4];
        reorder(&mut list, 0, 2);
        assert_eq!(list, [2, 3, 1, 4]);
        reorder(&mut list, 3, 0);
        assert_eq!(list, [4, 2, 3, 1]);
        reorder(&mut list, 9, 0);
        assert_eq!(list, [4, 2, 3, 1]);
    }
}
