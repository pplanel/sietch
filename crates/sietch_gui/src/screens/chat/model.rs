//! What the Chat screen decides before it draws: which session an agent talks in, how a tool, a
//! duration or a refused answer is worded, and how much of an output is shown.
//!
//! Nothing here imports `gpui`.

use sietch_common::{AgentId, SessionId};

use crate::{
    chat::ToolKind,
    client::{ClientError, SessionView, Stage},
};

/// How many lines of a tool's output the card shows; the rest is counted, not drawn.
pub const OUTPUT_LINES: usize = 40;

/// The session `agent` talks in: the latest one that is working, else the latest one whose end
/// was proposed (a turn takes it back to work). `None` when the agent has no open session.
#[must_use]
pub fn pick_session(sessions: &[SessionView], agent: AgentId) -> Option<SessionId> {
    let of_agent = || {
        sessions
            .iter()
            .rev()
            .filter(|session| session.agent == agent)
    };
    of_agent()
        .find(|session| session.stage == Stage::Working)
        .or_else(|| of_agent().next())
        .map(|session| session.id)
}

/// What Pedro typed, ready to send: trimmed at the end, `None` when there is nothing to say.
#[must_use]
pub fn message(typed: &str) -> Option<String> {
    let text = typed.trim_end();
    (!text.trim_start().is_empty()).then(|| text.to_owned())
}

/// The word for a kind of tool call.
#[must_use]
pub const fn kind_word(kind: ToolKind) -> &'static str {
    match kind {
        ToolKind::Read => "read",
        ToolKind::Write => "write",
        ToolKind::Edit => "edit",
        ToolKind::List => "list",
        ToolKind::Search => "search",
        ToolKind::Shell => "shell",
        ToolKind::Other => "tool",
    }
}

/// A duration in the unit a reader takes in at a glance: "850 ms", "1.2 s", "2 min 5 s".
#[must_use]
pub fn duration_text(ms: u64) -> String {
    match ms {
        0..1_000 => format!("{ms} ms"),
        1_000..60_000 => format!("{}.{} s", ms / 1_000, ms % 1_000 / 100),
        _ => format!("{} min {} s", ms / 60_000, ms % 60_000 / 1_000),
    }
}

/// Why the daemon did not take Pedro's answer to an approval, in words for him.
#[must_use]
pub fn approval_error_text(error: &ClientError) -> String {
    match error {
        ClientError::NotFound { .. } => "this approval no longer exists".to_owned(),
        ClientError::Conflict { .. } => "this approval was already answered".to_owned(),
        ClientError::Gone { .. } => "this approval expired".to_owned(),
        ClientError::Invalid { reason } => format!("the daemon refused this answer: {reason}"),
        other => other.to_string(),
    }
}

/// The part of `output` the card shows, and how many lines were left out.
#[must_use]
pub fn clip_output(output: &str) -> (String, usize) {
    let total = output.lines().count();
    if total <= OUTPUT_LINES {
        return (output.trim_end().to_owned(), 0);
    }
    let shown = output
        .lines()
        .take(OUTPUT_LINES)
        .collect::<Vec<_>>()
        .join("\n");
    (shown, total - OUTPUT_LINES)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use sietch_common::Timestamp;

    use super::*;
    use crate::client::Opener;

    fn session(agent: AgentId, stage: Stage) -> SessionView {
        SessionView {
            id: SessionId::random(),
            agent,
            objective: "chat".to_owned(),
            project: PathBuf::from("/work"),
            opened_by: Opener::Pedro,
            opened_at: Timestamp::from_unix_millis(0),
            stage,
            cost: "$0".to_owned(),
        }
    }

    #[test]
    fn an_agent_talks_in_its_latest_working_session() {
        let first = session(AgentId::Liet, Stage::Working);
        let other = session(AgentId::Duncan, Stage::Working);
        let second = session(AgentId::Liet, Stage::Working);
        let proposed = session(
            AgentId::Liet,
            Stage::EndProposed {
                summary: "done".to_owned(),
            },
        );
        let sessions = [first, other.clone(), second.clone(), proposed];

        assert_eq!(pick_session(&sessions, AgentId::Liet), Some(second.id));
        assert_eq!(pick_session(&sessions, AgentId::Duncan), Some(other.id));
        assert_eq!(pick_session(&sessions, AgentId::Thufir), None);
    }

    #[test]
    fn a_session_whose_end_was_proposed_is_the_last_resort() {
        let proposed = session(
            AgentId::Liet,
            Stage::EndProposed {
                summary: "done".to_owned(),
            },
        );
        assert_eq!(
            pick_session(std::slice::from_ref(&proposed), AgentId::Liet),
            Some(proposed.id)
        );
    }

    #[test]
    fn blank_text_is_not_a_message_and_the_rest_loses_its_trailing_whitespace() {
        assert_eq!(message(""), None);
        assert_eq!(message(" \n\t"), None);
        assert_eq!(message("  hi there\n\n"), Some("  hi there".to_owned()));
    }

    #[test]
    fn durations_use_the_unit_that_reads_at_a_glance() {
        assert_eq!(duration_text(850), "850 ms");
        assert_eq!(duration_text(1_250), "1.2 s");
        assert_eq!(duration_text(125_000), "2 min 5 s");
    }

    #[test]
    fn a_refused_answer_says_why_in_words_for_pedro() {
        let what = || "approval x".to_owned();
        assert_eq!(
            approval_error_text(&ClientError::NotFound { what: what() }),
            "this approval no longer exists"
        );
        assert_eq!(
            approval_error_text(&ClientError::Conflict { reason: what() }),
            "this approval was already answered"
        );
        assert_eq!(
            approval_error_text(&ClientError::Gone { what: what() }),
            "this approval expired"
        );
        assert_eq!(
            approval_error_text(&ClientError::Invalid {
                reason: "a refusal cannot be persistent".to_owned()
            }),
            "the daemon refused this answer: a refusal cannot be persistent"
        );
        assert_eq!(
            approval_error_text(&ClientError::Unauthenticated),
            "the daemon refused the credential"
        );
    }

    #[test]
    fn a_long_output_is_cut_and_the_cut_is_counted() {
        let long = (0..OUTPUT_LINES + 5)
            .map(|n| format!("line {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (shown, left_out) = clip_output(&long);
        assert_eq!(shown.lines().count(), OUTPUT_LINES);
        assert_eq!(left_out, 5);

        assert_eq!(clip_output("ok\n"), ("ok".to_owned(), 0));
    }
}
