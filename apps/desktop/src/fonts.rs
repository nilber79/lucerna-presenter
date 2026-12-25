//! Loads the bundled Inter font so the app looks the same on every system.

use std::borrow::Cow;

use gpui::App;

/// The interface font.
pub const REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
/// Its heavy version.
pub const BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");

const FONTS: [&[u8]; 4] = [
    REGULAR,
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    BOLD,
];

/// Registers the bundled fonts. If this fails the system font is used and
/// the app still works.
pub fn load(cx: &App) -> Result<(), String> {
    let fonts = FONTS.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();
    cx.text_system()
        .add_fonts(fonts)
        .map_err(|error| format!("{error:#}"))
}
