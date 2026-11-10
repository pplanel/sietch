use serde::{Deserialize, Serialize};

/// How well a service, or the daemon as a whole, is running. Ordered from best to worst, so the
/// worst of several is their `max`. `existing`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Running as it should.
    Up,
    /// Running, with a part of its work not being done.
    Degraded,
    /// Not serving.
    Down,
}

/// One service's health. `existing`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServiceHealth {
    /// The service's name (`health`, `guardrails`, `chat`, `sessions`, `approvals`, `dashboard`,
    /// `http`).
    pub name: String,
    /// Its status.
    pub status: Status,
    /// Why it is not up; absent when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The daemon's health: the worst status of its services, and each service. `existing`
/// (`GET /health`; the HTTP code is 503 when `status` is `down`, with this same body).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    /// The worst status among `services`.
    pub status: Status,
    /// Every service, in registration order.
    pub services: Vec<ServiceHealth>,
}

impl Health {
    /// The health of `services`; its status is the worst of theirs (`up` when there are none).
    #[must_use]
    pub fn of(services: Vec<ServiceHealth>) -> Self {
        let status = services
            .iter()
            .map(|service| service.status)
            .max()
            .unwrap_or(Status::Up);
        Self { status, services }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn service(name: &str, status: Status, reason: Option<&str>) -> ServiceHealth {
        ServiceHealth {
            name: name.to_owned(),
            status,
            reason: reason.map(str::to_owned),
        }
    }

    #[test]
    fn the_daemon_is_as_healthy_as_its_worst_service() {
        let health = Health::of(vec![
            service("chat", Status::Up, None),
            service(
                "guardrails",
                Status::Degraded,
                Some("the replica could not be synced"),
            ),
        ]);
        assert_eq!(health.status, Status::Degraded);
        assert_eq!(Health::of(Vec::new()).status, Status::Up);
    }

    #[test]
    fn health_has_the_daemons_json_shape() {
        let health = Health::of(vec![
            service("chat", Status::Up, None),
            service("http", Status::Down, Some("stopped")),
        ]);
        let json = serde_json::to_value(&health).expect("serializes");
        assert_eq!(
            json,
            serde_json::json!({
                "status": "down",
                "services": [
                    {"name": "chat", "status": "up"},
                    {"name": "http", "status": "down", "reason": "stopped"},
                ],
            })
        );
        assert_eq!(
            serde_json::from_value::<Health>(json).expect("parses"),
            health
        );
    }
}
