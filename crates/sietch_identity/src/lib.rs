//! Identity: what makes an agent who it is, encrypted at rest with the agent's own key (ADR 0002).
//! The core depends on [`Identity`]. Beneath it, [`IdentityStore`] keeps the encrypted bytes
//! ([`LocalIdentityStore`] is the v1 implementation, [`InMemoryIdentityStore`] the one for tests);
//! the keys and the crypto come from `sietch_secrets`.

mod identity;
mod identity_store;

pub use identity::{Core, DiaryEntry, DiaryError, Identity, IdentityError, Import, Version};
pub use identity_store::{
    IdentityStore, InMemoryIdentityStore, LocalIdentityStore, Part, StoreError,
};
