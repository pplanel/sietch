use std::{
    collections::VecDeque,
    sync::{Mutex, PoisonError},
};

use futures::{StreamExt, stream};

use crate::{ModelError, ModelEvent, ModelProvider, ModelRequest, ModelStream};

/// A fake model that answers each call with the next reply of its script, for tests. A call past
/// the end of the script fails with [`ModelError::Reply`].
#[derive(Debug, Default)]
pub struct ScriptedModel {
    replies: Mutex<VecDeque<Vec<Result<ModelEvent, ModelError>>>>,
    requests: Mutex<Vec<ModelRequest>>,
}

impl ScriptedModel {
    /// A model with no reply scripted yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Script the reply to the next unscripted call: `items` in order, then the end.
    #[must_use]
    pub fn reply(self, items: impl IntoIterator<Item = Result<ModelEvent, ModelError>>) -> Self {
        self.replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(items.into_iter().collect());
        self
    }

    /// Every request the model received, in order.
    #[must_use]
    pub fn requests(&self) -> Vec<ModelRequest> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl ModelProvider for ScriptedModel {
    fn stream(&self, request: ModelRequest) -> ModelStream {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        let reply = self
            .replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or_else(|| {
                vec![Err(ModelError::Reply(
                    "the script has no more replies".into(),
                ))]
            });
        stream::iter(reply).boxed()
    }
}

#[cfg(test)]
mod tests {
    use futures::TryStreamExt;

    use super::*;
    use crate::{CallReport, ModelId, Usage};

    fn finished() -> ModelEvent {
        ModelEvent::Finished(CallReport {
            model: ModelId::parse("scripted").unwrap(),
            usage: Usage::default(),
            reasoning: String::new(),
        })
    }

    #[tokio::test]
    async fn replays_each_reply_in_order_and_records_requests() {
        let model = ScriptedModel::new()
            .reply([Ok(ModelEvent::Text("one".into())), Ok(finished())])
            .reply([Ok(ModelEvent::Text("two".into())), Ok(finished())]);

        let first: Vec<_> = model
            .stream(ModelRequest::new("a"))
            .try_collect()
            .await
            .unwrap();
        let second: Vec<_> = model
            .stream(ModelRequest::new("b"))
            .try_collect()
            .await
            .unwrap();

        assert_eq!(first, vec![ModelEvent::Text("one".into()), finished()]);
        assert_eq!(second, vec![ModelEvent::Text("two".into()), finished()]);
        assert_eq!(
            model.requests(),
            vec![ModelRequest::new("a"), ModelRequest::new("b")]
        );
    }

    #[tokio::test]
    async fn a_call_past_the_script_fails() {
        let model = ScriptedModel::new();
        let reply: Result<Vec<_>, _> = model.stream(ModelRequest::new("a")).try_collect().await;
        assert!(matches!(reply, Err(ModelError::Reply(_))));
    }
}
