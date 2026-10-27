//! Authentication: who may call the API. The core depends on [`Auth`]; [`TokenAuth`] is the v1
//! implementation and [`InMemoryAuth`] the one for tests.

mod auth;
mod token;

pub use auth::{Auth, AuthError, Credential, InMemoryAuth};
pub use token::TokenAuth;
