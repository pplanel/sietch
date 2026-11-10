//! The window's layout: a sidebar that lists the registered screens, and the active one beside it.

use std::collections::HashMap;

use gpui_kit::{
    AnyView, ClickEvent, Context, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};

use crate::{
    screen::{ScreenId, ScreenRegistry, Services},
    theme::Theme,
};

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

        let rows = self.registry.entries().iter().map(|entry| {
            let id = entry.id;
            let active = self.active == Some(id);
            div()
                .id(id.0)
                .px_4()
                .py_2()
                .cursor_pointer()
                .text_color(if active {
                    palette.ink.rgba()
                } else {
                    palette.ink_muted.rgba()
                })
                .when(active, |row| row.bg(palette.surface_raised.rgba()))
                .hover(|row| row.bg(palette.surface_raised.rgba()))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(id, cx)))
                .child(entry.title)
        });

        let sidebar = div()
            .w(px(200.0))
            .h_full()
            .flex()
            .flex_col()
            .py_4()
            .bg(palette.surface.rgba())
            .border_r_1()
            .border_color(palette.line.rgba())
            .child(div().px_4().pb_4().child("sietch"))
            .children(rows);

        div()
            .size_full()
            .flex()
            .bg(palette.ground.rgba())
            .text_color(palette.ink.rgba())
            .child(sidebar)
            .child(div().flex_1().children(self.active_view(window, cx)))
    }
}
