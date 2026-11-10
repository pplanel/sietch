# 23: Session vocabulary in `sietch_common`

**What to build:** The plain data of a session and of the model's conversation moves to `sietch_common`, next to `SessionId`, so a client of the daemon can use it without depending on the model boundary or the agents' orchestration. Motivation (Pedro, 2026-11-10): `sietch_model` was mostly data, and only its Anthropic adapter needs `rig`; a client depending on `sietch_agents` also reached the whole `Session`, conversation included.

**Blocked by:** none.

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. Gate: `just check` green and `nix flake check`.

- [x] To `sietch_common`: `Message`, `AssistantTurn`, `ToolCall`, `ToolResult` and `NativeTurn` (the conversation); `Usage`, `ModelId` and `CallReport` (what a model call consumed); `Opener` and `Stage` (the session's vocabulary). Their JSON shapes are fixed by tests.
- [x] `sietch_model` keeps the model boundary (`ModelProvider` and its request, event and error types, `ScriptedModel`, `AnthropicModel`) and `ToolSpec`, and re-exports what moved, so its dependents do not change; `sietch_agents` re-exports `Opener` and `Stage` the same way.
- [x] `sietch_observability` no longer depends on `sietch_model`, so it does not reach `rig`.
- [x] `NativeTurn` is built with `new` and read with `as_str`, since only the provider's adapter, in another crate now, makes one. Its `Debug` still shows only its size. Open for Pedro: this lets any crate build one; the encapsulation that kept it to the adapter is gone.
