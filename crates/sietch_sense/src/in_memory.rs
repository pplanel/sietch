//! Deterministic fakes for every sensory trait: no hardware, no network, no clock.

// The fakes hold one short critical section per call; tightening guards would only obscure it.
#![allow(clippy::significant_drop_tightening)]

mod audio;
mod capture;
mod link;
mod permissions;
mod sense;

use std::sync::{Mutex, MutexGuard};

pub use audio::{InMemoryAudioSink, InMemoryAudioSource};
pub use capture::{InMemoryCameraCapture, InMemoryScreenCapture};
pub use link::{InMemoryLink, in_memory_link_pair};
pub use permissions::InMemoryPermissions;
pub use sense::InMemorySense;

use crate::types::SenseError;

/// Locks `mutex`, reporting a poisoned lock as a platform failure.
fn lock<T>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>, SenseError> {
    mutex
        .lock()
        .map_err(|_| SenseError::Platform("in-memory fake lock poisoned".to_owned()))
}
