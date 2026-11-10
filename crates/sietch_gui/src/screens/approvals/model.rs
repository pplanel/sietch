//! What the Approvals screen decides before it draws: which approvals a filter shows and in what
//! order, how old one is, what a persistent answer would add, and each rule in words.
//!
//! Nothing here imports `gpui`.

use sietch_common::{SessionId, Timestamp};

use crate::client::{
    ActionKind, AgentRule, Approval, ApprovalId, ApprovalKind, ApprovalStatus, ApprovalView,
    Effect, GuardrailsView, Rule,
};

/// How many approvals wait for Pedro. The sidebar shows it as a badge once the shell takes one.
#[must_use]
pub fn pending(approvals: &[ApprovalView]) -> usize {
    approvals
        .iter()
        .filter(|view| view.approval.status == ApprovalStatus::Pending)
        .count()
}

/// Which approvals the queue lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// Only the ones that wait.
    #[default]
    Pending,
    /// The approved and the refused ones.
    Answered,
    /// The ones nobody waits for any more.
    Expired,
    /// Every one.
    All,
}

impl Filter {
    /// Every filter, in the order the control lists them.
    pub const ALL: [Self; 4] = [Self::Pending, Self::Answered, Self::Expired, Self::All];

    /// What the control calls it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Answered => "answered",
            Self::Expired => "expired",
            Self::All => "all",
        }
    }

    /// Whether an approval in `status` is listed.
    #[must_use]
    pub const fn admits(self, status: &ApprovalStatus) -> bool {
        match self {
            Self::All => true,
            Self::Pending => matches!(status, ApprovalStatus::Pending),
            Self::Answered => matches!(
                status,
                ApprovalStatus::Approved | ApprovalStatus::Refused { .. }
            ),
            Self::Expired => matches!(status, ApprovalStatus::Expired),
        }
    }
}

/// The approvals `filter` lists: the ones that wait first, then the rest, each group oldest first.
#[must_use]
pub fn queue(approvals: &[ApprovalView], filter: Filter) -> Vec<ApprovalView> {
    let mut listed: Vec<_> = approvals
        .iter()
        .filter(|view| filter.admits(&view.approval.status))
        .cloned()
        .collect();
    listed.sort_by_key(|view| {
        (
            view.approval.status != ApprovalStatus::Pending,
            view.approval.asked_at,
        )
    });
    listed
}

/// How long ago `then` was, as of `now`: "8s ago", "5m ago", "2h ago", "3d ago". A moment ahead of
/// `now` (clocks of two machines differ) reads as "just now".
#[must_use]
pub fn age_text(now: Timestamp, then: Timestamp) -> String {
    let seconds = now.unix_millis().saturating_sub(then.unix_millis()) / 1000;
    match seconds {
        0 => "just now".to_owned(),
        1..=59 => format!("{seconds}s ago"),
        60..=3599 => format!("{}m ago", seconds / 60),
        3600..=86_399 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86_400),
    }
}

/// The word for where an approval stands.
#[must_use]
pub const fn status_word(status: &ApprovalStatus) -> &'static str {
    match status {
        ApprovalStatus::Pending => "pending",
        ApprovalStatus::Approved => "approved",
        ApprovalStatus::Refused { .. } => "refused",
        ApprovalStatus::Expired => "expired",
    }
}

/// The word for what an approval is about.
#[must_use]
pub const fn kind_word(kind: ApprovalKind) -> &'static str {
    match kind {
        ApprovalKind::Action => "action",
        ApprovalKind::ProjectRule => "project rule",
    }
}

/// The first eight characters of a session's id: enough to tell sessions apart in a row.
#[must_use]
pub fn short_session(session: SessionId) -> String {
    session.to_string().chars().take(8).collect()
}

/// The first eight characters of an approval's id.
#[must_use]
pub fn short_approval(approval: ApprovalId) -> String {
    approval.to_string().chars().take(8).collect()
}

/// What remembering an answer would add to the guardrails, in words: an `allow` rule when
/// `approve`, a `deny` rule when not. `None` when the approval cannot be answered that way (not an
/// action, or no agent to tie the rule to) or its `what` is not one the wording can read, in which
/// case the daemon works the rule out from the action itself.
///
/// The daemon's rule matches a command by the text it starts with, as a whole word, so a command
/// reads as "commands starting with", never as an exact match. Any other action reads as "under"
/// the path: the rule covers the paths that sit below it.
#[must_use]
pub fn persistent_wording(approval: &Approval, approve: bool) -> Option<String> {
    if approval.kind != ApprovalKind::Action {
        return None;
    }
    let agent = approval.agent?;
    let (kind, rest) = approval.what.split_once(' ')?;
    let covered = if kind == "shell" {
        let (command, cwd) = match rest.split_once(" in ") {
            Some((command, cwd)) => (command, Some(cwd)),
            None => (rest, None),
        };
        cwd.map_or_else(
            || format!("commands starting with {command}"),
            |cwd| format!("commands starting with {command}, run under {cwd}"),
        )
    } else {
        let verb = match kind {
            "read" => "reads",
            "write" => "writes",
            "list" => "listings",
            "search" => "searches",
            _ => return None,
        };
        format!("{verb} of anything under {rest}")
    };
    let effect = if approve { "allow" } else { "deny" };
    Some(format!("{effect} {covered}, for {} only", agent.as_str()))
}

/// One rule of the guardrails, every part of it in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleLine {
    /// Whose it is: the base, a project, or the agent a persistent approval tied it to.
    pub scope: String,
    /// "allow", "deny" or "ask".
    pub effect: &'static str,
    /// The kinds of action it covers.
    pub actions: String,
    /// Where the action must sit.
    pub under: String,
    /// What a command must start with.
    pub command: String,
    /// Why, as the rule says.
    pub reason: String,
}

const NONE: &str = "\u{2014}";

const fn effect_word(effect: Effect) -> &'static str {
    match effect {
        Effect::Allow => "allow",
        Effect::Deny => "deny",
        Effect::Ask => "ask",
    }
}

fn line(scope: String, rule: &Rule) -> RuleLine {
    let actions = if rule.actions.is_empty() {
        "every kind".to_owned()
    } else {
        rule.actions
            .iter()
            .map(|kind: &ActionKind| kind.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    RuleLine {
        scope,
        effect: effect_word(rule.effect),
        actions,
        under: rule.under.as_ref().map_or_else(
            || "anywhere".to_owned(),
            |path| format!("under {}", path.display()),
        ),
        command: rule.command.as_ref().map_or_else(
            || NONE.to_owned(),
            |command| format!("starting with {command}"),
        ),
        reason: rule.reason.clone().unwrap_or_else(|| NONE.to_owned()),
    }
}

fn agent_scope(agent_rule: &AgentRule) -> String {
    format!(
        "{} (approval {})",
        agent_rule.agent.as_str(),
        short_approval(agent_rule.approval)
    )
}

/// Every rule in force, as lines: the base first, then each project's, then the agent-tied ones.
#[must_use]
pub fn rule_lines(view: &GuardrailsView) -> Vec<RuleLine> {
    let base = view.rules.iter().map(|rule| line("base".to_owned(), rule));
    let projects = view.projects.iter().map(|project| {
        line(
            format!("project {}", project.project.display()),
            &project.rule,
        )
    });
    let agents = view
        .agents
        .iter()
        .map(|agent_rule| line(agent_scope(agent_rule), &agent_rule.rule));
    base.chain(projects).chain(agents).collect()
}

#[cfg(test)]
mod tests {
    use sietch_common::AgentId;

    use super::*;
    use crate::client::ProjectRule;

    const ID: &str = "00000000-0000-4000-8000-000000000007";

    fn approval(n: u64, asked_at: u64, status: ApprovalStatus) -> ApprovalView {
        ApprovalView {
            approval: Approval {
                id: ApprovalId::parse(&format!("00000000-0000-4000-8000-{n:012}")).expect("an id"),
                kind: ApprovalKind::Action,
                agent: Some(AgentId::Liet),
                what: "shell `cargo test` in /work".to_owned(),
                why: "see it pass".to_owned(),
                asked_at: Timestamp::from_unix_millis(asked_at),
                status,
            },
            session: None,
            call: None,
        }
    }

    fn ids(views: &[ApprovalView]) -> Vec<String> {
        views
            .iter()
            .map(|v| short_approval(v.approval.id))
            .collect()
    }

    fn mixed() -> Vec<ApprovalView> {
        vec![
            approval(1, 100, ApprovalStatus::Approved),
            approval(2, 300, ApprovalStatus::Pending),
            approval(3, 50, ApprovalStatus::Expired),
            approval(4, 200, ApprovalStatus::Pending),
            approval(
                5,
                10,
                ApprovalStatus::Refused {
                    reason: "no".to_owned(),
                },
            ),
        ]
    }

    #[test]
    fn the_pending_count_ignores_the_answered_and_the_expired() {
        assert_eq!(pending(&mixed()), 2);
        assert_eq!(pending(&[]), 0);
    }

    #[test]
    fn the_queue_lists_the_pending_first_and_each_group_oldest_first() {
        let listed = queue(&mixed(), Filter::All);
        let numbers: Vec<_> = listed
            .iter()
            .map(|v| v.approval.asked_at.unix_millis())
            .collect();
        // Pending 200, 300; then 10 (refused), 50 (expired), 100 (approved).
        assert_eq!(numbers, [200, 300, 10, 50, 100]);
        assert_eq!(ids(&listed).len(), 5);
    }

    #[test]
    fn a_filter_lists_only_its_statuses() {
        let count = |filter| queue(&mixed(), filter).len();
        assert_eq!(count(Filter::Pending), 2);
        assert_eq!(count(Filter::Answered), 2);
        assert_eq!(count(Filter::Expired), 1);
        assert_eq!(count(Filter::All), 5);
    }

    #[test]
    fn an_age_reads_in_the_largest_unit_and_never_negative() {
        let at = |millis| Timestamp::from_unix_millis(millis);
        assert_eq!(age_text(at(5_000), at(5_000)), "just now");
        assert_eq!(age_text(at(1_000), at(5_000)), "just now");
        assert_eq!(age_text(at(13_000), at(5_000)), "8s ago");
        assert_eq!(age_text(at(305_000), at(5_000)), "5m ago");
        assert_eq!(age_text(at(7_205_000), at(5_000)), "2h ago");
        assert_eq!(age_text(at(259_205_000), at(5_000)), "3d ago");
    }

    #[test]
    fn a_session_and_an_approval_are_named_by_their_first_eight_characters() {
        let id = ApprovalId::parse(ID).expect("an id");
        assert_eq!(short_approval(id), "00000000");
        assert_eq!(short_session(SessionId::random()).len(), 8);
    }

    #[test]
    fn a_persistent_command_reads_as_a_prefix_never_as_exact() {
        let view = approval(1, 1, ApprovalStatus::Pending);
        let wording =
            persistent_wording(&view.approval, true).expect("a command can be persistent");
        assert_eq!(
            wording,
            "allow commands starting with `cargo test`, run under /work, for liet only"
        );
        assert!(!wording.contains("exactly"));
    }

    #[test]
    fn a_persistent_path_action_reads_as_under_the_path() {
        let mut view = approval(1, 1, ApprovalStatus::Pending);
        view.approval.what = "write /work/NOTES.md".to_owned();
        assert_eq!(
            persistent_wording(&view.approval, true).as_deref(),
            Some("allow writes of anything under /work/NOTES.md, for liet only")
        );
        assert_eq!(
            persistent_wording(&view.approval, false).as_deref(),
            Some("deny writes of anything under /work/NOTES.md, for liet only")
        );
    }

    #[test]
    fn what_cannot_be_persistent_has_no_wording() {
        let mut view = approval(1, 1, ApprovalStatus::Pending);
        view.approval.kind = ApprovalKind::ProjectRule;
        assert_eq!(persistent_wording(&view.approval, true), None);

        let mut no_agent = approval(1, 1, ApprovalStatus::Pending);
        no_agent.approval.agent = None;
        assert_eq!(persistent_wording(&no_agent.approval, true), None);

        let mut odd = approval(1, 1, ApprovalStatus::Pending);
        odd.approval.what = "teleport somewhere".to_owned();
        assert_eq!(persistent_wording(&odd.approval, true), None);
    }

    #[test]
    fn rules_read_in_words_base_then_projects_then_agents() {
        let view = GuardrailsView {
            rules: vec![Rule {
                effect: Effect::Deny,
                actions: vec![ActionKind::Read, ActionKind::Write],
                under: Some("/secret".into()),
                command: None,
                reason: Some("keys".to_owned()),
            }],
            projects: vec![ProjectRule {
                project: "/work".into(),
                rule: Rule {
                    effect: Effect::Allow,
                    actions: Vec::new(),
                    under: None,
                    command: Some("cargo".to_owned()),
                    reason: None,
                },
            }],
            agents: vec![AgentRule {
                agent: AgentId::Duncan,
                rule: Rule {
                    effect: Effect::Ask,
                    actions: vec![ActionKind::Run],
                    under: None,
                    command: None,
                    reason: None,
                },
                approval: ApprovalId::parse(ID).expect("an id"),
            }],
        };

        let lines = rule_lines(&view);

        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            RuleLine {
                scope: "base".to_owned(),
                effect: "deny",
                actions: "read, write".to_owned(),
                under: "under /secret".to_owned(),
                command: NONE.to_owned(),
                reason: "keys".to_owned(),
            }
        );
        assert_eq!(lines[1].scope, "project /work");
        assert_eq!(lines[1].actions, "every kind");
        assert_eq!(lines[1].under, "anywhere");
        assert_eq!(lines[1].command, "starting with cargo");
        assert_eq!(lines[2].scope, "duncan (approval 00000000)");
        assert_eq!(lines[2].effect, "ask");
    }
}
