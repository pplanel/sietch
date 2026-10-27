# 13: Events: between agents and external

**What to build:** Liet sends a message to Duncan, and it reaches him as an event. Something external, such as a webhook or a file change, also wakes an agent.

**Blocked by:** 12 (Events: time and session end).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] "Agent-to-agent message" source: one agent sends, and the recipient's free agent receives.
- [ ] "Webhook" source: an authenticated HTTP endpoint generates an event for the target agent.
- [ ] "File" source: a change to a watched path generates an event.
- [ ] Tests for each source through the `EventSource` interface.
