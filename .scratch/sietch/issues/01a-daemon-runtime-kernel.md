# 01a: Daemon runtime kernel

**What to build:** The daemon becomes a runtime kernel (ADR 0011): it receives its configuration, starts the logging and runs the services registered in it. Every service answers `health()`, and a task polls them. The transports become a primitive, `sietch_transport`, with an HTTP module that services mount on. The first service is Health, which shows the aggregate at `/health`. The `/query` endpoint is not loaded for now: its code, its tests and its approval stay in the `sietch` crate, untouched, until there is a service to encapsulate it. The CLI only parses arguments and calls the daemon.

**Blocked by:** 01 (Free agent query).

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

**Decided by Pedro (2026-10-27):** the services are modules of the daemon crate, which brings most of the dependencies; the kernel itself names no transport. A service enters the registry by implementing the `Service` trait; the configuration decides what is registered, and there is no discovery. Each service chooses its transports; HTTP shares one listener and each service declares its prefix. The `/query` endpoint stays unloaded: it served ticket 01 to validate the free agent and comes back when a service encapsulates it. `tower` is already in `[workspace.dependencies]`.

**Crates:** `sietch_daemon` (the kernel: `Config`, logging, the `Service` trait, the registry, the health task; and the services as its modules, Health first) and `sietch_transport` (the primitive, HTTP as a module). The `sietch` crate becomes the CLI; its `/query` code stays in it, unregistered.

- [x] `Service` trait, dyn-compatible: it runs until a shutdown signal, and `health()` answers Up, Degraded or Down, with a reason.
- [x] A registry, filled in code (Pedro, 2026-10-27: services are not defined by configuration). It starts the services in registration order and stops them in reverse. A service that panics or ends with an error is reported Down and does not stop the others.
- [x] `Daemon` takes the `Config`, runs the registry and stops cleanly on Ctrl-C (checked by hand; no automated test). The logging is `start_logging` in the daemon crate, called once by the CLI before any subcommand.
- [x] A health task iterates the registry, calling each service's `health()` with a timeout (a timeout counts as Down), keeps the last answer of each service and exposes the aggregate.
- [x] `sietch_transport`, HTTP module: serves a `tower::Service` with the bearer token (`sietch_auth`) applied as a layer to everything it serves. Prefix mounting on a shared listener is dropped for now (Pedro, 2026-10-27: the Health service composes the primitive itself; the trait signatures are to be grilled).
- [x] The Health service, mounted on HTTP, shows the aggregate at `/health`.
- [x] The `/query` code and its tests stay in the `sietch` crate, unchanged and still passing; the daemon does not register it.
- [x] The CLI only parses arguments and calls the daemon; `keygen` and `import` stay subcommands and use the same wiring of storages.
- [x] Tests through the interface: the registry and the health with in-memory fake services (up, degraded, down, one that never answers, one that panics); authentication through the router.

**Not in this ticket:** restarting a failed service (it is reported, not restarted); the gRPC transport (it comes with the Proxy service, ticket 14); mTLS; the abstraction around the query; any domain service (`SessionService` and the others come with their tickets); LeaseD.
