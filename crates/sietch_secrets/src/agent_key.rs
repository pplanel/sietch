use std::{fmt, str::FromStr};

use age::x25519;
use secrecy::SecretString;

/// An agent's key: the one thing that opens its identity. It is an `age` X25519 key, so one
/// secret both encrypts (through its public half) and decrypts. Never printed.
pub struct AgentKey(x25519::Identity);

/// Data that could not be sealed.
#[derive(Debug, thiserror::Error)]
#[error("could not seal the data")]
pub struct SealError(#[source] age::EncryptError);

/// Data that this key could not open: sealed by another key, or damaged.
#[derive(Debug, thiserror::Error)]
#[error("the data does not open with this key")]
pub struct OpenError(#[source] age::DecryptError);

/// A secret that is not an `age` X25519 key (`AGE-SECRET-KEY-1…`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not an age secret key")]
pub struct InvalidKey;

impl AgentKey {
    /// A new random key.
    #[must_use]
    pub fn generate() -> Self {
        Self(x25519::Identity::generate())
    }

    /// The key written as `secret`, an `AGE-SECRET-KEY-1…` string.
    ///
    /// # Errors
    ///
    /// [`InvalidKey`] when `secret` is not one.
    pub fn parse(secret: &SecretString) -> Result<Self, InvalidKey> {
        use secrecy::ExposeSecret;
        x25519::Identity::from_str(secret.expose_secret())
            .map(Self)
            .map_err(|_| InvalidKey)
    }

    /// This key as the secret string [`AgentKey::parse`] reads back.
    #[must_use]
    pub fn to_secret(&self) -> SecretString {
        self.0.to_string()
    }

    /// `plaintext`, sealed so that only this key opens it.
    ///
    /// # Errors
    ///
    /// [`SealError`] when the encryption fails.
    pub fn seal(&self, plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
        age::encrypt(&self.0.to_public(), plaintext).map_err(SealError)
    }

    /// What `sealed` holds, opened with this key.
    ///
    /// # Errors
    ///
    /// [`OpenError`] when this key is not the one that sealed it, or the data is damaged.
    pub fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, OpenError> {
        age::decrypt(&self.0, sealed).map_err(OpenError)
    }
}

impl fmt::Debug for AgentKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AgentKey(..)")
    }
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret;

    use super::*;

    #[test]
    fn a_key_round_trips_through_its_secret_string() {
        let key = AgentKey::generate();
        let again = AgentKey::parse(&key.to_secret()).unwrap();
        let sealed = key.seal(b"hello").unwrap();
        assert_eq!(again.open(&sealed).unwrap(), b"hello");
    }

    #[test]
    fn another_key_cannot_open_what_a_key_sealed() {
        let sealed = AgentKey::generate().seal(b"hello").unwrap();
        assert!(AgentKey::generate().open(&sealed).is_err());
    }

    #[test]
    fn text_that_is_not_a_key_is_refused() {
        assert_eq!(
            AgentKey::parse(&SecretString::from("hunter2")).unwrap_err(),
            InvalidKey
        );
    }

    #[test]
    fn debug_never_shows_the_secret() {
        let key = AgentKey::generate();
        let shown = format!("{key:?}");
        assert!(!shown.contains(key.to_secret().expose_secret()));
    }
}
