//! The daemon's configuration, read once at startup. The only module that reads the environment.
//!
//! Non-secret settings come from the JSON file named by `SIETCH_CONFIG`; the secrets come from
//! `SIETCH_API_TOKEN` and `ANTHROPIC_API_KEY`. The agents' keys are files in `keys_dir`.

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

const CONFIG_FILE: &str = "SIETCH_CONFIG";
const API_TOKEN: &str = "SIETCH_API_TOKEN";
const ANTHROPIC_API_KEY: &str = "ANTHROPIC_API_KEY";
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
        Self::parse(&path, &file, api_token, anthropic_api_key)
    }

    /// The configuration from the contents of the config `file` at `path` and the two secrets.
    fn parse(
        path: &Path,
        file: &str,
        api_token: SecretString,
        anthropic_api_key: SecretString,
    ) -> Result<Self, ConfigError> {
        let file = parse_file(path, file)?;
        let directories = file.directories();
        Ok(Self {
            listen: file.listen,
            directories,
            model: file.model,
            prices: file.prices,
            guardrails: file.guardrails,
            approval_timeout: Duration::from_secs(file.approval_timeout_secs),
            api_token,
            anthropic_api_key,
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

/// The config `file` found at `path`, checked: its model must have a price.
fn parse_file(path: &Path, file: &str) -> Result<ConfigFile, ConfigError> {
    let file: ConfigFile = serde_json::from_str(file).map_err(|source| ConfigError::Parse {
        path: path.to_owned(),
        source,
    })?;
    if !file.prices.prices(&file.model.id) {
        return Err(ConfigError::Unpriced(file.model.id));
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
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => Ok(value),
        Ok(_) | Err(VarError::NotPresent) => Err(ConfigError::Missing(name)),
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
        let shown = format!("{:?}", parse(FILE).unwrap());
        assert!(
            !shown.contains("tok-7f3a") && !shown.contains("key-9c1e"),
            "{shown}"
        );
    }
}
