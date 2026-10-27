//! The daemon's configuration, read once at startup. The only module that reads the environment.
//!
//! Non-secret settings come from the JSON file named by `SIETCH_CONFIG`; the secret comes from
//! `SIETCH_API_TOKEN`. The agents' keys are files in `keys_dir`.

use std::{
    env::VarError,
    net::SocketAddr,
    path::{Path, PathBuf},
};

use secrecy::SecretString;
use serde::Deserialize;

const CONFIG_FILE: &str = "SIETCH_CONFIG";
const API_TOKEN: &str = "SIETCH_API_TOKEN";
const LOG_FILTER: &str = "RUST_LOG";

/// Everything the daemon needs to start.
#[derive(Debug)]
pub struct Config {
    /// Where the Health service listens.
    pub listen: SocketAddr,
    /// Where the daemon keeps its data and where the agents' keys are.
    pub directories: Directories,
    /// The bearer token clients must present.
    pub api_token: SecretString,
}

/// The two folders the daemon uses, so the commands that only manage identity can read them
/// without the API token.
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    listen: SocketAddr,
    data_dir: PathBuf,
    keys_dir: PathBuf,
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
        Self::parse(&path, &file, api_token)
    }

    /// The configuration from the contents of the config `file` at `path` and the API token.
    fn parse(path: &Path, file: &str, api_token: SecretString) -> Result<Self, ConfigError> {
        let file = parse_file(path, file)?;
        let directories = file.directories();
        Ok(Self {
            listen: file.listen,
            directories,
            api_token,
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

/// The config `file` found at `path`.
fn parse_file(path: &Path, file: &str) -> Result<ConfigFile, ConfigError> {
    serde_json::from_str(file).map_err(|source| ConfigError::Parse {
        path: path.to_owned(),
        source,
    })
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
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"{
        "listen": "127.0.0.1:7878",
        "data_dir": "/var/lib/sietch",
        "keys_dir": "/etc/sietch/keys"
    }"#;

    fn parse(file: &str) -> Result<Config, ConfigError> {
        Config::parse(
            Path::new("sietch.json"),
            file,
            SecretString::from("tok-7f3a"),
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
    }

    #[test]
    fn refuses_unknown_fields() {
        assert!(matches!(
            parse(&FILE.replace(r#""listen""#, r#""port": 1, "listen""#)),
            Err(ConfigError::Parse { .. })
        ));
    }

    #[test]
    fn secrets_do_not_show_in_debug() {
        let shown = format!("{:?}", parse(FILE).unwrap());
        assert!(!shown.contains("tok-7f3a"), "{shown}");
    }
}
