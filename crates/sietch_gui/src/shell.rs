//! The window's layout: a sidebar that lists the registered screens, and the active one beside it.

use std::collections::HashMap;

use gpui_kit::{
    AnyView, ClickEvent, Context, IntoElement, ParentElement, Render, Styled, Window,
    component::{
        ActiveTheme as _, Side,
        button::{Button, ButtonVariants as _},
        h_flex,
        sidebar::{
            Sidebar, SidebarFooter, SidebarGroup, SidebarHeader, SidebarMenu, SidebarMenuItem,
        },
    },
    div,
};

use crate::{
    screen::{ScreenId, ScreenRegistry, Services},
    theme::{self, Scheme},
};

/// The root view of the harness.
#[derive(Debug)]
pub struct Shell {
    registry: ScreenRegistry,
    services: Services,
    scheme: Scheme,
    active: Option<ScreenId>,
    /// The views already built: a screen is built the first time it is shown, then kept.
    views: HashMap<ScreenId, AnyView>,
}

impl Shell {
    /// A shell over `registry`, in `scheme`, opening on the registry's first screen.
    #[must_use]
    pub fn new(registry: ScreenRegistry, services: Services, scheme: Scheme) -> Self {
        let active = registry.first().map(|entry| entry.id);
        Self {
            registry,
            services,
            scheme,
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

    fn toggle_scheme(&mut self, cx: &mut Context<'_, Self>) {
        self.scheme = self.scheme.toggled();
        theme::apply(self.scheme, cx);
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
        let items = self.registry.entries().iter().map(|entry| {
            let id = entry.id;
            SidebarMenuItem::new(entry.title)
                .active(self.active == Some(id))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.select(id, cx)))
        });

        let other = match self.scheme.toggled() {
            Scheme::Dark => "dark theme",
            Scheme::Light => "light theme",
        };
        let sidebar =
            Sidebar::new("sidebar")
                .side(Side::Left)
                .collapsible(false)
                .header(SidebarHeader::new().child("sietch"))
                .child(SidebarGroup::new("screens").child(SidebarMenu::new().children(items)))
                .footer(SidebarFooter::new().child(
                    Button::new("theme").ghost().label(other).on_click(
                        cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_scheme(cx)),
                    ),
                ));

        let theme = cx.theme();
        h_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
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
