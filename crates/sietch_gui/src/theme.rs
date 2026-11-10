//! The `ShiftCompute` design tokens as typed colours, for the dark and the light theme.
//!
//! `theme/tokens.json` is the design system's own file, copied as it is; the palettes below are
//! its colours in Rust, and a test fails if the two drift apart.

use gpui_kit::{App, Global, Rgba};

pub mod scale;

/// Which of the two themes is painted. Dark is the brand's default; light is a full theme, not an
/// inversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scheme {
    /// The default.
    #[default]
    Dark,
    /// The light theme.
    Light,
}

impl Scheme {
    /// The other theme.
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

/// One colour as `0xRRGGBB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hex(pub u32);

impl Hex {
    /// The colour GPUI paints with.
    #[must_use]
    pub fn rgba(self) -> Rgba {
        gpui_kit::rgb(self.0)
    }
}

/// The palette in force, kept as a GPUI global so a screen reads it without it being passed down.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    /// Which theme it is.
    pub scheme: Scheme,
    /// Its colours.
    pub palette: Palette,
}

impl Theme {
    /// The theme of `scheme`.
    #[must_use]
    pub const fn of(scheme: Scheme) -> Self {
        Self {
            scheme,
            palette: Palette::of(scheme),
        }
    }

    /// The palette in force.
    #[must_use]
    pub fn palette(cx: &App) -> Palette {
        cx.global::<Self>().palette
    }

    /// The theme in force.
    #[must_use]
    pub fn scheme(cx: &App) -> Scheme {
        cx.global::<Self>().scheme
    }

    /// Paints every window in `scheme`.
    pub fn set(scheme: Scheme, cx: &mut App) {
        cx.set_global(Self::of(scheme));
        cx.refresh_windows();
    }
}

impl Global for Theme {}

/// Every colour token of one theme, named as in `tokens.json` (`-` is `_`).
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Page background.
    pub ground: Hex,
    /// Cards, table rows, alternate bands.
    pub surface: Hex,
    /// Inputs, the open row, hover on hairline rows.
    pub surface_raised: Hex,
    /// Headlines and body copy.
    pub ink: Hex,
    /// Secondary copy.
    pub ink_muted: Hex,
    /// Source lines and captions; never for anything the reader must act on.
    pub ink_faint: Hex,
    /// Decorative hairlines.
    pub line: Hex,
    /// Borders that carry meaning.
    pub line_strong: Hex,
    /// Built, hit, reused: filled shapes.
    pub warm: Hex,
    /// Warm as text.
    pub warm_text: Hex,
    /// Text on a `warm` fill.
    pub on_warm: Hex,
    /// Quiet warm background.
    pub warm_tint: Hex,
    /// Compiling, missed: filled shapes.
    pub cold: Hex,
    /// Cold as text.
    pub cold_text: Hex,
    /// Text on a `cold` fill.
    pub on_cold: Hex,
    /// Quiet cold background.
    pub cold_tint: Hex,
    /// Errors, beside the word for what failed.
    pub danger_text: Hex,
    /// Terminal and code blocks; dark in both themes.
    pub terminal_ground: Hex,
    /// Default text on `terminal_ground`.
    pub terminal_ink: Hex,
    /// Prompts and timing on `terminal_ground`.
    pub terminal_muted: Hex,
    /// Hit lines on `terminal_ground`.
    pub terminal_warm: Hex,
    /// Compile lines on `terminal_ground`.
    pub terminal_cold: Hex,
    /// Failures on `terminal_ground`.
    pub terminal_danger: Hex,
    /// The focus ring.
    pub focus: Hex,
}

impl Palette {
    /// The palette of a theme.
    #[must_use]
    pub const fn of(scheme: Scheme) -> Self {
        match scheme {
            Scheme::Dark => Self::DARK,
            Scheme::Light => Self::LIGHT,
        }
    }

    const DARK: Self = Self {
        ground: Hex(0x10_1211),
        surface: Hex(0x17_1a19),
        surface_raised: Hex(0x22_2625),
        ink: Hex(0xf1_efe8),
        ink_muted: Hex(0xb0_b5b0),
        ink_faint: Hex(0x8d_938e),
        line: Hex(0x2d_3230),
        line_strong: Hex(0x73_7a76),
        warm: Hex(0xff_6b2c),
        warm_text: Hex(0xff_9361),
        on_warm: Hex(0x19_0a03),
        warm_tint: Hex(0x37_190c),
        cold: Hex(0x4f_7f9a),
        cold_text: Hex(0xa4_c6da),
        on_cold: Hex(0x05_090c),
        cold_tint: Hex(0x18_262e),
        danger_text: Hex(0xff_9db0),
        terminal_ground: Hex(0x0a_0b0b),
        terminal_ink: Hex(0xe6_e4dd),
        terminal_muted: Hex(0x96_9c97),
        terminal_warm: Hex(0xff_9361),
        terminal_cold: Hex(0xa4_c6da),
        terminal_danger: Hex(0xff_9db0),
        focus: Hex(0xf1_efe8),
    };

    const LIGHT: Self = Self {
        ground: Hex(0xf3_f1ea),
        surface: Hex(0xfb_faf6),
        surface_raised: Hex(0xff_ffff),
        ink: Hex(0x14_1716),
        ink_muted: Hex(0x50_564f),
        ink_faint: Hex(0x62_685f),
        line: Hex(0xd8_d5ca),
        line_strong: Hex(0x83_877e),
        warm: Hex(0xe0_500f),
        warm_text: Hex(0xad_3600),
        on_warm: Hex(0x19_0a03),
        warm_tint: Hex(0xfb_e2d5),
        cold: Hex(0x4f_7f9a),
        cold_text: Hex(0x2f_5a73),
        on_cold: Hex(0x05_090c),
        cold_tint: Hex(0xdb_e7ed),
        danger_text: Hex(0xa8_0f3c),
        terminal_ground: Hex(0x14_1716),
        terminal_ink: Hex(0xe6_e4dd),
        terminal_muted: Hex(0x96_9c97),
        terminal_warm: Hex(0xff_9361),
        terminal_cold: Hex(0xa4_c6da),
        terminal_danger: Hex(0xff_9db0),
        focus: Hex(0x14_1716),
    };

    /// Every token with its `tokens.json` name, in the file's order.
    #[must_use]
    pub const fn entries(&self) -> [(&'static str, Hex); 24] {
        [
            ("ground", self.ground),
            ("surface", self.surface),
            ("surface-raised", self.surface_raised),
            ("ink", self.ink),
            ("ink-muted", self.ink_muted),
            ("ink-faint", self.ink_faint),
            ("line", self.line),
            ("line-strong", self.line_strong),
            ("warm", self.warm),
            ("warm-text", self.warm_text),
            ("on-warm", self.on_warm),
            ("warm-tint", self.warm_tint),
            ("cold", self.cold),
            ("cold-text", self.cold_text),
            ("on-cold", self.on_cold),
            ("cold-tint", self.cold_tint),
            ("danger-text", self.danger_text),
            ("terminal-ground", self.terminal_ground),
            ("terminal-ink", self.terminal_ink),
            ("terminal-muted", self.terminal_muted),
            ("terminal-warm", self.terminal_warm),
            ("terminal-cold", self.terminal_cold),
            ("terminal-danger", self.terminal_danger),
            ("focus", self.focus),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKENS: &str = include_str!("../theme/tokens.json");

    /// `#rrggbb` as a number; `None` for anything else.
    fn hex(text: &str) -> Option<u32> {
        let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
        u32::from_str_radix(digits, 16).ok()
    }

    /// The colour a token has in a theme, following an `{alias}` to the token it names; `None`
    /// when the token, its theme or its colour is missing or malformed.
    fn value(tokens: &[serde_json::Value], name: &str, theme: &str) -> Option<u32> {
        let token = tokens.iter().find(|token| token["name"] == name)?;
        let text = token["value"][theme].as_str()?;
        text.strip_prefix('{')
            .and_then(|alias| alias.strip_suffix('}'))
            .map_or_else(|| hex(text), |alias| value(tokens, alias, theme))
    }

    #[test]
    fn the_palettes_match_the_design_systems_tokens() {
        let file: serde_json::Value = serde_json::from_str(TOKENS).expect("tokens.json parses");
        let tokens = file["color"]["tokens"].as_array().expect("a token list");

        for (scheme, theme) in [(Scheme::Dark, "dark"), (Scheme::Light, "light")] {
            let entries = Palette::of(scheme).entries();
            assert_eq!(entries.len(), tokens.len(), "a token is missing in {theme}");
            for (name, colour) in entries {
                assert_eq!(
                    Some(colour.0),
                    value(tokens, name, theme),
                    "{name} in {theme}"
                );
            }
        }
    }

    #[test]
    fn dark_is_the_default() {
        assert_eq!(Scheme::default(), Scheme::Dark);
    }

    #[test]
    fn toggling_twice_comes_back() {
        assert_eq!(Scheme::Dark.toggled(), Scheme::Light);
        assert_eq!(Scheme::Light.toggled(), Scheme::Dark);
        assert_eq!(Scheme::Dark.toggled().toggled(), Scheme::Dark);
    }

    #[test]
    fn a_theme_carries_the_palette_of_its_scheme() {
        let light = Theme::of(Scheme::Light);
        assert_eq!(light.scheme, Scheme::Light);
        assert_eq!(light.palette.ground, Palette::of(Scheme::Light).ground);
        assert_ne!(light.palette.ground, Palette::of(Scheme::Dark).ground);
    }
}
