use std::{
    collections::VecDeque,
    sync::{Mutex, PoisonError},
};

use futures::{FutureExt, future::BoxFuture};

use crate::{Speech, SpeechError, SpeechProvider, SpeechRequest};

/// A fake voice that answers each request with the next result of its script, for tests. A
/// request past the end of the script fails with [`SpeechError::NoAudio`].
#[derive(Debug, Default)]
pub struct ScriptedSpeech {
    replies: Mutex<VecDeque<Result<Speech, SpeechError>>>,
    requests: Mutex<Vec<SpeechRequest>>,
}

impl ScriptedSpeech {
    /// A voice with nothing scripted yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Script the result of the next unscripted request.
    #[must_use]
    pub fn reply(self, result: Result<Speech, SpeechError>) -> Self {
        self.replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(result);
        self
    }

    /// Every request the voice received, in order.
    #[must_use]
    pub fn requests(&self) -> Vec<SpeechRequest> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl SpeechProvider for ScriptedSpeech {
    fn speak(&self, request: SpeechRequest) -> BoxFuture<'_, Result<Speech, SpeechError>> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request);
        let reply = self
            .replies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop_front()
            .unwrap_or(Err(SpeechError::NoAudio));
        futures::future::ready(reply).boxed()
    }
}

#[cfg(test)]
mod tests {
    use sietch_model::{ModelId, Usage};

    use super::*;
    use crate::Audio;

    fn spoken(data: &str) -> Speech {
        Speech {
            audio: Audio::new("audio/wav", data),
            model: ModelId::parse("scripted").unwrap(),
            usage: Usage::default(),
        }
    }

    #[tokio::test]
    async fn replays_each_reply_in_order_and_records_requests() {
        let voice = ScriptedSpeech::new()
            .reply(Ok(spoken("one")))
            .reply(Ok(spoken("two")));

        let first = voice.speak(SpeechRequest::new("a")).await.unwrap();
        let second = voice
            .speak(SpeechRequest::new("b").with_style("calm"))
            .await
            .unwrap();

        assert_eq!(first, spoken("one"));
        assert_eq!(second, spoken("two"));
        assert_eq!(
            voice.requests(),
            vec![
                SpeechRequest::new("a"),
                SpeechRequest::new("b").with_style("calm")
            ]
        );
    }

    #[tokio::test]
    async fn a_request_past_the_script_fails() {
        let voice = ScriptedSpeech::new();
        let got = voice.speak(SpeechRequest::new("a")).await;
        assert!(matches!(got, Err(SpeechError::NoAudio)));
    }
}
