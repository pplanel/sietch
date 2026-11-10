//! The daemon's health: each service, its status and why it is not up.

use std::sync::Arc;

use gpui_kit::{
    AppContext, ClickEvent, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, Styled, Window, div, prelude::FluentBuilder, px,
};

use crate::{
    client::{Client, ClientError, Health, ServiceHealth, Status},
    screen::{ScreenEntry, ScreenId},
    theme::{
        Palette, Theme,
        scale::{Type, Typeset, space},
    },
    ui::{self, Button, MarkShape},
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
    /// Whether an answer is awaited. The last one stays on screen meanwhile.
    refreshing: bool,
}

impl HealthScreen {
    fn new(client: Arc<dyn Client>, cx: &mut Context<'_, Self>) -> Self {
        let mut screen = Self {
            client,
            load: Load::Loading,
            refreshing: false,
        };
        screen.refresh(cx);
        screen
    }

    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        cx.notify();
        let client = Arc::clone(&self.client);
        cx.spawn(async move |this, cx| {
            let result = client.health().await;
            let updated = this.update(cx, |this, cx| {
                this.refreshing = false;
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

/// A solid mark for a service that is serving, a hollow one for the one that is partly not, and a
/// solid `danger-text` one for the one that is not. The word beside it says the same.
const fn status_shape(status: Status) -> MarkShape {
    match status {
        Status::Up | Status::Down => MarkShape::Solid,
        Status::Degraded => MarkShape::Hollow,
    }
}

/// One line about the daemon as a whole: how many services are not up.
fn detail(health: &Health) -> String {
    let total = health.services.len();
    let not_up = health
        .services
        .iter()
        .filter(|service| service.status != Status::Up)
        .count();
    match (total, not_up) {
        (0, _) => "the daemon reported no services".to_owned(),
        (1, 0) => "the one service is up".to_owned(),
        (_, 0) => format!("all {total} services up"),
        (_, n) => format!("{n} of {total} services not up"),
    }
}

/// The services with the worst first; the daemon's registration order among equals.
fn worst_first(health: &Health) -> Vec<&ServiceHealth> {
    let mut services: Vec<_> = health.services.iter().collect();
    services.sort_by_key(|service| std::cmp::Reverse(service.status));
    services
}

const NAME_COLUMN: f32 = 168.0;
const STATUS_COLUMN: f32 = 128.0;

impl Render for HealthScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = Theme::palette(cx);

        let refresh = Button::new(
            "refresh",
            if self.refreshing {
                "refreshing"
            } else {
                "refresh"
            },
        )
        .disabled(self.refreshing)
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)));

        let body = match &self.load {
            Load::Loading => loading(&palette),
            Load::Failed(error) => failed(&palette, error, self.refreshing, cx),
            Load::Loaded(health) => loaded(&palette, health),
        };

        ui::page(&palette, "health", refresh, body)
    }
}

/// The block above the table: what the daemon is as a whole, large, and one line under it.
fn overview(
    palette: &Palette,
    status: MarkShape,
    colour: gpui_kit::Rgba,
    word: &str,
    detail: String,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(space::S2)
        .child(ui::section_header(palette, "daemon"))
        .child(ui::status_mark(status, colour, word, Type::HeadingLg))
        .child(
            div()
                .typed(Type::Body)
                .text_color(palette.ink_muted.rgba())
                .child(detail),
        )
}

fn loaded(palette: &Palette, health: &Health) -> gpui_kit::Div {
    let rows = worst_first(health);
    let count = rows.len();
    div()
        .flex()
        .flex_col()
        .gap(space::S6)
        .child(overview(
            palette,
            status_shape(health.status),
            status_colour(palette, health.status),
            status_word(health.status),
            detail(health),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(space::S3)
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_baseline()
                        .child(ui::section_header(palette, "services"))
                        .child(
                            div()
                                .typed(Type::Code)
                                .text_color(palette.ink_faint.rgba())
                                .child(count.to_string()),
                        ),
                )
                .child(table(palette, rows)),
        )
}

/// The frame of the services: a hairline box on `surface`, a header row, then a row per service.
fn table_frame(palette: &Palette) -> gpui_kit::Div {
    let heading = |text: &str| ui::section_header(palette, text);
    div()
        .w_full()
        .flex()
        .flex_col()
        .bg(palette.surface.rgba())
        .border_1()
        .border_color(palette.line.rgba())
        .child(
            div()
                .px(space::S4)
                .py(space::S2)
                .flex()
                .gap(space::S4)
                .child(
                    div()
                        .w(px(NAME_COLUMN))
                        .flex_none()
                        .child(heading("service")),
                )
                .child(
                    div()
                        .w(px(STATUS_COLUMN))
                        .flex_none()
                        .child(heading("status")),
                )
                .child(div().flex_1().min_w_0().child(heading("reason"))),
        )
}

fn table(palette: &Palette, services: Vec<&ServiceHealth>) -> gpui_kit::Div {
    let frame = table_frame(palette);
    if services.is_empty() {
        return frame.child(ui::hairline(palette)).child(
            div()
                .px(space::S4)
                .py(space::S5)
                .text_color(palette.ink_muted.rgba())
                .child("no services to show"),
        );
    }
    services.into_iter().fold(frame, |frame, service| {
        frame
            .child(ui::hairline(palette))
            .child(service_row(palette, service))
    })
}

fn service_row(palette: &Palette, service: &ServiceHealth) -> impl IntoElement {
    let reason = service.reason.clone().filter(|reason| !reason.is_empty());
    div()
        .px(space::S4)
        .py(space::S3)
        .flex()
        .items_start()
        .gap(space::S4)
        .hover(|row| row.bg(palette.surface_raised.rgba()))
        .child(
            div()
                .w(px(NAME_COLUMN))
                .flex_none()
                .typed(Type::Code)
                .child(service.name.clone()),
        )
        .child(
            div().w(px(STATUS_COLUMN)).flex_none().child(
                ui::status_mark(
                    status_shape(service.status),
                    status_colour(palette, service.status),
                    status_word(service.status),
                    Type::BodySm,
                )
                .font_weight(FontWeight::MEDIUM),
            ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .typed(Type::BodySm)
                .when_some(reason.clone(), |cell, reason| {
                    cell.text_color(palette.ink_muted.rgba()).child(reason)
                })
                .when(reason.is_none(), |cell| {
                    cell.text_color(palette.ink_faint.rgba()).child("\u{2014}")
                }),
        )
}

/// The first read: the same shape as the answer, in outline, so nothing jumps when it arrives.
fn loading(palette: &Palette) -> gpui_kit::Div {
    let bar = |width: f32| {
        div()
            .h(px(12.0))
            .w(px(width))
            .max_w_full()
            .bg(palette.surface_raised.rgba())
    };
    let row = |name: f32, reason: f32| {
        div()
            .px(space::S4)
            .py(space::S3)
            .flex()
            .gap(space::S4)
            .child(div().w(px(NAME_COLUMN)).flex_none().child(bar(name)))
            .child(div().w(px(STATUS_COLUMN)).flex_none().child(bar(56.0)))
            .child(div().flex_1().min_w_0().child(bar(reason)))
    };
    let rows = [(96.0, 280.0), (72.0, 180.0), (112.0, 240.0), (88.0, 140.0)];
    div()
        .flex()
        .flex_col()
        .gap(space::S6)
        .child(overview(
            palette,
            MarkShape::Hollow,
            palette.cold_text.rgba(),
            "reading",
            "asking the daemon for its services".to_owned(),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(space::S3)
                .child(ui::section_header(palette, "services"))
                .child(
                    rows.into_iter()
                        .fold(table_frame(palette), |frame, (name, reason)| {
                            frame.child(ui::hairline(palette)).child(row(name, reason))
                        }),
                ),
        )
}

/// The read failed: what failed in the word, the daemon's error as it was said, and a retry.
fn failed(
    palette: &Palette,
    error: &ClientError,
    refreshing: bool,
    cx: &Context<'_, HealthScreen>,
) -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .gap(space::S4)
        .p(space::S5)
        .bg(palette.surface.rgba())
        .border_1()
        .border_color(palette.line_strong.rgba())
        .child(ui::status_mark(
            MarkShape::Solid,
            palette.danger_text.rgba(),
            "failed",
            Type::HeadingMd,
        ))
        .child(
            div()
                .typed(Type::Body)
                .text_color(palette.ink_muted.rgba())
                .child("the daemon's health could not be read"),
        )
        .child(
            div()
                .px(space::S4)
                .py(space::S3)
                .bg(palette.terminal_ground.rgba())
                .text_color(palette.terminal_danger.rgba())
                .typed(Type::Code)
                .child(error.to_string()),
        )
        .child(
            div().flex().child(
                Button::new("retry", if refreshing { "retrying" } else { "retry" })
                    .disabled(refreshing)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx))),
            ),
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
    fn the_detail_counts_the_services_that_are_not_up() {
        let all_up = Health::of(vec![service("chat", Status::Up, None)]);
        assert_eq!(detail(&all_up), "the one service is up");
        assert_eq!(
            detail(&Health::of(Vec::new())),
            "the daemon reported no services"
        );

        let degraded = Health::of(vec![
            service("chat", Status::Up, None),
            service("guardrails", Status::Degraded, Some("not synced")),
        ]);
        assert_eq!(detail(&degraded), "1 of 2 services not up");
    }
}
