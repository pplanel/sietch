# 04: Base tools under guardrails

**What to build:** The free agent uses the base tools (read, write, edit, search, list, shell). The Guardrails module decides every action in code, against a local guardrails base, before the tool runs. A denied action comes back to the agent as a clear refusal. The middleware hooks before and after a turn and a tool are the point where Guardrails and Observability plug in.

**Blocked by:** 01 (Free agent query).

**Status:** done

**Decided while building, without Pedro (2026-10-27, to review):** the tools act through `LocalSystem`, the interface the Proxy service will expose (Pedro: tools go through the Proxy); `LocalMachine` is the in-process one, and the remote one comes with 14. The guardrails base is a JSON file named by the config's optional `guardrails`; without it every tool call is refused. Rules match an action kind, a path root (judged after `..` is applied) and a whole-word command prefix; an `allow` never matches a command with shell control characters. `edit` reads then writes (not atomic on the target machine yet). Search is a plain substring search.

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. A new crate or a new dependency only with Pedro's ok (skill `add-dependency`; a new crate follows §17). Gate: `just check` green.

- [x] Base tools available in the fixed tool list.
- [x] Trait `Hook` with hooks before and after a turn and a tool.
- [x] The Guardrails module decides yes, no or ask for each action, against a local guardrails base (the single service arrives in 07).
- [x] A denied action never runs, and the agent receives the refusal.
- [x] "Ask", until the queue exists (06), is treated as a denial.
- [x] Tests for the Guardrails module and the Tools module, through each one's interface.
