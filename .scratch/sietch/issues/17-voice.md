# 17: Voice

**What to build:** An agent can speak. Speaking is an action the agent chooses, a `speak` tool, not
a marker in its text. The daemon turns the text into audio through a `SpeechProvider` and streams
it to the client with the answer; the client plays it where Pedro is (the dashboard, in the
browser). The daemon never plays sound itself.

**Decided by Pedro, 2026-11-06** (outside the v1 spec): the `speak` tool; audio as an answer event
the client plays; a new crate `sietch_voice` with the trait, the Gemini adapter and an in-memory
fake; `reqwest` for the Gemini call.

**Blocked by:** 04 (Base tools under guardrails).

**Status:** in-progress

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. Gate:
`just check` green.

- [ ] Crate `sietch_voice`: trait `SpeechProvider`, adapter `GeminiSpeech` (saved voice, style
      instruction), fake `ScriptedSpeech`.
- [ ] A `speak` tool, with its own action under the guardrails.
- [ ] The audio reaches the client as an answer event; the history records what was said, not
      the audio.
- [ ] The dashboard plays it.
- [ ] Config: the Gemini key from the secrets, the voice and the style; no voice configured means
      no `speak` tool.
- [ ] Tests for the Voice module through its interface, without network.
