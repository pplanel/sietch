//! The Chat: talk to an agent, see what it says and does, and answer its approvals.
//!
//! One screen over the pure model in [`crate::chat`]: a [`Transcript`] per session, grouped into
//! rows, drawn by the kit's message scroller. The screen holds no layout of its own; every part
//! is a kit component.

mod model;

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use futures::StreamExt as _;
use gpui_kit::{
    AnyElement, AppContext, ClickEvent, Context, ElementId, Entity, IntoElement, ParentElement,
    Render, Styled, Subscription, Window,
    component::{
        ActiveTheme as _, Disableable as _, IconName, Sizable as _,
        alert::Alert,
        bubble::{Bubble, BubbleVariant},
        button::{Button, ButtonVariants as _},
        collapsible::Collapsible,
        group_box::{GroupBox, GroupBoxVariants as _},
        h_flex,
        input::{InputEvent, Textarea, TextareaState},
        message::{Message, MessageAlignment, MessageContent},
        message_scroller::{MessageScroller, MessageScrollerState},
        spinner::Spinner,
        tab::{Tab, TabBar},
        tag::Tag,
        text::TextView,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
};
use sietch_common::{AgentId, SessionId};

use crate::{
    chat::{
        Activity, ActivityState, Row, Step, ToolEntry, ToolKind, ToolState, Transcript, headline,
        rows,
    },
    client::{Answer, ApprovalId, Client, ClientError, OpenSession, TurnEvent},
    screen::{ScreenEntry, ScreenId},
    theme,
};

/// The registry entry of this screen.
#[must_use]
pub const fn entry() -> ScreenEntry {
    ScreenEntry {
        id: ScreenId("chat"),
        title: "chat",
        build: |services, window, cx| {
            let client = Arc::clone(&services.client);
            cx.new(|cx| ChatScreen::new(client, window, cx)).into()
        },
    }
}

/// What a session opened from here is for. A real objective and project picker is a later ticket;
/// until then the Chat opens a plain session when the agent has none.
const OBJECTIVE: &str = "chat";
const PROJECT: &str = "/work";

/// Where the screen is in getting a session for the chosen agent.
#[derive(Debug)]
enum Load {
    Opening,
    Ready,
    Failed(ClientError),
}

/// A part of a row Pedro opened or closed, against what it starts as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Toggle {
    /// The steps of the activity at this row.
    Activity(usize),
    /// A thought, or the output of a tool: this step of the activity at this row.
    Step(usize, usize),
}

/// One session's conversation, and which of its parts Pedro flipped.
#[derive(Debug, Default)]
struct Conversation {
    transcript: Transcript,
    /// The parts that are not as they start: an open one that starts closed, or the reverse.
    toggled: HashSet<Toggle>,
}

impl Conversation {
    fn is_open(&self, part: Toggle, starts_open: bool) -> bool {
        self.toggled.contains(&part) != starts_open
    }
}

/// The screen: the agent's tabs, the transcript, and the composer.
pub struct ChatScreen {
    client: Arc<dyn Client>,
    agent: AgentId,
    load: Load,
    /// The session the transcript on screen belongs to; set once `load` is ready.
    session: Option<SessionId>,
    /// The session each agent was opened in, so switching back finds its transcript.
    sessions: HashMap<AgentId, SessionId>,
    conversations: HashMap<SessionId, Conversation>,
    scroller: Entity<MessageScrollerState>,
    composer: Entity<TextareaState>,
    /// Approvals whose answer is on its way: their buttons wait.
    answering: HashSet<ApprovalId>,
    /// Why the daemon did not take an answer.
    answer_errors: HashMap<ApprovalId, String>,
    _composer_events: Subscription,
}

impl std::fmt::Debug for ChatScreen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatScreen")
            .field("agent", &self.agent)
            .field("session", &self.session)
            .finish_non_exhaustive()
    }
}

impl ChatScreen {
    fn new(client: Arc<dyn Client>, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        // Enter sends and Shift+Enter breaks the line: the textarea's `submit_on_enter`, which the
        // kit keeps out of its docs but tests for exactly this composer.
        let composer = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .placeholder("message")
                .submit_on_enter(true)
        });
        let composer_events = cx.subscribe_in(
            &composer,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { shift: false, .. } = event {
                    this.send(window, cx);
                }
            },
        );
        let mut screen = Self {
            client,
            agent: AgentId::ALL[0],
            load: Load::Opening,
            session: None,
            sessions: HashMap::new(),
            conversations: HashMap::new(),
            scroller,
            composer,
            answering: HashSet::new(),
            answer_errors: HashMap::new(),
            _composer_events: composer_events,
        };
        screen.choose(AgentId::ALL[0], window, cx);
        screen
    }

    fn conversation(&self) -> Option<&Conversation> {
        self.conversations.get(&self.session?)
    }

    fn turn_open(&self) -> bool {
        self.conversation()
            .is_some_and(|conversation| conversation.transcript.turn_open())
    }

    /// Talk to `agent`: in the session it already has here, else in its latest open one, else in
    /// a new one.
    fn choose(&mut self, agent: AgentId, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.agent = agent;
        if let Some(&session) = self.sessions.get(&agent) {
            self.activate(session, window, cx);
            return;
        }
        self.load = Load::Opening;
        self.session = None;
        cx.notify();
        let client = Arc::clone(&self.client);
        cx.spawn_in(window, async move |this, cx| {
            let result = match client.sessions().await {
                Ok(sessions) => match model::pick_session(&sessions, agent) {
                    Some(session) => Ok(session),
                    None => {
                        client
                            .open_session(OpenSession {
                                agent,
                                objective: OBJECTIVE.to_owned(),
                                project: PROJECT.into(),
                            })
                            .await
                    }
                },
                Err(error) => Err(error),
            };
            let updated = this.update_in(cx, |this, window, cx| {
                // Pedro moved on to another agent while this one was opening.
                if this.agent != agent {
                    return;
                }
                match result {
                    Ok(session) => {
                        this.sessions.insert(agent, session);
                        this.activate(session, window, cx);
                    }
                    Err(error) => {
                        this.load = Load::Failed(error);
                        cx.notify();
                    }
                }
            });
            if updated.is_err() {
                tracing::debug!("the chat closed before its session opened");
            }
        })
        .detach();
    }

    /// Show the transcript of `session`.
    fn activate(&mut self, session: SessionId, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.session = Some(session);
        self.load = Load::Ready;
        let count = self.row_count();
        self.scroller
            .update(cx, |scroller, cx| scroller.reset(count, cx));
        self.composer
            .update(cx, |composer, cx| composer.focus(window, cx));
        cx.notify();
    }

    fn row_count(&self) -> usize {
        self.conversation().map_or(0, |conversation| {
            rows(conversation.transcript.entries()).len()
        })
    }

    /// Tell the scroller what the transcript on screen grew into. The row that was last may have
    /// changed too, so it is measured again; a scroller that follows the tail stays at the end.
    fn sync_scroller(&self, cx: &mut Context<'_, Self>) {
        let count = self.row_count();
        self.scroller.update(cx, |scroller, cx| {
            let before = scroller.item_count();
            if count < before {
                scroller.reset(count, cx);
                return;
            }
            if before > 0 {
                scroller.remeasure_items(before - 1..before, cx);
            }
            if count > before {
                scroller.append(count - before, cx);
            }
        });
    }

    /// Send what is in the composer, and follow the turn it starts.
    fn send(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(session) = self.session else {
            return;
        };
        if self.turn_open() {
            return;
        }
        let Some(text) = model::message(&self.composer.read(cx).value()) else {
            return;
        };
        self.composer
            .update(cx, |composer, cx| composer.set_value("", window, cx));
        self.conversations
            .entry(session)
            .or_default()
            .transcript
            .say(text.clone());
        self.sync_scroller(cx);
        self.scroller
            .update(cx, MessageScrollerState::scroll_to_end);
        cx.notify();

        let mut stream = self.client.turn(session, text);
        cx.spawn_in(window, async move |this, cx| {
            while let Some(item) = stream.next().await {
                let event = item.unwrap_or_else(|error| TurnEvent::Error {
                    error: error.to_string(),
                });
                let updated =
                    this.update_in(cx, |this, window, cx| this.take(session, event, window, cx));
                if updated.is_err() {
                    tracing::debug!("the chat closed during a turn");
                    return;
                }
            }
            // A stream that ends without `done` or `error` must not leave the composer locked.
            let closed = this.update_in(cx, |this, window, cx| {
                let open = this
                    .conversations
                    .get(&session)
                    .is_some_and(|conversation| conversation.transcript.turn_open());
                if open {
                    let error = TurnEvent::Error {
                        error: "the daemon ended the stream before the turn ended".to_owned(),
                    };
                    this.take(session, error, window, cx);
                }
            });
            if closed.is_err() {
                tracing::debug!("the chat closed at the end of a turn");
            }
        })
        .detach();
    }

    /// Take one event of a turn into the transcript of `session`.
    fn take(
        &mut self,
        session: SessionId,
        event: TurnEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let conversation = self.conversations.entry(session).or_default();
        if let Err(error) = conversation.transcript.apply(event) {
            tracing::warn!(%error, "an event of a turn named a tool call that never started");
        }
        let turn_open = conversation.transcript.turn_open();
        if self.session == Some(session) {
            self.sync_scroller(cx);
            if !turn_open {
                self.composer
                    .update(cx, |composer, cx| composer.focus(window, cx));
            }
        }
        cx.notify();
    }

    /// Open or close a part of the row at `row`.
    fn toggle(&mut self, part: Toggle, row: usize, cx: &mut Context<'_, Self>) {
        let Some(session) = self.session else {
            return;
        };
        let toggled = &mut self.conversations.entry(session).or_default().toggled;
        if !toggled.remove(&part) {
            toggled.insert(part);
        }
        self.scroller.update(cx, |scroller, cx| {
            scroller.remeasure_items(row..row + 1, cx)
        });
        cx.notify();
    }

    /// Answer an approval. The turn that waits on it goes on through its own stream.
    fn answer(&mut self, approval: ApprovalId, answer: Answer, cx: &mut Context<'_, Self>) {
        if !self.answering.insert(approval) {
            return;
        }
        self.answer_errors.remove(&approval);
        cx.notify();
        let client = Arc::clone(&self.client);
        cx.spawn(async move |this, cx| {
            let result = client.answer(approval, answer).await;
            let updated = this.update(cx, |this, cx| {
                this.answering.remove(&approval);
                if let Err(error) = result {
                    this.answer_errors
                        .insert(approval, model::approval_error_text(&error));
                    // The error takes room under the card it belongs to.
                    let count = this.row_count();
                    this.scroller.update(cx, |scroller, cx| {
                        scroller.remeasure_items(count.saturating_sub(1)..count, cx);
                    });
                }
                cx.notify();
            });
            if updated.is_err() {
                tracing::debug!("the chat closed before an approval was answered");
            }
        })
        .detach();
    }

    /// The row at `ix` of the transcript on screen.
    fn row(&self, ix: usize, cx: &Context<'_, Self>) -> AnyElement {
        let Some(conversation) = self.conversation() else {
            return div().into_any_element();
        };
        let rows = rows(conversation.transcript.entries());
        match rows.get(ix) {
            None => div().into_any_element(),
            Some(Row::User(text)) => Message::new()
                .alignment(MessageAlignment::End)
                .content(
                    MessageContent::new().bubble(
                        Bubble::new()
                            .with_variant(BubbleVariant::Secondary)
                            .child((*text).to_owned()),
                    ),
                )
                .into_any_element(),
            Some(Row::Answer(text)) => Message::new()
                .content(MessageContent::new().child(
                    TextView::markdown(id("answer", ix, 0), (*text).to_owned()).selectable(true),
                ))
                .into_any_element(),
            Some(Row::Failure(text)) => Message::new()
                .content(
                    MessageContent::new().bubble(
                        Bubble::new()
                            .with_variant(BubbleVariant::Destructive)
                            .child(format!("failed: {text}")),
                    ),
                )
                .into_any_element(),
            Some(Row::Activity(activity)) => self.activity(ix, activity, conversation, cx),
        }
    }

    /// An activity: its summary and state, and the steps under it.
    fn activity(
        &self,
        ix: usize,
        activity: &Activity<'_>,
        conversation: &Conversation,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let state = activity.state();
        let open = conversation.is_open(
            Toggle::Activity(ix),
            !matches!(state, ActivityState::Done { .. }),
        );
        let duration = activity.duration_ms();
        let muted = cx.theme().muted_foreground;

        let header = h_flex()
            .gap_2()
            .items_center()
            .child(
                Button::new(id("activity", ix, 0))
                    .ghost()
                    .small()
                    .icon(chevron(open))
                    .label(activity.summary())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle(Toggle::Activity(ix), ix, cx);
                    })),
            )
            .child(div().text_color(muted).child(activity.step_count()))
            .when(duration > 0, |header| {
                header.child(
                    div()
                        .text_color(muted)
                        .child(model::duration_text(duration)),
                )
            })
            .child(activity_state(state, muted));

        let steps = activity
            .steps()
            .iter()
            .enumerate()
            .map(|(step_ix, step)| match step {
                Step::Thought(text) => Self::thought(ix, step_ix, text, conversation, cx),
                Step::Tool(tool) => self.tool(ix, step_ix, tool, conversation, cx),
            });

        Message::new()
            .content(
                MessageContent::new().child(
                    Collapsible::new()
                        .open(open)
                        .gap_2()
                        .child(header)
                        .content(v_flex().gap_2().pl_4().children(steps)),
                ),
            )
            .into_any_element()
    }

    /// The agent's summarized reasoning, closed until Pedro opens it.
    fn thought(
        ix: usize,
        step: usize,
        text: &str,
        conversation: &Conversation,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let part = Toggle::Step(ix, step);
        let open = conversation.is_open(part, false);
        Collapsible::new()
            .open(open)
            .child(
                Button::new(id("thought", ix, step))
                    .ghost()
                    .small()
                    .icon(chevron(open))
                    .label("Thought")
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.toggle(part, ix, cx);
                    })),
            )
            .content(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(text.to_owned()),
            )
            .into_any_element()
    }

    /// A tool call: what it does, where it is, its output, and the approval it waits on.
    fn tool(
        &self,
        ix: usize,
        step: usize,
        tool: &ToolEntry,
        conversation: &Conversation,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let mono = cx.theme().mono_font_family.clone();
        let part = Toggle::Step(ix, step);

        let output = match &tool.state {
            ToolState::Ran { output, .. } | ToolState::Failed { output, .. } => Some(output),
            ToolState::Running | ToolState::Waiting(_) | ToolState::Refused { .. } => None,
        }
        .filter(|output| !output.trim().is_empty());
        let failed = matches!(tool.state, ToolState::Failed { .. });
        let open = conversation.is_open(part, failed);

        let title = h_flex()
            .gap_2()
            .items_center()
            .when(output.is_some(), |title| {
                title.child(
                    Button::new(id("output", ix, step))
                        .ghost()
                        .small()
                        .icon(chevron(open))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.toggle(part, ix, cx);
                        })),
                )
            })
            .child(
                div()
                    .text_color(muted)
                    .child(model::kind_word(ToolKind::of(&tool.call.name))),
            )
            .child(div().font_family(mono.clone()).child(headline(&tool.call)))
            .child(tool_state(&tool.state, muted));

        let reason = match &tool.state {
            ToolState::Failed { reason, .. } | ToolState::Refused { reason } => reason.as_ref(),
            _ => None,
        };

        let mut card = GroupBox::new()
            .id(id("tool", ix, step))
            .outline()
            .title(title)
            .children(reason.map(|reason| div().text_color(muted).child(reason.clone())));

        if let Some(output) = output {
            let (shown, left_out) = model::clip_output(output);
            let palette = theme::palette(cx);
            card = card.child(
                Collapsible::new().open(open).content(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .p_2()
                                .rounded(cx.theme().radius)
                                .bg(palette.terminal_ground.hsla())
                                .text_color(palette.terminal_ink.hsla())
                                .font_family(mono)
                                .text_sm()
                                .child(shown),
                        )
                        .when(left_out > 0, |block| {
                            block.child(
                                div()
                                    .text_color(palette.terminal_muted.hsla())
                                    .text_sm()
                                    .child(format!("{left_out} more lines not shown")),
                            )
                        }),
                ),
            );
        }

        if let ToolState::Waiting(approval) = tool.state {
            card = card.child(self.approval(ix, step, approval, cx));
        }
        card.into_any_element()
    }

    /// The three answers to an approval, and why the last one was not taken.
    fn approval(
        &self,
        ix: usize,
        step: usize,
        approval: ApprovalId,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let waiting = self.answering.contains(&approval);
        let answer = |name: &'static str, answer: fn() -> Answer, button: Button| {
            button
                .small()
                .disabled(waiting)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.answer(approval, answer(), cx);
                }))
                .tooltip(name)
        };
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .child(answer(
                        "Run it this once",
                        Answer::approve,
                        Button::new(id("approve", ix, step))
                            .primary()
                            .label("Approve"),
                    ))
                    .child(answer(
                        "Run it, and do not ask again for this",
                        Answer::approve_always,
                        Button::new(id("approve-always", ix, step))
                            .outline()
                            .label("Approve always"),
                    ))
                    .child(answer(
                        "Do not run it",
                        || Answer::refuse(None),
                        Button::new(id("refuse", ix, step))
                            .outline()
                            .danger()
                            .label("Refuse"),
                    )),
            )
            .children(
                self.answer_errors
                    .get(&approval)
                    .map(|text| Alert::error(id("approval-error", ix, step), text.clone())),
            )
            .into_any_element()
    }
}

/// An element id for part `part` of the row at `ix`.
fn id(kind: &'static str, ix: usize, part: usize) -> ElementId {
    ElementId::Name(format!("chat-{kind}-{ix}-{part}").into())
}

const fn chevron(open: bool) -> IconName {
    if open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    }
}

/// Where an activity is, in words: a failure is said, not only coloured.
fn activity_state(state: ActivityState, muted: gpui_kit::Hsla) -> AnyElement {
    match state {
        ActivityState::Waiting => Tag::secondary()
            .small()
            .child("waiting for approval")
            .into_any_element(),
        ActivityState::Running => running().into_any_element(),
        ActivityState::Done { failed, refused } => h_flex()
            .gap_2()
            .child(div().text_color(muted).child("done"))
            .when(failed > 0, |row| {
                row.child(Tag::danger().small().child(format!("{failed} failed")))
            })
            .when(refused > 0, |row| {
                row.child(Tag::secondary().small().child(format!("{refused} refused")))
            })
            .into_any_element(),
    }
}

/// Where a tool call is, in words.
fn tool_state(state: &ToolState, muted: gpui_kit::Hsla) -> AnyElement {
    match state {
        ToolState::Running => running().into_any_element(),
        ToolState::Waiting(_) => Tag::secondary()
            .small()
            .child("waiting for approval")
            .into_any_element(),
        ToolState::Ran { duration_ms, .. } => div()
            .text_color(muted)
            .child(format!("ran, {}", model::duration_text(*duration_ms)))
            .into_any_element(),
        ToolState::Failed { duration_ms, .. } => h_flex()
            .gap_2()
            .child(Tag::danger().small().child("failed"))
            .child(
                div()
                    .text_color(muted)
                    .child(model::duration_text(*duration_ms)),
            )
            .into_any_element(),
        ToolState::Refused { .. } => Tag::secondary().small().child("refused").into_any_element(),
    }
}

fn running() -> impl IntoElement {
    h_flex()
        .gap_1()
        .items_center()
        .child(Spinner::new().small())
        .child("running")
}

impl Render for ChatScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let danger = theme.danger;
        let turn_open = self.turn_open();

        let selected = AgentId::ALL
            .iter()
            .position(|agent| *agent == self.agent)
            .unwrap_or(0);
        let agents = TabBar::new("agents")
            .segmented()
            .selected_index(selected)
            .children(
                AgentId::ALL
                    .iter()
                    .map(|agent| Tab::new().label(agent.as_str())),
            )
            .on_click(cx.listener(|this, ix: &usize, window, cx| {
                if let Some(agent) = AgentId::ALL.get(*ix) {
                    this.choose(*agent, window, cx);
                }
            }));

        let body: AnyElement = match &self.load {
            Load::Opening => div()
                .text_color(muted)
                .child("opening a session")
                .into_any_element(),
            Load::Failed(error) => v_flex()
                .gap_2()
                .child(div().text_color(danger).child("failed"))
                .child(div().text_color(muted).child(error.to_string()))
                .child(
                    Button::new("retry")
                        .outline()
                        .label("retry")
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            let agent = this.agent;
                            this.sessions.remove(&agent);
                            this.choose(agent, window, cx);
                        })),
                )
                .into_any_element(),
            Load::Ready => {
                let this = cx.entity();
                MessageScroller::new("messages", self.scroller.clone(), move |ix, _, cx| {
                    this.update(cx, |screen, cx| screen.row(ix, cx))
                })
                .into_any_element()
            }
        };

        let ready = matches!(self.load, Load::Ready);
        v_flex()
            .size_full()
            .p_6()
            .gap_4()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(div().text_xl().child("chat"))
                    .child(agents),
            )
            .child(div().flex_1().min_h_0().child(body))
            .child(
                h_flex()
                    .gap_2()
                    .items_end()
                    .child(
                        div()
                            .flex_1()
                            .child(Textarea::new(&self.composer).disabled(turn_open || !ready)),
                    )
                    .child(
                        Button::new("send")
                            .primary()
                            .icon(IconName::ArrowUp)
                            .label("send")
                            .loading(turn_open)
                            .disabled(turn_open || !ready)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.send(window, cx);
                            })),
                    ),
            )
    }
}
