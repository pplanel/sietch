# 14: Proxy service

**What to build:** The Proxy service gives access to its machine's local system; it runs in every daemon, whatever the role (ADR 0011). A session on the principal runs a command or works on a file of a project on another machine, a follower, through that machine's Proxy service. The guardrails are checked on the principal, before dispatch. The Proxy service also exposes the local processes and terminals (tmux, a dev server) to the agents.

**Blocked by:** 04 (Base tools under guardrails), 08 (Session with an objective).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] The gRPC transport, a module of `sietch_transport`: one server where the services register, authenticated by the `Auth` trait.
- [ ] The Proxy service, on gRPC, serves commands and file operations on its machine.
- [ ] A session tool runs on the project's machine, through its Proxy service.
- [ ] The guardrails are checked on the principal, with the project rules of the session's project; a denied action never reaches the Proxy service.
- [ ] Local processes and terminals listed and operable by the agent through the Proxy service.
- [ ] Tests for the Tools module (dispatch to the Proxy service) and for the Proxy service through their interface.
