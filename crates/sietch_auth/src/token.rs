use secrecy::{ExposeSecret, SecretString};

use crate::{Auth, AuthError, Credential};

/// Accepts the one bearer token it was configured with.
#[derive(Debug)]
pub struct TokenAuth {
    token: SecretString,
}

impl TokenAuth {
    /// Authentication accepting only `token`.
    #[must_use]
    pub const fn new(token: SecretString) -> Self {
        Self { token }
    }
}

impl Auth for TokenAuth {
    fn authenticate(&self, credential: &Credential) -> Result<(), AuthError> {
        if constant_time_eq(self.token.expose_secret(), credential.expose()) {
            Ok(())
        } else {
            Err(AuthError::Refused)
        }
    }
}

/// Whether `a` and `b` are equal, in time that depends only on their lengths, so the comparison
/// does not reveal how much of a guessed token was right.
fn constant_time_eq(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0_u8, |diff, (x, y)| diff | (x ^ y))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn auth() -> TokenAuth {
        TokenAuth::new(SecretString::from("s3cret-token"))
    }

    #[test]
    fn accepts_the_configured_token() {
        assert_eq!(
            auth().authenticate(&Credential::bearer("s3cret-token")),
            Ok(())
        );
    }

    #[test]
    fn refuses_any_other_token() {
        for wrong in [
            "",
            "s3cret-toke",
            "s3cret-token!",
            "S3cret-token",
            "x3cret-token",
        ] {
            assert_eq!(
                auth().authenticate(&Credential::bearer(wrong)),
                Err(AuthError::Refused),
                "{wrong:?} accepted"
            );
        }
    }

    #[test]
    fn the_token_does_not_show_in_debug() {
        assert!(!format!("{:?}", auth()).contains("s3cret"));
    }
}
