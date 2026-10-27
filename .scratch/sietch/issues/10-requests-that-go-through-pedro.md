# 10: Requests that go through Pedro

**What to build:** Two kinds of agent request go to the approval queue and take effect only with Pedro's ok: using a capability outside the session's profile, and proposing a new capability for the catalog.

**Blocked by:** 06 (Approval queue), 09 (Catalog and profile).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Requesting a capability outside the profile goes through the guardrails and, if needed, the queue; once approved, it is available only in that session.
- [ ] Proposing a new capability creates an item in the queue; once approved, it enters the catalog.
- [ ] If refused, the agent receives the refusal.
- [ ] Tests through the interface of the Capabilities and Approvals modules.
