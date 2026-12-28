//! Brand colors and type from the Lucerna Presenter brand kit v1.0
//! (`brand/guidelines/BRAND_GUIDELINES.md`). Navy and neutral surfaces carry the
//! interface; gold marks live and selected states only. The names are those of
//! the dark theme; in the light one each has a light counterpart.

use std::cell::Cell;

use gpui::{Hsla, rgb};

thread_local! {
    /// Whether the window is drawn light. Everything is drawn on one thread.
    static LIGHT: Cell<bool> = const { Cell::new(false) };
}

/// Draws light from now on, or dark.
pub fn set_light(light: bool) {
    LIGHT.set(light);
}

/// Whether the window is drawn light.
pub fn is_light() -> bool {
    LIGHT.get()
}

/// The color `of` gives in the light or the dark theme, whichever is on.
pub fn in_theme(light: bool, of: impl Fn() -> Hsla) -> Hsla {
    let was = LIGHT.replace(light);
    let color = of();
    LIGHT.set(was);
    color
}

/// The color for the dark theme or the light one.
fn pick(dark: u32, light: u32) -> Hsla {
    rgb(if LIGHT.get() { light } else { dark }).into()
}

/// The interface font. Bundled in `assets/fonts` (SIL Open Font License).
pub const FONT: &str = "Inter";

/// Primary dark surface.
pub fn midnight_navy() -> Hsla {
    pick(0x071629, 0xEEF2F7)
}

/// Elevated dark surface: panels, cards, buttons.
pub fn deep_navy() -> Hsla {
    pick(0x0D2138, 0xFFFFFF)
}

/// Signature accent: live and selected states.
pub fn warm_gold() -> Hsla {
    pick(0xF5A623, 0xEE9A10)
}

/// Highlight accent.
pub fn soft_gold() -> Hsla {
    pick(0xFFD27A, 0x8F5600)
}

/// Primary text on dark surfaces.
pub fn soft_white() -> Hsla {
    pick(0xF5F7FA, 0x14243A)
}

/// Secondary text on dark surfaces.
pub fn mist() -> Hsla {
    pick(0xB8C2D0, 0x4C5B70)
}

/// Muted interface text and borders.
pub fn slate() -> Hsla {
    pick(0x64748B, 0x8593A6)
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
    pick(0x1E3557, 0xD5DDE8)
}

/// Borders of buttons and menus.
pub fn line_strong() -> Hsla {
    pick(0x2A4268, 0xB3C0D0)
}

/// Buttons, menus and other raised surfaces.
pub fn raised() -> Hsla {
    pick(0x12294A, 0xF4F7FB)
}

/// The chosen row, tab or tool.
pub fn selected() -> Hsla {
    pick(0x25447A, 0xCFE0FA)
}

/// The slide lined up in Preview, and selections that aren't live. Blue
/// against live gold, and lighter, so the two are told apart without
/// color vision.
pub fn preview_blue() -> Hsla {
    pick(0x6FA8FF, 0x2C6BD8)
}

/// Meters below −18 dB.
pub fn meter_green() -> Hsla {
    pick(0x4FBF8A, 0x2A8C5C)
}

/// Overtime, clipping and other things that need attention.
pub fn alert() -> Hsla {
    pick(0xF0675F, 0xC5352C)
}

/// The color a song part's name is shown in, by the kind of part.
pub fn part_color(name: &str) -> Hsla {
    let name = name.to_lowercase();
    let color = if name.starts_with("pre") {
        (0xE58FB8, 0xA83A74)
    } else if name.starts_with("chorus") || name.starts_with("refrain") {
        (0xF08A7B, 0xB5402F)
    } else if name.starts_with("bridge") {
        (0xB59BF2, 0x6A45C4)
    } else if name.starts_with("verse") {
        (0x7FB2FF, 0x2260C4)
    } else if name.starts_with("tag") || name.starts_with("ending") || name.starts_with("outro") {
        (0x6FD0B0, 0x1E7F60)
    } else {
        (0xB8C2D0, 0x4C5B70)
    };
    pick(color.0, color.1)
}

/// The colors of what outputs show, which are the same in both themes.
pub mod output {
    use gpui::{Hsla, rgb};

    use crate::matte::ink;

    pub use super::{FONT, output_black};

    /// Behind stage layouts.
    pub fn midnight_navy() -> Hsla {
        ink(rgb(0x071629).into())
    }

    /// Words, and the clock.
    pub fn soft_white() -> Hsla {
        ink(rgb(0xF5F7FA).into())
    }

    /// What comes next, and names.
    pub fn mist() -> Hsla {
        ink(rgb(0xB8C2D0).into())
    }

    /// Words that say there is nothing.
    pub fn slate() -> Hsla {
        ink(rgb(0x64748B).into())
    }

    /// Notes.
    pub fn soft_gold() -> Hsla {
        ink(rgb(0xFFD27A).into())
    }

    /// Headings of what is measured.
    pub fn warm_gold() -> Hsla {
        ink(rgb(0xF5A623).into())
    }
}
