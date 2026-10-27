# 05: Runtime-state storage

**What to build:** The third storage layer, separate from identity and history, where runtime state lives (ADR 0008). The daemon writes its role and its mandate to it. Every write carries the mandate, and the storage refuses a write with an old mandate. Pedro sees the role and the mandate through the API, and they survive a daemon restart.

**Blocked by:** 01 (Free agent query).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Runtime-state storage trait, with a local adapter and an in-memory one.
- [ ] Every write carries the mandate; a write with a mandate lower than the current one is refused.
- [ ] The daemon writes its role (principal) and its mandate.
- [ ] An HTTP endpoint shows role and mandate.
- [ ] Restarting the daemon preserves what is in runtime-state storage.
- [ ] Tests for runtime-state storage through its interface, including the refusal for an old mandate.
