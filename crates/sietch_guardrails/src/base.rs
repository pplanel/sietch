//! The guardrails base: ordered rules, the first that matches decides.

use std::path::PathBuf;

use serde::Deserialize;

use crate::Action;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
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
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// What happens to a matching action.
    pub effect: Effect,
    /// The kinds of action it covers (`read`, `write`, `list`, `search`, `run`); every kind when
    /// empty.
    #[serde(default)]
    pub actions: Vec<String>,
    /// The action's path must sit under this one.
    #[serde(default)]
    pub under: Option<PathBuf>,
    /// For `run`: the command must start with this text, as a whole word.
    #[serde(default)]
    pub command: Option<String>,
    /// Why, shown to the agent when the rule denies or asks.
    #[serde(default)]
    pub reason: Option<String>,
}

/// The guardrails: a base of rules, read in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Guardrails {
    rules: Vec<Rule>,
}

/// Why a guardrails base could not be read.
#[derive(Debug, thiserror::Error)]
pub enum GuardrailsError {
    /// The base is not valid JSON of rules.
    #[error("invalid guardrails base")]
    Parse(#[source] serde_json::Error),
}

impl Guardrails {
    /// The guardrails with `rules`, read in order.
    #[must_use]
    pub const fn new(rules: Vec<Rule>) -> Self {
        Self { rules }
    }

    /// The guardrails from a JSON base: `{"rules": [...]}`.
    ///
    /// # Errors
    /// [`GuardrailsError::Parse`] when `json` is not such a base.
    pub fn from_json(json: &str) -> Result<Self, GuardrailsError> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Base {
            rules: Vec<Rule>,
        }
        let base: Base = serde_json::from_str(json).map_err(GuardrailsError::Parse)?;
        Ok(Self::new(base.rules))
    }

    /// The decision for `action`: the first rule that matches decides. When none does, Pedro
    /// decides.
    #[must_use]
    pub fn decide(&self, action: &Action) -> Decision {
        self.rules
            .iter()
            .find(|rule| rule.matches(action))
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

impl Rule {
    fn matches(&self, action: &Action) -> bool {
        let kind = self.actions.is_empty() || self.actions.iter().any(|kind| kind == action.kind());
        let under = self.under.as_ref().is_none_or(|root| {
            action
                .paths()
                .iter()
                .all(|path| path.is_absolute() && path.starts_with(root))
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
        kind && under && command && safe
    }
}

/// Whether `command` starts with `prefix` followed by the end or a space.
fn starts_with_word(command: &str, prefix: &str) -> bool {
    command
        .strip_prefix(prefix)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}
