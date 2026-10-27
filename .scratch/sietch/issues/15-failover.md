# 15: Failover

**What to build:** Pedro kills the principal daemon and the first healthy proxy in the priority list takes over, with the next mandate. The free agents, open sessions, approval queue and scheduled events come back. The turn that was in progress restarts without redoing the interrupted tools. Writes from the old principal are refused, and when it comes back, it comes back as a proxy (ADR 0008).

**Blocked by:** 05 (Runtime-state storage), 06 (Approval queue), 08 (Session with an objective), 12 (Events: time and session end), 14 (Proxy).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] The principal renews a lease in runtime-state storage; the proxies read the state continuously (hot standby).
- [ ] Lease expired: the first healthy proxy in the list Pedro configured takes it, with the next mandate.
- [ ] The new principal recovers the free agents, the sessions, the queue and the events.
- [ ] The interrupted turn restarts without redoing any interrupted tool.
- [ ] A stuck principal that writes with the old mandate is refused (by identity, history and runtime state).
- [ ] The former principal comes back as a proxy.
- [ ] Tests for the Role module, plus a test with two daemons in the same process sharing an in-memory runtime-state storage.
