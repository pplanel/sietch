# 01a: Daemon runtime kernel

**What to build:** The daemon becomes a runtime kernel (ADR 0010): it receives its configuration, starts the logging and runs the services that register in it. Every service answers `health()`, and a task polls them. HTTP becomes a module of `sietch_transport`, itself a service, that mounts `tower::Service`s. `POST /query` keeps answering as before, as a provisional service registered in the kernel; its abstraction is left for later. The CLI only parses arguments and calls the daemon.

**Blocked by:** 01 (Free agent query).

**Status:** proposed (the questions below need Pedro's answer).

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

**Crates:** `sietch_daemon` (the kernel: `Config`, logging, the `Service` trait, the registry, the health task; no dependency on a transport or an agent) and `sietch_transport` (HTTP as a module). The `sietch` crate becomes the CLI.

- [ ] `Service` trait, dyn-compatible: it runs until a shutdown signal, and `health()` answers Up, Degraded or Down, with a reason.
- [ ] A registry where services register. It starts them in registration order and stops them in reverse. A service that panics or ends with an error is reported Down and does not stop the others.
- [ ] `Daemon` takes the `Config`, starts the logging, runs the registry and stops cleanly on Ctrl-C.
- [ ] A health task iterates registry, service, `health()`, with a timeout on each call (a timeout counts as Down), keeps the last answer of each service and exposes the aggregate.
- [ ] `sietch_transport`, HTTP module: a service that listens and exposes an API to mount a `tower::Service`. Authentication is applied once, as a layer, to everything mounted. A `/health` route, itself registered, shows the aggregate.
- [ ] `POST /query` answers exactly as before, as a provisional registered service; the existing HTTP tests pass, apart from their imports.
- [ ] The CLI only parses arguments and calls the daemon; `keygen` and `import` stay subcommands and use the same wiring of storages.
- [ ] Tests through the interface: the registry and the health with in-memory fake services (up, degraded, down, one that never answers, one that panics); HTTP mounting and authentication through the router.

**Not in this ticket:** restarting a failed service (it is reported, not restarted); the abstraction around the query; the lease service.

**Questions for Pedro:**

- Where does the provisional `/query` service live? The daemon crate loses the free agent, so it cannot be there. My proposal is a `query` module in the `sietch` crate, which already depends on everything, removed or moved when the abstraction is found. It sits a little against "the CLI is only the CLI".
- Should the daemon hold a transport-neutral registry of endpoints (it would depend on `tower` and `http` only), where a service registers a `tower::Service` and the transport reads it? Or does each service call `mount` on the transport directly? With the second, whatever stitches modules together cannot live in the daemon crate.
- New dependencies: `tower` (runtime, today dev only), `http`, and maybe `tokio-util` for the shutdown signal.
