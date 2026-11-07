//! The guardrails base: ordered rules, the first that matches decides.

use std::{
    path::PathBuf,
    sync::{Arc, PoisonError, RwLock},
};

use serde::{Deserialize, Serialize};
use sietch_common::AgentId;

use crate::{Action, ActionKind};

/// Characters that let one command line run another, or redirect it. An `allow` rule never
/// matches a command holding any of them, so allowing `ls` does not allow `ls; rm -rf ~`.
const SHELL_CONTROL: &[char] = &[';', '&', '|', '`', '$', '>', '<', '\n', '(', ')'];

/// What the guardrails answer for an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// It may run.
    Allow,
    /// It may not run, and why.
    Deny(String),
    /// Only Pedro can decide, and why.
    Ask(String),
}

/// What a rule does with the actions it matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// Let them run.
    Allow,
    /// Refuse them.
    Deny,
    /// Leave them to Pedro.
    Ask,
}

/// One rule of the base. It matches an action when every condition it sets holds.
///
/// What a rule can and cannot see: `under` confines a path, or for `run` the directory the
/// command runs in, not the paths among the command's arguments, and never matches `speak`, which
/// touches no path; `command` matches the text the
/// command starts with, so a `deny` on `rm` does not catch `/bin/rm` or `env rm`. Safety comes
/// from `allow` rules being narrow, since whatever no rule covers is left to Pedro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// What happens to a matching action.
    pub effect: Effect,
    /// The agents it covers; every agent when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<AgentId>,
    /// The kinds of action it covers; every kind when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<ActionKind>,
    /// The action's path must sit under this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<PathBuf>,
    /// For `run`: the command must start with this text, as a whole word.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// Why, shown to the agent when the rule denies or asks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// A rule that applies to one project only: to the actions whose path sits under the project's
/// root. It exists only once Pedro approved it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRule {
    /// The project's root.
    pub project: PathBuf,
    /// The rule.
    pub rule: Rule,
}

impl ProjectRule {
    /// Why the rule cannot be kept, if it cannot: its project must be an absolute, normalized
    /// path below the root, so a project rule never applies everywhere.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if !absolute_and_normalized(&self.project) || self.project.parent().is_none() {
            return Some(format!(
                "{} is not a project root: it must be an absolute, normalized path below /",
                self.project.display()
            ));
        }
        self.rule.problem()
    }
}

/// The base of rules, as it is written and kept: `{"rules": [...]}`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Base {
    /// The rules, read in order.
    pub rules: Vec<Rule>,
}

/// The guardrails: the base and the project rules merged into it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Guardrails {
    base: Base,
    projects: Vec<ProjectRule>,
}

/// Why a guardrails base could not be read.
#[derive(Debug, thiserror::Error)]
pub enum GuardrailsError {
    /// The base is not valid JSON of rules.
    #[error("invalid guardrails base")]
    Parse(#[source] serde_json::Error),
}

impl Guardrails {
    /// The guardrails with the base `rules`, read in order.
    #[must_use]
    pub const fn new(rules: Vec<Rule>) -> Self {
        Self {
            base: Base { rules },
            projects: Vec::new(),
        }
    }

    /// The guardrails from a JSON base: `{"rules": [...]}`.
    ///
    /// # Errors
    /// [`GuardrailsError::Parse`] when `json` is not such a base.
    pub fn from_json(json: &str) -> Result<Self, GuardrailsError> {
        let base: Base = serde_json::from_str(json).map_err(GuardrailsError::Parse)?;
        Ok(Self::new(base.rules))
    }

    /// These guardrails with `projects` merged in: each applies only under its project's root.
    #[must_use]
    pub fn with_projects(mut self, projects: Vec<ProjectRule>) -> Self {
        self.projects = projects;
        self
    }

    /// The base.
    #[must_use]
    pub const fn base(&self) -> &Base {
        &self.base
    }

    /// The project rules merged in.
    #[must_use]
    pub fn projects(&self) -> &[ProjectRule] {
        &self.projects
    }

    /// The decision for `action`, taken by `agent`. The base's `deny` rules come first, since
    /// they are hard definitions no project loosens; then the rules of the project the action
    /// falls in, as Pedro approved them for it; then the rest of the base. The first rule that
    /// covers the agent and matches decides; when none does, Pedro decides.
    #[must_use]
    pub fn decide(&self, agent: AgentId, action: &Action) -> Decision {
        self.decide_for(agent, action, None)
    }

    /// The decision for `action`, taken by `agent` for `project`: only the rules of that
    /// project, or of a project holding it, come ahead of the base, as a session works in one
    /// project. Without a project, the rules of whichever project the action falls in apply.
    #[must_use]
    pub fn decide_for(
        &self,
        agent: AgentId,
        action: &Action,
        project: Option<&std::path::Path>,
    ) -> Decision {
        let path = action.path();
        let (denies, rest): (Vec<&Rule>, Vec<&Rule>) = self
            .base
            .rules
            .iter()
            .partition(|rule| rule.effect == Effect::Deny);
        let projects = self
            .projects
            .iter()
            .filter(|rule| project.is_none_or(|project| project.starts_with(&rule.project)))
            .filter(|project| {
                path.as_ref()
                    .is_some_and(|path| path.is_absolute() && path.starts_with(&project.project))
            })
            .map(|project| &project.rule);
        denies
            .into_iter()
            .chain(projects)
            .chain(rest)
            .find(|rule| rule.matches(agent, action))
            .map_or_else(
                || Decision::Ask(format!("no rule covers this {}", action.kind())),
                |rule| {
                    let reason = || {
                        rule.reason
                            .clone()
                            .unwrap_or_else(|| format!("a rule refuses this {}", action.kind()))
                    };
                    match rule.effect {
                        Effect::Allow => Decision::Allow,
                        Effect::Deny => Decision::Deny(reason()),
                        Effect::Ask => Decision::Ask(reason()),
                    }
                },
            )
    }
}

/// The guardrails a daemon decides from: its replica, the copy it keeps until the next sync.
///
/// A decision costs no network round trip. Replacing it takes effect on the next decision. Cheap
/// to clone; clones share one replica.
#[derive(Debug, Clone, Default)]
pub struct Replica(Arc<RwLock<Arc<Guardrails>>>);

impl Replica {
    /// A replica holding `guardrails`.
    #[must_use]
    pub fn new(guardrails: Guardrails) -> Self {
        Self(Arc::new(RwLock::new(Arc::new(guardrails))))
    }

    /// The guardrails as they are now.
    #[must_use]
    pub fn current(&self) -> Arc<Guardrails> {
        Arc::clone(&self.0.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Replace the guardrails, as of the next decision.
    pub fn replace(&self, guardrails: Guardrails) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(guardrails);
    }
}

impl From<Guardrails> for Replica {
    fn from(guardrails: Guardrails) -> Self {
        Self::new(guardrails)
    }
}

/// Whether `path` is absolute and has no `..` in it, as every resolved path is.
fn absolute_and_normalized(path: &std::path::Path) -> bool {
    path.is_absolute()
        && !path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
}

impl Rule {
    /// Why the rule cannot be kept as written, if it cannot: an `under` that is relative or not
    /// normalized would never match a resolved path, and an empty `command` would match every
    /// command.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        if let Some(under) = &self.under
            && !absolute_and_normalized(under)
        {
            return Some(format!(
                "{} is not an absolute, normalized path",
                under.display()
            ));
        }
        if self
            .command
            .as_ref()
            .is_some_and(|command| command.trim().is_empty())
        {
            return Some("the command is empty".into());
        }
        None
    }

    fn matches(&self, agent: AgentId, action: &Action) -> bool {
        let who = self.agents.is_empty() || self.agents.contains(&agent);
        let kind = self.actions.is_empty() || self.actions.contains(&action.kind());
        let under = self.under.as_ref().is_none_or(|root| {
            action
                .path()
                .is_some_and(|path| path.is_absolute() && path.starts_with(root))
        });
        let command = self.command.as_ref().is_none_or(|prefix| {
            action
                .command()
                .is_some_and(|command| starts_with_word(command.trim_start(), prefix))
        });
        let safe = self.effect != Effect::Allow
            || action
                .command()
                .is_none_or(|command| !command.contains(SHELL_CONTROL));
        who && kind && under && command && safe
    }
}

/// Whether `command` starts with `prefix` followed by the end or a space.
fn starts_with_word(command: &str, prefix: &str) -> bool {
    command
        .strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}
