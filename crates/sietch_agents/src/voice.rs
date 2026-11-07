//! The agent's voice: the `speak` tool, through which the agent chooses to say something aloud.
//! Speaking is an action of its own under the guardrails; the audio goes to the client with the
//! answer, and only the words go to history.

use std::{path::Path, sync::Arc};

use serde::Deserialize;
use serde_json::json;
use sietch_common::{AgentId, error_chain};
use sietch_guardrails::{Action, Decision, Replica};
use sietch_model::{ToolCall, ToolSpec};
use sietch_voice::{Speech, SpeechProvider, SpeechRequest};

/// The name of the tool.
const SPEAK: &str = "speak";

/// An agent's voice: a speech provider, the guardrails that judge each `speak`, and the style the
/// voice speaks in.
#[derive(Debug, Clone)]
pub struct Voice {
    speech: Arc<dyn SpeechProvider>,
    guardrails: Replica,
    style: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpeakInput {
    text: String,
}

impl Voice {
    /// A voice speaking through `speech`, each `speak` judged by `guardrails` as they are then.
    #[must_use]
    pub fn new(speech: Arc<dyn SpeechProvider>, guardrails: impl Into<Replica>) -> Self {
        Self {
            speech,
            guardrails: guardrails.into(),
            style: None,
        }
    }

    /// This voice speaking in `style`, such as an accent or a mood.
    #[must_use]
    pub fn with_style(mut self, style: impl Into<String>) -> Self {
        self.style = Some(style.into());
        self
    }

    /// The `speak` tool as offered to the model.
    #[must_use]
    pub fn specs() -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: SPEAK.into(),
            description: "Say something aloud, in your own voice, to Pedro where he is. Only the words you pass are spoken; the rest of your answer stays written.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"],
                "additionalProperties": false,
            })
            .to_string(),
        }]
    }

    /// Whether `name` is the voice's tool.
    #[must_use]
    pub fn handles(name: &str) -> bool {
        name == SPEAK
    }

    /// The words `call` asks to say, or why it cannot be read.
    pub(crate) fn words(call: &ToolCall) -> Result<String, String> {
        let input: SpeakInput =
            serde_json::from_str(&call.input).map_err(|error| error.to_string())?;
        if input.text.trim().is_empty() {
            return Err("the text is blank".into());
        }
        Ok(input.text)
    }

    /// What the guardrails say about `agent` saying `text`, for `project`.
    pub(crate) fn judge(&self, agent: AgentId, text: &str, project: Option<&Path>) -> Decision {
        self.guardrails.current().decide_for(
            agent,
            &Action::Speak {
                text: text.to_owned(),
            },
            project,
        )
    }

    /// Saying `text`, for Pedro to approve.
    pub(crate) fn describe(text: &str) -> String {
        format!("speak \"{text}\"")
    }

    /// Say `text`: the speech, or why the provider did not speak, for the model to read.
    pub(crate) async fn speak(&self, text: &str) -> Result<Speech, String> {
        let mut request = SpeechRequest::new(text);
        if let Some(style) = &self.style {
            request = request.with_style(style.clone());
        }
        self.speech
            .speak(request)
            .await
            .map_err(|error| format!("could not speak: {}", error_chain(&error)))
    }
}
