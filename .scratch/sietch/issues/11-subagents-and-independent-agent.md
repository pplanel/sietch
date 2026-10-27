# 11: Subagents and independent agent

**What to build:** A session creates a subagent from an `agent.md` in the catalog. The subagent has no identity and has its own profile and guardrails. Pedro can also run an independent agent: a subagent with no parent session, no identity and no diary, to evaluate the harness.

**Blocked by:** 09 (Catalog and profile).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] A session creates a subagent from an `agent.md` and receives its result.
- [ ] The subagent receives no core, no diary and no identity write tool.
- [ ] The subagent is limited by its profile and by the guardrails.
- [ ] Run an independent agent through the API, with no parent session.
- [ ] Tests for the Subagents module through its interface.
