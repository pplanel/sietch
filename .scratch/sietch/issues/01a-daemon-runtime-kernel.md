# 01a: Daemon runtime kernel

**What to build:** The daemon becomes a runtime kernel (ADR 0010): it receives its configuration, starts the logging and runs the services that register in it. Every service answers `health()`, and a task polls them. HTTP becomes a module of `sietch_transport`, itself a service, that mounts what the services register. The `/query` endpoint is not loaded for now: its code, its tests and its approval stay in the `sietch` crate, untouched, until there is something to encapsulate that primitive. The CLI only parses arguments and calls the daemon.

**Blocked by:** 01 (Free agent query).

**Status:** proposed (the question below needs Pedro's answer).

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

**Decided by Pedro (2026-10-28):** the services are modules of the daemon crate, in several kinds (a `SessionService`, an `ObservabilityService` and so on). No new dependency for now. The `/query` endpoint stays unloaded.

**Crates:** `sietch_daemon` (the kernel: `Config`, logging, the `Service` trait, the registry, the health task; it never depends on a transport, and at first on no agent) and `sietch_transport` (HTTP as a module). The `sietch` crate becomes the CLI; its `/query` code stays in it, unregistered.

- [ ] `Service` trait, dyn-compatible: it runs until a shutdown signal, and `health()` answers Up, Degraded or Down, with a reason.
- [ ] A registry where services register. It starts them in registration order and stops them in reverse. A service that panics or ends with an error is reported Down and does not stop the others.
- [ ] `Daemon` takes the `Config`, starts the logging, runs the registry and stops cleanly on Ctrl-C.
- [ ] A health task iterates registry, service, `health()`, with a timeout on each call (a timeout counts as Down), keeps the last answer of each service and exposes the aggregate.
- [ ] `sietch_transport`, HTTP module: a service that listens and mounts what the services registered. Authentication is applied once, as a layer, to everything mounted. A `/health` route, itself registered, shows the aggregate.
- [ ] The `/query` code and its tests stay in the `sietch` crate, unchanged and still passing; the daemon does not register it.
- [ ] The CLI only parses arguments and calls the daemon; `keygen` and `import` stay subcommands and use the same wiring of storages.
- [ ] Tests through the interface: the registry and the health with in-memory fake services (up, degraded, down, one that never answers, one that panics); HTTP mounting and authentication through the router.

**Not in this ticket:** restarting a failed service (it is reported, not restarted); the abstraction around the query; any domain service (`SessionService` and the others come with their tickets); the lease service.

**Question for Pedro:**

- The services are modules of the daemon crate, which cannot depend on the transport, so my reading is that the daemon holds a transport-neutral registry of endpoints and the transport mounts from it. axum re-exports `http`, `Router` and its own `ServiceExt`, but not the `tower::Service` trait, so the registry would store an `axum::Router`: it is a `tower::Service` itself, and tonic's routes convert to one, with no new dependency. The daemon crate then names axum's types, though not our transport. Is that what you meant?
