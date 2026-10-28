# 07: Single guardrails and project rules

**What to build:** The guardrails become a single service, managed by Pedro, with a replica in each daemon, its copy until the next sync. A change to the guardrails base takes effect without restarting the daemon. A local edit is merged into the replica and applies only to the project it refers to, after it is approved through the queue (ADR 0004).

**Blocked by:** 06 (Approval queue).

**Status:** done

**Decided while building, without Pedro (2026-10-27, to review):** the single guardrails live in the runtime state (`guardrails/base`, `guardrails/projects/<id>`), so the storage backend is what makes them single across daemons; each daemon's Guardrails service syncs them into its `Replica` on every change of the state, and the tools decide from the replica. The config's guardrails file only seeds the base on the first run; after that Pedro edits it with `PUT /guardrails`. A project rule is proposed with `POST /guardrails/projects` (Pedro's local edit, from any client), kept under `guardrails/proposals/<approval>` and applied by the next sync after Pedro approves it, restart or not; it applies to actions under the project's root, after the base's `deny` rules (hard definitions no project loosens) and ahead of the rest of the base, since Pedro approved it for that project. That order came from the review; Pedro to confirm it. A rule whose `under` is relative or holds `..`, or whose `command` is empty, is refused, whether it is seeded, PUT or proposed. Agents do not propose rules yet (ticket 10).

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [x] The single guardrails service, and the daemon syncing its replica with it.
- [x] Between syncs, and when a sync fails, the daemon decides from its replica.
- [x] A change to the guardrails base takes effect without restarting the daemon.
- [x] A proposed project rule enters the queue and takes effect only after Pedro approves it.
- [x] A project rule applies only to the project it refers to, merged into the replica.
- [x] Tests for the Guardrails module covering the replica, change without restart, and the scope of project rules.
