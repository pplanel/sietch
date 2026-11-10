//! The Chat: talk to an agent, see what it says and does, and answer its approvals.
//!
//! One screen over the pure model in [`crate::chat`]: a [`Transcript`] per session, grouped into
//! rows, drawn by the kit's message scroller. The screen holds no layout of its own; every part
//! is a kit component.

pub(crate) mod model;

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use futures::StreamExt as _;
use gpui_kit::{
    AnyElement, AppContext, ClickEvent, Context, ElementId, Entity, Hsla, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement, Render, StatefulInteractiveElement as _, Styled,
    Subscription, Window,
    component::{
        ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
        alert::Alert,
        bubble::{Bubble, BubbleVariant},
        button::{Button, ButtonVariants as _},
        clipboard::Clipboard,
        collapsible::Collapsible,
        h_flex,
        input::{InputEvent, Textarea, TextareaState},
        list::ListItem,
        message::{Message, MessageAlignment, MessageContent, MessageFooter},
        message_scroller::{MessageScroller, MessageScrollerState},
        progress::Progress,
        resizable::{h_resizable, resizable_panel},
        spinner::Spinner,
        status_bar::StatusBar,
        tab::{Tab, TabBar},
        tag::Tag,
        text::TextView,
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    relative,
};
use model::Panel;
use sietch_common::{AgentId, Clock, SessionId, Timestamp};

use crate::{
    chat::{
        Activity, ActivityState, Row, Said, Step, ToolEntry, ToolKind, ToolState, Transcript,
        cost_text, headline, input_text, rows,
    },
    client::{
        Answer, ApprovalId, Client, ClientError, OpenSession, Replay, SessionView, TurnEvent,
    },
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
            let clock = Arc::clone(&services.clock);
            cx.new(|cx| ChatScreen::new(client, clock, window, cx))
                .into()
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

/// One session's conversation, which activity its side panel shows, and which steps Pedro
/// flipped open or closed.
#[derive(Debug, Default)]
struct Conversation {
    transcript: Transcript,
    panel: Panel,
    /// The steps (activity row, step) that are not as they start: an open one that starts closed,
    /// or the reverse.
    flipped: HashSet<(usize, usize)>,
}

impl Conversation {
    /// Take the history of the session in, as it happened. A result for a call that never started
    /// is logged and skipped, as in a live turn.
    fn replay(&mut self, history: Vec<Replay>) {
        for item in history {
            if let Err(error) = self.transcript.replay(item) {
                tracing::warn!(%error, "a replayed event named a tool call that never started");
            }
        }
    }

    fn is_expanded(&self, row: usize, step: usize, starts_open: bool) -> bool {
        self.flipped.contains(&(row, step)) != starts_open
    }
}

/// The screen: the agent's tabs, the transcript with its side panel, and the composer.
pub struct ChatScreen {
    client: Arc<dyn Client>,
    clock: Arc<dyn Clock>,
    agent: AgentId,
    load: Load,
    /// The session the transcript on screen belongs to; set once `load` is ready.
    session: Option<SessionId>,
    /// The session each agent was opened in, so switching back finds its transcript.
    sessions: HashMap<AgentId, SessionId>,
    /// How many tokens each session's context window holds, when the daemon said.
    context_windows: HashMap<SessionId, u64>,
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
    fn new(
        client: Arc<dyn Client>,
        clock: Arc<dyn Clock>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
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
            clock,
            agent: AgentId::ALL[0],
            load: Load::Opening,
            session: None,
            sessions: HashMap::new(),
            context_windows: HashMap::new(),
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
            let result = Self::open(client.as_ref(), agent).await;
            let updated = this.update_in(cx, |this, window, cx| {
                // Pedro moved on to another agent while this one was opening.
                if this.agent != agent {
                    return;
                }
                match result {
                    Ok((session, context_window, history)) => {
                        this.sessions.insert(agent, session);
                        this.conversations
                            .entry(session)
                            .or_default()
                            .replay(history);
                        if let Some(tokens) = context_window {
                            this.context_windows.insert(session, tokens);
                        }
                        this.activate(session, window, cx);
                        this.scroller
                            .update(cx, MessageScrollerState::scroll_to_end);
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

    /// The session `agent` talks in, and how big its context window is when the daemon says.
    async fn open(
        client: &dyn Client,
        agent: AgentId,
    ) -> Result<(SessionId, Option<u64>, Vec<Replay>), ClientError> {
        let sessions = client.sessions().await?;
        if let Some(session) = model::pick_session(&sessions, agent) {
            let history = client.replay(session).await?;
            return Ok((session, model::context_window(&sessions, session), history));
        }
        let session = client
            .open_session(OpenSession {
                agent,
                objective: OBJECTIVE.to_owned(),
                project: PROJECT.into(),
            })
            .await?;
        // The list that found no session predates the one just opened.
        let sessions: Vec<SessionView> = client.sessions().await?;
        let history = client.replay(session).await?;
        Ok((session, model::context_window(&sessions, session), history))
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

    fn now(&self) -> Timestamp {
        self.clock.now()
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
        let at = Some(self.now());
        self.conversations
            .entry(session)
            .or_default()
            .transcript
            .say_at(text.clone(), at);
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
        let at = Some(self.now());
        let conversation = self.conversations.entry(session).or_default();
        if let Err(error) = conversation.transcript.apply_at(event, at) {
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

    /// Open the panel on the activity at `row`, or close it when it already shows that one.
    fn toggle_panel(&mut self, row: usize, cx: &mut Context<'_, Self>) {
        let Some(session) = self.session else {
            return;
        };
        self.conversations
            .entry(session)
            .or_default()
            .panel
            .toggle(row);
        self.panel_changed(cx);
    }

    /// Close the panel of the conversation on screen.
    fn close_panel(&mut self, cx: &mut Context<'_, Self>) {
        let Some(conversation) = self.session.and_then(|s| self.conversations.get_mut(&s)) else {
            return;
        };
        if conversation.panel.shown().is_none() {
            return;
        }
        conversation.panel.close();
        self.panel_changed(cx);
    }

    /// The panel took or gave back room: the rows are measured again at their new width.
    fn panel_changed(&self, cx: &mut Context<'_, Self>) {
        self.scroller.update(cx, MessageScrollerState::remeasure);
        cx.notify();
    }

    /// Open or close the output of the step `step` of the activity at `row`.
    fn flip(&mut self, row: usize, step: usize, cx: &mut Context<'_, Self>) {
        let Some(session) = self.session else {
            return;
        };
        let flipped = &mut self.conversations.entry(session).or_default().flipped;
        if !flipped.remove(&(row, step)) {
            flipped.insert((row, step));
        }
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
                }
                cx.notify();
            });
            if updated.is_err() {
                tracing::debug!("the chat closed before an approval was answered");
            }
        })
        .detach();
    }

    /// The row at `ix` of the transcript on screen, in a column that stays readable and centred.
    fn row(&self, ix: usize, cx: &Context<'_, Self>) -> AnyElement {
        let Some(conversation) = self.conversation() else {
            return div().into_any_element();
        };
        let rows = rows(conversation.transcript.entries());
        let inner = match rows.get(ix) {
            None => return div().into_any_element(),
            Some(Row::User(said)) => Self::user(ix, said),
            Some(Row::Answer(said)) => Self::answer_row(ix, said),
            Some(Row::Failure(text)) => Message::new()
                .content(
                    MessageContent::new().bubble(
                        Bubble::new()
                            .with_variant(BubbleVariant::Destructive)
                            .child(format!("failed: {text}")),
                    ),
                )
                .into_any_element(),
            Some(Row::Activity(activity)) => Self::activity_row(ix, activity, conversation, cx),
        };
        h_flex()
            .w_full()
            .justify_center()
            .child(div().w_full().max_w(relative(0.8)).child(inner))
            .into_any_element()
    }

    /// What Pedro said: a light, unfilled-looking bubble at the end, with a copy button and the
    /// time.
    fn user(ix: usize, said: &Said) -> AnyElement {
        Message::new()
            .alignment(MessageAlignment::End)
            .content(
                MessageContent::new().bubble(
                    Bubble::new()
                        .with_variant(BubbleVariant::Muted)
                        .child(said.text.clone()),
                ),
            )
            .footer(Self::footer("user", ix, said))
            .into_any_element()
    }

    /// The agent's answer: plain Markdown, no bubble, with a copy button and the time.
    fn answer_row(ix: usize, said: &Said) -> AnyElement {
        Message::new()
            .content(
                MessageContent::new().child(
                    TextView::markdown(id("answer", ix, 0), said.text.clone()).selectable(true),
                ),
            )
            .footer(Self::footer("answer", ix, said))
            .into_any_element()
    }

    fn footer(kind: &'static str, ix: usize, said: &Said) -> MessageFooter {
        MessageFooter::new()
            .child(
                Clipboard::new(id(kind, ix, 1))
                    .value(said.text.clone())
                    .tooltip("Copy"),
            )
            .children(said.at.map(|at| div().child(model::clock_text(at))))
    }

    /// An activity: one row, with where it is. Clicking it opens its steps in the side panel.
    fn activity_row(
        ix: usize,
        activity: &Activity<'_>,
        conversation: &Conversation,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let duration = activity.duration_ms();
        ListItem::new(id("activity", ix, 0))
            .selected(conversation.panel.is_showing(ix))
            .rounded(cx.theme().radius)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_panel(ix, cx)))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(activity_state(activity.state(), cx))
                    .child(div().flex_1().truncate().child(activity.summary()))
                    .child(div().text_color(muted).child(activity.step_count()))
                    .when(duration > 0, |row| {
                        row.child(
                            div()
                                .text_color(muted)
                                .child(model::duration_text(duration)),
                        )
                    })
                    .child(Icon::new(IconName::ChevronRight).text_color(muted)),
            )
            .into_any_element()
    }

    /// The side panel over the activity at `row`: its steps, one under another. It lists whatever
    /// steps it is given, so a panel of all the steps of a session is the same list.
    fn panel(&self, row: usize, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let conversation = self.conversation()?;
        let rows = rows(conversation.transcript.entries());
        let Some(Row::Activity(activity)) = rows.get(row) else {
            return None;
        };
        let muted = cx.theme().muted_foreground;
        let duration = activity.duration_ms();
        let summary = if duration > 0 {
            format!(
                "{} · {}",
                activity.step_count(),
                model::duration_text(duration)
            )
        } else {
            activity.step_count()
        };

        let header = h_flex()
            .p_3()
            .gap_2()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().text_lg().child("Activity"))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_color(muted).child(summary))
                    .child(
                        Button::new("activity-close")
                            .ghost()
                            .small()
                            .icon(IconName::Close)
                            .tooltip("Close")
                            .on_click(
                                cx.listener(|this, _: &ClickEvent, _, cx| this.close_panel(cx)),
                            ),
                    ),
            );
        let steps = self.steps(row, activity.steps(), conversation, cx);
        Some(
            v_flex()
                .size_full()
                .child(header)
                .child(
                    v_flex()
                        .id("activity-steps")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(steps),
                )
                .into_any_element(),
        )
    }

    /// The steps of the activity at `row`, each keyed by its place in that activity.
    fn steps(
        &self,
        row: usize,
        steps: &[Step<'_>],
        conversation: &Conversation,
        cx: &Context<'_, Self>,
    ) -> Vec<AnyElement> {
        steps
            .iter()
            .enumerate()
            .map(|(ix, step)| match step {
                Step::Thought(text) => Self::thought(row, ix, text, conversation, cx),
                Step::Tool(tool) => self.tool(row, ix, tool, conversation, cx),
            })
            .collect()
    }

    /// One step of the panel: its header (a row that opens and closes it in place) and, when
    /// open, `body` under it.
    fn step(
        row: usize,
        ix: usize,
        head: Head,
        body: Option<AnyElement>,
        open: bool,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let mono = cx.theme().mono_font_family.clone();
        let header = ListItem::new(id("step", row, ix))
            .selected(open)
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.flip(row, ix, cx)))
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(Icon::new(head.icon).text_color(muted))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().child(head.name))
                            .child(
                                div()
                                    .truncate()
                                    .font_family(mono)
                                    .text_sm()
                                    .text_color(muted)
                                    .child(head.headline),
                            ),
                    )
                    .child(
                        v_flex()
                            .items_end()
                            .child(head.state)
                            .children(head.at.map(|at| {
                                div()
                                    .text_sm()
                                    .text_color(muted)
                                    .child(model::stamp_text(at))
                            })),
                    )
                    .child(Icon::new(chevron(open)).text_color(muted)),
            );
        Collapsible::new()
            .open(open)
            .child(header)
            .content(body.map_or_else(|| div().into_any_element(), IntoElement::into_any_element))
            .into_any_element()
    }

    /// The agent's summarized reasoning, closed until Pedro opens it.
    fn thought(
        row: usize,
        ix: usize,
        text: &str,
        conversation: &Conversation,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let open = conversation.is_expanded(row, ix, false);
        let head = Head {
            icon: IconName::Bot,
            name: "thought".to_owned(),
            headline: text.lines().next().unwrap_or_default().to_owned(),
            state: div().into_any_element(),
            at: None,
        };
        let body = div()
            .px_3()
            .pb_2()
            .text_color(cx.theme().muted_foreground)
            .child(text.to_owned())
            .into_any_element();
        Self::step(row, ix, head, Some(body), open, cx)
    }

    /// A tool call: what it does, where it is; opened, what it was given, what it printed, why it
    /// failed or was refused, and the approval it waits on.
    fn tool(
        &self,
        row: usize,
        ix: usize,
        tool: &ToolEntry,
        conversation: &Conversation,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let waiting = matches!(tool.state, ToolState::Waiting(_));
        let failed = matches!(tool.state, ToolState::Failed { .. });
        // A failure and a question for Pedro are not left closed.
        let open = conversation.is_expanded(row, ix, failed || waiting);
        let kind = ToolKind::of(&tool.call.name);

        let head = Head {
            icon: kind_icon(kind),
            name: model::kind_word(kind).to_owned(),
            headline: headline(&tool.call),
            state: tool_state(&tool.state, cx),
            at: tool.at,
        };

        let output = match &tool.state {
            ToolState::Ran { output, .. } | ToolState::Failed { output, .. } => Some(output),
            ToolState::Running | ToolState::Waiting(_) | ToolState::Refused { .. } => None,
        }
        .filter(|output| !output.trim().is_empty());
        let reason = match &tool.state {
            ToolState::Failed { reason, .. } | ToolState::Refused { reason } => reason.as_ref(),
            _ => None,
        };

        let body = v_flex()
            .gap_2()
            .px_3()
            .py_2()
            .when_some(reason, |body, reason| {
                body.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(if failed {
                            Tag::danger().small().child("failed")
                        } else {
                            Tag::secondary().small().child("refused")
                        })
                        .child(div().text_color(muted).child(reason.clone())),
                )
            })
            .child(section(
                "Input",
                terminal_block(input_text(&tool.call), cx),
                cx,
            ))
            .when_some(output, |body, output| {
                let (shown, left_out) = model::clip_output(output);
                body.child(section(
                    "Output",
                    v_flex()
                        .gap_1()
                        .child(terminal_block(shown, cx))
                        .when(left_out > 0, |block| {
                            block.child(
                                div()
                                    .text_color(muted)
                                    .text_sm()
                                    .child(format!("{left_out} more lines not shown")),
                            )
                        }),
                    cx,
                ))
            })
            .when_some(
                match tool.state {
                    ToolState::Waiting(approval) => Some(approval),
                    _ => None,
                },
                |body, approval| body.child(self.approval(row, ix, approval, cx)),
            )
            .into_any_element();
        Self::step(row, ix, head, Some(body), open, cx)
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
                    ))
                    .child(answer(
                        "Do not run it, and refuse it again for this agent",
                        || Answer::refuse_always(None),
                        Button::new(id("refuse-always", ix, step))
                            .outline()
                            .danger()
                            .label("Refuse always"),
                    )),
            )
            .children(
                self.answer_errors
                    .get(&approval)
                    .map(|text| Alert::error(id("approval-error", ix, step), text.clone())),
            )
            .into_any_element()
    }

    /// Under the composer: the model, the cache hit rate, the cost and how full the context is.
    fn status(&self, cx: &Context<'_, Self>) -> AnyElement {
        let totals = self
            .conversation()
            .map(|conversation| conversation.transcript.totals());
        let window = self
            .session
            .and_then(|session| self.context_windows.get(&session).copied());

        let model = totals.and_then(|totals| totals.model()).map_or_else(
            || "no model call yet".to_owned(),
            |model| model.as_str().to_owned(),
        );
        let mut bar = StatusBar::new().left(model);
        if let Some(totals) = totals.filter(|totals| totals.calls() > 0) {
            if let Some(percent) = totals.cache_hit_percent() {
                bar = bar.right(format!("cache {percent}%"));
            }
            bar = bar.right(cost_text(totals.cost()));
            if let Some((percent, window)) = window.and_then(|window| {
                totals
                    .context_percent(window)
                    .map(|percent| (percent, window))
            }) {
                bar = bar
                    .right(
                        Progress::new("context")
                            .w_24()
                            .value(f32::from(u16::try_from(percent).unwrap_or(100)))
                            .accessibility_label("Context used"),
                    )
                    .right(format!("{percent}%/{}", model::tokens_text(window)));
            }
        }
        let _ = cx;
        bar.into_any_element()
    }
}

impl ChatScreen {
    /// The left of the split: the transcript (or why there is none), the composer and the status.
    fn main(&self, body: AnyElement, cx: &Context<'_, Self>) -> AnyElement {
        let locked = self.turn_open() || !matches!(self.load, Load::Ready);
        v_flex()
            .size_full()
            .p_6()
            .gap_4()
            .child(div().flex_1().min_h_0().child(body))
            .child(
                h_flex()
                    .gap_2()
                    .items_end()
                    .child(
                        div()
                            .flex_1()
                            .child(Textarea::new(&self.composer).disabled(locked)),
                    )
                    .child(
                        Button::new("send")
                            .primary()
                            .icon(IconName::ArrowUp)
                            .label("send")
                            .loading(self.turn_open())
                            .disabled(locked)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.send(window, cx);
                            })),
                    ),
            )
            .child(self.status(cx))
            .into_any_element()
    }
}

/// What the header of a step of the panel shows.
struct Head {
    icon: IconName,
    name: String,
    headline: String,
    state: AnyElement,
    at: Option<Timestamp>,
}

/// A labelled part of an opened step.
fn section(
    label: &'static str,
    content: impl IntoElement,
    cx: &Context<'_, ChatScreen>,
) -> AnyElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(label),
        )
        .child(content)
        .into_any_element()
}

/// Text in a mono block on the terminal colours; a long line is clipped, not wrapped.
fn terminal_block(text: String, cx: &Context<'_, ChatScreen>) -> gpui_kit::Div {
    let palette = theme::palette(cx);
    div()
        .p_2()
        .rounded(cx.theme().radius)
        .bg(palette.terminal_ground.hsla())
        .text_color(palette.terminal_ink.hsla())
        .font_family(cx.theme().mono_font_family.clone())
        .text_sm()
        .whitespace_nowrap()
        .overflow_hidden()
        .child(text)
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

/// The glyph of a kind of tool call; the kit has no glyph for every kind, so some share one.
const fn kind_icon(kind: ToolKind) -> IconName {
    match kind {
        ToolKind::Shell => IconName::SquareTerminal,
        ToolKind::Read => IconName::FileText,
        ToolKind::Write => IconName::File,
        ToolKind::Edit => IconName::Replace,
        ToolKind::List => IconName::Folder,
        ToolKind::Search => IconName::Search,
        ToolKind::Other => IconName::Settings,
    }
}

/// Where an activity is, as a glyph and, where it matters, a word: a failure is said, not only
/// coloured, and a call that waits for Pedro is marked.
fn activity_state(state: ActivityState, cx: &Context<'_, ChatScreen>) -> AnyElement {
    match state {
        ActivityState::Waiting => Tag::warning()
            .small()
            .child("needs approval")
            .into_any_element(),
        ActivityState::Running => Spinner::new().small().into_any_element(),
        ActivityState::Done { failed, refused } => h_flex()
            .gap_2()
            .items_center()
            .child(Icon::new(IconName::Check).text_color(cx.theme().success))
            .when(failed > 0, |row| {
                row.child(Tag::danger().small().child(format!("{failed} failed")))
            })
            .when(refused > 0, |row| {
                row.child(Tag::secondary().small().child(format!("{refused} refused")))
            })
            .into_any_element(),
    }
}

/// Where a tool call is, in a glyph and words.
fn tool_state(state: &ToolState, cx: &Context<'_, ChatScreen>) -> AnyElement {
    let muted: Hsla = cx.theme().muted_foreground;
    match state {
        ToolState::Running => h_flex()
            .gap_1()
            .items_center()
            .child(Spinner::new().small())
            .child("running")
            .into_any_element(),
        ToolState::Waiting(_) => Tag::warning()
            .small()
            .child("needs approval")
            .into_any_element(),
        ToolState::Ran { duration_ms, .. } => h_flex()
            .gap_1()
            .items_center()
            .text_color(muted)
            .child(Icon::new(IconName::Check).text_color(cx.theme().success))
            .child(model::duration_text(*duration_ms))
            .into_any_element(),
        ToolState::Failed { duration_ms, .. } => h_flex()
            .gap_2()
            .items_center()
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

impl Render for ChatScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let danger = theme.danger;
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

        let main = self.main(body, cx);

        // The side panel is a second panel of the split only while an activity is open; Esc
        // closes it from anywhere in the screen.
        let panel = self
            .conversation()
            .and_then(|conversation| conversation.panel.shown())
            .and_then(|row| self.panel(row, cx));
        let split = h_resizable("chat-split")
            .child(resizable_panel().child(main))
            .when_some(panel, |split, panel| {
                split.child(resizable_panel().child(panel))
            });

        v_flex()
            .size_full()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.close_panel(cx);
                }
            }))
            .child(
                h_flex()
                    .px_6()
                    .pt_6()
                    .justify_between()
                    .items_center()
                    .child(div().text_xl().child("chat"))
                    .child(agents),
            )
            .child(div().flex_1().min_h_0().child(split))
    }
}
