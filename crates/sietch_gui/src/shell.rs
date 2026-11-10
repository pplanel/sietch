//! The window's content. For now it paints the theme: the ground, the ink and every colour token.

use gpui_kit::{Context, IntoElement, Render, Window, div, prelude::*, px};

use crate::theme::{Palette, Scheme};

/// The root view of the harness.
#[derive(Debug)]
pub struct Shell {
    scheme: Scheme,
}

impl Shell {
    /// A shell painted with `scheme`.
    #[must_use]
    pub const fn new(scheme: Scheme) -> Self {
        Self { scheme }
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = Palette::of(self.scheme);

        let swatches = palette.entries().into_iter().map(|(name, colour)| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .w(px(24.0))
                        .h(px(24.0))
                        .bg(colour.rgba())
                        .border_1()
                        .border_color(palette.line_strong.rgba()),
                )
                .child(name)
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .bg(palette.ground.rgba())
            .text_color(palette.ink.rgba())
            .child("sietch")
            .child(div().flex().flex_col().gap_2().children(swatches))
    }
}
