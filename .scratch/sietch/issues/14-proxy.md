# 14: Proxy

**What to build:** A second daemon, running in the proxy role, gives access to its machine's local system. A session on the principal runs a command or works on a file of a project on that other machine through the proxy. The guardrails are checked on the principal, before dispatch. The proxy also exposes the local processes and terminals (tmux, a dev server) to the agents.

**Blocked by:** 04 (Base tools under guardrails), 08 (Session with an objective).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] gRPC between daemons, authenticated by the `Auth` trait.
- [ ] A daemon in the proxy role serves commands and file operations on its machine.
- [ ] A session tool runs on the project's machine, through the proxy.
- [ ] The guardrails are checked on the principal, with the project rules of the session's project; a denied action never reaches the proxy.
- [ ] Local processes and terminals listed and operable by the agent through the proxy.
- [ ] Tests for the Tools module (dispatch to the proxy) and for the proxy through their interface.
