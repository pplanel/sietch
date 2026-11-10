//! The daemon's health: its overall status, and each service's status and why it is not up.

use std::sync::Arc;

use gpui_kit::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Window,
    component::{
        ActiveTheme as _,
        button::Button,
        h_flex,
        table::{Column, DataTable, TableDelegate, TableState},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};

use crate::{
    client::{Client, ClientError, Health, ServiceHealth, Status},
    screen::{ScreenEntry, ScreenId},
};

/// The registry entry of this screen.
#[must_use]
pub const fn entry() -> ScreenEntry {
    ScreenEntry {
        id: ScreenId("health"),
        title: "health",
        build: |services, window, cx| {
            let client = Arc::clone(&services.client);
            cx.new(|cx| HealthScreen::new(client, window, cx)).into()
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

/// The rows of the services table: the worst first.
#[derive(Debug, Default)]
struct ServicesTable {
    rows: Vec<ServiceHealth>,
}

impl TableDelegate for ServicesTable {
    fn columns_count(&self, _: &App) -> usize {
        3
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        match col_ix {
            0 => Column::new("service", "service"),
            1 => Column::new("status", "status"),
            _ => Column::new("reason", "reason"),
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<'_, TableState<Self>>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let Some(service) = self.rows.get(row_ix) else {
            return div().into_any_element();
        };
        match col_ix {
            0 => div()
                .font_family(theme.mono_font_family.clone())
                .child(service.name.clone())
                .into_any_element(),
            1 => div()
                .when(service.status == Status::Down, |cell| {
                    cell.text_color(theme.danger)
                })
                .child(status_word(service.status))
                .into_any_element(),
            _ => div()
                .text_color(theme.muted_foreground)
                .child(
                    service
                        .reason
                        .clone()
                        .unwrap_or_else(|| "\u{2014}".to_owned()),
                )
                .into_any_element(),
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<gpui_kit::SharedString> {
        let service = self.rows.get(row_ix)?;
        Some(match col_ix {
            0 => service.name.clone().into(),
            1 => status_word(service.status).into(),
            _ => service.reason.clone().unwrap_or_default().into(),
        })
    }
}

/// The screen: reads `Client::health` when it opens and on each refresh.
#[derive(Debug)]
pub struct HealthScreen {
    client: Arc<dyn Client>,
    load: Load,
    /// Whether an answer is awaited. The last one stays on screen meanwhile.
    refreshing: bool,
    table: Entity<TableState<ServicesTable>>,
}

impl HealthScreen {
    fn new(client: Arc<dyn Client>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let table = cx.new(|cx| TableState::new(ServicesTable::default(), window, cx));
        let mut screen = Self {
            client,
            load: Load::Loading,
            refreshing: false,
            table,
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
                    Ok(health) => {
                        let rows = worst_first(&health).into_iter().cloned().collect();
                        this.table.update(cx, |table, cx| {
                            table.delegate_mut().rows = rows;
                            cx.notify();
                        });
                        Load::Loaded(health)
                    }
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

impl Render for HealthScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let danger = theme.danger;

        let refresh = Button::new("refresh")
            .outline()
            .label(if self.refreshing {
                "refreshing"
            } else {
                "refresh"
            })
            .loading(self.refreshing)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)));

        let body: AnyElement = match &self.load {
            Load::Loading => div()
                .text_color(muted)
                .child("reading the daemon")
                .into_any_element(),
            Load::Failed(error) => v_flex()
                .gap_1()
                .child(div().text_color(danger).child("failed"))
                .child(div().text_color(muted).child(error.to_string()))
                .into_any_element(),
            Load::Loaded(health) => v_flex()
                .flex_1()
                .gap_4()
                .child(
                    v_flex()
                        .gap_1()
                        .child(div().text_xl().child(status_word(health.status)))
                        .child(div().text_color(muted).child(detail(health))),
                )
                .child(
                    div()
                        .flex_1()
                        .child(DataTable::new(&self.table).bordered(true)),
                )
                .into_any_element(),
        };

        v_flex()
            .size_full()
            .p_6()
            .gap_4()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(div().text_xl().child("health"))
                    .child(refresh),
            )
            .child(body)
    }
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
