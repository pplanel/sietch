# 12: Events: time and session end

**What to build:** A schedule wakes the free agent with a fresh context. When a session ends, the free agent of that session's agent is notified. An event can also open a session, and in that case it is the free agent that confirms the end, and it can escalate to Pedro. Scheduled events are kept in runtime-state storage.

**Blocked by:** 08 (Session with an objective).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Trait `EventSource`, extensible, with a time source (time of day and interval).
- [ ] An event wakes the free agent of the right agent, with a fresh context.
- [ ] The end of a session fires the "session end" event for the free agent.
- [ ] An event can open a session; the free agent confirms its end or escalates to Pedro.
- [ ] Scheduled events live in runtime-state storage and survive a restart.
- [ ] Tests for the Events module through its interface.
