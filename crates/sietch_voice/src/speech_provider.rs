use std::fmt;

use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use sietch_model::{BoxError, ModelId, Usage};

/// Something that turns text into an agent's spoken voice.
pub trait SpeechProvider: Send + Sync + fmt::Debug {
    /// Speak `request` in the configured voice.
    ///
    /// # Errors
    /// [`SpeechError`] when the provider cannot be reached, refuses, or answers without audio.
    fn speak(&self, request: SpeechRequest) -> BoxFuture<'_, Result<Speech, SpeechError>>;
}

/// What to say, and optionally how: a style instruction such as an accent or a mood.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeechRequest {
    text: String,
    style: Option<String>,
}

impl SpeechRequest {
    /// Say `text` in the voice's own way.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            style: None,
        }
    }

    /// This request said in `style`.
    #[must_use]
    pub fn with_style(mut self, style: impl Into<String>) -> Self {
        self.style = Some(style.into());
        self
    }

    /// The words to say.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// How to say them, if asked.
    #[must_use]
    pub fn style(&self) -> Option<&str> {
        self.style.as_deref()
    }
}

/// What a provider said: the audio, the model that said it and the tokens billed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Speech {
    /// The audio, ready for the client to play.
    pub audio: Audio,
    /// The model that spoke.
    pub model: ModelId,
    /// The tokens the call was billed for.
    pub usage: Usage,
}

/// Encoded audio, kept in base64 as the provider sent it, so a client plays it as a `data:` URL
/// without the daemon ever decoding it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Audio {
    mime_type: String,
    base64: String,
}

impl Audio {
    /// Audio of type `mime_type`, such as `audio/wav`, encoded as `base64`.
    #[must_use]
    pub fn new(mime_type: impl Into<String>, base64: impl Into<String>) -> Self {
        Self {
            mime_type: mime_type.into(),
            base64: base64.into(),
        }
    }

    /// Its media type, such as `audio/wav`.
    #[must_use]
    pub fn mime_type(&self) -> &str {
        &self.mime_type
    }

    /// Its bytes, in base64.
    #[must_use]
    pub fn base64(&self) -> &str {
        &self.base64
    }
}

impl fmt::Debug for Audio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Audio")
            .field("mime_type", &self.mime_type)
            .field("base64_len", &self.base64.len())
            .finish()
    }
}

/// The name a provider knows a saved voice by, such as `voice_01c5h9b02757`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VoiceId(String);

impl VoiceId {
    /// The voice named `id`.
    ///
    /// # Errors
    /// [`VoiceIdError`] when `id` is empty or holds whitespace.
    pub fn parse(id: impl Into<String>) -> Result<Self, VoiceIdError> {
        let id = id.into();
        if id.is_empty() || id.chars().any(char::is_whitespace) {
            return Err(VoiceIdError(id));
        }
        Ok(Self(id))
    }

    /// The name, as the provider knows it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for VoiceId {
    type Error = VoiceIdError;

    fn try_from(id: String) -> Result<Self, Self::Error> {
        Self::parse(id)
    }
}

impl From<VoiceId> for String {
    fn from(id: VoiceId) -> Self {
        id.0
    }
}

impl fmt::Display for VoiceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A voice id that is empty or holds whitespace.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid voice id {0:?}: it must be non-empty, without whitespace")]
pub struct VoiceIdError(String);

/// Why speaking failed.
#[derive(Debug, thiserror::Error)]
pub enum SpeechError {
    /// The provider could not be reached, or its reply could not be read.
    #[error("could not reach the speech provider")]
    Request(#[source] BoxError),
    /// The provider answered with an error, such as exhausted credits.
    #[error("the speech provider refused: {message}")]
    Refused {
        /// The provider's explanation.
        message: String,
    },
    /// The provider answered without any audio.
    #[error("the speech reply carried no audio")]
    NoAudio,
    /// The provider did not report the tokens the ledger needs.
    #[error("the speech reply did not report its usage")]
    MissingUsage,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_audios_debug_shows_its_size_not_its_bytes() {
        let shown = format!("{:?}", Audio::new("audio/wav", "UklGRsecretbytes"));
        assert!(!shown.contains("secretbytes"), "{shown}");
        assert!(shown.contains("16"), "{shown}");
    }

    #[test]
    fn a_voice_id_rejects_empty_and_whitespace() {
        assert!(VoiceId::parse("").is_err());
        assert!(VoiceId::parse("voice 1").is_err());
        assert_eq!(
            VoiceId::parse("voice_01c5h9b02757").unwrap().as_str(),
            "voice_01c5h9b02757"
        );
    }
}
