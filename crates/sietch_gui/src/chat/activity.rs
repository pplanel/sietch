//! The transcript as rows: messages, and each run of thoughts and tool calls between them folded
//! into one activity row, as "Ran 4 commands, read a file · 5 steps".

use std::collections::BTreeMap;

use super::{
    tool::ToolKind,
    transcript::{Entry, Said, ToolEntry, ToolState},
};

/// One row of the Chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row<'a> {
    /// What Pedro said.
    User(&'a Said),
    /// The agent's answer.
    Answer(&'a Said),
    /// The turn broke.
    Failure(&'a str),
    /// A run of thoughts and tool calls.
    Activity(Activity<'a>),
}

/// One step of an activity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step<'a> {
    /// The agent's summarized reasoning.
    Thought(&'a str),
    /// A tool call.
    Tool(&'a ToolEntry),
}

/// Where an activity is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityState {
    /// A call waits for Pedro: the turn stalls until he answers.
    Waiting,
    /// A call runs.
    Running,
    /// Every call has ended.
    Done {
        /// How many failed.
        failed: usize,
        /// How many were refused.
        refused: usize,
    },
}

/// A run of steps with nothing said in between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Activity<'a> {
    steps: Vec<Step<'a>>,
}

impl<'a> Activity<'a> {
    /// The steps, in order.
    #[must_use]
    pub fn steps(&self) -> &[Step<'a>] {
        &self.steps
    }

    fn tools(&self) -> impl Iterator<Item = &'a ToolEntry> + '_ {
        self.steps.iter().filter_map(|step| match step {
            Step::Tool(tool) => Some(*tool),
            Step::Thought(_) => None,
        })
    }

    /// Where it is.
    #[must_use]
    pub fn state(&self) -> ActivityState {
        let (mut waiting, mut running, mut failed, mut refused) = (false, false, 0, 0);
        for tool in self.tools() {
            match tool.state {
                ToolState::Waiting(_) => waiting = true,
                ToolState::Running => running = true,
                ToolState::Failed { .. } => failed += 1,
                ToolState::Refused { .. } => refused += 1,
                ToolState::Ran { .. } => {}
            }
        }
        if waiting {
            ActivityState::Waiting
        } else if running {
            ActivityState::Running
        } else {
            ActivityState::Done { failed, refused }
        }
    }

    /// The time its finished calls took, together.
    #[must_use]
    pub fn duration_ms(&self) -> u64 {
        self.tools()
            .map(|tool| match tool.state {
                ToolState::Ran { duration_ms, .. } | ToolState::Failed { duration_ms, .. } => {
                    duration_ms
                }
                ToolState::Running | ToolState::Waiting(_) | ToolState::Refused { .. } => 0,
            })
            .sum()
    }

    /// What it did, in a phrase: "Ran 4 commands, read a file". An activity of thoughts only is
    /// "Thought".
    #[must_use]
    pub fn summary(&self) -> String {
        let mut counts: BTreeMap<u8, (ToolKind, usize)> = BTreeMap::new();
        for tool in self.tools() {
            let kind = ToolKind::of(&tool.call.name);
            counts.entry(order(kind)).or_insert((kind, 0)).1 += 1;
        }
        if counts.is_empty() {
            return "Thought".to_owned();
        }
        let phrase = counts
            .values()
            .map(|&(kind, n)| phrase(kind, n))
            .collect::<Vec<_>>()
            .join(", ");
        let mut chars = phrase.chars();
        chars.next().map_or_else(String::new, |first| {
            first.to_uppercase().chain(chars).collect()
        })
    }

    /// "1 step", "5 steps".
    #[must_use]
    pub fn step_count(&self) -> String {
        match self.steps.len() {
            1 => "1 step".to_owned(),
            n => format!("{n} steps"),
        }
    }
}

/// Where a kind comes in a summary: what the agent does most often to change things first.
const fn order(kind: ToolKind) -> u8 {
    match kind {
        ToolKind::Shell => 0,
        ToolKind::Read => 1,
        ToolKind::Edit => 2,
        ToolKind::Write => 3,
        ToolKind::List => 4,
        ToolKind::Search => 5,
        ToolKind::Other => 6,
    }
}

/// `n` calls of `kind`, as words: "ran 4 commands", "read a file".
fn phrase(kind: ToolKind, n: usize) -> String {
    let (verb, one, many) = match kind {
        ToolKind::Shell => ("ran", "a command", "commands"),
        ToolKind::Read => ("read", "a file", "files"),
        ToolKind::Edit => ("edited", "a file", "files"),
        ToolKind::Write => ("wrote", "a file", "files"),
        ToolKind::List => ("listed", "a directory", "directories"),
        ToolKind::Search => ("searched", "once", "times"),
        ToolKind::Other => ("used", "a tool", "tools"),
    };
    if n == 1 {
        format!("{verb} {one}")
    } else {
        format!("{verb} {n} {many}")
    }
}

/// The rows of `entries`: a run of thoughts and tool calls is one activity.
#[must_use]
pub fn rows(entries: &[Entry]) -> Vec<Row<'_>> {
    let mut rows = Vec::new();
    for entry in entries {
        match entry {
            Entry::User(said) => rows.push(Row::User(said)),
            Entry::Answer(said) => rows.push(Row::Answer(said)),
            Entry::Failure(text) => rows.push(Row::Failure(text)),
            Entry::Reasoning(text) => push_step(&mut rows, Step::Thought(text)),
            Entry::Tool(tool) => push_step(&mut rows, Step::Tool(tool)),
        }
    }
    rows
}

fn push_step<'a>(rows: &mut Vec<Row<'a>>, step: Step<'a>) {
    if let Some(Row::Activity(activity)) = rows.last_mut() {
        activity.steps.push(step);
    } else {
        rows.push(Row::Activity(Activity { steps: vec![step] }));
    }
}

#[cfg(test)]
mod tests {
    use sietch_common::ToolCall;

    use super::*;
    use crate::{
        chat::Transcript,
        client::{Outcome, TurnEvent},
    };

    fn tool(id: &str, name: &str, outcome: Option<Outcome>) -> [TurnEvent; 2] {
        let started = TurnEvent::ToolStarted {
            call: ToolCall {
                id: id.to_owned(),
                name: name.to_owned(),
                input: "{}".to_owned(),
            },
        };
        let finished = TurnEvent::ToolFinished {
            call: id.to_owned(),
            outcome: outcome.unwrap_or(Outcome::Ran),
            output: String::new(),
            reason: None,
            duration_ms: 100,
        };
        [started, finished]
    }

    fn transcript(events: Vec<TurnEvent>) -> Transcript {
        let mut transcript = Transcript::new();
        for event in events {
            transcript.apply(event).expect("applies");
        }
        transcript
    }

    #[test]
    fn calls_with_nothing_said_between_them_are_one_activity() {
        let mut events = Vec::new();
        for (i, name) in ["shell", "shell", "read", "shell", "shell"]
            .iter()
            .enumerate()
        {
            events.extend(tool(&format!("c{i}"), name, None));
        }
        events.push(TurnEvent::Text {
            text: "Done.".to_owned(),
        });
        let transcript = transcript(events);
        let rows = rows(transcript.entries());

        assert_eq!(rows.len(), 2);
        let Row::Activity(activity) = &rows[0] else {
            unreachable!("the first row is the activity");
        };
        assert_eq!(activity.summary(), "Ran 4 commands, read a file");
        assert_eq!(activity.step_count(), "5 steps");
        assert_eq!(activity.duration_ms(), 500);
        assert_eq!(
            activity.state(),
            ActivityState::Done {
                failed: 0,
                refused: 0
            }
        );
        assert_eq!(rows[1], Row::Answer(&Said::new("Done.".to_owned())));
    }

    #[test]
    fn a_message_between_two_runs_splits_them() {
        let mut events = Vec::new();
        events.extend(tool("a", "read", None));
        events.push(TurnEvent::Text {
            text: "Found it.".to_owned(),
        });
        events.extend(tool("b", "edit", None));
        let transcript = transcript(events);

        let kinds: Vec<_> = rows(transcript.entries())
            .iter()
            .map(|row| matches!(row, Row::Activity(_)))
            .collect();
        assert_eq!(kinds, [true, false, true]);
    }

    #[test]
    fn thoughts_alone_are_thought_and_count_as_steps() {
        let transcript = transcript(vec![TurnEvent::Reasoning {
            text: "hmm".to_owned(),
        }]);
        let rows = rows(transcript.entries());
        let Row::Activity(activity) = &rows[0] else {
            unreachable!("a thought is an activity");
        };
        assert_eq!(activity.summary(), "Thought");
        assert_eq!(activity.step_count(), "1 step");
    }

    #[test]
    fn an_activity_says_when_it_waits_runs_fails_or_is_refused() {
        let mut events: Vec<TurnEvent> = Vec::new();
        events.extend(tool("a", "shell", Some(Outcome::Failed)));
        events.extend(tool("b", "shell", Some(Outcome::Refused)));
        let done = transcript(events.clone());
        let rows_done = rows(done.entries());
        let Row::Activity(activity) = &rows_done[0] else {
            unreachable!("an activity");
        };
        assert_eq!(
            activity.state(),
            ActivityState::Done {
                failed: 1,
                refused: 1
            }
        );

        events.push(TurnEvent::ToolStarted {
            call: ToolCall {
                id: "c".to_owned(),
                name: "shell".to_owned(),
                input: "{}".to_owned(),
            },
        });
        let running = transcript(events);
        let rows_running = rows(running.entries());
        let Row::Activity(activity) = &rows_running[0] else {
            unreachable!("an activity");
        };
        assert_eq!(activity.state(), ActivityState::Running);
    }

    #[test]
    fn counts_are_worded_once_and_many() {
        assert_eq!(phrase(ToolKind::Shell, 1), "ran a command");
        assert_eq!(phrase(ToolKind::Shell, 4), "ran 4 commands");
        assert_eq!(phrase(ToolKind::Search, 1), "searched once");
        assert_eq!(phrase(ToolKind::Search, 3), "searched 3 times");
        assert_eq!(phrase(ToolKind::List, 2), "listed 2 directories");
    }
}
