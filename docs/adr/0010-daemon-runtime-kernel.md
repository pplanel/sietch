# The daemon is a runtime kernel; the services register in it

Status: accepted (2026-10-27, PR #5); reworked 2026-10-28, for Pedro's review.

The daemon is a long-lived process that receives its configuration, starts the logging and runs the **services** that register in it through a `Service` trait. It starts them in the order they registered and stops them in reverse. Every service answers `health()`, and a task of the daemon keeps polling the registry for it. The daemon never depends on a transport, and at first on no agent. The services are modules of the daemon crate, in several kinds (a `SessionService`, an `ObservabilityService` and so on), and they stitch the modules of the system together; each arrives with its own ticket. The CLI is only the CLI: it parses arguments and calls the daemon.

A transport is a module of `sietch_transport`, HTTP first, and is itself a service. It exposes an API to mount a `tower::Service` (axum, tonic and others), holds no logic of its own, and authenticates what is mounted on it.

The gRPC between daemons is a different thing: the channel through which the principal commands a proxy's local system for a session. It is not a way for clients to reach the daemon.

## Considered Options

- The HTTP server as the shell of the daemon (the code before this): refused, because the daemon would be whatever the handlers hang from, and a second transport would mean moving logic out of them.
- The daemon starting the transports itself: refused, because it would depend on them. They register like any other service.
- A crate per transport: refused. A transport is a module of `sietch_transport`.
- An abstraction around the query now (`SessionService`, `ChatService`, `ProjectService`): refused until the right one appears. The query stays a provisional service that talks to the free agent directly.
