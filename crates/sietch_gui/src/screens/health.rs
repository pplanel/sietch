//! The daemon's health: each service, its status and why it is not up.

use std::sync::Arc;

use gpui_kit::{
    AppContext, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, StatefulInteractiveElement, Styled, Window, div, px,
};

use crate::{
    client::{Client, ClientError, Health, ServiceHealth, Status},
    screen::{ScreenEntry, ScreenId},
    theme::{Palette, Theme},
};

/// The registry entry of this screen.
#[must_use]
pub const fn entry() -> ScreenEntry {
    ScreenEntry {
        id: ScreenId("health"),
        title: "health",
        build: |services, _, cx| {
            let client = Arc::clone(&services.client);
            cx.new(|cx| HealthScreen::new(client, cx)).into()
        },
    }
}

/// Where the screen is in reading the daemon's health.
#[derive(Debug)]
enum Load {
    Loading,
    Loaded(Health),
    Failed(ClientError),
}

/// The screen: reads `Client::health` when it opens and on each refresh.
#[derive(Debug)]
pub struct HealthScreen {
    client: Arc<dyn Client>,
    load: Load,
}

impl HealthScreen {
    fn new(client: Arc<dyn Client>, cx: &mut Context<'_, Self>) -> Self {
        let mut screen = Self {
            client,
            load: Load::Loading,
        };
        screen.refresh(cx);
        screen
    }

    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        self.load = Load::Loading;
        cx.notify();
        let client = Arc::clone(&self.client);
        cx.spawn(async move |this, cx| {
            let result = client.health().await;
            let updated = this.update(cx, |this, cx| {
                this.load = match result {
                    Ok(health) => Load::Loaded(health),
                    Err(error) => Load::Failed(error),
                };
                cx.notify();
            });
            if updated.is_err() {
                tracing::debug!("the health screen closed before its answer arrived");
            }
        })
        .detach();
    }
}

/// The words that say how a status stands.
const fn status_word(status: Status) -> &'static str {
    match status {
        Status::Up => "up",
        Status::Degraded => "degraded",
        Status::Down => "down",
    }
}

/// `down` is the only status painted apart, in `danger-text` beside its word; a pass is `ink`.
fn status_colour(palette: &Palette, status: Status) -> gpui_kit::Rgba {
    match status {
        Status::Down => palette.danger_text.rgba(),
        Status::Up | Status::Degraded => palette.ink.rgba(),
    }
}

/// One line about the daemon as a whole: its status, and how many services are not up.
fn summary(health: &Health) -> String {
    let not_up = health
        .services
        .iter()
        .filter(|service| service.status != Status::Up)
        .count();
    match not_up {
        0 => status_word(health.status).to_owned(),
        n => format!(
            "{} · {n} of {} services not up",
            status_word(health.status),
            health.services.len()
        ),
    }
}

/// The services with the worst first; the daemon's registration order among equals.
fn worst_first(health: &Health) -> Vec<&ServiceHealth> {
    let mut services: Vec<_> = health.services.iter().collect();
    services.sort_by_key(|service| std::cmp::Reverse(service.status));
    services
}

impl Render for HealthScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = Theme::palette(cx);

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(div().font_weight(FontWeight::SEMIBOLD).child("health"))
            .child(
                div()
                    .id("refresh")
                    .px_3()
                    .py_1()
                    .border_1()
                    .border_color(palette.line_strong.rgba())
                    .rounded(px(2.0))
                    .cursor_pointer()
                    .hover(|style| style.bg(palette.surface_raised.rgba()))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)))
                    .child("refresh"),
            );

        let body = match &self.load {
            Load::Loading => div()
                .text_color(palette.ink_muted.rgba())
                .child("reading the daemon"),
            Load::Failed(error) => div()
                .text_color(palette.danger_text.rgba())
                .child(format!("could not read the daemon's health: {error}")),
            Load::Loaded(health) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .text_color(status_colour(&palette, health.status))
                        .child(summary(health)),
                )
                .child(
                    div().flex().flex_col().children(
                        worst_first(health)
                            .into_iter()
                            .map(|service| service_row(&palette, service)),
                    ),
                ),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(header)
            .child(body)
    }
}

fn service_row(palette: &Palette, service: &ServiceHealth) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap_4()
        .py_2()
        .border_b_1()
        .border_color(palette.line.rgba())
        .child(div().w(px(120.0)).child(service.name.clone()))
        .child(
            div()
                .w(px(80.0))
                .text_color(status_colour(palette, service.status))
                .child(status_word(service.status)),
        )
        .child(
            div()
                .text_color(palette.ink_muted.rgba())
                .child(service.reason.clone().unwrap_or_default()),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(name: &str, status: Status, reason: Option<&str>) -> ServiceHealth {
        ServiceHealth {
            name: name.to_owned(),
            status,
            reason: reason.map(str::to_owned),
        }
    }

    #[test]
    fn the_worst_services_come_first_and_equals_keep_their_order() {
        let health = Health::of(vec![
            service("chat", Status::Up, None),
            service("http", Status::Down, Some("stopped")),
            service("approvals", Status::Up, None),
            service("guardrails", Status::Degraded, Some("not synced")),
        ]);

        let names: Vec<_> = worst_first(&health)
            .into_iter()
            .map(|service| service.name.as_str())
            .collect();
        assert_eq!(names, ["http", "guardrails", "chat", "approvals"]);
    }

    #[test]
    fn the_summary_counts_the_services_that_are_not_up() {
        let all_up = Health::of(vec![service("chat", Status::Up, None)]);
        assert_eq!(summary(&all_up), "up");

        let degraded = Health::of(vec![
            service("chat", Status::Up, None),
            service("guardrails", Status::Degraded, Some("not synced")),
        ]);
        assert_eq!(summary(&degraded), "degraded · 1 of 2 services not up");
    }
}
