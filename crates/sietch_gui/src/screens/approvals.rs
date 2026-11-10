//! The Approvals: what the agents ask Pedro to decide, and the rules his answers left behind.
//!
//! One screen over the pure model in [`model`]. An approval is an action and the agent that asks
//! for it; Pedro approves or denies it (a denial may carry a comment), and either answer can be
//! remembered as a rule tied to that agent. Every part is a kit component.

mod model;

use std::{sync::Arc, time::Duration};

use gpui_kit::{
    AnyElement, App, AppContext, ClickEvent, Context, Entity, IntoElement, ParentElement, Render,
    Styled, Subscription, Task, Window,
    component::{
        ActiveTheme as _, Disableable as _, Sizable as _,
        alert::Alert,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        description_list::DescriptionList,
        h_flex,
        input::{Textarea, TextareaState},
        resizable::{h_resizable, resizable_panel},
        tab::{Tab, TabBar},
        table::{Column, DataTable, TableDelegate, TableEvent, TableState},
        tag::Tag,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};
pub use model::pending;
use model::{Filter, RuleLine};
use sietch_common::{Clock, Timestamp};

use crate::{
    client::{
        Answer, ApprovalId, ApprovalKind, ApprovalStatus, ApprovalView, Client, ClientError,
        GuardrailsView,
    },
    screen::{ScreenEntry, ScreenId},
    screens::chat::model::approval_error_text,
};

/// How often the screen asks the daemon again while it is open, until the daemon can push.
const POLL: Duration = Duration::from_secs(3);

/// The registry entry of this screen.
#[must_use]
pub const fn entry() -> ScreenEntry {
    ScreenEntry {
        id: ScreenId("approvals"),
        title: "approvals",
        build: |services, window, cx| {
            let client = Arc::clone(&services.client);
            let clock = Arc::clone(&services.clock);
            cx.new(|cx| ApprovalsScreen::new(client, clock, window, cx))
                .into()
        },
    }
}

/// What the daemon last said.
#[derive(Debug)]
struct Loaded {
    approvals: Vec<ApprovalView>,
    guardrails: GuardrailsView,
}

/// The two sections of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Section {
    Queue,
    Rules,
}

impl Section {
    const ALL: [Self; 2] = [Self::Queue, Self::Rules];

    const fn label(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Rules => "rules",
        }
    }
}

/// The rows of the queue: what the filter lists, with the age of each as of `now`.
#[derive(Debug)]
struct QueueTable {
    rows: Vec<ApprovalView>,
    now: Timestamp,
}

impl TableDelegate for QueueTable {
    fn columns_count(&self, _: &App) -> usize {
        6
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        match col_ix {
            0 => Column::new("asked", "asked"),
            1 => Column::new("agent", "agent"),
            2 => Column::new("kind", "kind"),
            3 => Column::new("what", "what"),
            4 => Column::new("session", "session"),
            _ => Column::new("status", "status"),
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<'_, TableState<Self>>,
    ) -> impl IntoElement {
        let mono = cx.theme().mono_font_family.clone();
        let Some(text) = self.cell_text(row_ix, col_ix) else {
            return div().into_any_element();
        };
        match col_ix {
            0 | 4 => div().font_family(mono).child(text).into_any_element(),
            3 => div()
                .font_family(mono)
                .overflow_hidden()
                .child(text)
                .into_any_element(),
            _ => div().child(text).into_any_element(),
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<gpui_kit::SharedString> {
        self.cell_text(row_ix, col_ix).map(Into::into)
    }
}

impl QueueTable {
    fn cell_text(&self, row_ix: usize, col_ix: usize) -> Option<String> {
        let view = self.rows.get(row_ix)?;
        let approval = &view.approval;
        Some(match col_ix {
            0 => model::age_text(self.now, approval.asked_at),
            1 => approval
                .agent
                .map_or_else(|| "\u{2014}".to_owned(), |agent| agent.as_str().to_owned()),
            2 => model::kind_word(approval.kind).to_owned(),
            3 => approval.what.clone(),
            4 => view
                .session
                .map_or_else(|| "\u{2014}".to_owned(), model::short_session),
            _ => model::status_word(&approval.status).to_owned(),
        })
    }
}

/// The rows of the rules table.
#[derive(Debug, Default)]
struct RulesTable {
    rows: Vec<RuleLine>,
}

impl TableDelegate for RulesTable {
    fn columns_count(&self, _: &App) -> usize {
        6
    }

    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        match col_ix {
            0 => Column::new("scope", "scope"),
            1 => Column::new("effect", "effect"),
            2 => Column::new("actions", "actions"),
            3 => Column::new("under", "under"),
            4 => Column::new("command", "command"),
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
        let mono = cx.theme().mono_font_family.clone();
        let Some(text) = self.cell_text(row_ix, col_ix) else {
            return div().into_any_element();
        };
        match col_ix {
            3 | 4 => div().font_family(mono).child(text).into_any_element(),
            _ => div().child(text).into_any_element(),
        }
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<gpui_kit::SharedString> {
        self.cell_text(row_ix, col_ix).map(Into::into)
    }
}

impl RulesTable {
    fn cell_text(&self, row_ix: usize, col_ix: usize) -> Option<String> {
        let line = self.rows.get(row_ix)?;
        Some(match col_ix {
            0 => line.scope.clone(),
            1 => line.effect.to_owned(),
            2 => line.actions.clone(),
            3 => line.under.clone(),
            4 => line.command.clone(),
            _ => line.reason.clone(),
        })
    }
}

/// The screen: reads the queue and the rules when it opens, on each refresh and every few seconds.
pub struct ApprovalsScreen {
    client: Arc<dyn Client>,
    clock: Arc<dyn Clock>,
    section: Section,
    filter: Filter,
    /// The last answer from the daemon; stays on screen while a newer one is awaited or failed.
    loaded: Option<Loaded>,
    /// Why the last read failed.
    failure: Option<ClientError>,
    refreshing: bool,
    queue: Entity<TableState<QueueTable>>,
    rules: Entity<TableState<RulesTable>>,
    /// The approval whose pane is open. Kept when the filter no longer lists it.
    selected: Option<ApprovalId>,
    /// The comment of a denial.
    comment: Entity<TextareaState>,
    /// Whether the answer is also remembered as a rule.
    remember: bool,
    /// Whether an answer is awaited.
    answering: bool,
    /// Why the daemon did not take the last answer, and to which approval.
    answer_error: Option<(ApprovalId, String)>,
    _selection: Subscription,
    _poll: Task<()>,
}

impl std::fmt::Debug for ApprovalsScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApprovalsScreen")
            .field("section", &self.section)
            .field("filter", &self.filter)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl ApprovalsScreen {
    fn new(
        client: Arc<dyn Client>,
        clock: Arc<dyn Clock>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let now = clock.now();
        let queue = cx.new(|cx| {
            TableState::new(
                QueueTable {
                    rows: Vec::new(),
                    now,
                },
                window,
                cx,
            )
        });
        let rules = cx.new(|cx| TableState::new(RulesTable::default(), window, cx));
        let comment = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 4)
                .placeholder("why (optional)")
        });
        let selection = cx.subscribe_in(
            &queue,
            window,
            |this, table, event: &TableEvent, window, cx| {
                if let TableEvent::SelectRow(ix) = event {
                    let id = table
                        .read(cx)
                        .delegate()
                        .rows
                        .get(*ix)
                        .map(|view| view.approval.id);
                    this.select(id, window, cx);
                }
            },
        );
        let poll = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if this.update(cx, Self::refresh).is_err() {
                    break;
                }
            }
        });
        let mut screen = Self {
            client,
            clock,
            section: Section::Queue,
            filter: Filter::default(),
            loaded: None,
            failure: None,
            refreshing: false,
            queue,
            rules,
            selected: None,
            comment,
            remember: false,
            answering: false,
            answer_error: None,
            _selection: selection,
            _poll: poll,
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
            let (approvals, guardrails) =
                futures::future::join(client.approvals(), client.guardrails()).await;
            let updated = this.update(cx, |this, cx| {
                this.refreshing = false;
                match (approvals, guardrails) {
                    (Ok(approvals), Ok(guardrails)) => {
                        this.failure = None;
                        this.loaded = Some(Loaded {
                            approvals,
                            guardrails,
                        });
                    }
                    (Err(error), _) | (_, Err(error)) => this.failure = Some(error),
                }
                this.apply(cx);
            });
            if updated.is_err() {
                tracing::debug!("the approvals screen closed before its answer arrived");
            }
        })
        .detach();
    }

    /// Put what was loaded into the tables, under the filter and as of now.
    fn apply(&self, cx: &mut Context<'_, Self>) {
        let now = self.clock.now();
        let (rows, lines) = self.loaded.as_ref().map_or_else(
            || (Vec::new(), Vec::new()),
            |loaded| {
                (
                    model::queue(&loaded.approvals, self.filter),
                    model::rule_lines(&loaded.guardrails),
                )
            },
        );
        let at = self
            .selected
            .and_then(|id| rows.iter().position(|view| view.approval.id == id));
        self.queue.update(cx, |table, cx| {
            let delegate = table.delegate_mut();
            delegate.rows = rows;
            delegate.now = now;
            match at {
                Some(ix) => table.set_selected_row(ix, cx),
                None => table.clear_selection(cx),
            }
            cx.notify();
        });
        self.rules.update(cx, |table, cx| {
            table.delegate_mut().rows = lines;
            cx.notify();
        });
        cx.notify();
    }

    fn select(&mut self, id: Option<ApprovalId>, window: &mut Window, cx: &mut Context<'_, Self>) {
        if id.is_none() || id == self.selected {
            return;
        }
        self.selected = id;
        self.remember = false;
        self.answer_error = None;
        self.comment
            .update(cx, |comment, cx| comment.set_value("", window, cx));
        cx.notify();
    }

    fn answer(&mut self, approval: ApprovalId, answer: Answer, cx: &mut Context<'_, Self>) {
        if self.answering {
            return;
        }
        self.answering = true;
        self.answer_error = None;
        cx.notify();
        let client = Arc::clone(&self.client);
        cx.spawn(async move |this, cx| {
            let result = client.answer(approval, answer).await;
            let updated = this.update(cx, |this, cx| {
                this.answering = false;
                if let Err(error) = result {
                    this.answer_error = Some((approval, approval_error_text(&error)));
                }
                // Whatever came of it, the queue has changed: read it again.
                this.refresh(cx);
                cx.notify();
            });
            if updated.is_err() {
                tracing::debug!("the approvals screen closed before an approval was answered");
            }
        })
        .detach();
    }

    fn approval(&self, id: ApprovalId) -> Option<&ApprovalView> {
        self.loaded
            .as_ref()?
            .approvals
            .iter()
            .find(|view| view.approval.id == id)
    }

    /// The filter control and the queue beside the pane of the approval selected.
    fn queue_section(&self, cx: &Context<'_, Self>) -> AnyElement {
        let selected = Filter::ALL
            .iter()
            .position(|filter| *filter == self.filter)
            .unwrap_or(0);
        let filters = TabBar::new("filter")
            .segmented()
            .selected_index(selected)
            .children(
                Filter::ALL
                    .iter()
                    .map(|filter| Tab::new().label(filter.label())),
            )
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                if let Some(filter) = Filter::ALL.get(*ix) {
                    this.filter = *filter;
                    this.apply(cx);
                }
            }));
        let empty = self.queue.read(cx).delegate().rows.is_empty();
        let muted = cx.theme().muted_foreground;
        let list = v_flex()
            .size_full()
            .gap_2()
            .child(h_flex().child(filters))
            .child(
                div()
                    .flex_1()
                    .child(DataTable::new(&self.queue).bordered(true)),
            )
            .when(empty, |list| {
                list.child(div().text_color(muted).child(match self.filter {
                    Filter::Pending => "nothing waits for you".to_owned(),
                    Filter::All => "no approval yet".to_owned(),
                    other => format!("no {} approval", other.label()),
                }))
            });
        let pane = self
            .selected
            .and_then(|id| self.approval(id))
            .map(|view| self.pane(view, cx));
        let split = h_resizable("approvals-split").child(resizable_panel().child(list));
        div()
            .flex_1()
            .child(match pane {
                Some(pane) => split.child(resizable_panel().child(pane)),
                None => split,
            })
            .into_any_element()
    }

    /// One approval: the action and the agent that asks for it, why, and how to answer it.
    fn pane(&self, view: &ApprovalView, cx: &Context<'_, Self>) -> AnyElement {
        let theme = cx.theme();
        let (muted, mono) = (theme.muted_foreground, theme.mono_font_family.clone());
        let approval = &view.approval;
        let agent = approval
            .agent
            .map_or("an unnamed agent", |agent| agent.as_str());
        let status = match &approval.status {
            ApprovalStatus::Pending => Tag::warning().small().child("pending"),
            other => Tag::secondary().small().child(model::status_word(other)),
        };
        let mut details = DescriptionList::new()
            .columns(1)
            .bordered(false)
            .item("why", approval.why.clone(), 1)
            .item(
                "asked",
                model::age_text(self.clock.now(), approval.asked_at),
                1,
            )
            .item("kind", model::kind_word(approval.kind), 1);
        if let ApprovalStatus::Refused { reason } = &approval.status {
            details = details.item("denied because", reason.clone(), 1);
        }
        if let Some(session) = view.session {
            details = details.item("session", session.to_string(), 1);
        }
        if let Some(call) = &view.call {
            details = details.item("call", call.clone(), 1);
        }
        v_flex()
            .size_full()
            .p_4()
            .gap_4()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_color(muted).child(format!("{agent} asks")))
                            .child(status),
                    )
                    .child(
                        div()
                            .text_xl()
                            .font_family(mono)
                            .child(approval.what.clone()),
                    ),
            )
            .child(details)
            .when(approval.status == ApprovalStatus::Pending, |pane| {
                pane.child(self.answer_controls(view, cx))
            })
            .into_any_element()
    }

    /// Approve or deny, with a comment, and the choice to remember the answer as a rule.
    fn answer_controls(&self, view: &ApprovalView, cx: &Context<'_, Self>) -> AnyElement {
        let approval = &view.approval;
        let id = approval.id;
        let muted = cx.theme().muted_foreground;
        let remember = self.remember;
        let busy = self.answering;
        // Only an action by a named agent can become a rule.
        let rememberable = approval.kind == ApprovalKind::Action && approval.agent.is_some();
        let agent = approval.agent.map_or("the agent", |agent| agent.as_str());
        let wording = |approve: bool| {
            model::persistent_wording(approval, approve)
                .unwrap_or_else(|| "a rule the daemon works out from the action".to_owned())
        };

        let approve = Button::new("approve")
            .primary()
            .disabled(busy)
            .label(if remember {
                "Approve always"
            } else {
                "Approve"
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let answer = if this.remember {
                    Answer::approve_always()
                } else {
                    Answer::approve()
                };
                this.answer(id, answer, cx);
            }));
        let deny = Button::new("deny")
            .outline()
            .danger()
            .disabled(busy)
            .label(if remember { "Deny always" } else { "Deny" })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                let typed = this.comment.read(cx).value();
                let reason = Some(typed.trim().to_owned()).filter(|text| !text.is_empty());
                let answer = if this.remember {
                    Answer::refuse_always(reason)
                } else {
                    Answer::refuse(reason)
                };
                this.answer(id, answer, cx);
            }));

        v_flex()
            .gap_2()
            .child(Textarea::new(&self.comment).disabled(busy))
            .when(rememberable, |controls| {
                controls
                    .child(
                        Checkbox::new("remember")
                            .label(format!("also add a rule for {agent}"))
                            .checked(remember)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                this.remember = *checked;
                                cx.notify();
                            })),
                    )
                    .when(remember, |controls| {
                        controls.child(
                            v_flex()
                                .gap_1()
                                .text_color(muted)
                                .child(format!("Approve adds: {}", wording(true)))
                                .child(format!("Deny adds: {}", wording(false))),
                        )
                    })
            })
            .child(h_flex().gap_2().child(approve).child(deny))
            .children(
                self.answer_error
                    .as_ref()
                    .filter(|(failed, _)| *failed == id)
                    .map(|(_, text)| Alert::error("answer-error", text.clone())),
            )
            .into_any_element()
    }
}

impl Render for ApprovalsScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);

        let refresh = Button::new("refresh")
            .outline()
            .label(if self.refreshing {
                "refreshing"
            } else {
                "refresh"
            })
            .loading(self.refreshing)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.refresh(cx)));
        let sections = TabBar::new("sections")
            .underline()
            .selected_index(
                Section::ALL
                    .iter()
                    .position(|section| *section == self.section)
                    .unwrap_or(0),
            )
            .children(
                Section::ALL
                    .iter()
                    .map(|section| Tab::new().label(section.label())),
            )
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                if let Some(section) = Section::ALL.get(*ix) {
                    this.section = *section;
                    cx.notify();
                }
            }));

        let body: AnyElement = match (&self.loaded, &self.failure) {
            (None, None) => div()
                .text_color(muted)
                .child("reading the daemon")
                .into_any_element(),
            (None, Some(error)) => v_flex()
                .gap_1()
                .child(div().text_color(danger).child("failed"))
                .child(div().text_color(muted).child(error.to_string()))
                .into_any_element(),
            (Some(_), failure) => v_flex()
                .flex_1()
                .gap_2()
                .children(failure.as_ref().map(|error| {
                    Alert::error("refresh-error", format!("failed: {error}"))
                }))
                .child(match self.section {
                    Section::Queue => self.queue_section(cx),
                    Section::Rules => v_flex()
                        .flex_1()
                        .gap_2()
                        .child(div().text_color(muted).child(
                            "the rules in force: the base, each project's, and the ones an answer remembered",
                        ))
                        .child(
                            div()
                                .flex_1()
                                .child(DataTable::new(&self.rules).bordered(true)),
                        )
                        .into_any_element(),
                })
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
                    .child(div().text_xl().child("approvals"))
                    .child(refresh),
            )
            .child(sections)
            .child(body)
    }
}
