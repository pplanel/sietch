//! The voice boundary: business logic talks to [`SpeechProvider`], never to an HTTP client. The
//! only real implementation is [`GeminiSpeech`]; [`ScriptedSpeech`] replays a script in tests.
//! The audio is produced here and played by the client, never by the daemon.

mod gemini;
mod scripted;
mod speech_provider;

pub use gemini::GeminiSpeech;
pub use scripted::ScriptedSpeech;
pub use speech_provider::{
    Audio, Speech, SpeechError, SpeechProvider, SpeechRequest, VoiceId, VoiceIdError,
};
