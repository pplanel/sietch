# 15: Failover

**What to build:** Pedro kills the principal daemon and the first healthy proxy in the priority list takes over, with the next mandate. The free agents, open sessions, approval queue and scheduled events come back. The turn that was in progress restarts without redoing the interrupted tools. Writes from the old principal are refused, and when it comes back, it comes back as a proxy (ADR 0008, 0009).

**Blocked by:** 05 (State store and mandate), 06 (Approval queue), 08 (Session with an objective), 12 (Events: time and session end), 14 (Proxy), 14a (Lease service).

**Status:** proposed (blockers changed with ADR 0009).

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] The principal renews a lease through the lease service; the proxies watch the state continuously (hot standby).
- [ ] Lease expired or released: the first healthy proxy in the list Pedro configured takes it, with the next mandate.
- [ ] The new principal recovers the free agents, the sessions, the queue and the events.
- [ ] The interrupted turn restarts without redoing any interrupted tool.
- [ ] A stuck principal that writes with the old mandate is refused (by identity, history and runtime state).
- [ ] The former principal comes back as a proxy.
- [ ] Tests for the lease service and for routing by role, plus a test with two daemons in the same process sharing an in-memory state store.

**Open:** identity and history are local files today, outside the arbiter, so their refusal of an old mandate and their reach from a new principal on another machine are not settled (DESIGN §6).
