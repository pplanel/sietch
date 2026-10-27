# 08: Session with an objective

**What to build:** Pedro, or the free agent, opens a session over HTTP giving the agent, the objective and the project. The same agent can have several sessions open at the same time, all kept in runtime state. The agent proposes the end and whoever opened the session confirms. After each turn, tool results the response did not use are pruned. Cost is totaled per session and per agent, and the agent can reread its own summarized reasoning. There is no profile yet (it arrives in ticket 09).

**Blocked by:** 02 (The agent is who it is), 04 (Base tools under guardrails), 05 (State store and mandate).

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [x] Open a session (agent, objective, project), by Pedro over HTTP and by the free agent.
- [x] Several concurrent sessions of the same agent; their state is kept in runtime state.
- [x] List the open sessions and the objective of each one.
- [x] The agent proposes "objective accomplished"; the session closes only when whoever opened it confirms.
- [x] The guardrails use the project rules of the session's project.
- [x] Pruning, after each turn, of tool results the response did not use.
- [x] Cost ledger per session and per agent; summarized reasoning queryable by the agent itself.
- [x] Tests for the Agents and sessions module through its interface.

**Decided while building (for Pedro to confirm):**

- **Pruning.** The spec does not say how to tell whether the answer "used" a tool result. The reading taken: once a turn is answered, the content of *every* tool result kept in the session's conversation is replaced by a stub; the call and its result stay paired, as the provider requires. The answer already holds what it took from them. It is one function (`prune` in `sietch_agents::session`), so another reading is a small change.
- **Turns.** Opening a session does not run a turn. Pedro drives it with `POST /sessions/{id}/turns`. A session the free agent opens (`open_session`) starts working toward its objective at once, in the background, since nobody else drives it. One turn per session at a time (409 otherwise); several sessions, of the same agent too, run at once. A turn on a session whose end was proposed puts it back to work.
- **End.** The agent proposes with the `propose_end` tool. Whoever opened the session confirms: Pedro with `POST /sessions/{id}/end`, the free agent with `confirm_session_end`, and only for its own agent's sessions. A closed session leaves the runtime state; its record stays in history. The "session ended" event is ticket 12.
- **Cost and reasoning.** Each ledger record of a session's call carries the session's id (`SessionId` moved to `sietch_common`), so the ledger is per session and survives the close. An open session also keeps its running cost and the summarized reasoning of each call; the agent rereads it with `session_reasoning`. An agent's total covers its sessions, open and closed (`GET /costs/{agent}`, kept in the runtime state under `session_costs/`). The free agent's own queries stay in the ledger only.
- **Project rules.** A session judges actions with the base and only the rules of its project, or of a project holding it (`Guardrails::decide_for`). The project path is taken as given, not resolved through symlinks, since it may be on another machine (Proxy, ticket 14).
- **The tool list.** The session tools and the free agent's session tools are added to the turn's tools. ADR 0003's fixed list (with the catalog's meta-tools) arrives with ticket 09.
