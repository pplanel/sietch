# The daemon is a set of routines; the API is one way to reach it

Status: superseded by ADR 0011 (accepted 2026-10-27, PR #5).

The daemon is a long-lived process that runs routines (agents, role, events and so on) under a supervisor. It is not an HTTP server. The core exposes what the daemon can do as an in-process interface (query, state), and each way of reaching it is a thin transport that translates a protocol and holds no logic: HTTP with SSE for clients now; a local socket and others later. A transport authenticates before it calls the core. Adding a transport never changes the core.

The gRPC between daemons is a different thing: the channel through which the principal commands a proxy's local system for a session. It is not a way for clients to reach the core.

## Considered Options

- The HTTP server as the shell of the daemon (the code today): refused, because the daemon would be whatever the handlers hang from, and a second transport would mean moving logic out of them.
- A `Transport` trait now: refused, because with one transport it is speculative abstraction (CONVENTIONS §16). A new transport is one more crate that calls the same core.
