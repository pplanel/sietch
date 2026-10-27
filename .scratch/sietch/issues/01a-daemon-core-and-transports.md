# 01a: Daemon core and transports

**What to build:** The daemon stops being "the axum server". A core holds what the daemon does as an in-process interface, and HTTP becomes one transport over it (ADR 0010). Nothing changes for clients: `POST /query` answers as before.

**Blocked by:** 01 (Free agent query).

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

**Crates:** `sietch_daemon` (the core) and `sietch_transport` (the transports, with HTTP as its `http` module). The `sietch` crate stays the binary and the configuration.

- [x] The core exposes the query operation as a typed interface with no HTTP types (no axum, no `http`, no SSE).
- [x] HTTP is a transport: it authenticates, parses, calls the core and maps the answer to SSE. No business logic in it.
- [x] `POST /query` behaves exactly as before; the existing HTTP tests pass unchanged.
- [x] The core is tested without any transport: a query through its interface, scripted fake model, injected clock.
- [x] The binary composes the core and starts the transport; adding a routine to the core touches no transport.

**Left for the first routine:** a supervisor that runs routines. None exists yet, so adding one now would be dead code (CONVENTIONS §16); it arrives with the first routine (ticket 05).
