# 06: Approval queue

**What to build:** When the guardrails answer "ask", the action waits in an approval queue kept in runtime-state storage. Pedro is alerted by a notification and answers over HTTP, from any client. Meanwhile, the agent can keep working on something else.

**Blocked by:** 04 (Base tools under guardrails), 05 (Runtime-state storage).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] An "ask" action enters the queue and does not run until the decision.
- [ ] The queue lives in runtime-state storage and survives a restart.
- [ ] Trait `Notifier`, with a terminal adapter and an in-memory one; Pedro is alerted when an item enters.
- [ ] List and answer approvals over HTTP; yes runs the action, no returns the refusal to the agent.
- [ ] While the action waits, the agent can go on with something else.
- [ ] Tests for the Approvals module through its interface.
