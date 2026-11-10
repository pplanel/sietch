//! The design system's scales: the fonts, the type scale and the spacing and radius steps.
//!
//! The fonts are named once, here, and embedded from `assets/fonts/` by [`install_fonts`]. Every
//! piece of text is set through [`Typeset::typed`], so no screen names a font or a size. GPUI
//! cannot select a width of a variable font, so Martian Mono runs at its default width, not the
//! condensed one the design system asks for.

use std::borrow::Cow;

use gpui_kit::{App, FontWeight, Pixels, Styled, px};

/// The family words are set in.
pub const SANS: &str = "Instrument Sans";

/// The family anything a machine produced is set in: ids, numbers, commands, cost.
pub const MONO: &str = "Martian Mono";

/// Registers the embedded fonts with GPUI. A font that fails to load is logged and the platform's
/// stands in for it.
pub fn install_fonts(cx: &App) {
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

/// The spacing steps of `tokens.json`, `space-1` to `space-10`.
pub mod space {
    use super::{Pixels, px};

    /// 4px: the base step.
    pub const S1: Pixels = px(4.0);
    /// 8px: badge padding, label to value.
    pub const S2: Pixels = px(8.0);
    /// 12px: compact stacks.
    pub const S3: Pixels = px(12.0);
    /// 16px: control padding, the gutter on a small window.
    pub const S4: Pixels = px(16.0);
    /// 24px: card padding, the desktop gutter.
    pub const S5: Pixels = px(24.0);
    /// 32px: between blocks.
    pub const S6: Pixels = px(32.0);
    /// 48px: a heading to its body.
    pub const S7: Pixels = px(48.0);
    /// 64px.
    pub const S8: Pixels = px(64.0);
    /// 96px.
    pub const S9: Pixels = px(96.0);
    /// 136px.
    pub const S10: Pixels = px(136.0);
}

/// `radius-sm`: controls only. Everything else is square.
pub const RADIUS_SM: Pixels = px(2.0);

/// The text styles of the design system's type scale that the harness uses, named as in
/// `tokens.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    /// Eyebrows, table headers. Mono, uppercase.
    Label,
    /// Commands, ids and figures.
    Code,
    /// Source lines and small figures.
    CodeSm,
    /// Navigation, buttons, table cells.
    BodySm,
    /// Default copy.
    Body,
    /// Feature titles; the title of a screen.
    HeadingSm,
    /// Layer and step titles.
    HeadingMd,
    /// The one thing a screen is about.
    HeadingLg,
}

/// What a [`Type`] is made of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypeSpec {
    /// The font family.
    pub family: &'static str,
    /// Size in px.
    pub size: f32,
    /// Line height in px.
    pub line: f32,
    /// Weight, 100 to 900.
    pub weight: f32,
    /// Whether it is set in capitals. GPUI has no text transform, so [`Type::text`] does it.
    pub upper: bool,
}

impl Type {
    /// The size, line height, weight and family of the style.
    #[must_use]
    pub const fn spec(self) -> TypeSpec {
        let (family, size, line, weight, upper) = match self {
            Self::Label => (MONO, 11.0, 16.0, 500.0, true),
            Self::Code => (MONO, 13.0, 21.0, 400.0, false),
            Self::CodeSm => (MONO, 11.5, 18.0, 400.0, false),
            Self::BodySm => (SANS, 14.0, 21.0, 400.0, false),
            Self::Body => (SANS, 16.0, 25.0, 400.0, false),
            Self::HeadingSm => (SANS, 18.0, 24.0, 600.0, false),
            Self::HeadingMd => (SANS, 26.0, 32.0, 600.0, false),
            Self::HeadingLg => (SANS, 40.0, 44.0, 600.0, false),
        };
        TypeSpec {
            family,
            size,
            line,
            weight,
            upper,
        }
    }

    /// `text` as the style sets it: in capitals for `label`, as it is for the rest.
    #[must_use]
    pub fn text(self, text: &str) -> String {
        if self.spec().upper {
            text.to_uppercase()
        } else {
            text.to_owned()
        }
    }
}

/// Sets an element's text in a style of the type scale.
pub trait Typeset: Styled + Sized {
    /// The family, size, line height and weight of `style`.
    #[must_use]
    fn typed(self, style: Type) -> Self {
        let spec = style.spec();
        self.font_family(spec.family)
            .text_size(px(spec.size))
            .line_height(px(spec.line))
            .font_weight(FontWeight(spec.weight))
    }
}

impl<T: Styled> Typeset for T {}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKENS: &str = include_str!("../../theme/tokens.json");

    fn tokens() -> serde_json::Value {
        serde_json::from_str(TOKENS).expect("tokens.json parses")
    }

    /// A length such as `"11.5px"` as a number.
    fn length(text: &serde_json::Value) -> f32 {
        text.as_str()
            .and_then(|text| text.strip_suffix("px"))
            .and_then(|digits| digits.parse().ok())
            .expect("a length in px")
    }

    #[test]
    fn the_spacing_steps_match_the_design_systems_tokens() {
        let file = tokens();
        let steps = [
            ("space-1", space::S1),
            ("space-2", space::S2),
            ("space-3", space::S3),
            ("space-4", space::S4),
            ("space-5", space::S5),
            ("space-6", space::S6),
            ("space-7", space::S7),
            ("space-8", space::S8),
            ("space-9", space::S9),
            ("space-10", space::S10),
        ];
        let listed = file["spacing"]["tokens"].as_array().expect("a token list");
        assert_eq!(listed.len(), steps.len());
        for (name, step) in steps {
            let token = listed
                .iter()
                .find(|token| token["name"] == name)
                .expect("the step is in tokens.json");
            assert!(
                (length(&token["value"]) - f32::from(step)).abs() < f32::EPSILON,
                "{name}"
            );
        }
    }

    #[test]
    fn the_radius_of_a_control_matches_the_design_systems_token() {
        let file = tokens();
        let token = file["radius"]["tokens"]
            .as_array()
            .and_then(|tokens| tokens.iter().find(|token| token["name"] == "radius-sm"))
            .expect("radius-sm is in tokens.json");
        assert!((length(&token["value"]) - f32::from(RADIUS_SM)).abs() < f32::EPSILON);
    }

    #[test]
    fn the_type_scale_matches_the_design_systems_tokens() {
        let file = tokens();
        let styles: Vec<&serde_json::Value> = file["type"]["groups"]
            .as_array()
            .expect("type groups")
            .iter()
            .flat_map(|group| group["styles"].as_array().expect("styles"))
            .collect();
        let scale = [
            (Type::Label, "label"),
            (Type::Code, "code"),
            (Type::CodeSm, "code-sm"),
            (Type::BodySm, "body-sm"),
            (Type::Body, "body"),
            (Type::HeadingSm, "heading-sm"),
            (Type::HeadingMd, "heading-md"),
            (Type::HeadingLg, "heading-lg"),
        ];
        for (style, name) in scale {
            let token = styles
                .iter()
                .find(|token| token["name"] == name)
                .expect("the style is in tokens.json");
            let spec = style.spec();
            assert!(
                (length(&token["fontSize"]) - spec.size).abs() < f32::EPSILON,
                "{name} size"
            );
            assert!(
                (length(&token["lineHeight"]) - spec.line).abs() < f32::EPSILON,
                "{name} line"
            );
            assert_eq!(
                token["fontWeight"].as_f64(),
                Some(f64::from(spec.weight)),
                "{name}"
            );
        }
    }

    #[test]
    fn machine_text_is_mono_and_words_are_not() {
        for style in [Type::Label, Type::Code, Type::CodeSm] {
            assert_eq!(style.spec().family, MONO);
        }
        for style in [
            Type::BodySm,
            Type::Body,
            Type::HeadingSm,
            Type::HeadingMd,
            Type::HeadingLg,
        ] {
            assert_eq!(style.spec().family, SANS);
        }
    }

    #[test]
    fn only_the_label_is_set_in_capitals() {
        assert_eq!(Type::Label.text("services"), "SERVICES");
        assert_eq!(Type::BodySm.text("services"), "services");
    }
}
