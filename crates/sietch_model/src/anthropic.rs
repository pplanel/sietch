//! [`ModelProvider`] over Anthropic's Messages API, through `rig`. The only place `rig` appears.

use std::{collections::VecDeque, fmt};

use futures::{Stream, StreamExt, stream};
use rig_core::{
    completion::{CacheRetention, CompletionRequest, CompletionResponse, ToolDefinition},
    driver::Model,
    message::{
        self as rig, AssistantContent, AssistantMessage, CallId, ToolFunction, ToolName,
        ToolResultContent,
    },
    providers::anthropic::{Anthropic, Messages},
    streaming::{CompletionStream, Item, StreamEvent},
};
use secrecy::{ExposeSecret, SecretString};
use serde_json::json;

use crate::{
    CallReport, Message, ModelError, ModelEvent, ModelId, ModelProvider, ModelRequest, ModelStream,
    NativeTurn, ToolCall, Usage,
};

/// An Anthropic model, called with adaptive thinking whose reasoning comes back summarized.
#[derive(Clone)]
pub struct AnthropicModel {
    model: Model<Messages>,
    id: ModelId,
    max_tokens: u64,
}

impl AnthropicModel {
    /// The model `id`, authenticated by `api_key`, capping each reply at `max_tokens` output
    /// tokens. Never fails: a bad key or model surfaces on the first call.
    #[must_use]
    pub fn new(api_key: &SecretString, id: ModelId, max_tokens: u64) -> Self {
        let model = Anthropic::new(api_key.expose_secret()).completion(id.as_str());
        Self {
            model,
            id,
            max_tokens,
        }
    }
}

impl fmt::Debug for AnthropicModel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnthropicModel")
            .field("id", &self.id)
            .field("max_tokens", &self.max_tokens)
            .finish_non_exhaustive()
    }
}

impl ModelProvider for AnthropicModel {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        let completion = match completion_of(&request) {
            Ok(completion) => completion
                .additional_params(
                    json!({"thinking": {"type": "adaptive", "display": "summarized"}}),
                )
                .cache(CacheRetention::Short)
                .max_tokens(self.max_tokens),
            Err(error) => return stream::iter([Err(error)]).boxed(),
        };
        match self.model.stream(completion) {
            Ok(streamed) => relay(streamed, self.id.clone()).boxed(),
            Err(error) => stream::iter([Err(ModelError::Open(Box::new(error)))]).boxed(),
        }
    }
}

/// `request` as rig's: the system prompt, the tools, and the conversation, whose last message is
/// the prompt.
fn completion_of(request: &ModelRequest) -> Result<CompletionRequest, ModelError> {
    let mut messages = request
        .messages()
        .iter()
        .map(message_of)
        .collect::<Result<Vec<_>, _>>()?;
    let prompt = messages
        .pop()
        .ok_or_else(|| ModelError::Open("a call needs at least one message".into()))?;
    let tools = request
        .tools()
        .iter()
        .map(|tool| {
            let schema = serde_json::from_str(&tool.input_schema)
                .map_err(|error| ModelError::Open(Box::new(error)))?;
            Ok(ToolDefinition::new(
                tool_name(&tool.name)?,
                tool.description.clone(),
                schema,
            ))
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let mut completion = CompletionRequest::new(prompt).messages(messages);
    if !tools.is_empty() {
        completion = completion.tools(tools);
    }
    if let Some(system) = request.system() {
        completion = completion.preamble(system);
    }
    Ok(completion)
}

/// One of our messages as rig's. An assistant turn the provider encoded is replayed as it was,
/// so its signed reasoning goes back intact.
fn message_of(message: &Message) -> Result<rig::Message, ModelError> {
    match message {
        Message::User(text) => Ok(rig::Message::user(text)),
        Message::Assistant(turn) => {
            if let Some(native) = &turn.native {
                return serde_json::from_str(native.as_str())
                    .map_err(|error| ModelError::Open(Box::new(error)));
            }
            let mut content = Vec::new();
            if !turn.text.is_empty() {
                content.push(AssistantContent::text(&turn.text));
            }
            for call in &turn.tool_calls {
                // The input is what the model sent; one that is not JSON cannot be replayed.
                let arguments = serde_json::from_str(&call.input)
                    .map_err(|error| ModelError::Open(Box::new(error)))?;
                content.push(AssistantContent::ToolCall(rig::ToolCall::from_wire(
                    &call.id,
                    ToolFunction::new(tool_name(&call.name)?, arguments),
                )));
            }
            Ok(rig::Message::Assistant(AssistantMessage::new(content)))
        }
        Message::ToolResults(results) => results
            .iter()
            .map(|result| {
                Ok(rig::ToolResult {
                    call: CallId::from_wire(&result.call_id),
                    name: tool_name(&result.name)?,
                    content: vec![ToolResultContent::text(&result.content)],
                    is_error: result.is_error,
                })
            })
            .collect::<Result<Vec<_>, ModelError>>()
            .map(rig::Message::tool_results),
    }
}

fn tool_name(name: &str) -> Result<ToolName, ModelError> {
    ToolName::new(name).map_err(|error| ModelError::Open(Box::new(error)))
}

/// `streamed` as our events: text, reasoning and tool calls as they come, then the turn as the
/// provider encoded it and the report folded from its end. A failure ends the stream.
fn relay(
    streamed: CompletionStream,
    id: ModelId,
) -> impl Stream<Item = Result<ModelEvent, ModelError>> {
    enum Relay {
        Streaming(Box<CompletionStream>),
        Ending(VecDeque<Result<ModelEvent, ModelError>>),
    }
    stream::unfold(Relay::Streaming(Box::new(streamed)), move |state| {
        let id = id.clone();
        async move {
            match state {
                Relay::Ending(mut rest) => rest.pop_front().map(|item| (item, Relay::Ending(rest))),
                Relay::Streaming(mut streamed) => loop {
                    match streamed.next().await {
                        Some(Ok(item)) => {
                            if let Some(event) = event_of(item) {
                                return Some((Ok(event), Relay::Streaming(streamed)));
                            }
                        }
                        Some(Err(error)) => {
                            return Some((
                                Err(ModelError::Reply(Box::new(error))),
                                Relay::Ending(VecDeque::new()),
                            ));
                        }
                        None => {
                            let mut rest = ending(streamed.finish().await, id);
                            let first = rest.pop_front()?;
                            return Some((first, Relay::Ending(rest)));
                        }
                    }
                },
            }
        }
    })
}

/// The last events of a reply: the provider's encoding of the turn, when there is one, then the
/// report; or the failure.
fn ending(
    finished: Result<CompletionResponse, rig_core::ProviderError>,
    id: ModelId,
) -> VecDeque<Result<ModelEvent, ModelError>> {
    let response = match finished {
        Ok(response) => response,
        Err(error) => return VecDeque::from([Err(ModelError::Reply(Box::new(error)))]),
    };
    let mut events = VecDeque::new();
    if let Some(message) = response.message() {
        match serde_json::to_string(&message) {
            Ok(native) => events.push_back(Ok(ModelEvent::Native(NativeTurn::new(native)))),
            // The turn is then rebuilt from its text and calls on the next call; the report
            // still goes out, so the call is recorded.
            Err(error) => {
                tracing::warn!(%error, "could not encode the provider's turn; it will be rebuilt");
            }
        }
    }
    events.push_back(report_of(&response, id).map(ModelEvent::Finished));
    events
}

/// The event a rig stream item carries for us, if any: text and reasoning fragments, and complete
/// tool calls.
fn event_of(item: Item<StreamEvent>) -> Option<ModelEvent> {
    match item {
        Item::Event(StreamEvent::Text { text, .. }) => Some(ModelEvent::Text(text)),
        Item::Event(StreamEvent::Reasoning { text, .. }) => Some(ModelEvent::Reasoning(text)),
        Item::Event(StreamEvent::End {
            content: AssistantContent::ToolCall(call),
            ..
        }) => Some(ModelEvent::ToolCall(tool_call_of(&call))),
        Item::Event(_) => None,
        Item::Unknown(payload) => {
            tracing::debug!(
                ?payload,
                "ignoring a payload the Anthropic decoder does not model"
            );
            None
        }
    }
}

/// A complete rig tool call as ours: arguments that were not a JSON object are passed on as the
/// model sent them, for the tool to refuse.
fn tool_call_of(call: &rig::ToolCall) -> ToolCall {
    let input =
        call.function.invalid_arguments.clone().unwrap_or_else(|| {
            serde_json::Value::Object(call.function.arguments.clone()).to_string()
        });
    ToolCall {
        id: call.id.wire().into_owned(),
        name: call.function.name.as_str().to_owned(),
        input,
    }
}

fn report_of(response: &CompletionResponse, model: ModelId) -> Result<CallReport, ModelError> {
    if let Some(reason) = &response.error {
        return Err(ModelError::Failed {
            reason: reason.clone(),
        });
    }
    Ok(CallReport {
        model,
        usage: usage_of(&response.usage)?,
        reasoning: response.reasoning(),
    })
}

/// rig's counts split into disjoint billing buckets: rig's `input_tokens` includes the cache reads
/// and writes. An unreported cache counter means no cache traffic.
fn usage_of(usage: &rig_core::completion::Usage) -> Result<Usage, ModelError> {
    let input = usage
        .input_tokens
        .ok_or(ModelError::MissingUsage("input tokens"))?;
    let output_tokens = usage
        .output_tokens
        .ok_or(ModelError::MissingUsage("output tokens"))?;
    let cache_read_tokens = usage.cached_input_tokens.unwrap_or(0);
    let cache_write_tokens = usage.cache_creation_input_tokens.unwrap_or(0);
    let input_tokens = input
        .checked_sub(cache_read_tokens)
        .and_then(|rest| rest.checked_sub(cache_write_tokens))
        .ok_or(ModelError::InconsistentUsage)?;
    Ok(Usage {
        input_tokens,
        output_tokens,
        cache_read_tokens,
        cache_write_tokens,
    })
}

#[cfg(test)]
mod tests {
    use rig_core::completion::Usage as RigUsage;

    use super::*;

    fn rig_usage(input: u64, output: u64, read: Option<u64>, write: Option<u64>) -> RigUsage {
        let mut usage = RigUsage::new();
        usage.input_tokens = Some(input);
        usage.output_tokens = Some(output);
        usage.cached_input_tokens = read;
        usage.cache_creation_input_tokens = write;
        usage
    }

    #[test]
    fn usage_splits_cache_traffic_out_of_input() {
        let usage = usage_of(&rig_usage(1_000, 200, Some(600), Some(300))).unwrap();
        assert_eq!(
            usage,
            Usage {
                input_tokens: 100,
                output_tokens: 200,
                cache_read_tokens: 600,
                cache_write_tokens: 300,
            }
        );
    }

    #[test]
    fn unreported_cache_counters_are_zero() {
        let usage = usage_of(&rig_usage(50, 7, None, None)).unwrap();
        assert_eq!(usage.input_tokens, 50);
        assert_eq!(usage.cache_read_tokens, 0);
        assert_eq!(usage.cache_write_tokens, 0);
    }

    #[test]
    fn missing_token_counts_are_an_error() {
        assert!(matches!(
            usage_of(&RigUsage::new()),
            Err(ModelError::MissingUsage("input tokens"))
        ));
    }

    #[test]
    fn cache_counts_above_input_are_an_error() {
        assert!(matches!(
            usage_of(&rig_usage(10, 1, Some(20), None)),
            Err(ModelError::InconsistentUsage)
        ));
    }

    #[test]
    fn text_and_reasoning_fragments_become_events() {
        let item = |value| serde_json::from_value::<Item<StreamEvent>>(value).unwrap();
        assert_eq!(
            event_of(item(
                json!({"item": "event", "value": {"event": "text", "part": 0, "text": "hi"}})
            )),
            Some(ModelEvent::Text("hi".into()))
        );
        assert_eq!(
            event_of(item(
                json!({"item": "event", "value": {"event": "reasoning", "part": 1, "text": "hm"}})
            )),
            Some(ModelEvent::Reasoning("hm".into()))
        );
        assert_eq!(
            event_of(item(
                json!({"item": "event", "value": {"event": "start", "part": 0, "kind": "text"}})
            )),
            None
        );
    }

    #[test]
    fn a_native_turn_is_replayed_as_the_provider_encoded_it() {
        let original = rig::Message::assistant("thinking, then text");
        let turn = crate::AssistantTurn {
            text: "ignored when native".into(),
            tool_calls: Vec::new(),
            native: Some(NativeTurn::new(serde_json::to_string(&original).unwrap())),
        };
        assert_eq!(message_of(&Message::Assistant(turn)).unwrap(), original);
    }

    #[test]
    fn tool_results_answer_their_calls_by_id() {
        let results = Message::ToolResults(vec![crate::ToolResult {
            call_id: "toolu_1".into(),
            name: "read".into(),
            content: "refused".into(),
            is_error: true,
        }]);
        let message = message_of(&results).unwrap();
        assert!(
            matches!(
                &message,
                rig::Message::User { content } if matches!(
                    content.as_slice(),
                    [rig::UserContent::ToolResult(result)]
                        if result.call.wire() == "toolu_1" && result.is_error
                )
            ),
            "{message:?}"
        );
    }

    #[test]
    fn a_tool_with_an_invalid_schema_does_not_open_the_call() {
        let request = ModelRequest::new("hi").with_tools(vec![crate::ToolSpec {
            name: "read".into(),
            description: "read a file".into(),
            input_schema: "not json".into(),
        }]);
        assert!(matches!(completion_of(&request), Err(ModelError::Open(_))));
    }
}
