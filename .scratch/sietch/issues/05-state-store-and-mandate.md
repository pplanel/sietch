# 05: State store and mandate

**What to build:** The state store and the mandate (ADR 0009), still in-process. The state store is where the modules persist their parts of the runtime state, behind a trait. The `Role` module holds the daemon's role and mandate. Every write to the store carries the mandate, and one with a mandate lower than the current is refused. Other layers read role and mandate from a view that can be watched. Pedro sees them through the API, and they survive a daemon restart. The lease service as a process, NATS and the lease itself come later (14a, 15).

**Blocked by:** 01a (Daemon core and transports).

**Status:** proposed (reworked from the earlier "Runtime-state storage" text, after the review of ADR 0009).

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] State store trait (name provisional): read, write conditional on a version, watch. A local adapter with an atomic write, and an in-memory one. It knows nothing about mandates.
- [ ] Writes to the store go through a writer that carries the mandate; one with a mandate lower than the current is refused with a typed error. The rule belongs to the mandate, not to the store trait.
- [ ] The daemon writes its role (principal, from the typed config) and its mandate when it starts.
- [ ] A view of role and mandate that other layers can watch.
- [ ] A transport-neutral `role` operation on the daemon core, and an HTTP endpoint (`GET /role`) over it.
- [ ] Restarting the daemon preserves role and mandate.
- [ ] Tests through the `Role` interface, including the refusal for an old mandate; the store trait's contract run against both adapters.

**Questions for Pedro:**

- Does a restart of the same daemon keep its mandate? My reading of the glossary ("the period during which a daemon is principal") is that only a takeover raises it (ticket 15).
- Two crates, `sietch_state` (the store trait with its adapters, which sessions, queue and events will use too) and `sietch_role`? That is my lean, following the crate-per-module rule.
