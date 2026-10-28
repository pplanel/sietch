# 04: Base tools under guardrails

**What to build:** The free agent uses the base tools (read, write, edit, search, list, shell). The Guardrails module decides every action in code, against a local guardrails base, before the tool runs. A denied action comes back to the agent as a clear refusal. The middleware hooks before and after a turn and a tool are the point where Guardrails and Observability plug in.

**Blocked by:** 01 (Free agent query).

**Status:** ready-for-agent

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [ ] Base tools available in the fixed tool list.
- [ ] Trait `Hook` with hooks before and after a turn and a tool.
- [ ] The Guardrails module decides yes, no or ask for each action, against a local guardrails base (the single service arrives in 07).
- [ ] A denied action never runs, and the agent receives the refusal.
- [ ] "Ask", until the queue exists (06), is treated as a denial.
- [ ] Tests for the Guardrails module and the Tools module, through each one's interface.
