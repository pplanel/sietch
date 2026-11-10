use serde::{Deserialize, Serialize};
use sietch_common::ToolCall;
use sietch_observability::CallRecord;

use super::ApprovalId;

/// How a tool call ended. `existing`: the `outcome` of the daemon's `tool` event, from the agents'
/// `ToolOutcome` (`Ran`, `Failed`, `Refused(reason)`), which does not serialize; on the wire the
/// reason is its own field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// It ran and succeeded.
    Ran,
    /// It ran and failed.
    Failed,
    /// It did not run: the guardrails, or Pedro, refused it.
    Refused,
}

/// One thing that happens during a turn, in order. The turn ends with `done` or `error`.
///
/// Over SSE the tag is the `event:` name and the rest is the `data:` JSON; this type is the two
/// merged into one object (`{"event": "text", "text": "..."}`).
///
/// `existing`: `text`, `reasoning`, `done` and `error`. The daemon also sends one `tool` event
/// (`name`, `outcome`, `reason`) after a whole round of calls has run; `tool_started` and
/// `tool_finished` replace it. `proposed`: `tool_started`, `tool_finished`, `approval_requested`
/// and `call`, which the Chat and Activity views need and the stream lacks today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum TurnEvent {
    /// A fragment of the answer.
    Text {
        /// The fragment.
        text: String,
    },
    /// A fragment of the agent's summarized reasoning.
    Reasoning {
        /// The fragment.
        text: String,
    },
    /// A tool call began (`proposed`). It is the model's own [`ToolCall`]: its `id` names the call
    /// in the events that follow, and `input` is the JSON text the model gave.
    ToolStarted {
        /// The call.
        call: ToolCall,
    },
    /// A tool call ended (`proposed`).
    ToolFinished {
        /// The `id` of the call that ended.
        call: String,
        /// How it ended.
        outcome: Outcome,
        /// What it printed or returned, cut at 30,000 characters.
        output: String,
        /// Why it did not run or failed, when it did not succeed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        /// How long it took.
        duration_ms: u64,
    },
    /// A call waits for Pedro (`proposed`): the turn stalls until the approval is answered; today
    /// the stream just goes quiet.
    ApprovalRequested {
        /// The approval in the queue.
        approval: ApprovalId,
        /// The `id` of the call that waits.
        call: String,
    },
    /// One model call finished (`proposed`): the ledger's record of it, with its tokens, cache use,
    /// model, cost and summarized reasoning. The daemon makes it (`AnswerEvent::Call`) and drops
    /// it.
    Call(CallRecord),
    /// The turn ended.
    Done,
    /// The turn broke; nothing follows.
    Error {
        /// What went wrong.
        error: String,
    },
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_existing_events_keep_their_names_and_data() {
        let text = TurnEvent::Text {
            text: "hello".to_owned(),
        };
        assert_eq!(
            serde_json::to_value(&text).expect("serializes"),
            json!({"event": "text", "text": "hello"})
        );
        assert_eq!(
            serde_json::to_value(TurnEvent::Done).expect("serializes"),
            json!({"event": "done"})
        );
        assert_eq!(
            serde_json::to_value(TurnEvent::Error {
                error: "boom".to_owned()
            })
            .expect("serializes"),
            json!({"event": "error", "error": "boom"})
        );
    }

    #[test]
    fn a_started_call_is_the_models_tool_call() {
        let call = ToolCall {
            id: "toolu_1".to_owned(),
            name: "shell".to_owned(),
            input: r#"{"command":"cargo test","cwd":"/work"}"#.to_owned(),
        };
        let event = TurnEvent::ToolStarted { call };
        let json = serde_json::to_value(&event).expect("serializes");
        assert_eq!(
            json,
            json!({
                "event": "tool_started",
                "call": {"id": "toolu_1", "name": "shell", "input": "{\"command\":\"cargo test\",\"cwd\":\"/work\"}"},
            })
        );
        assert_eq!(
            serde_json::from_value::<TurnEvent>(json).expect("parses"),
            event
        );
    }

    #[test]
    fn a_finished_call_has_its_json_shape() {
        let event = TurnEvent::ToolFinished {
            call: "toolu_1".to_owned(),
            outcome: Outcome::Refused,
            output: String::new(),
            reason: Some("Pedro said no".to_owned()),
            duration_ms: 0,
        };
        let json = serde_json::to_value(&event).expect("serializes");
        assert_eq!(
            json,
            json!({
                "event": "tool_finished", "call": "toolu_1", "outcome": "refused",
                "output": "", "reason": "Pedro said no", "duration_ms": 0,
            })
        );
        assert_eq!(
            serde_json::from_value::<TurnEvent>(json).expect("parses"),
            event
        );
    }

    #[test]
    fn a_model_call_is_the_ledgers_record() {
        // The shape `ledger.jsonl` writes, with the event tag beside it.
        let json = json!({
            "event": "call",
            "query": "00000000-0000-4000-8000-000000000003",
            "agent": "liet",
            "session": "00000000-0000-4000-8000-000000000001",
            "at": 1_794_000_000_000_u64,
            "model": "claude-opus-5-5",
            "usage": {
                "input_tokens": 1200, "output_tokens": 340,
                "cache_read_tokens": 9000, "cache_write_tokens": 0,
            },
            "cost": 85_000_000_000_u64,
            "reasoning": "start with the manifest",
        });
        let event: TurnEvent = serde_json::from_value(json.clone()).expect("parses");
        assert!(
            matches!(event, TurnEvent::Call(_)),
            "a `call` event reads as a record"
        );
        if let TurnEvent::Call(record) = &event {
            assert_eq!(record.usage.cache_read_tokens, 9000);
            assert_eq!(record.cost.to_string(), "$0.085000000000");
        }
        assert_eq!(serde_json::to_value(&event).expect("serializes"), json);
    }
}
