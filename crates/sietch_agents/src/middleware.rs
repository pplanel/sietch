//! The middleware: hooks before and after a turn and a tool, where modules such as the guardrails
//! extend the loop without changing it.

use std::{fmt, path::Path};

use futures::future::{self, BoxFuture, FutureExt as _};
use sietch_approvals::{Answer, Approvals};
use sietch_common::{AgentId, error_chain};
use sietch_guardrails::Decision;
use sietch_model::{CallReport, ToolCall, ToolResult};
use sietch_tools::{Prepared, Tools};

/// What a hook says about a tool call before it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// It may run, as far as this hook is concerned.
    Proceed,
    /// It must not run; the agent is told why.
    Refuse(String),
}

/// A point where a module plugs into the agent's loop. Every method has a default that does
/// nothing, so a hook implements only what it needs.
pub trait Hook: Send + Sync + fmt::Debug {
    /// Before each model call of `agent`'s turn.
    fn before_turn(&self, _agent: AgentId) -> BoxFuture<'_, ()> {
        future::ready(()).boxed()
    }

    /// After each model call, with what it consumed.
    fn after_turn<'a>(&'a self, _agent: AgentId, _report: &'a CallReport) -> BoxFuture<'a, ()> {
        future::ready(()).boxed()
    }

    /// Before a tool call runs. The first hook that refuses stops it.
    fn before_tool<'a>(&'a self, _agent: AgentId, _call: &'a ToolCall) -> BoxFuture<'a, Verdict> {
        future::ready(Verdict::Proceed).boxed()
    }

    /// After a tool call ran or was refused, with its result.
    fn after_tool<'a>(
        &'a self,
        _agent: AgentId,
        _call: &'a ToolCall,
        _result: &'a ToolResult,
    ) -> BoxFuture<'a, ()> {
        future::ready(()).boxed()
    }
}

/// The guardrails, run by the agent's loop ahead of every hook for each base tool call: the call
/// is prepared once (its path resolved), judged for the turn's `project`, and, when only Pedro
/// can decide, put to him through `approvals` with the very action that will run. What comes
/// back is the call to run, or why it may not.
pub async fn guard(
    tools: &Tools,
    approvals: Option<&Approvals>,
    agent: AgentId,
    call: &ToolCall,
    project: Option<&Path>,
) -> Result<Prepared, String> {
    let prepared = tools
        .prepare(call)
        .await
        .map_err(|error| format!("refused by the guardrails: {error}"))?;
    let decision = tools.judge_prepared(agent, &prepared, project);
    settle(decision, approvals, agent, Tools::describe(&prepared))
        .await
        .map(|()| prepared)
}

/// Settle `decision` on the action `described`: allowed, refused, or, when only Pedro can decide,
/// put to him through `approvals`. What comes back is whether it may run, or why not.
pub async fn settle(
    decision: Decision,
    approvals: Option<&Approvals>,
    agent: AgentId,
    described: String,
) -> Result<(), String> {
    match decision {
        Decision::Allow => Ok(()),
        Decision::Deny(reason) => Err(format!("refused by the guardrails: {reason}")),
        Decision::Ask(reason) => {
            let Some(approvals) = approvals else {
                return Err(format!(
                    "needs Pedro's approval, which cannot be asked here: {reason}"
                ));
            };
            match approvals.ask(agent, described, reason).await {
                Ok(Answer::Approved) => Ok(()),
                Ok(Answer::Refused(why)) => Err(format!("Pedro refused: {why}")),
                Ok(Answer::TimedOut) => {
                    Err("Pedro did not answer in time; the action was not taken".into())
                }
                Err(error) => Err(format!("could not ask Pedro: {}", error_chain(&error))),
            }
        }
    }
}
