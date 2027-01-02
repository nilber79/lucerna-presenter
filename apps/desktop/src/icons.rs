//! The interface's icons: Lucide (ISC license, see
//! `assets/icons/LICENSE.txt`), built into the app and drawn in the text
//! color. A few of the toolbar's (fill, corners, guides and so on) are
//! Lucerna's own, drawn in the same style.

use std::borrow::Cow;

use gpui::{AssetSource, Hsla, Result, SharedString, Svg, prelude::*, px, svg};

macro_rules! icons {
    ($($name:literal)*) => {
        /// Every bundled icon and its file.
        const ICONS: &[(&str, &[u8])] = &[
            $(($name, include_bytes!(concat!("../assets/icons/", $name, ".svg")))),*
        ];
    };
}

icons! {
    "align-center" "align-center-horizontal" "align-center-vertical"
    "align-end-horizontal" "align-end-vertical" "align-horizontal-space-around"
    "align-left" "align-right" "align-start-horizontal" "align-start-vertical"
    "align-vertical-space-around" "arrow-down" "arrow-left" "arrow-up" "blend" "bold" "book-open"
    "bring-to-front" "calendar" "camera" "check" "chevron-down" "chevron-left"
    "chevron-right" "chevron-up" "circle" "clock" "columns-2" "copy" "crop" "download"
    "ellipsis" "eraser" "external-link" "eye" "eye-off" "file-text" "folder" "folder-open" "git-branch" "globe"
    "grip-vertical" "group" "heading" "headphones" "highlighter" "history" "image" "import" "info"
    "italic" "keyboard" "layers" "layout-dashboard" "layout-grid" "list" "list-ordered"
    "list-video" "lock" "lock-open" "magnet" "maximize" "message-square" "mic" "captions" "minus"
    "monitor" "monitor-off" "music" "palette" "pause" "pencil" "play" "plus" "pointer"
    "presentation" "signature" "qr-code" "redo-2" "refresh-cw" "repeat" "rotate-ccw" "rotate-cw" "save" "search" "send" "send-to-back"
    "settings" "shuffle" "skip-back" "skip-forward" "slash" "sliders-horizontal"
    "smartphone" "spline" "square" "square-play" "sun" "tag" "text-cursor-input" "timer"
    "trash-2" "triangle-alert" "tv" "type" "underline" "undo-2" "ungroup" "upload" "variable" "table" "user-round" "puzzle" "metronome" "lightbulb" "messages-square"
    "clipboard-paste" "clipboard-type" "panel-left-close" "panel-left-open" "ruler"
    "chart-bar" "chart-column" "chart-line" "chart-pie" "cloud-sun" "scissors" "sparkles" "spell-check" "bring-forward" "send-backward"
    "corners" "fill" "format-clear" "guides" "indent-less" "indent-more" "letter-outline"
    "letter-shadow" "line-spacing" "text-larger" "text-smaller"
    "row-above" "row-below" "column-left" "column-right" "row-delete" "column-delete"
    "cells-merge" "cells-split" "rows-even" "columns-even" "borders"
    "video" "volume-2" "volume-x" "wand-sparkles" "x" "zap" "zoom-in" "zoom-out"
}

/// Serves the bundled icons to GPUI as "icons/<name>".
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(path
            .strip_prefix("icons/")
            .and_then(|name| ICONS.iter().find(|(n, _)| *n == name))
            .map(|(_, bytes)| Cow::Borrowed(*bytes))
            // GPUI's drawing of SVG files, which turned words go through,
            // takes bundled fonts from these two places only.
            .or_else(|| {
                match path {
                    "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf" => Some(crate::fonts::REGULAR),
                    "fonts/lilex/Lilex-Regular.ttf" => Some(crate::fonts::BOLD),
                    _ => None,
                }
                .map(Cow::Borrowed)
            }))
    }

    fn list(&self, _: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS.iter().map(|(n, _)| SharedString::from(*n)).collect())
    }
}

/// The icon called `name`, `size` pixels square.
pub fn icon(name: &'static str, size: f32, color: Hsla) -> Svg {
    debug_assert!(ICONS.iter().any(|(n, _)| *n == name), "no icon {name}");
    svg()
        .path(SharedString::from(format!("icons/{name}")))
        .size(px(size))
        .flex_none()
        .text_color(color)
}
