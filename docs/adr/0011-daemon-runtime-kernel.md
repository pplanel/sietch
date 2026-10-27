# The daemon is a runtime kernel; the services register in it

Status: proposed (2026-10-27, for Pedro's review); supersedes ADR 0010.

The daemon is a single long-lived executable that receives its configuration, starts the logging and runs the **services** registered in it. A service enters the registry by implementing the `Service` trait, and the configuration (or Pedro) decides what is registered; there is no discovery. The daemon starts the services in the order they registered and stops them in reverse. Every service answers `health()`, and a task of the daemon keeps polling the registry for it. Every daemon runs every service, whatever its role; each service reads the role to decide whether it acts. The only thing outside the daemon is LeaseD. The CLI is only the CLI: it parses arguments and calls the daemon.

A service composes **primitives**, the core modules that each do one thing and that a client never uses on their own (identity, context, model, history, transports and so on), to deliver one business rule. The services are modules of the daemon crate, so that crate brings most of the dependencies; the kernel itself (registry, health, lifecycle) names no transport.

A **transport** is a primitive, a module of `sietch_transport`: HTTP with SSE and gRPC, others later. It mounts a `tower::Service` (axum, tonic and others) and holds no logic. Each service chooses the transports that fit it, and several run at once. HTTP shares one listener, where each service declares its prefix; gRPC is one server where the services register. The channel through which the principal commands another machine's local system is a service like any other, the Proxy service, over the gRPC transport.

Authentication stays the bearer token, applied by the HTTP transport to everything mounted on it. Moving to mTLS with client certificates, which would take authentication out of the transport, is open.

## Considered Options

- The HTTP server as the shell of the daemon (the code before this): refused, because the daemon would be whatever the handlers hang from, and a second transport would mean moving logic out of them.
- Transports as services that the daemon registers: refused. A transport only carries a service's communication; it is a primitive the service chooses.
- One transport chosen for the whole daemon: refused. Each service chooses, so HTTP and gRPC run side by side.
- A crate per transport: refused. A transport is a module of `sietch_transport`.
- gRPC between daemons as a channel apart from the services: refused. It is the Proxy service on the gRPC transport.
- An abstraction around the query now (`SessionService`, `ChatService`, `ProjectService`): refused until the right one appears. The `/query` endpoint, which served ticket 01 to validate the free agent, is not loaded until there is a service to encapsulate it.
