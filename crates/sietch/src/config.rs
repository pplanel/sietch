//! The daemon's configuration, read once at startup. The only module that reads the environment.
//!
//! Non-secret settings come from the JSON file named by `SIETCH_CONFIG`; the secrets come from
//! `SIETCH_API_TOKEN` and `ANTHROPIC_API_KEY`.

use std::{
    env::VarError,
    net::SocketAddr,
    num::NonZeroU64,
    path::{Path, PathBuf},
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
    /// Where the HTTP API listens.
    pub listen: SocketAddr,
    /// Where the local history log and ledger live.
    pub data_dir: PathBuf,
    /// The model the free agent calls.
    pub model: ModelConfig,
    /// The price of each model, for the ledger.
    pub prices: PriceTable,
    /// The bearer token clients must present.
    pub api_token: SecretString,
    /// The Anthropic API key.
    pub anthropic_api_key: SecretString,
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
    model: ModelConfig,
    prices: PriceTable,
}

impl Config {
    /// The configuration from the process environment and the file it names.
    ///
    /// # Errors
    /// [`ConfigError`] when a variable is missing or empty, or the file is unreadable or invalid.
    pub fn from_env() -> Result<Self, ConfigError> {
        let path = PathBuf::from(var(CONFIG_FILE)?);
        let file = std::fs::read_to_string(&path).map_err(|source| ConfigError::Read {
            path: path.clone(),
            source,
        })?;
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
        let file: ConfigFile = serde_json::from_str(file).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })?;
        if !file.prices.prices(&file.model.id) {
            return Err(ConfigError::Unpriced(file.model.id));
        }
        Ok(Self {
            listen: file.listen,
            data_dir: file.data_dir,
            model: file.model,
            prices: file.prices,
            api_token,
            anthropic_api_key,
        })
    }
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
        assert_eq!(config.data_dir, PathBuf::from("/var/lib/sietch"));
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
