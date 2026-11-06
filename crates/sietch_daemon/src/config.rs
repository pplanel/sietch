//! The daemon's configuration, read once at startup. The only module that reads the environment.
//!
//! Non-secret settings come from the JSON file named by `SIETCH_CONFIG`; the secrets come from
//! `SIETCH_API_TOKEN` and `ANTHROPIC_API_KEY`, and `GEMINI_API_KEY` when a voice is configured.
//! The agents' keys are files in `keys_dir`.

use std::{
    env::VarError,
    net::SocketAddr,
    num::NonZeroU64,
    path::{Path, PathBuf},
    time::Duration,
};

use secrecy::SecretString;
use serde::Deserialize;
use sietch_model::ModelId;
use sietch_observability::PriceTable;
use sietch_voice::VoiceId;

const CONFIG_FILE: &str = "SIETCH_CONFIG";
const API_TOKEN: &str = "SIETCH_API_TOKEN";
const ANTHROPIC_API_KEY: &str = "ANTHROPIC_API_KEY";
const GEMINI_API_KEY: &str = "GEMINI_API_KEY";
const LOG_FILTER: &str = "RUST_LOG";

/// Everything the daemon needs to start.
#[derive(Debug)]
pub struct Config {
    /// Where the HTTP transport listens.
    pub listen: SocketAddr,
    /// Where the daemon keeps its data and where the agents' keys are.
    pub directories: Directories,
    /// The model the free agent calls.
    pub model: ModelConfig,
    /// The price of each model, for the ledger.
    pub prices: PriceTable,
    /// The file holding the guardrails base, as JSON rules. Without one, every action is left to
    /// Pedro, which until the approval queue exists means refused.
    pub guardrails: Option<PathBuf>,
    /// How long a tool call waits for Pedro's approval before it gives up; the approval stays in
    /// his queue.
    pub approval_timeout: Duration,
    /// The bearer token clients must present.
    pub api_token: SecretString,
    /// The Anthropic API key.
    pub anthropic_api_key: SecretString,
    /// The agents' voice. Without one, they have no `speak` tool.
    pub voice: Option<VoiceConfig>,
}

/// The voice the agents speak in, through Gemini.
#[derive(Debug)]
pub struct VoiceConfig {
    /// The text-to-speech model.
    pub model: ModelId,
    /// The saved voice.
    pub voice: VoiceId,
    /// How the voice speaks, such as an accent or a mood; its own way when unset.
    pub style: Option<String>,
    /// The Gemini API key.
    pub api_key: SecretString,
}

/// The voice as the config file writes it, without its key.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct VoiceFile {
    model: ModelId,
    voice: VoiceId,
    #[serde(default)]
    style: Option<String>,
}

/// The two folders the daemon uses, so the commands that only manage identity can read them
/// without the API token or the Anthropic key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directories {
    /// The local history log, the ledger and the encrypted identities.
    pub data_dir: PathBuf,
    /// One key file per agent. Kept apart from `data_dir`, so the identities and the keys that
    /// open them are never copied around together.
    pub keys_dir: PathBuf,
}

impl Directories {
    /// The directories from the config file named by the environment.
    ///
    /// # Errors
    /// [`ConfigError`] when the file is not named, unreadable or invalid.
    pub async fn from_env() -> Result<Self, ConfigError> {
        let (path, file) = read_file().await?;
        let file = parse_file(&path, &file)?;
        Ok(file.directories())
    }
}

/// The model the free agent calls.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ModelConfig {
    /// The model's name.
    pub id: ModelId,
    /// The cap on each reply's output tokens.
    pub max_tokens: NonZeroU64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    listen: SocketAddr,
    data_dir: PathBuf,
    keys_dir: PathBuf,
    model: ModelConfig,
    prices: PriceTable,
    #[serde(default)]
    guardrails: Option<PathBuf>,
    #[serde(default = "default_approval_timeout_secs")]
    approval_timeout_secs: u64,
    #[serde(default)]
    voice: Option<VoiceFile>,
}

/// Fifteen minutes: long enough to answer from the phone, short enough not to hold a turn
/// forever.
const fn default_approval_timeout_secs() -> u64 {
    15 * 60
}

impl ConfigFile {
    fn directories(&self) -> Directories {
        Directories {
            data_dir: self.data_dir.clone(),
            keys_dir: self.keys_dir.clone(),
        }
    }
}

impl Config {
    /// The configuration from the process environment and the file it names.
    ///
    /// # Errors
    /// [`ConfigError`] when a variable is missing or empty, or the file is unreadable or invalid.
    pub async fn from_env() -> Result<Self, ConfigError> {
        let (path, file) = read_file().await?;
        let api_token = SecretString::from(var(API_TOKEN)?);
        let anthropic_api_key = SecretString::from(var(ANTHROPIC_API_KEY)?);
        let gemini_api_key = optional_var(GEMINI_API_KEY)?.map(SecretString::from);
        Self::parse(&path, &file, api_token, anthropic_api_key, gemini_api_key)
    }

    /// The configuration from the contents of the config `file` at `path` and the secrets.
    fn parse(
        path: &Path,
        file: &str,
        api_token: SecretString,
        anthropic_api_key: SecretString,
        gemini_api_key: Option<SecretString>,
    ) -> Result<Self, ConfigError> {
        let file = parse_file(path, file)?;
        let directories = file.directories();
        let voice = match (file.voice, gemini_api_key) {
            (None, _) => None,
            (Some(_), None) => return Err(ConfigError::Missing(GEMINI_API_KEY)),
            (Some(voice), Some(api_key)) => Some(VoiceConfig {
                model: voice.model,
                voice: voice.voice,
                style: voice.style,
                api_key,
            }),
        };
        Ok(Self {
            listen: file.listen,
            directories,
            model: file.model,
            prices: file.prices,
            guardrails: file.guardrails,
            approval_timeout: Duration::from_secs(file.approval_timeout_secs),
            api_token,
            anthropic_api_key,
            voice,
        })
    }
}

/// The config file named by `SIETCH_CONFIG`, and where it is.
async fn read_file() -> Result<(PathBuf, String), ConfigError> {
    let path = PathBuf::from(var(CONFIG_FILE)?);
    let file = tokio::fs::read_to_string(&path)
        .await
        .map_err(|source| ConfigError::Read {
            path: path.clone(),
            source,
        })?;
    Ok((path, file))
}

/// The config `file` found at `path`, checked: its model, and its voice's, must have a price.
fn parse_file(path: &Path, file: &str) -> Result<ConfigFile, ConfigError> {
    let file: ConfigFile = serde_json::from_str(file).map_err(|source| ConfigError::Parse {
        path: path.to_owned(),
        source,
    })?;
    if !file.prices.prices(&file.model.id) {
        return Err(ConfigError::Unpriced(file.model.id));
    }
    if let Some(voice) = &file.voice
        && !file.prices.prices(&voice.model)
    {
        return Err(ConfigError::Unpriced(voice.model.clone()));
    }
    Ok(file)
}

/// The tracing filter from `RUST_LOG`, `info` when unset.
///
/// # Errors
/// [`ConfigError::NotUnicode`] when `RUST_LOG` is set but not valid Unicode.
pub fn log_filter() -> Result<String, ConfigError> {
    match std::env::var(LOG_FILTER) {
        Ok(filter) => Ok(filter),
        Err(VarError::NotPresent) => Ok("info".to_owned()),
        Err(VarError::NotUnicode(_)) => Err(ConfigError::NotUnicode(LOG_FILTER)),
    }
}

/// The non-empty value of the environment variable `name`. Callers wrap a secret at once.
fn var(name: &'static str) -> Result<String, ConfigError> {
    optional_var(name)?.ok_or(ConfigError::Missing(name))
}

/// The value of the environment variable `name`, or `None` when it is unset or empty.
fn optional_var(name: &'static str) -> Result<Option<String>, ConfigError> {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => Ok(Some(value)),
        Ok(_) | Err(VarError::NotPresent) => Ok(None),
        Err(VarError::NotUnicode(_)) => Err(ConfigError::NotUnicode(name)),
    }
}

/// Why the daemon could not be configured.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// A required environment variable is unset or empty.
    #[error("the environment variable {0} is required")]
    Missing(&'static str),
    /// An environment variable is set but not valid Unicode.
    #[error("the environment variable {0} is not valid Unicode")]
    NotUnicode(&'static str),
    /// The config file could not be read.
    #[error("could not read the config file {path}")]
    Read {
        /// The file.
        path: PathBuf,
        /// The cause.
        #[source]
        source: std::io::Error,
    },
    /// The config file is not valid.
    #[error("invalid config file {path}")]
    Parse {
        /// The file.
        path: PathBuf,
        /// The cause.
        #[source]
        source: serde_json::Error,
    },
    /// The configured model has no price, so its calls could not be recorded.
    #[error("the configured model {0} has no entry in prices")]
    Unpriced(ModelId),
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
        "listen": "127.0.0.1:7878",
        "data_dir": "/var/lib/sietch",
        "keys_dir": "/etc/sietch/keys",
        "model": {"id": "claude-opus-5-5", "max_tokens": 16000},
        "prices": {
            "claude-opus-5-5": {"input": "5", "output": "25", "cache_read": "0.50", "cache_write": "6.25"}
        }
    }"#;

    fn parse(file: &str) -> Result<Config, ConfigError> {
        Config::parse(
            Path::new("sietch.json"),
            file,
            SecretString::from("tok-7f3a"),
            SecretString::from("key-9c1e"),
            Some(SecretString::from("gem-5d2b")),
        )
    }

    /// `FILE` with a voice, and the voice model's price.
    fn with_voice(voice: &str) -> String {
        FILE.replace(
            r#""prices": {"#,
            &format!(
                r#""voice": {voice},
        "prices": {{
            "gemini-tts": {{"input": "1", "output": "20", "cache_read": "0", "cache_write": "0"}},"#
            ),
        )
    }

    #[test]
    fn reads_a_complete_file() {
        let config = parse(FILE).unwrap();
        assert_eq!(config.listen, "127.0.0.1:7878".parse().unwrap());
        assert_eq!(
            config.directories,
            Directories {
                data_dir: PathBuf::from("/var/lib/sietch"),
                keys_dir: PathBuf::from("/etc/sietch/keys"),
            }
        );
        assert_eq!(config.model.id.as_str(), "claude-opus-5-5");
        assert_eq!(config.model.max_tokens.get(), 16_000);
    }

    #[test]
    fn refuses_a_model_without_a_price() {
        let file = FILE.replace(r#""id": "claude-opus-5-5""#, r#""id": "claude-haiku-4-5""#);
        assert!(matches!(parse(&file), Err(ConfigError::Unpriced(_))));
    }

    #[test]
    fn refuses_a_zero_token_cap_and_unknown_fields() {
        assert!(matches!(
            parse(&FILE.replace("16000", "0")),
            Err(ConfigError::Parse { .. })
        ));
        assert!(matches!(
            parse(&FILE.replace(r#""listen""#, r#""port": 1, "listen""#)),
            Err(ConfigError::Parse { .. })
        ));
    }

    #[test]
    fn secrets_do_not_show_in_debug() {
        let file = with_voice(r#"{"model": "gemini-tts", "voice": "voice_01"}"#);
        let shown = format!("{:?}", parse(&file).unwrap());
        assert!(
            !shown.contains("tok-7f3a")
                && !shown.contains("key-9c1e")
                && !shown.contains("gem-5d2b"),
            "{shown}"
        );
    }

    #[test]
    fn without_a_voice_there_is_none() {
        assert!(parse(FILE).unwrap().voice.is_none());
    }

    #[test]
    fn reads_a_voice_with_its_style_and_key() {
        let file = with_voice(r#"{"model": "gemini-tts", "voice": "voice_01", "style": "calm"}"#);
        let voice = parse(&file).unwrap().voice.unwrap();
        assert_eq!(voice.model.as_str(), "gemini-tts");
        assert_eq!(voice.voice.as_str(), "voice_01");
        assert_eq!(voice.style.as_deref(), Some("calm"));
    }

    #[test]
    fn a_voice_needs_its_key_its_price_and_a_valid_voice() {
        let file = with_voice(r#"{"model": "gemini-tts", "voice": "voice_01"}"#);
        let keyless = Config::parse(
            Path::new("sietch.json"),
            &file,
            SecretString::from("tok"),
            SecretString::from("key"),
            None,
        );
        assert!(matches!(keyless, Err(ConfigError::Missing(GEMINI_API_KEY))));
        assert!(matches!(
            parse(&with_voice(
                r#"{"model": "other-tts", "voice": "voice_01"}"#
            )),
            Err(ConfigError::Unpriced(_))
        ));
        assert!(matches!(
            parse(&with_voice(
                r#"{"model": "gemini-tts", "voice": "voice 01"}"#
            )),
            Err(ConfigError::Parse { .. })
        ));
    }
}
