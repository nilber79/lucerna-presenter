//! The operator's stage layouts for a browser's stage screen. The words are
//! worked out here, so the page only places them.

use lucerna_core::{
    BoxContent, Element, Fill, HAlign, Layout, LiveSnapshot, OverlayKind, OverlayPlace, TextStyle,
    VAlign,
    chords::Sung,
    fill,
    layout::{key_line, slide_text, slide_words},
};
use serde_json::{Value, json};

use crate::Extra;

/// A timer as a stage layout shows it.
#[derive(Debug, Clone, Default)]
#[expect(missing_docs, reason = "the names say it")]
pub struct StageTimer {
    pub id: u32,
    pub name: String,
    pub time: String,
    pub overtime: bool,
    pub running: bool,
    pub on_screen: bool,
}

pub(crate) fn layouts_json(snapshot: &LiveSnapshot, extra: &Extra) -> Vec<Value> {
    extra
        .stage_layouts
        .iter()
        .map(|layout| layout_json(layout, snapshot, extra))
        .collect()
}

fn layout_json(layout: &Layout, snapshot: &LiveSnapshot, extra: &Extra) -> Value {
    let design = layout.to_design();
    let background = match &design.fill {
        Some(Fill::Color(color)) => color.to_hex(),
        _ => "#000000".into(),
    };
    json!({
        "id": layout.id,
        "name": layout.name,
        "background": background,
        "chord_color": extra.chord_color,
        "message_box": layout.has_message_box(),
        "boxes": design
            .elements
            .iter()
            .filter(|e| !e.hidden)
            .filter_map(|e| box_json(e, snapshot, extra))
            .collect::<Vec<_>>(),
    })
}

/// The words of the messages to every stage screen.
pub(crate) fn stage_messages(snapshot: &LiveSnapshot) -> String {
    snapshot
        .overlays
        .iter()
        .filter(|o| o.kind == OverlayKind::Message && o.place == OverlayPlace::Stage)
        .map(|o| fill(&slide_text(&o.slide, None), &snapshot.variables))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What a source says now, and whether that is a timer past its end.
fn source_words(
    source: &BoxContent,
    snapshot: &LiveSnapshot,
    timers: &[StageTimer],
    late: &mut bool,
) -> Option<String> {
    Some(match source {
        BoxContent::Clock(_) => "clock".into(),
        BoxContent::Timer(id) => timers
            .iter()
            .find(|t| t.id == *id)
            .map(|t| {
                *late = t.overtime;
                t.time.clone()
            })
            .unwrap_or_default(),
        BoxContent::Timers | BoxContent::ScreenTimers => timers
            .iter()
            .filter(|t| match source {
                BoxContent::Timers => t.running,
                _ => t.on_screen,
            })
            .map(|t| format!("{} {}", t.name, t.time))
            .collect::<Vec<_>>()
            .join("\n"),
        BoxContent::Slide | BoxContent::OutputCopy(_) => {
            let shown = snapshot.shows_slide() && !snapshot.blanked;
            snapshot
                .stage_slide()
                .filter(|_| shown)
                .map(|s| slide_words(s, None, &snapshot.variables))
                .unwrap_or_default()
        }
        BoxContent::Message => stage_messages(snapshot),
        BoxContent::CurrentSlide => BoxContent::CurrentText { text_box: None }.text(snapshot)?,
        BoxContent::NextSlide => BoxContent::NextText { text_box: None }.text(snapshot)?,
        content => content.text(snapshot)?,
    })
}

/// One box. Browsers get a slide's words in place of its picture.
fn box_json(element: &Element, snapshot: &LiveSnapshot, extra: &Extra) -> Option<Value> {
    let timers = &extra.stage_timers;
    let source = element.source.as_ref();
    let mut late = false;
    if let Some(condition) = &element.show_when {
        let words = match condition.of.as_ref().or(source) {
            None => element.words().map(|w| fill(&w, &snapshot.variables)),
            Some(source) => source_words(source, snapshot, timers, &mut false),
        };
        if words.is_some_and(|w| !condition.holds(&w)) {
            return None;
        }
    }
    let mut text = match source {
        None => fill(&element.words()?, &snapshot.variables),
        // The page keeps the time itself.
        Some(BoxContent::Clock(_)) => String::new(),
        Some(source) => source_words(source, snapshot, timers, &mut late)?,
    };
    // The band sees the key beside the song's name.
    if source == Some(&BoxContent::ItemName)
        && !text.is_empty()
        && extra.chord_color.is_some()
        && let Some(key) = key_line(snapshot)
    {
        text += &format!(" \u{00b7} {key}");
    }
    let slide = source.is_some_and(BoxContent::is_picture);
    let style = if slide {
        // Words as a slide shows them, in its box.
        TextStyle {
            size: element.bounds.height * 0.16,
            ..Default::default()
        }
    } else {
        element
            .text_box()
            .map(|t| t.style.clone())
            .unwrap_or_default()
    };
    let mut style = style;
    let from_elsewhere = source.is_some() || element.words().is_some_and(|w| !w.trim().is_empty());
    if from_elsewhere && text.trim().is_empty() && !matches!(source, Some(BoxContent::Clock(_))) {
        style.remove_panel();
    }
    let bounds = element.bounds;
    // Words with chords come in pieces: each chord with what is sung to it.
    let chords = source.and_then(|s| s.chords(snapshot)).map(|lines| {
        let piece = |s: &Sung| json!([s.chord, s.words]);
        let line = |l: &Vec<Sung>| l.iter().map(piece).collect::<Vec<_>>();
        lines.iter().map(line).collect::<Vec<_>>()
    });
    Some(json!({
        "chords": chords,
        "x": bounds.x,
        "y": bounds.y,
        "width": bounds.width,
        "height": bounds.height,
        "turn": element.turn,
        "text": text,
        "clock": match source {
            Some(BoxContent::Clock(format)) => Some(format.key()),
            _ => None,
        },
        "slide": slide,
        "late": late,
        "size": style.size,
        "color": style.color.to_hex(),
        "bold": style.bold,
        "outline": style.outline.map(|c| c.to_hex()),
        "outline_width": style.outline_width,
        "fill": style.fill.map(|c| c.to_hex()),
        "border": style.border.map(|c| c.to_hex()),
        "border_width": style.border_width,
        "corner_radius": style.corner_radius,
        "italic": style.italic,
        "align": match style.align {
            HAlign::Left => "left",
            HAlign::Center => "center",
            HAlign::Right => "right",
        },
        "valign": match style.valign {
            VAlign::Top => "start",
            VAlign::Middle => "center",
            VAlign::Bottom => "end",
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lucerna_core::builtin_layouts;

    #[test]
    fn every_layout_gives_its_boxes_and_a_late_timer_says_so() {
        let mut layouts = builtin_layouts();
        let mut design = layouts[5].to_design();
        design.elements[0].source = Some(BoxContent::Timer(7));
        layouts.push(Layout::custom("Preacher", &design));
        let extra = Extra {
            stage_layouts: layouts,
            stage_timers: vec![StageTimer {
                id: 7,
                name: "Sermon".into(),
                time: "-0:12".into(),
                overtime: true,
                running: true,
                on_screen: false,
            }],
            ..Default::default()
        };
        let sent = layouts_json(&LiveSnapshot::default(), &extra);
        assert_eq!(sent.len(), 7);
        assert_eq!(sent[5]["boxes"][0]["clock"], "seconds");
        assert_eq!(sent[6]["id"], "custom:Preacher");
        assert_eq!(sent[6]["boxes"][0]["text"], "-0:12");
        assert_eq!(sent[6]["boxes"][0]["late"], true);
        let timers = sent[4]["boxes"][1]["text"].as_str();
        assert_eq!(timers, Some("Sermon -0:12"));
    }
}
