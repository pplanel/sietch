# 05: State store and mandate

**What to build:** The state store and the mandate (ADR 0009), still in-process. The state store is where the modules persist their parts of the runtime state, behind a trait. A fenced store refuses a write that carries a mandate lower than the current one. The daemon knows its role, an enum (principal or proxy), and the core routes by it; here the role comes from the typed config and is always principal. Pedro sees role and mandate through the API, and they survive a daemon restart. The lease, its TTL and the loss of the mandate come with the lease service (14a) and failover (15).

**Blocked by:** 01a (Daemon core and transports).

**Status:** proposed (reworked from the earlier "Runtime-state storage" text, after the review of ADR 0009).

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

**Decided by Pedro (2026-10-27):** a daemon that does not renew its lease within the TTL loses the mandate. Until the lease exists (this ticket), a restart keeps the stored mandate, because nobody else can take it.

- [ ] `Role` (enum: principal, proxy) and `Mandate` (newtype) in `sietch_common`.
- [ ] State store trait (name provisional): read, write conditional on a version, watch. A local adapter with an atomic write, and an in-memory one. It knows nothing about mandates.
- [ ] A fenced store, a wrapper over any state store in the same crate: a write carries the mandate, and one lower than the current is refused with a typed error. The rule lives in the wrapper, not in the adapters.
- [ ] The daemon writes its role (from the typed config, principal by default) and its mandate when it starts, and keeps the stored mandate across a restart.
- [ ] A view of role and mandate that other layers can watch.
- [ ] A transport-neutral `role` operation on the daemon core, and an HTTP endpoint (`GET /role`) over it.
- [ ] Tests through the fenced store's interface, including the refusal for an old mandate; the state store contract run against both adapters.
