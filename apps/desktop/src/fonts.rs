//! Loads the bundled Inter font so the app looks the same on every system.

use std::borrow::Cow;

use gpui::App;

const FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/Inter-Bold.ttf"),
];

/// Registers the bundled fonts. If this fails the system font is used and
/// the app still works.
pub fn load(cx: &App) -> Result<(), String> {
    let fonts = FONTS.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();
    cx.text_system()
        .add_fonts(fonts)
        .map_err(|error| format!("{error:#}"))
}
