//! The window's layout: a sidebar that lists the registered screens, and the active one beside it.

use std::collections::HashMap;

use gpui_kit::{
    AnyView, ClickEvent, Context, FontWeight, IntoElement, ParentElement, Render, Styled, Window,
    div, px,
};

use crate::{
    screen::{ScreenId, ScreenRegistry, Services},
    theme::{
        Scheme, Theme,
        scale::{Type, Typeset, space},
    },
    ui::{BAR_HEIGHT, Button, MarkShape, SidebarItem, hairline, mark, section_header},
};

/// Below this window width the sidebar narrows, to leave the screen its room.
const COMPACT_BELOW: f32 = 760.0;
const SIDEBAR_WIDTH: f32 = 224.0;
const SIDEBAR_WIDTH_COMPACT: f32 = 176.0;

/// The root view of the harness.
#[derive(Debug)]
pub struct Shell {
    registry: ScreenRegistry,
    services: Services,
    active: Option<ScreenId>,
    /// The views already built: a screen is built the first time it is shown, then kept.
    views: HashMap<ScreenId, AnyView>,
}

impl Shell {
    /// A shell over `registry`, opening on its first screen.
    #[must_use]
    pub fn new(registry: ScreenRegistry, services: Services) -> Self {
        let active = registry.first().map(|entry| entry.id);
        Self {
            registry,
            services,
            active,
            views: HashMap::new(),
        }
    }

    fn select(&mut self, id: ScreenId, cx: &mut Context<'_, Self>) {
        if self.active != Some(id) {
            self.active = Some(id);
            cx.notify();
        }
    }

    /// The view of the active screen, built if it is the first time it is shown.
    fn active_view(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> Option<AnyView> {
        let id = self.active?;
        if let Some(view) = self.views.get(&id) {
            return Some(view.clone());
        }
        let entry = self.registry.get(id)?;
        let view = (entry.build)(&self.services, window, cx);
        self.views.insert(id, view.clone());
        Some(view)
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = Theme::palette(cx);
        let scheme = Theme::scheme(cx);
        let width = if window.viewport_size().width < px(COMPACT_BELOW) {
            SIDEBAR_WIDTH_COMPACT
        } else {
            SIDEBAR_WIDTH
        };

        let brand = div()
            .h(px(BAR_HEIGHT))
            .flex_none()
            .px(space::S4)
            .flex()
            .items_center()
            .gap(space::S3)
            .child(mark(MarkShape::Solid, 12.0, palette.warm.rgba()))
            .child(
                div()
                    .typed(Type::HeadingSm)
                    .font_weight(FontWeight::BOLD)
                    .child("sietch"),
            );

        let items = self.registry.entries().iter().map(|entry| {
            let id = entry.id;
            SidebarItem::new(id.0, entry.title)
                .active(self.active == Some(id))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(id, cx)))
        });
        let screens = div()
            .flex_1()
            .min_h_0()
            .p(space::S2)
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div()
                    .px(space::S3)
                    .py(space::S2)
                    .child(section_header(&palette, "screens")),
            )
            .children(items);

        let themes = [(Scheme::Dark, "dark"), (Scheme::Light, "light")].map(|(option, name)| {
            div().flex_1().child(
                Button::new(name, name)
                    .selected(scheme == option)
                    .on_click(move |_, _, cx| Theme::set(option, cx)),
            )
        });
        let footer = div()
            .flex_none()
            .p(space::S2)
            .flex()
            .flex_col()
            .child(
                div()
                    .px(space::S3)
                    .py(space::S2)
                    .child(section_header(&palette, "theme")),
            )
            .child(div().flex().children(themes));

        let sidebar = div()
            .w(px(width))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(palette.surface.rgba())
            .border_r_1()
            .border_color(palette.line.rgba())
            .child(brand)
            .child(hairline(&palette))
            .child(screens)
            .child(hairline(&palette))
            .child(footer);

        div()
            .size_full()
            .flex()
            .bg(palette.ground.rgba())
            .text_color(palette.ink.rgba())
            .typed(Type::BodySm)
            .child(sidebar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .children(self.active_view(window, cx)),
            )
    }
}
