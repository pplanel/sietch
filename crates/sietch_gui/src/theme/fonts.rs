//! The design system's two families, named once and embedded from `assets/fonts/`.
//!
//! GPUI cannot select a width of a variable font, so Martian Mono runs at its default width, not
//! the condensed one the design system asks for.

use std::borrow::Cow;

use gpui_kit::App;

/// The family words are set in.
pub const SANS: &str = "Instrument Sans";

/// The family anything a machine produced is set in: ids, numbers, commands, cost.
pub const MONO: &str = "Martian Mono";

/// Registers the embedded fonts with GPUI. A font that fails to load is logged and the platform's
/// stands in for it.
pub fn install(cx: &App) {
    let fonts = vec![
        Cow::Borrowed(
            include_bytes!("../../assets/fonts/InstrumentSans[wdth,wght].ttf").as_slice(),
        ),
        Cow::Borrowed(include_bytes!("../../assets/fonts/MartianMono[wdth,wght].ttf").as_slice()),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        tracing::warn!(%error, "could not load the design system's fonts");
    }
}
