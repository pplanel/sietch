//! Guardrails, a primitive: the hard definitions of what an agent may do, decided in code before
//! any action runs (ADR 0004). A base of rules answers yes, no or ask for each action.

mod action;
mod base;

pub use action::{Action, ActionKind};
pub use base::{Base, Decision, Effect, Guardrails, GuardrailsError, ProjectRule, Replica, Rule};
