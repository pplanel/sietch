use serde::{Deserialize, Serialize};
pub use sietch_approvals::{Approval, ApprovalId, Kind as ApprovalKind, Status as ApprovalStatus};
use sietch_common::SessionId;

use super::Rule;

/// One entry of the approval queue: the daemon's [`Approval`] and what a client wants besides.
///
/// `existing`: everything in [`Approval`] (`id`, `kind`, `agent`, `what`, `why`, `asked_at`,
/// `status`); the daemon lists only the pending ones today. `proposed`: `session` and `call`, to
/// tie the entry to the tool call in the transcript, and listing the answered ones too. The daemon
/// would add the two fields to `Approval` itself; this wrapper stands in until then, flattened so
/// the JSON is the same either way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalView {
    /// The daemon's approval.
    #[serde(flatten)]
    pub approval: Approval,
    /// The session that asked (`proposed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    /// The id of the tool call that waits (`proposed`): the `id` of the model's tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<String>,
}

/// Pedro's answer to an approval.
///
/// `existing` (`POST /approvals/{id}`, a private `AnswerBody` today; the daemon refuses unknown
/// fields): `approve` and `reason`. `proposed`: `persistent`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// Approve (`true`) or refuse (`false`).
    pub approve: bool,
    /// Why, shown to the agent when refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Remember it: the daemon adds a rule to the guardrails state, tied to the agent that asked
    /// and covering the action, so the same request is not asked again. An approval adds an
    /// `allow` rule, a refusal a `deny` rule (the reason is the rule's). Only an approval of an
    /// action can be persistent.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub persistent: bool,
}

impl Answer {
    /// Approve this once.
    #[must_use]
    pub const fn approve() -> Self {
        Self {
            approve: true,
            reason: None,
            persistent: false,
        }
    }

    /// Approve, and add a rule so the agent is not asked again.
    #[must_use]
    pub const fn approve_always() -> Self {
        Self {
            approve: true,
            reason: None,
            persistent: true,
        }
    }

    /// Refuse, and add a `deny` rule so the agent is not allowed it again, saying why when
    /// `reason` is given.
    #[must_use]
    pub const fn refuse_always(reason: Option<String>) -> Self {
        Self {
            approve: false,
            reason,
            persistent: true,
        }
    }

    /// Refuse, saying why when `reason` is given.
    #[must_use]
    pub const fn refuse(reason: Option<String>) -> Self {
        Self {
            approve: false,
            reason,
            persistent: false,
        }
    }
}

/// What the daemon says once an approval is answered. `existing`: `answered`, the approval's id
/// (a `json!` today). `proposed`: `rule`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answered {
    /// The approval that was answered.
    pub answered: ApprovalId,
    /// The rule a persistent approval added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<Rule>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const ID: &str = "00000000-0000-4000-8000-000000000007";

    #[test]
    fn what_the_daemon_lists_today_reads_back_without_the_proposed_fields() {
        let body = json!({
            "id": ID, "kind": "action", "agent": "liet",
            "what": "shell `cargo test` in /work", "why": "see it pass",
            "asked_at": 1_794_000_000_000_u64, "status": "pending",
        });
        let view: ApprovalView = serde_json::from_value(body.clone()).expect("parses");
        assert_eq!(view.approval.status, ApprovalStatus::Pending);
        assert_eq!(view.session, None);
        assert_eq!(serde_json::to_value(&view).expect("serializes"), body);
    }

    #[test]
    fn the_proposed_fields_sit_beside_the_daemons() {
        let body = json!({
            "id": ID, "kind": "action", "agent": "liet", "what": "w", "why": "y",
            "asked_at": 1, "status": "refused", "reason": "no",
            "session": "00000000-0000-4000-8000-000000000001", "call": "toolu_1",
        });
        let view: ApprovalView = serde_json::from_value(body.clone()).expect("parses");
        assert_eq!(
            view.approval.status,
            ApprovalStatus::Refused {
                reason: "no".to_owned()
            }
        );
        assert_eq!(view.call.as_deref(), Some("toolu_1"));
        assert_eq!(serde_json::to_value(&view).expect("serializes"), body);
    }

    #[test]
    fn an_answer_has_the_daemons_json_shape() {
        assert_eq!(
            serde_json::to_value(Answer::approve()).expect("serializes"),
            json!({"approve": true})
        );
        assert_eq!(
            serde_json::to_value(Answer::refuse(Some("no".to_owned()))).expect("serializes"),
            json!({"approve": false, "reason": "no"})
        );
    }

    #[test]
    fn a_persistent_answer_says_so() {
        assert_eq!(
            serde_json::to_value(Answer::approve_always()).expect("serializes"),
            json!({"approve": true, "persistent": true})
        );
        assert_eq!(
            serde_json::to_value(Answer::refuse_always(Some("no".to_owned()))).expect("serializes"),
            json!({"approve": false, "reason": "no", "persistent": true})
        );
        let read: Answer = serde_json::from_value(json!({"approve": true})).expect("parses");
        assert!(
            !read.persistent,
            "an answer that does not say it is persistent is not"
        );
    }

    #[test]
    fn what_the_daemon_says_back_names_the_rule_only_when_there_is_one() {
        let answered = ApprovalId::parse(ID).expect("an id");
        assert_eq!(
            serde_json::to_value(Answered {
                answered,
                rule: None
            })
            .expect("serializes"),
            json!({"answered": ID})
        );
    }
}
