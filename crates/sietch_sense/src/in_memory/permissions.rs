use std::{collections::BTreeMap, sync::Mutex};

use futures::future::{BoxFuture, FutureExt};

use super::lock;
use crate::{
    traits::SensePermissions,
    types::{PermissionStatus, SenseError, Sensor},
};

#[derive(Debug, Clone, Copy)]
struct Entry {
    status: PermissionStatus,
    answer: PermissionStatus,
}

/// Permissions that start undetermined and answer a request as scripted.
#[derive(Debug, Default)]
pub struct InMemoryPermissions {
    entries: Mutex<BTreeMap<Sensor, Entry>>,
}

impl InMemoryPermissions {
    /// Every sensor undetermined; a request will be granted unless scripted otherwise.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every sensor already granted.
    #[must_use]
    pub fn granted_all() -> Self {
        let entry = Entry {
            status: PermissionStatus::Granted,
            answer: PermissionStatus::Granted,
        };
        Self {
            entries: Mutex::new(
                [
                    Sensor::Microphone,
                    Sensor::Speaker,
                    Sensor::Screen,
                    Sensor::Camera,
                ]
                .into_iter()
                .map(|sensor| (sensor, entry))
                .collect(),
            ),
        }
    }

    fn entry(map: &BTreeMap<Sensor, Entry>, sensor: Sensor) -> Entry {
        map.get(&sensor).copied().unwrap_or(Entry {
            status: PermissionStatus::NotDetermined,
            answer: PermissionStatus::Granted,
        })
    }

    /// Sets the current status of `sensor`.
    ///
    /// # Errors
    /// [`SenseError::Platform`] when the fake's lock is poisoned.
    pub fn set_status(&self, sensor: Sensor, status: PermissionStatus) -> Result<(), SenseError> {
        let mut map = lock(&self.entries)?;
        let entry = Self::entry(&map, sensor);
        map.insert(sensor, Entry { status, ..entry });
        Ok(())
    }

    /// Sets what the user will answer when asked about `sensor`.
    ///
    /// # Errors
    /// [`SenseError::Platform`] when the fake's lock is poisoned.
    pub fn set_answer(&self, sensor: Sensor, answer: PermissionStatus) -> Result<(), SenseError> {
        let mut map = lock(&self.entries)?;
        let entry = Self::entry(&map, sensor);
        map.insert(sensor, Entry { answer, ..entry });
        Ok(())
    }

    fn request_now(&self, sensor: Sensor) -> Result<PermissionStatus, SenseError> {
        let mut map = lock(&self.entries)?;
        let entry = Self::entry(&map, sensor);
        let status = if entry.status == PermissionStatus::NotDetermined {
            entry.answer
        } else {
            entry.status
        };
        map.insert(sensor, Entry { status, ..entry });
        Ok(status)
    }
}

impl SensePermissions for InMemoryPermissions {
    fn status(&self, sensor: Sensor) -> PermissionStatus {
        // A poisoned fake cannot tell; the safe answer is that nothing is allowed.
        lock(&self.entries).map_or(PermissionStatus::Denied, |map| {
            Self::entry(&map, sensor).status
        })
    }

    fn request(&self, sensor: Sensor) -> BoxFuture<'_, Result<PermissionStatus, SenseError>> {
        async move { self.request_now(sensor) }.boxed()
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;

    use super::*;

    #[test]
    fn starts_undetermined_and_request_applies_the_answer() {
        let permissions = InMemoryPermissions::new();
        assert_eq!(
            permissions.status(Sensor::Camera),
            PermissionStatus::NotDetermined
        );
        assert_eq!(
            block_on(permissions.request(Sensor::Camera)),
            Ok(PermissionStatus::Granted)
        );
        assert_eq!(
            permissions.status(Sensor::Camera),
            PermissionStatus::Granted
        );
    }

    #[test]
    fn a_denied_answer_sticks() {
        let permissions = InMemoryPermissions::new();
        permissions
            .set_answer(Sensor::Microphone, PermissionStatus::Denied)
            .unwrap();
        assert_eq!(
            block_on(permissions.request(Sensor::Microphone)),
            Ok(PermissionStatus::Denied)
        );
        permissions
            .set_answer(Sensor::Microphone, PermissionStatus::Granted)
            .unwrap();
        assert_eq!(
            block_on(permissions.request(Sensor::Microphone)),
            Ok(PermissionStatus::Denied)
        );
    }

    #[test]
    fn granted_all_and_set_status() {
        let permissions = InMemoryPermissions::granted_all();
        assert_eq!(
            permissions.status(Sensor::Screen),
            PermissionStatus::Granted
        );
        permissions
            .set_status(Sensor::Screen, PermissionStatus::Restricted)
            .unwrap();
        assert_eq!(
            permissions.status(Sensor::Screen),
            PermissionStatus::Restricted
        );
    }
}
