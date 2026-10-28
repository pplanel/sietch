//! [`ModelProvider`] over Anthropic's Messages API, through `rig`. The only place `rig` appears.

use std::fmt;

use futures::{Stream, StreamExt, stream};
use rig_core::{
    completion::{CacheRetention, CompletionRequest, CompletionResponse},
    driver::Model,
    providers::anthropic::{Anthropic, Messages},
    streaming::{CompletionStream, Item, StreamEvent},
};
use secrecy::{ExposeSecret, SecretString};
use serde_json::json;

use crate::{
    CallReport, ModelError, ModelEvent, ModelId, ModelProvider, ModelRequest, ModelStream, Usage,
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
        let mut completion = CompletionRequest::new(request.prompt())
            .additional_params(json!({"thinking": {"type": "adaptive", "display": "summarized"}}))
            .cache(CacheRetention::Short)
            .max_tokens(self.max_tokens);
        if let Some(system) = request.system() {
            completion = completion.preamble(system);
        }
        match self.model.stream(completion) {
            Ok(streamed) => relay(streamed, self.id.clone()).boxed(),
            Err(error) => stream::iter([Err(ModelError::Open(Box::new(error)))]).boxed(),
        }
    }
}

/// `streamed` as our events: its text and reasoning fragments, then the report folded from its
/// end. A failure ends the stream.
fn relay(
    streamed: CompletionStream,
    id: ModelId,
) -> impl Stream<Item = Result<ModelEvent, ModelError>> {
    stream::unfold(Some(streamed), move |state| {
        let id = id.clone();
        async move {
            let mut streamed = state?;
            loop {
                match streamed.next().await {
                    Some(Ok(item)) => {
                        if let Some(event) = event_of(item) {
                            return Some((Ok(event), Some(streamed)));
                        }
                    }
                    Some(Err(error)) => {
                        return Some((Err(ModelError::Reply(Box::new(error))), None));
                    }
                    None => {
                        let report = streamed
                            .finish()
                            .await
                            .map_err(|error| ModelError::Reply(Box::new(error)))
                            .and_then(|response| report_of(&response, id));
                        return Some((report.map(ModelEvent::Finished), None));
                    }
                }
            }
        }
    })
}

/// The event a rig stream item carries for us, if any: only text and reasoning fragments.
fn event_of(item: Item<StreamEvent>) -> Option<ModelEvent> {
    match item {
        Item::Event(StreamEvent::Text { text, .. }) => Some(ModelEvent::Text(text)),
        Item::Event(StreamEvent::Reasoning { text, .. }) => Some(ModelEvent::Reasoning(text)),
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
}
