use serde::{Deserialize, Serialize};
use sietch_common::AgentId;
pub use sietch_guardrails::{ActionKind, Effect, ProjectRule, Rule};

use super::ApprovalId;

/// A rule tied to the agent that asked, added by a persistent approval.
///
/// `proposed`: it sits beside [`ProjectRule`] (a rule tied to a project), in the guardrails state
/// under `guardrails/agents/{approval id}`, and the decision takes the asking agent into account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRule {
    /// The agent the rule is tied to: the one that asked.
    pub agent: AgentId,
    /// The rule: an `allow` for the action that was approved.
    pub rule: Rule,
    /// The approval that added it.
    pub approval: ApprovalId,
}

/// The rules in force, as `GET /guardrails` answers.
///
/// `existing`: `rules` (the base) and `projects`, built with `json!` in the service. `proposed`:
/// `agents`. The daemon's `Guardrails` has no `Serialize` and private fields, so it is not the wire
/// type; this is the body made public.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GuardrailsView {
    /// The base rules, which every project shares.
    pub rules: Vec<Rule>,
    /// The rules of each project.
    pub projects: Vec<ProjectRule>,
    /// The rules tied to an agent by a persistent approval.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<AgentRule>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::client::ApprovalId;

    #[test]
    fn what_the_daemon_serves_today_reads_back_with_no_agent_rules() {
        let body = json!({
            "rules": [{"effect": "deny", "actions": ["read"], "under": "/secret"}],
            "projects": [{"project": "/work", "rule": {"effect": "allow", "command": "cargo"}}],
        });
        let view: GuardrailsView = serde_json::from_value(body.clone()).expect("parses");
        assert_eq!(view.rules.len(), 1);
        assert_eq!(view.projects.len(), 1);
        assert_eq!(view.agents, Vec::<AgentRule>::new());
        assert_eq!(serde_json::to_value(&view).expect("serializes"), body);
    }

    #[test]
    fn a_rule_tied_to_an_agent_names_the_agent_and_its_approval() {
        let approval = ApprovalId::parse("00000000-0000-4000-8000-000000000002").expect("an id");
        let agent_rule = AgentRule {
            agent: AgentId::Duncan,
            rule: Rule {
                effect: Effect::Allow,
                actions: vec![ActionKind::Write],
                under: Some("/work/NOTES.md".into()),
                command: None,
                reason: None,
            },
            approval,
        };
        assert_eq!(
            serde_json::to_value(&agent_rule).expect("serializes"),
            json!({
                "agent": "duncan",
                "rule": {"effect": "allow", "actions": ["write"], "under": "/work/NOTES.md"},
                "approval": "00000000-0000-4000-8000-000000000002",
            })
        );
    }
}
