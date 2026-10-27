# 07: Single guardrails and project rules

**What to build:** The guardrails become a single service, managed by Pedro, with a replica in each daemon to decide offline. A change to the guardrails base takes effect without restarting the daemon. A local edit is merged into the replica and applies only to the project it refers to, after it is approved through the queue (ADR 0004).

**Blocked by:** 06 (Approval queue).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] The single guardrails service, and the daemon syncing its replica with it.
- [ ] Without access to the service, the daemon decides from the replica.
- [ ] A change to the guardrails base takes effect without restarting the daemon.
- [ ] A proposed project rule enters the queue and takes effect only after Pedro approves it.
- [ ] A project rule applies only to the project it refers to, merged into the replica.
- [ ] Tests for the Guardrails module covering the offline replica, change without restart, and the scope of project rules.
