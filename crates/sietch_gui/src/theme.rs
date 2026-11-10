//! The `ShiftCompute` design tokens as typed colours, for the dark and the light theme.
//!
//! `theme/tokens.json` is the design system's own file, copied as it is; the palettes below are
//! its colours in Rust, and a test fails if the two drift apart.

use gpui_kit::{
    App, FontWeight, Hsla, Rgba,
    base::{SemanticThemeTokens, TextStyleToken},
    component::{ActiveTheme as _, Theme, ThemeColor, ThemeMode},
    px,
};

pub mod fonts;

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

    /// The colour the kit's theme holds.
    #[must_use]
    pub fn hsla(self) -> Hsla {
        self.rgba().into()
    }
}

/// Paints every window in `scheme`: the design system's colours, radii and type, set once on the
/// kit's own theme, so every kit component takes them without a line of styling.
pub fn apply(scheme: Scheme, cx: &mut App) {
    let mode = match scheme {
        Scheme::Dark => ThemeMode::Dark,
        Scheme::Light => ThemeMode::Light,
    };
    // Changing the mode loads the kit's stock colours, so ours go on in a second edit.
    Theme::change(mode, None, cx);
    let palette = Palette::of(scheme);
    Theme::update(cx, |theme| {
        let tokens = bridge(theme.semantic_tokens(), &palette);
        theme.apply_semantic_tokens(&tokens);
        components(&mut theme.colors, &palette);
    });
}

/// The palette in force, read from the kit's theme: the `terminal-*` colours of a code block are
/// the one thing the kit's roles do not name.
#[must_use]
pub fn palette(cx: &App) -> Palette {
    Palette::of(if cx.theme().mode.is_dark() {
        Scheme::Dark
    } else {
        Scheme::Light
    })
}

/// `tokens` with the design system's colours, radii and type over the kit's own.
///
/// The roles line up as: `ground` is the background, `warm` is `primary` (the primary button and
/// the mark), `surface-raised` is what hover and selection fill, `line` is the border and
/// `line-strong` the input's, `focus` is the ring. The base size is `body-sm`: this is an app,
/// not a page. Controls take `radius-sm`; everything else is square.
fn bridge(mut tokens: SemanticThemeTokens, palette: &Palette) -> SemanticThemeTokens {
    let colors = &mut tokens.colors;
    colors.background = palette.ground.hsla();
    colors.foreground = palette.ink.hsla();
    colors.surface = palette.surface.hsla();
    colors.surface_foreground = palette.ink.hsla();
    colors.primary = palette.warm.hsla();
    colors.primary_foreground = palette.on_warm.hsla();
    colors.secondary = palette.surface_raised.hsla();
    colors.secondary_foreground = palette.ink.hsla();
    colors.muted = palette.surface.hsla();
    colors.muted_foreground = palette.ink_muted.hsla();
    colors.accent = palette.surface_raised.hsla();
    colors.accent_foreground = palette.ink.hsla();
    colors.destructive = palette.danger_text.hsla();
    colors.destructive_foreground = palette.ground.hsla();
    colors.border = palette.line.hsla();
    colors.input = palette.line_strong.hsla();
    colors.ring = palette.focus.hsla();
    colors.selection = palette.cold.hsla().alpha(0.3);

    tokens.radius.none = px(0.0);
    tokens.radius.sm = px(2.0);
    tokens.radius.md = px(2.0);
    tokens.radius.lg = px(0.0);
    tokens.radius.xl = px(0.0);

    let typography = &mut tokens.typography;
    typography.sans = fonts::SANS.into();
    typography.mono = fonts::MONO.into();
    typography.xs = text(11.0, 16.0, FontWeight::MEDIUM);
    typography.sm = text(12.0, 18.0, FontWeight::NORMAL);
    typography.md = text(14.0, 21.0, FontWeight::NORMAL);
    typography.lg = text(16.0, 25.0, FontWeight::NORMAL);
    typography.xl = text(18.0, 24.0, FontWeight::SEMIBOLD);
    typography.mono_md = text(13.0, 21.0, FontWeight::NORMAL);

    // Depth comes from borders; only what floats casts a shadow.
    tokens.shadow.sm.clear();
    tokens.shadow.md.clear();
    tokens
}

/// The colours the kit keeps per component, which the semantic roles do not reach: a primary
/// button, the sidebar, tables, tabs, lists and the rest. Each takes the role it plays in the
/// design system. `success`, `warning` and `info` are not green, amber and blue here: the system
/// has no green, a pass is `ink`, warm is the one accent and cold its opposite.
fn components(colors: &mut ThemeColor, palette: &Palette) {
    buttons(colors, palette);
    chrome(colors, palette);
    lists(colors, palette);
    controls(colors, palette);
}

/// Buttons: primary is the warm fill and moves to `warm-text`; the others are quiet surfaces.
fn buttons(colors: &mut ThemeColor, palette: &Palette) {
    let ink = palette.ink.hsla();
    let ground = palette.ground.hsla();
    let raised = palette.surface_raised.hsla();
    let warm = palette.warm.hsla();
    let on_warm = palette.on_warm.hsla();
    let warm_text = palette.warm_text.hsla();
    let cold = palette.cold.hsla();
    let on_cold = palette.on_cold.hsla();
    let danger = palette.danger_text.hsla();
    colors.primary_hover = warm_text;
    colors.primary_active = warm_text;
    colors.button_primary = warm;
    colors.button_primary_hover = warm_text;
    colors.button_primary_active = warm_text;
    colors.button_primary_foreground = on_warm;
    colors.button = raised;
    colors.button_hover = raised;
    colors.button_active = raised;
    colors.button_foreground = ink;
    colors.button_secondary = raised;
    colors.button_secondary_hover = raised;
    colors.button_secondary_active = raised;
    colors.button_secondary_foreground = ink;
    colors.button_danger = danger;
    colors.button_danger_hover = danger;
    colors.button_danger_active = danger;
    colors.button_danger_foreground = ground;
    colors.danger_hover = danger;
    colors.danger_active = danger;
    colors.button_success = ink;
    colors.button_success_hover = ink;
    colors.button_success_active = ink;
    colors.button_success_foreground = ground;
    colors.button_warning = warm;
    colors.button_warning_hover = warm_text;
    colors.button_warning_active = warm_text;
    colors.button_warning_foreground = on_warm;
    colors.button_info = cold;
    colors.button_info_hover = cold;
    colors.button_info_active = cold;
    colors.button_info_foreground = on_cold;
    colors.success = ink;
    colors.success_hover = ink;
    colors.success_active = ink;
    colors.success_foreground = ground;
    colors.warning = warm;
    colors.warning_hover = warm_text;
    colors.warning_active = warm_text;
    colors.warning_foreground = on_warm;
    colors.info = cold;
    colors.info_hover = cold;
    colors.info_active = cold;
    colors.info_foreground = on_cold;
}

/// Navigation and surfaces.
fn chrome(colors: &mut ThemeColor, palette: &Palette) {
    let ink = palette.ink.hsla();
    let ink_muted = palette.ink_muted.hsla();
    let ground = palette.ground.hsla();
    let surface = palette.surface.hsla();
    let raised = palette.surface_raised.hsla();
    let line = palette.line.hsla();
    let warm = palette.warm.hsla();
    let on_warm = palette.on_warm.hsla();
    colors.sidebar = surface;
    colors.sidebar_foreground = ink;
    colors.sidebar_border = line;
    colors.sidebar_accent = raised;
    colors.sidebar_accent_foreground = ink;
    colors.sidebar_primary = warm;
    colors.sidebar_primary_foreground = on_warm;
    colors.title_bar = ground;
    colors.title_bar_border = line;
    colors.status_bar = surface;
    colors.status_bar_border = line;
    colors.window_border = line;
    colors.tab_bar = surface;
    colors.tab_bar_segmented = surface;
    colors.tab_active = raised;
    colors.tab_active_foreground = ink;
    colors.tab_foreground = ink_muted;
    colors.group_box = surface;
    colors.group_box_foreground = ink;
    colors.accordion = ground;
    colors.skeleton = raised;
    colors.description_list_label = surface;
    colors.description_list_label_foreground = ink_muted;
}

/// Lists and tables.
fn lists(colors: &mut ThemeColor, palette: &Palette) {
    let ink_muted = palette.ink_muted.hsla();
    let ground = palette.ground.hsla();
    let surface = palette.surface.hsla();
    let raised = palette.surface_raised.hsla();
    let line = palette.line.hsla();
    let strong = palette.line_strong.hsla();
    colors.list = ground;
    colors.list_even = ground;
    colors.list_head = surface;
    colors.list_hover = raised;
    colors.list_active = raised;
    colors.list_active_border = strong;
    colors.table = ground;
    colors.table_even = ground;
    colors.table_head = surface;
    colors.table_head_foreground = ink_muted;
    colors.table_foot = surface;
    colors.table_foot_foreground = ink_muted;
    colors.table_hover = raised;
    colors.table_active = raised;
    colors.table_active_border = strong;
    colors.table_row_border = line;
}

/// Controls and marks.
fn controls(colors: &mut ThemeColor, palette: &Palette) {
    let ink = palette.ink.hsla();
    let strong = palette.line_strong.hsla();
    colors.link = palette.warm_text.hsla();
    colors.link_hover = ink;
    colors.link_active = ink;
    colors.caret = ink;
    colors.progress_bar = ink;
    colors.slider_bar = ink;
    colors.slider_thumb = ink;
    colors.switch = strong;
    colors.switch_thumb = ink;
    colors.drag_border = ink;
}

fn text(size: f32, line_height: f32, weight: FontWeight) -> TextStyleToken {
    let mut style = TextStyleToken::default();
    style.size = px(size);
    style.line_height = px(line_height);
    style.weight = weight;
    style
}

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
    fn the_kits_roles_take_the_design_systems_colours() {
        for scheme in [Scheme::Dark, Scheme::Light] {
            let palette = Palette::of(scheme);
            let tokens = bridge(SemanticThemeTokens::default(), &palette);

            assert_eq!(tokens.colors.background, palette.ground.hsla());
            assert_eq!(tokens.colors.primary, palette.warm.hsla());
            assert_eq!(tokens.colors.border, palette.line.hsla());
            assert_eq!(tokens.colors.ring, palette.focus.hsla());
            assert_eq!(tokens.colors.destructive, palette.danger_text.hsla());
        }
    }

    #[test]
    fn the_primary_button_is_the_warm_fill_and_nothing_is_green() {
        for scheme in [Scheme::Dark, Scheme::Light] {
            let palette = Palette::of(scheme);
            let mut colors = ThemeColor::default();
            components(&mut colors, &palette);

            assert_eq!(colors.button_primary, palette.warm.hsla());
            assert_eq!(colors.button_primary_foreground, palette.on_warm.hsla());
            assert_eq!(colors.success, palette.ink.hsla());
            assert_ne!(colors.success, ThemeColor::default().success);
        }
    }

    #[test]
    fn controls_are_two_pixels_round_and_everything_else_is_square() {
        let tokens = bridge(SemanticThemeTokens::default(), &Palette::of(Scheme::Dark));

        assert_eq!(tokens.radius.md, px(2.0));
        assert_eq!(tokens.radius.lg, px(0.0));
        assert_eq!(tokens.radius.xl, px(0.0));
    }

    #[test]
    fn the_app_is_set_in_the_design_systems_fonts_at_body_sm() {
        let tokens = bridge(SemanticThemeTokens::default(), &Palette::of(Scheme::Dark));

        assert_eq!(tokens.typography.sans.as_ref(), fonts::SANS);
        assert_eq!(tokens.typography.mono.as_ref(), fonts::MONO);
        assert_eq!(tokens.typography.md.size, px(14.0));
        assert_eq!(tokens.typography.md.line_height, px(21.0));
    }
}
