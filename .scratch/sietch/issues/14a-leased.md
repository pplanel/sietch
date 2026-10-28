# 14a: LeaseD

**What to build:** LeaseD as a process of its own (ADR 0009). It holds the lease and the mandate in the NATS cluster, outlives the daemon and watches it. The state store gets its NATS adapter. Pedro kills the daemon with SIGKILL and LeaseD keeps running and releases the lease at once; a hung daemon loses the lease at its TTL.

**Blocked by:** 05 (State store and mandate), 01a (Daemon runtime kernel). Outside this repo: the NATS cluster, 3 voters, running through nix-darwin (Pedro reviews that PR).

**Status:** ready-for-agent. It may be split when it is planned.

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency (the NATS client) only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Moved from 05 (Pedro, 2026-10-27): `Role` (principal, follower) and `Mandate`; the fencing of the part of the runtime state only the principal operates (a write with an old mandate is refused, the rule outside the backends); how Pedro sees each daemon's role and mandate (story 13), not through `/health`.
- [ ] Spike first: two competing writers against a NATS JetStream server prove that a write made under a lost lease is refused atomically. If it cannot be done, stop and tell Pedro; ADR 0009 is reopened.
- [ ] LeaseD is a binary of its own; the daemon reaches it over its IPC API.
- [ ] State store adapter for NATS: conditional write and watch.
- [ ] LeaseD renews the lease only while the daemon's heartbeat arrives; a daemon that stops sending it loses the lease and the mandate at its TTL, and taking the lease again gives the next mandate.
- [ ] LeaseD sees the daemon's process die, SIGKILL included, and releases the lease at once.
- [ ] Killing the daemon does not stop LeaseD.
- [ ] A principal that cannot renew its lease steps down.
- [ ] Tests through the interface with the in-memory store and a fake clock; the NATS adapter against a `nats-server` on localhost, no other network.

**To debate when this ticket starts, with a spike:** is LeaseD the parent of the daemon (`waitpid`, no PID reuse) or its sibling under launchd (`kqueue` process watch, with the PID reuse window)? List the pros and cons first.

**Infra:** nothing before this ticket needs it. When it starts, `nats-server` must come from the flake dev shell (a flake change, with Pedro's ok) and the cluster from nix-darwin.
