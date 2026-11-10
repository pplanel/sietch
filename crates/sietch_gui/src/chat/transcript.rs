//! The transcript of a session: what Pedro said, and what the agent said and did, in order.

use sietch_common::{Timestamp, ToolCall};

use super::Totals;
use crate::client::{ApprovalId, Outcome, Replay, TurnEvent};

/// Where a tool call is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolState {
    /// It runs.
    Running,
    /// It waits for Pedro to answer the approval.
    Waiting(ApprovalId),
    /// It ran and succeeded.
    Ran {
        /// What it printed or returned.
        output: String,
        /// How long it took.
        duration_ms: u64,
    },
    /// It ran and failed.
    Failed {
        /// What it printed or returned.
        output: String,
        /// Why it failed, when it said.
        reason: Option<String>,
        /// How long it took.
        duration_ms: u64,
    },
    /// It did not run: the guardrails, or Pedro, refused it.
    Refused {
        /// Why, when it was said.
        reason: Option<String>,
    },
}

/// One tool call and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolEntry {
    /// The call the model made.
    pub call: ToolCall,
    /// When the call started, when the screen stamped it.
    pub at: Option<Timestamp>,
    /// Where it is.
    pub state: ToolState,
}

/// A message of the conversation, and when it was said, when the screen stamped it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// What was said.
    pub text: String,
    /// When it was first said (an answer's first fragment).
    pub at: Option<Timestamp>,
}

impl Said {
    /// A message with no time.
    #[must_use]
    pub const fn new(text: String) -> Self {
        Self { text, at: None }
    }
}

/// One thing in the transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// What Pedro said.
    User(Said),
    /// The agent's answer, its fragments joined.
    Answer(Said),
    /// The agent's summarized reasoning, its fragments joined.
    Reasoning(String),
    /// A tool call.
    Tool(ToolEntry),
    /// The turn broke, and this is what went wrong.
    Failure(String),
}

/// A tool result for a call the transcript never saw start.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("a result for tool call {0:?}, which never started")]
pub struct UnknownCall(pub String);

/// A session's conversation as it is shown.
#[derive(Debug, Clone, Default)]
pub struct Transcript {
    entries: Vec<Entry>,
    turn_open: bool,
    totals: Totals,
}

impl Transcript {
    /// A transcript with nothing in it.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
            turn_open: false,
            totals: Totals::new(),
        }
    }

    /// Pedro says `text`: a turn begins, and lasts until the stream says `done` or `error`.
    pub fn say(&mut self, text: String) {
        self.say_at(text, None);
    }

    /// [`Self::say`], stamped with the moment Pedro said it.
    pub fn say_at(&mut self, text: String, at: Option<Timestamp>) {
        self.entries.push(Entry::User(Said { text, at }));
        self.turn_open = true;
    }

    /// Take one event of the turn in.
    ///
    /// # Errors
    /// [`UnknownCall`] when a result or an approval names a call that never started; the
    /// transcript is left as it was.
    pub fn apply(&mut self, event: TurnEvent) -> Result<(), UnknownCall> {
        self.apply_at(event, None)
    }

    /// [`Self::apply`], stamping what the event starts (an answer, a tool call) with `at`.
    ///
    /// # Errors
    /// [`UnknownCall`], as [`Self::apply`].
    pub fn apply_at(&mut self, event: TurnEvent, at: Option<Timestamp>) -> Result<(), UnknownCall> {
        match event {
            TurnEvent::Text { text } => match self.entries.last_mut() {
                Some(Entry::Answer(answer)) => answer.text.push_str(&text),
                _ => self.entries.push(Entry::Answer(Said { text, at })),
            },
            TurnEvent::Reasoning { text } => match self.entries.last_mut() {
                Some(Entry::Reasoning(thought)) => thought.push_str(&text),
                _ => self.entries.push(Entry::Reasoning(text)),
            },
            TurnEvent::ToolStarted { call } => self.entries.push(Entry::Tool(ToolEntry {
                call,
                at,
                state: ToolState::Running,
            })),
            TurnEvent::ToolFinished {
                call,
                outcome,
                output,
                reason,
                duration_ms,
            } => {
                self.tool(&call)?.state = match outcome {
                    Outcome::Ran => ToolState::Ran {
                        output,
                        duration_ms,
                    },
                    Outcome::Failed => ToolState::Failed {
                        output,
                        reason,
                        duration_ms,
                    },
                    Outcome::Refused => ToolState::Refused { reason },
                };
            }
            TurnEvent::ApprovalRequested { approval, call } => {
                self.tool(&call)?.state = ToolState::Waiting(approval);
            }
            TurnEvent::Call(call) => self.totals.record(&call),
            TurnEvent::Done => self.turn_open = false,
            TurnEvent::Error { error } => {
                self.entries.push(Entry::Failure(error));
                self.turn_open = false;
            }
        }
        Ok(())
    }

    /// Take one item of a session's replayed history in, keeping its moment.
    ///
    /// # Errors
    /// [`UnknownCall`], as [`Self::apply`].
    pub fn replay(&mut self, item: Replay) -> Result<(), UnknownCall> {
        match item {
            Replay::User { text, at } => {
                self.say_at(text, Some(at));
                Ok(())
            }
            Replay::Event { event, at } => self.apply_at(event, Some(at)),
        }
    }

    /// The entries, in order.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// What the model calls of this session have used so far.
    #[must_use]
    pub const fn totals(&self) -> &Totals {
        &self.totals
    }

    /// Whether a turn is still going: Pedro has spoken and the stream has not ended.
    #[must_use]
    pub const fn turn_open(&self) -> bool {
        self.turn_open
    }

    fn tool(&mut self, id: &str) -> Result<&mut ToolEntry, UnknownCall> {
        self.entries
            .iter_mut()
            .rev()
            .find_map(|entry| match entry {
                Entry::Tool(tool) if tool.call.id == id => Some(tool),
                _ => None,
            })
            .ok_or_else(|| UnknownCall(id.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> TurnEvent {
        TurnEvent::Text {
            text: text.to_owned(),
        }
    }

    fn started(id: &str, name: &str) -> TurnEvent {
        TurnEvent::ToolStarted {
            call: ToolCall {
                id: id.to_owned(),
                name: name.to_owned(),
                input: "{}".to_owned(),
            },
        }
    }

    fn finished(id: &str, outcome: Outcome) -> TurnEvent {
        TurnEvent::ToolFinished {
            call: id.to_owned(),
            outcome,
            output: "out".to_owned(),
            reason: None,
            duration_ms: 12,
        }
    }

    #[test]
    fn fragments_of_one_kind_in_a_row_make_one_entry() {
        let mut transcript = Transcript::new();
        transcript.say("hi".to_owned());
        for event in [
            TurnEvent::Reasoning {
                text: "look at ".to_owned(),
            },
            TurnEvent::Reasoning {
                text: "the manifest".to_owned(),
            },
            text("The "),
            text("answer."),
        ] {
            transcript.apply(event).expect("applies");
        }

        assert_eq!(
            transcript.entries(),
            [
                Entry::User(Said::new("hi".to_owned())),
                Entry::Reasoning("look at the manifest".to_owned()),
                Entry::Answer(Said::new("The answer.".to_owned())),
            ]
        );
    }

    #[test]
    fn a_tool_call_goes_from_running_to_how_it_ended() {
        let mut transcript = Transcript::new();
        transcript.apply(started("c1", "shell")).expect("applies");
        assert!(matches!(
            transcript.entries(),
            [Entry::Tool(ToolEntry {
                state: ToolState::Running,
                ..
            })]
        ));

        transcript
            .apply(finished("c1", Outcome::Ran))
            .expect("applies");
        assert!(matches!(
            transcript.entries(),
            [Entry::Tool(ToolEntry {
                state: ToolState::Ran {
                    duration_ms: 12,
                    ..
                },
                ..
            })]
        ));
    }

    #[test]
    fn a_refused_call_keeps_the_reason() {
        let mut transcript = Transcript::new();
        transcript.apply(started("c1", "shell")).expect("applies");
        transcript
            .apply(TurnEvent::ToolFinished {
                call: "c1".to_owned(),
                outcome: Outcome::Refused,
                output: String::new(),
                reason: Some("Pedro said no".to_owned()),
                duration_ms: 0,
            })
            .expect("applies");

        assert!(matches!(
            transcript.entries(),
            [Entry::Tool(ToolEntry {
                state: ToolState::Refused { reason: Some(reason) },
                ..
            })] if reason == "Pedro said no"
        ));
    }

    #[test]
    fn a_call_that_asks_waits_on_its_approval() {
        let approval =
            ApprovalId::parse("00000000-0000-4000-8000-000000000001").expect("an approval id");
        let mut transcript = Transcript::new();
        transcript.apply(started("c1", "shell")).expect("applies");
        transcript
            .apply(TurnEvent::ApprovalRequested {
                approval,
                call: "c1".to_owned(),
            })
            .expect("applies");

        assert!(matches!(
            transcript.entries(),
            [Entry::Tool(ToolEntry { state: ToolState::Waiting(waiting), .. })] if *waiting == approval
        ));
    }

    #[test]
    fn a_result_for_a_call_that_never_started_is_refused_and_changes_nothing() {
        let mut transcript = Transcript::new();
        transcript.say("hi".to_owned());

        assert_eq!(
            transcript.apply(finished("ghost", Outcome::Ran)),
            Err(UnknownCall("ghost".to_owned()))
        );
        assert_eq!(
            transcript.entries(),
            [Entry::User(Said::new("hi".to_owned()))]
        );
    }

    #[test]
    fn a_turn_lasts_until_done_or_an_error() {
        let mut transcript = Transcript::new();
        assert!(!transcript.turn_open());

        transcript.say("hi".to_owned());
        assert!(transcript.turn_open());
        transcript.apply(TurnEvent::Done).expect("applies");
        assert!(!transcript.turn_open());

        transcript.say("again".to_owned());
        transcript
            .apply(TurnEvent::Error {
                error: "boom".to_owned(),
            })
            .expect("applies");
        assert!(!transcript.turn_open());
        assert_eq!(
            transcript.entries().last(),
            Some(&Entry::Failure("boom".to_owned()))
        );
    }

    #[test]
    fn what_starts_in_a_stamped_turn_keeps_its_moment() {
        let at = |millis| Some(Timestamp::from_unix_millis(millis));
        let mut transcript = Transcript::new();
        transcript.say_at("hi".to_owned(), at(1));
        transcript
            .apply_at(started("c1", "shell"), at(2))
            .expect("applies");
        transcript.apply_at(text("The "), at(3)).expect("applies");
        transcript
            .apply_at(text("answer."), at(4))
            .expect("applies");

        let [Entry::User(said), Entry::Tool(tool), Entry::Answer(answer)] = transcript.entries()
        else {
            unreachable!("a message, a call and an answer");
        };
        assert_eq!(said.at, at(1));
        assert_eq!(tool.at, at(2));
        // The answer is stamped when it began, not when its last fragment came.
        assert_eq!((answer.text.as_str(), answer.at), ("The answer.", at(3)));
    }

    #[test]
    fn model_calls_feed_the_totals_and_not_the_entries() {
        use sietch_common::{AgentId, ModelId, QueryId, Usage};
        use sietch_observability::CallRecord;

        let mut transcript = Transcript::new();
        transcript
            .apply(TurnEvent::Call(CallRecord {
                query: QueryId::random(),
                agent: AgentId::Liet,
                session: None,
                at: Timestamp::from_unix_millis(0),
                model: ModelId::parse("m").expect("a model id"),
                usage: Usage {
                    input_tokens: 10,
                    output_tokens: 5,
                    cache_read_tokens: 30,
                    cache_write_tokens: 0,
                },
                cost: serde_json::from_str("15000000000").expect("a cost"),
                reasoning: String::new(),
            }))
            .expect("applies");

        assert_eq!(transcript.entries(), []);
        assert_eq!(transcript.totals().calls(), 1);
        assert_eq!(transcript.totals().cache_hit_percent(), Some(75));
    }

    #[test]
    fn a_replayed_history_builds_the_transcript_with_its_moments() {
        let at = |millis| Timestamp::from_unix_millis(millis);
        let mut transcript = Transcript::new();
        for item in [
            Replay::User {
                text: "hi".to_owned(),
                at: at(1),
            },
            Replay::Event {
                event: started("c1", "shell"),
                at: at(2),
            },
            Replay::Event {
                event: finished("c1", Outcome::Ran),
                at: at(3),
            },
            Replay::Event {
                event: text("done"),
                at: at(4),
            },
            Replay::Event {
                event: TurnEvent::Done,
                at: at(5),
            },
        ] {
            transcript.replay(item).expect("replays");
        }

        assert!(!transcript.turn_open());
        let [Entry::User(said), Entry::Tool(tool), Entry::Answer(answer)] = transcript.entries()
        else {
            unreachable!("a message, a call and an answer");
        };
        assert_eq!(
            (said.at, tool.at, answer.at),
            (Some(at(1)), Some(at(2)), Some(at(4)))
        );
        assert!(matches!(
            tool.state,
            ToolState::Ran {
                duration_ms: 12,
                ..
            }
        ));
    }

    #[test]
    fn a_replayed_result_for_an_unknown_call_is_an_error() {
        let mut transcript = Transcript::new();
        let result = transcript.replay(Replay::Event {
            event: finished("ghost", Outcome::Ran),
            at: Timestamp::from_unix_millis(1),
        });
        assert_eq!(result, Err(UnknownCall("ghost".to_owned())));
    }
}
