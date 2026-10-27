use std::fmt;

use secrecy::{ExposeSecret, SecretString};

/// Decides whether a caller may use the API.
pub trait Auth: Send + Sync + fmt::Debug {
    /// Accept or refuse the caller presenting `credential`.
    ///
    /// # Errors
    /// [`AuthError::Refused`] when the credential does not authenticate the caller.
    fn authenticate(&self, credential: &Credential) -> Result<(), AuthError>;
}

/// What a caller presents to authenticate. Never shown in `Debug` output.
#[derive(Debug, Clone)]
pub struct Credential(SecretString);

impl Credential {
    /// The bearer token `token`.
    #[must_use]
    pub fn bearer(token: &str) -> Self {
        Self(SecretString::from(token))
    }

    pub(crate) fn expose(&self) -> &str {
        self.0.expose_secret()
    }
}

/// Why a caller was not authenticated.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    /// The credential does not authenticate the caller.
    #[error("the credential was refused")]
    Refused,
}

/// Authentication with a fixed decision, for tests.
#[derive(Debug, Clone, Copy)]
pub struct InMemoryAuth {
    accepts: bool,
}

impl InMemoryAuth {
    /// Accepts every credential.
    #[must_use]
    pub const fn accepting_all() -> Self {
        Self { accepts: true }
    }

    /// Refuses every credential.
    #[must_use]
    pub const fn refusing_all() -> Self {
        Self { accepts: false }
    }
}

impl Auth for InMemoryAuth {
    fn authenticate(&self, _credential: &Credential) -> Result<(), AuthError> {
        if self.accepts {
            Ok(())
        } else {
            Err(AuthError::Refused)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_auth_keeps_its_decision() {
        let credential = Credential::bearer("anything");
        assert_eq!(
            InMemoryAuth::accepting_all().authenticate(&credential),
            Ok(())
        );
        assert_eq!(
            InMemoryAuth::refusing_all().authenticate(&credential),
            Err(AuthError::Refused)
        );
    }

    #[test]
    fn a_credential_does_not_show_in_debug() {
        let shown = format!("{:?}", Credential::bearer("hunter2"));
        assert!(!shown.contains("hunter2"), "{shown}");
    }
}
