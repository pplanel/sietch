# 14a: Lease service

**What to build:** The lease service as a process of its own (ADR 0009). It holds the lease and the mandate in the NATS cluster, outlives the daemon and watches it. The state store gets its NATS adapter. Pedro kills the daemon with SIGKILL and the lease service keeps running and releases the lease at once; a hung daemon loses the lease at its TTL.

**Blocked by:** 05 (State store and mandate), 01a (Daemon core and transports). Outside this repo: the NATS cluster, 3 voters, running through nix-darwin (Pedro reviews that PR).

**Status:** proposed (needs Pedro's ok on ADR 0009). It may be split when it is planned.

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency (the NATS client) only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Spike first: two competing writers against a NATS JetStream server prove that a write made under a lost lease is refused atomically. If it cannot be done, stop and tell Pedro; ADR 0009 is reopened.
- [ ] The lease service is a binary of its own; the daemon reaches it over a local socket transport.
- [ ] State store adapter for NATS: conditional write and watch.
- [ ] The lease service renews the lease only while the daemon's heartbeat arrives; a daemon that stops sending it loses the lease and the mandate at its TTL, and taking the lease again gives the next mandate.
- [ ] The lease service sees the daemon's process die, SIGKILL included, and releases the lease at once.
- [ ] Killing the daemon does not stop the lease service.
- [ ] A principal that cannot renew its lease steps down.
- [ ] Tests through the interface with the in-memory store and a fake clock; the NATS adapter against a `nats-server` on localhost, no other network.

**To debate when this ticket starts, with a spike:** is the lease service the parent of the daemon (`waitpid`, no PID reuse) or its sibling under launchd (`kqueue` process watch, with the PID reuse window)? List the pros and cons first.

**Infra:** nothing before this ticket needs it. When it starts, `nats-server` must come from the flake dev shell (a flake change, with Pedro's ok) and the cluster from nix-darwin.
