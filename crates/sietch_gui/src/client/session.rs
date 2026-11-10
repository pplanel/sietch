use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sietch_common::{AgentId, SessionId, Timestamp};
pub use sietch_common::{Opener, Stage};

/// One open session, as `GET /sessions` lists it.
///
/// `existing`: the daemon builds this with a private `View` that only serializes, and its `cost` is
/// the text of the cost (`"$0.085000000000"`, the observability `Cost` as `Display` writes it);
/// this is that body made public and readable. `Opener` and `Stage` are the daemon's own types.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionView {
    /// The session's id.
    pub id: SessionId,
    /// The agent working on it.
    pub agent: AgentId,
    /// What it is for.
    pub objective: String,
    /// The project root it works in: absolute and normalized.
    pub project: PathBuf,
    /// Who opened it.
    pub opened_by: Opener,
    /// When it was opened.
    pub opened_at: Timestamp,
    /// Where it is in its life, flattened as `stage` (and `summary` when the end is proposed).
    #[serde(flatten)]
    pub stage: Stage,
    /// What it has cost so far, as text.
    pub cost: String,
    /// How many tokens the model's context window holds, so the footer can say how full it is
    /// (`proposed`: the daemon does not send it; the Chat shows no bar without it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

/// What opens a session. `existing` (`POST /sessions`; the daemon refuses unknown fields, and
/// holds this in a private `OpenBody`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenSession {
    /// The agent that will work on it.
    pub agent: AgentId,
    /// What it is for; not blank.
    pub objective: String,
    /// The project root: absolute and normalized.
    pub project: PathBuf,
}

/// A session that was closed. `existing` (`POST /sessions/{id}/end`, a `json!` today).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndedSession {
    /// The session that was closed.
    pub closed: SessionId,
    /// What it cost in all, as text.
    pub cost: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(stage: Stage, opened_by: Opener) -> SessionView {
        SessionView {
            id: SessionId::random(),
            agent: AgentId::Liet,
            objective: "learn about iroh".to_owned(),
            project: PathBuf::from("/Users/pedro/src/iroh-ping"),
            opened_by,
            opened_at: Timestamp::from_unix_millis(1_794_000_000_000),
            stage,
            cost: "$0.085000000000".to_owned(),
            context_window: None,
        }
    }

    #[test]
    fn a_working_session_has_the_daemons_json_shape() {
        let session = view(Stage::Working, Opener::FreeAgent);
        let json = serde_json::to_value(&session).expect("serializes");
        assert_eq!(json["stage"], "working");
        assert_eq!(json["opened_by"], "free_agent");
        assert_eq!(json["cost"], "$0.085000000000");
        assert!(json.get("summary").is_none());
        assert_eq!(
            serde_json::from_value::<SessionView>(json).expect("parses"),
            session
        );
    }

    #[test]
    fn a_proposed_end_carries_its_summary_beside_the_stage() {
        let session = view(
            Stage::EndProposed {
                summary: "wrote the guide".to_owned(),
            },
            Opener::Pedro,
        );
        let json = serde_json::to_value(&session).expect("serializes");
        assert_eq!(json["stage"], "end_proposed");
        assert_eq!(json["summary"], "wrote the guide");
        assert_eq!(
            serde_json::from_value::<SessionView>(json).expect("parses"),
            session
        );
    }
}
