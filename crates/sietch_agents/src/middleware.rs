//! The middleware: hooks before and after a turn and a tool, where modules such as the guardrails
//! extend the loop without changing it.

use std::fmt;

use futures::future::{self, BoxFuture, FutureExt as _};
use sietch_common::AgentId;
use sietch_guardrails::Decision;
use sietch_model::{CallReport, ToolCall, ToolResult};
use sietch_tools::Tools;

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

/// The guardrails as a hook: each tool call is judged, on where it really lands, before it runs.
/// The agent installs it with its tools, so tools never run unguarded. Until the approval queue
/// exists (ticket 06), an action only Pedro can decide is refused.
#[derive(Debug, Clone)]
pub struct GuardrailsHook {
    tools: Tools,
}

impl GuardrailsHook {
    /// The hook judging calls to `tools` with their guardrails.
    pub const fn new(tools: Tools) -> Self {
        Self { tools }
    }
}

impl Hook for GuardrailsHook {
    fn before_tool<'a>(&'a self, _agent: AgentId, call: &'a ToolCall) -> BoxFuture<'a, Verdict> {
        async move {
            // The guardrails judge actions on a machine; the agent's own tools, such as its
            // diary, are not such actions.
            if !Tools::is_base_tool(&call.name) {
                return Verdict::Proceed;
            }
            match self.tools.judge(call).await {
                Decision::Allow => Verdict::Proceed,
                Decision::Deny(reason) => {
                    Verdict::Refuse(format!("refused by the guardrails: {reason}"))
                }
                Decision::Ask(reason) => Verdict::Refuse(format!(
                    "needs Pedro's approval, which cannot be asked yet: {reason}"
                )),
            }
        }
        .boxed()
    }
}
