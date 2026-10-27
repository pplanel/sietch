# 14b: Events over NATS

**What to build:** An `EventSource` adapter that reads from NATS JetStream with a durable consumer, consumed only by the principal (ADR 0009). An event published while there is no principal is delivered to the new one after the failover. The agent-to-agent source of ticket 13 can move onto it later.

**Blocked by:** 12 (Events: time and session end), 14a (Lease service).

**Status:** proposed (needs Pedro's ok on ADR 0009).

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] `EventSource` adapter for NATS with a durable consumer, delivered at least once with an ack.
- [ ] Only the principal consumes; a daemon that loses the role stops consuming.
- [ ] An event published with no principal is delivered to the new principal.
- [ ] A redelivered event does not wake the agent twice (idempotent by event id).
- [ ] Tests through the `EventSource` interface.
