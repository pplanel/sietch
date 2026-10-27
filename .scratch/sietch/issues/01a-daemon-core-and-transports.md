# 01a: Daemon core and transports

**What to build:** The daemon stops being "the axum server". A core holds what the daemon does as an in-process interface, and HTTP becomes one transport over it (ADR 0010). Nothing changes for clients: `POST /query` answers as before.

**Blocked by:** 01 (Free agent query).

**Status:** proposed (needs Pedro's ok on ADR 0010 and on the new crates).

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

**Proposed crates:** `sietch_daemon` (the core and its supervisor) and `sietch_http` (the transport). The `sietch` crate stays the binary and the configuration.

- [ ] The core exposes the query operation as a typed interface with no HTTP types (no axum, no `http`, no SSE).
- [ ] HTTP is a transport: it authenticates, parses, calls the core and maps the answer to SSE. No business logic in it.
- [ ] `POST /query` behaves exactly as before; the existing HTTP tests pass unchanged.
- [ ] The core is tested without any transport: a query through its interface, scripted fake model, injected clock.
- [ ] The binary composes the core and starts the transport; adding a routine to the core touches no transport.
