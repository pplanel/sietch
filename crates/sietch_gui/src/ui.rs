//! The recurring elements of the harness, painted with the design system: hairlines, section
//! headers, status marks, buttons, sidebar items and the frame of a screen.
//!
//! Screens compose these and never name a colour step, a spacing value or a font themselves.

use gpui_kit::{
    App, ClickEvent, Div, ElementId, InteractiveElement, IntoElement, ParentElement, RenderOnce,
    Rgba, SharedString, Stateful, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};

use crate::theme::{
    Palette, Theme,
    scale::{RADIUS_SM, Type, Typeset, space},
};

/// The height of the bar at the top of the sidebar and of a screen's header, so that their
/// hairlines are one line.
pub const BAR_HEIGHT: f32 = 56.0;

/// A one-pixel `line` rule across its parent.
#[must_use]
pub fn hairline(palette: &Palette) -> Div {
    div()
        .h(px(1.0))
        .w_full()
        .flex_none()
        .bg(palette.line.rgba())
}

/// The caption of a block: `label`, in capitals, `ink-muted`.
#[must_use]
pub fn section_header(palette: &Palette, text: &str) -> Div {
    div()
        .typed(Type::Label)
        .text_color(palette.ink_muted.rgba())
        .child(Type::Label.text(text))
}

/// The shape of a status mark. Shape says it as well as colour does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkShape {
    /// A filled square.
    Solid,
    /// An outlined square.
    Hollow,
}

/// A square mark of `size`, in `colour`.
#[must_use]
pub fn mark(shape: MarkShape, size: f32, colour: Rgba) -> Div {
    let mark = div()
        .size(px(size))
        .flex_none()
        .border_2()
        .border_color(colour);
    match shape {
        MarkShape::Solid => mark.bg(colour),
        MarkShape::Hollow => mark,
    }
}

/// A status: its mark beside the word for it, set in `style`. The colour reinforces; the word and
/// the shape carry the meaning.
#[must_use]
pub fn status_mark(shape: MarkShape, colour: Rgba, word: &str, style: Type) -> Div {
    let size = (style.spec().size * 0.4).round().max(8.0);
    div()
        .flex()
        .items_center()
        .gap(space::S2)
        .typed(style)
        .text_color(colour)
        .child(mark(shape, size, colour))
        .child(word.to_owned())
}

/// The ring around whatever has keyboard focus: 2px, with a 2px gap inside it. It is drawn by the
/// wrapper, which is the focusable element, so the control inside keeps its own size.
fn focusable(palette: &Palette, id: ElementId, tab_stop: bool) -> Stateful<Div> {
    div()
        .id(id)
        .p(px(2.0))
        .border_2()
        .border_color(gpui_kit::transparent_black())
        .rounded(RADIUS_SM)
        .when(tab_stop, |ring| {
            ring.tab_index(0)
                .focus_visible(|style| style.border_color(palette.focus.rgba()))
        })
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A control: a hairline box of `radius-sm` with a word in it.
///
/// Hover moves its border from `line-strong` to `ink`; `selected` holds it there; `disabled`
/// drops it to `line` and `ink-faint` and ignores clicks. Enter and Space activate it when it has
/// the keyboard focus.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    selected: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl Button {
    /// A button called `label`; `id` names it to GPUI.
    #[must_use]
    pub fn new(id: &'static str, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            selected: false,
            disabled: false,
            on_click: None,
        }
    }

    /// Whether it is the chosen one of a set, such as the theme in force.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Whether it ignores clicks and the keyboard.
    #[must_use]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What a click, or Enter or Space, does.
    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = Theme::palette(cx);
        let Self {
            id,
            label,
            selected,
            disabled,
            on_click,
        } = self;

        let face = div()
            .h(px(32.0))
            .px(space::S4)
            .flex()
            .items_center()
            .justify_center()
            .typed(Type::BodySm)
            .rounded(RADIUS_SM)
            .border_1()
            .whitespace_nowrap()
            .child(label);
        let face = if disabled {
            face.border_color(palette.line.rgba())
                .text_color(palette.ink_faint.rgba())
        } else if selected {
            face.border_color(palette.ink.rgba())
                .bg(palette.surface_raised.rgba())
                .text_color(palette.ink.rgba())
        } else {
            face.border_color(palette.line_strong.rgba())
                .text_color(palette.ink.rgba())
                .hover(|style| {
                    style
                        .border_color(palette.ink.rgba())
                        .bg(palette.surface_raised.rgba())
                })
        };

        focusable(&palette, id, !disabled)
            .when(!disabled, Styled::cursor_pointer)
            .when_some(on_click.filter(|_| !disabled), |ring, handler| {
                ring.on_click(handler)
            })
            .child(face)
    }
}

/// One line of the sidebar's list of screens.
///
/// The active one is `ink`, heavier, with a solid mark and a `surface-raised` ground inside a
/// hairline; the others are `ink-muted` and take the ground on hover.
#[derive(IntoElement)]
pub struct SidebarItem {
    id: ElementId,
    label: SharedString,
    active: bool,
    on_click: Option<ClickHandler>,
}

impl SidebarItem {
    /// An item called `label`; `id` names it to GPUI.
    #[must_use]
    pub fn new(id: &'static str, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            active: false,
            on_click: None,
        }
    }

    /// Whether it is the screen shown.
    #[must_use]
    pub const fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// What a click, or Enter or Space, does.
    #[must_use]
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for SidebarItem {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = Theme::palette(cx);
        let Self {
            id,
            label,
            active,
            on_click,
        } = self;

        let marker = if active {
            mark(MarkShape::Solid, 8.0, palette.ink.rgba())
        } else {
            div().size(px(8.0)).flex_none()
        };
        let face = div()
            .h(px(32.0))
            .px(space::S3)
            .flex()
            .items_center()
            .gap(space::S3)
            .typed(Type::BodySm)
            .rounded(RADIUS_SM)
            .border_1()
            .child(marker)
            .child(label);
        let face = if active {
            face.border_color(palette.line_strong.rgba())
                .bg(palette.surface_raised.rgba())
                .text_color(palette.ink.rgba())
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        } else {
            face.border_color(gpui_kit::transparent_black())
                .text_color(palette.ink_muted.rgba())
                .hover(|style| {
                    style
                        .bg(palette.surface_raised.rgba())
                        .text_color(palette.ink.rgba())
                })
        };

        focusable(&palette, id, true)
            .cursor_pointer()
            .when_some(on_click, |ring, handler| ring.on_click(handler))
            .child(face)
    }
}

/// The widest a screen's content grows, so a line of it stays easy to scan on a wide window.
const CONTENT_WIDTH: f32 = 960.0;

/// The frame of a screen: a header bar with its `title` and the `actions` on the right, then the
/// `body`, scrolling, with the desktop gutter and a comfortable width.
#[must_use]
pub fn page(
    palette: &Palette,
    title: &str,
    actions: impl IntoElement,
    body: impl IntoElement,
) -> Div {
    let header = div()
        .h(px(BAR_HEIGHT))
        .flex_none()
        .px(space::S5)
        .flex()
        .items_center()
        .justify_between()
        .gap(space::S4)
        .child(div().typed(Type::HeadingSm).child(title.to_owned()))
        .child(actions);

    div()
        .size_full()
        .min_w_0()
        .flex()
        .flex_col()
        .bg(palette.ground.rgba())
        .child(header)
        .child(hairline(palette))
        .child(
            div()
                .id("page-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(space::S5)
                .child(div().w_full().max_w(px(CONTENT_WIDTH)).child(body)),
        )
}

impl std::fmt::Debug for Button {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Button")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("selected", &self.selected)
            .field("disabled", &self.disabled)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for SidebarItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SidebarItem")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("active", &self.active)
            .finish_non_exhaustive()
    }
}
