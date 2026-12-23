//! Brand colors and type from the Lucerna Presenter brand kit v1.0
//! (`brand/guidelines/BRAND_GUIDELINES.md`). Navy and neutral surfaces carry the
//! interface; gold marks live and selected states only.

use gpui::{Hsla, rgb};

/// The interface font. Bundled in `assets/fonts` (SIL Open Font License).
pub const FONT: &str = "Inter";

/// Primary dark surface.
pub fn midnight_navy() -> Hsla {
    rgb(0x071629).into()
}

/// Elevated dark surface: panels, cards, buttons.
pub fn deep_navy() -> Hsla {
    rgb(0x0D2138).into()
}

/// Signature accent: live and selected states.
pub fn warm_gold() -> Hsla {
    rgb(0xF5A623).into()
}

/// Highlight accent.
pub fn soft_gold() -> Hsla {
    rgb(0xFFD27A).into()
}

/// Primary text on dark surfaces.
pub fn soft_white() -> Hsla {
    rgb(0xF5F7FA).into()
}

/// Secondary text on dark surfaces.
pub fn mist() -> Hsla {
    rgb(0xB8C2D0).into()
}

/// Muted interface text and borders.
pub fn slate() -> Hsla {
    rgb(0x64748B).into()
}

/// Text on light surfaces (used on gold buttons).
pub fn ink() -> Hsla {
    rgb(0x172334).into()
}

/// Black for output backgrounds: slides are content, not brand surfaces.
pub fn output_black() -> Hsla {
    rgb(0x000000).into()
}

/// Borders and dividers between panels; the selected tab.
pub fn line() -> Hsla {
    rgb(0x1E3557).into()
}

/// Borders of buttons and menus.
pub fn line_strong() -> Hsla {
    rgb(0x2A4268).into()
}

/// Buttons, menus and other raised surfaces.
pub fn raised() -> Hsla {
    rgb(0x12294A).into()
}

/// The chosen row, tab or tool.
pub fn selected() -> Hsla {
    rgb(0x25447A).into()
}

/// The slide lined up in Preview, and selections that aren't live. Blue
/// against live gold, and lighter, so the two are told apart without
/// color vision.
pub fn preview_blue() -> Hsla {
    rgb(0x6FA8FF).into()
}

/// Meters below −18 dB.
pub fn meter_green() -> Hsla {
    rgb(0x4FBF8A).into()
}

/// Overtime, clipping and other things that need attention.
pub fn alert() -> Hsla {
    rgb(0xF0675F).into()
}

/// The color a song part's name is shown in, by the kind of part.
pub fn part_color(name: &str) -> Hsla {
    let name = name.to_lowercase();
    let color = if name.starts_with("pre") {
        0xE58FB8
    } else if name.starts_with("chorus") || name.starts_with("refrain") {
        0xF08A7B
    } else if name.starts_with("bridge") {
        0xB59BF2
    } else if name.starts_with("verse") {
        0x7FB2FF
    } else if name.starts_with("tag") || name.starts_with("ending") || name.starts_with("outro") {
        0x6FD0B0
    } else {
        0xB8C2D0
    };
    rgb(color).into()
}
