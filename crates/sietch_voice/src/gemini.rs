use std::{fmt, time::Duration};

use futures::{FutureExt, future::BoxFuture};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use sietch_model::{ModelId, Usage};

use crate::{Audio, Speech, SpeechError, SpeechProvider, SpeechRequest, VoiceId};

/// Google's Interactions endpoint, which speaks with a saved voice.
const ENDPOINT: &str = "https://generativelanguage.googleapis.com/v1beta/interactions";

/// How long a reply may take; a long line takes several seconds to synthesize.
const TIMEOUT: Duration = Duration::from_secs(120);

/// Speech through Gemini's text-to-speech, in a voice saved with Google's voice design.
pub struct GeminiSpeech {
    client: reqwest::Client,
    api_key: SecretString,
    model: ModelId,
    voice: VoiceId,
    endpoint: String,
}

impl GeminiSpeech {
    /// Speak with `model` in the saved `voice`, billed to `api_key`. Never fails: a bad key, model
    /// or voice surfaces on the first call.
    #[must_use]
    pub fn new(api_key: SecretString, model: ModelId, voice: VoiceId) -> Self {
        Self {
            client: reqwest::Client::new(),
            api_key,
            model,
            voice,
            endpoint: ENDPOINT.to_owned(),
        }
    }

    /// This provider calling `endpoint` instead of Google's, such as a local fake in tests.
    #[must_use]
    pub fn with_endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = endpoint.into();
        self
    }

    async fn call(&self, request: SpeechRequest) -> Result<Speech, SpeechError> {
        let reply: Reply = self
            .client
            .post(&self.endpoint)
            .header("x-goog-api-key", self.api_key.expose_secret())
            .timeout(TIMEOUT)
            .json(&body(&self.model, &self.voice, &request))
            .send()
            .await
            .map_err(|error| SpeechError::Request(error.into()))?
            .json()
            .await
            .map_err(|error| SpeechError::Request(error.into()))?;
        speech(reply, &self.model)
    }
}

impl fmt::Debug for GeminiSpeech {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeminiSpeech")
            .field("model", &self.model)
            .field("voice", &self.voice)
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

impl SpeechProvider for GeminiSpeech {
    fn speak(&self, request: SpeechRequest) -> BoxFuture<'_, Result<Speech, SpeechError>> {
        self.call(request).boxed()
    }
}

/// The request body: one user turn holding the text and its style, answered in audio by `voice`.
fn body<'a>(model: &'a ModelId, voice: &'a VoiceId, request: &'a SpeechRequest) -> Body<'a> {
    Body {
        model: model.as_str(),
        input: [Turn {
            kind: "user_input",
            content: [Part {
                kind: "text",
                text: request.text(),
                annotations: request
                    .style()
                    .map(|style| Annotation {
                        kind: "speech_metadata",
                        style,
                    })
                    .into_iter()
                    .collect(),
            }],
        }],
        response_format: Format { kind: "audio" },
        generation_config: GenerationConfig {
            speech_config: [VoiceRef {
                voice: voice.as_str(),
            }],
        },
    }
}

/// The speech in `reply`: its last audio and its billed tokens, or why there is none.
fn speech(reply: Reply, model: &ModelId) -> Result<Speech, SpeechError> {
    if let Some(error) = reply.error {
        return Err(SpeechError::Refused {
            message: error.message,
        });
    }
    let audio = reply
        .steps
        .into_iter()
        .filter(|step| step.kind == "model_output")
        .flat_map(|step| step.content)
        .filter_map(|content| match content {
            Content {
                kind,
                data: Some(data),
                mime_type: Some(mime_type),
            } if kind == "audio" && !data.is_empty() => Some(Audio::new(mime_type, data)),
            Content { .. } => None,
        })
        .next_back()
        .ok_or(SpeechError::NoAudio)?;
    let usage = reply.usage.ok_or(SpeechError::MissingUsage)?;
    let cached = usage.cached.min(usage.input);
    Ok(Speech {
        audio,
        model: model.clone(),
        usage: Usage {
            input_tokens: usage.input - cached,
            output_tokens: usage.output,
            cache_read_tokens: cached,
            cache_write_tokens: 0,
        },
    })
}

#[derive(Debug, Serialize)]
struct Body<'a> {
    model: &'a str,
    input: [Turn<'a>; 1],
    response_format: Format,
    generation_config: GenerationConfig<'a>,
}

#[derive(Debug, Serialize)]
struct Turn<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    content: [Part<'a>; 1],
}

#[derive(Debug, Serialize)]
struct Part<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    text: &'a str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    annotations: Vec<Annotation<'a>>,
}

#[derive(Debug, Serialize)]
struct Annotation<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    style: &'a str,
}

#[derive(Debug, Serialize)]
struct Format {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Debug, Serialize)]
struct GenerationConfig<'a> {
    speech_config: [VoiceRef<'a>; 1],
}

#[derive(Debug, Serialize)]
struct VoiceRef<'a> {
    voice: &'a str,
}

#[derive(Debug, Deserialize)]
struct Reply {
    #[serde(default)]
    error: Option<ReplyError>,
    #[serde(default)]
    steps: Vec<Step>,
    #[serde(default)]
    usage: Option<ReplyUsage>,
}

#[derive(Debug, Deserialize)]
struct ReplyError {
    message: String,
}

#[derive(Debug, Deserialize)]
struct Step {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    content: Vec<Content>,
}

#[derive(Debug, Deserialize)]
struct Content {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    data: Option<String>,
    #[serde(default)]
    mime_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ReplyUsage {
    #[serde(default, rename = "total_input_tokens")]
    input: u64,
    #[serde(default, rename = "total_output_tokens")]
    output: u64,
    #[serde(default, rename = "total_cached_tokens")]
    cached: u64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn model() -> ModelId {
        ModelId::parse("gemini-3.8-flash-tts").unwrap()
    }

    fn reply(value: serde_json::Value) -> Reply {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn the_body_asks_the_saved_voice_for_audio_with_the_style() {
        let voice = VoiceId::parse("voice_01c5h9b02757").unwrap();
        let request = SpeechRequest::new("Oi, gato.").with_style("soft mineira accent");
        let sent = serde_json::to_value(body(&model(), &voice, &request)).unwrap();
        assert_eq!(
            sent,
            json!({
                "model": "gemini-3.8-flash-tts",
                "input": [{"type": "user_input", "content": [{"type": "text", "text": "Oi, gato.",
                    "annotations": [{"type": "speech_metadata", "style": "soft mineira accent"}]}]}],
                "response_format": {"type": "audio"},
                "generation_config": {"speech_config": [{"voice": "voice_01c5h9b02757"}]}
            })
        );
    }

    #[test]
    fn without_a_style_the_body_carries_no_annotation() {
        let voice = VoiceId::parse("v").unwrap();
        let request = SpeechRequest::new("Oi.");
        let sent = serde_json::to_value(body(&model(), &voice, &request)).unwrap();
        assert!(sent["input"][0]["content"][0].get("annotations").is_none());
    }

    #[test]
    fn a_reply_gives_its_last_audio_and_its_tokens() {
        let got = speech(
            reply(json!({
                "usage": {"total_input_tokens": 5, "total_output_tokens": 30, "total_cached_tokens": 2},
                "steps": [{"type": "model_output", "content": [
                    {"type": "audio", "mime_type": "audio/wav", "data": "first"},
                    {"type": "audio", "mime_type": "audio/wav", "data": "UklGR"}
                ]}]
            })),
            &model(),
        )
        .unwrap();
        assert_eq!(got.audio, Audio::new("audio/wav", "UklGR"));
        assert_eq!(got.model, model());
        assert_eq!(
            got.usage,
            Usage {
                input_tokens: 3,
                output_tokens: 30,
                cache_read_tokens: 2,
                cache_write_tokens: 0,
            }
        );
    }

    #[test]
    fn an_error_reply_is_a_refusal_with_its_message() {
        let got = speech(
            reply(json!({"error": {"code": 402, "message": "prepayment credits depleted"}})),
            &model(),
        );
        assert!(
            matches!(got, Err(SpeechError::Refused { message }) if message == "prepayment credits depleted")
        );
    }

    #[test]
    fn a_reply_without_audio_says_so() {
        let got = speech(
            reply(json!({
                "usage": {"total_input_tokens": 1, "total_output_tokens": 1},
                "steps": [{"type": "model_output", "content": [{"type": "text", "text": "hm"}]}]
            })),
            &model(),
        );
        assert!(matches!(got, Err(SpeechError::NoAudio)));
    }

    #[test]
    fn the_debug_hides_the_key() {
        let speech = GeminiSpeech::new(
            SecretString::from("sekret-key"),
            model(),
            VoiceId::parse("v").unwrap(),
        );
        assert!(!format!("{speech:?}").contains("sekret"));
    }
}
