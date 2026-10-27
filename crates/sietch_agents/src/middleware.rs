//! The middleware: hooks before and after a turn and a tool, where modules such as the guardrails
//! extend the loop without changing it.

use std::fmt;

use futures::future::{self, BoxFuture, FutureExt as _};
use sietch_approvals::{Answer, Approvals};
use sietch_common::{AgentId, error_chain};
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

/// How much of a tool call's input an approval shows Pedro.
const SHOWN_INPUT: usize = 500;

/// The guardrails as a hook: each base tool call is judged before it runs.
///
/// The judgement is on where the call really lands. The agent runs this hook ahead of every
/// other whenever it has tools, so tools never run unguarded. What only Pedro can decide goes to
/// the approval queue and waits for his answer; without a queue, it is refused.
#[derive(Debug, Clone)]
pub struct GuardrailsHook {
    tools: Tools,
    approvals: Option<Approvals>,
}

impl GuardrailsHook {
    /// The hook judging calls to `tools` with their guardrails, asking Pedro through `approvals`.
    #[must_use]
    pub const fn new(tools: Tools, approvals: Option<Approvals>) -> Self {
        Self { tools, approvals }
    }

    async fn ask(&self, agent: AgentId, call: &ToolCall, reason: String) -> Verdict {
        let Some(approvals) = &self.approvals else {
            return Verdict::Refuse(format!(
                "needs Pedro's approval, which cannot be asked here: {reason}"
            ));
        };
        let mut input = call.input.clone();
        if input.len() > SHOWN_INPUT {
            let mut cut = SHOWN_INPUT;
            while !input.is_char_boundary(cut) {
                cut -= 1;
            }
            input.truncate(cut);
            input.push('…');
        }
        match approvals
            .ask(agent, format!("{} {input}", call.name), reason)
            .await
        {
            Ok(Answer::Approved) => Verdict::Proceed,
            Ok(Answer::Refused(why)) => Verdict::Refuse(format!("Pedro refused: {why}")),
            Ok(Answer::TimedOut) => {
                Verdict::Refuse("Pedro did not answer in time; it waits in his queue".into())
            }
            Err(error) => Verdict::Refuse(format!("could not ask Pedro: {}", error_chain(&error))),
        }
    }
}

impl Hook for GuardrailsHook {
    fn before_tool<'a>(&'a self, agent: AgentId, call: &'a ToolCall) -> BoxFuture<'a, Verdict> {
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
                Decision::Ask(reason) => self.ask(agent, call, reason).await,
            }
        }
        .boxed()
    }
}
