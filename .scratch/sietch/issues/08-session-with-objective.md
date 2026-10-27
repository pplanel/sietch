# 08: Session with an objective

**What to build:** Pedro, or the free agent, opens a session over HTTP giving the agent, the objective and the project. The same agent can have several sessions open at the same time, all kept in runtime-state storage. The agent proposes the end and whoever opened the session confirms. After each turn, tool results the response did not use are pruned. Cost is totaled per session and per agent, and the agent can reread its own summarized reasoning. There is no profile yet (it arrives in ticket 09).

**Blocked by:** 02 (The agent is who it is), 04 (Base tools under guardrails), 05 (Runtime-state storage).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Open a session (agent, objective, project), by Pedro over HTTP and by the free agent.
- [ ] Several concurrent sessions of the same agent; their state is kept in runtime-state storage.
- [ ] List the open sessions and the objective of each one.
- [ ] The agent proposes "objective accomplished"; the session closes only when whoever opened it confirms.
- [ ] The guardrails use the project rules of the session's project.
- [ ] Pruning, after each turn, of tool results the response did not use.
- [ ] Cost ledger per session and per agent; summarized reasoning queryable by the agent itself.
- [ ] Tests for the Agents and sessions module through its interface.
