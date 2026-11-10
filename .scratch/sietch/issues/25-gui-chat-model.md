# 25: GUI chat model: the transcript and its activity rows

**What to build:** The part of the Chat that has no pixels: the `chat` module turns the events of a turn into a transcript, and groups the transcript into rows the way p2 does ("Ran 4 commands, read a file · 5 steps"). The Chat screen, the activity panel and the tool cards render from this; nothing here imports `gpui`.

**Blocked by:** 21.

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. No new crate, no new dependency. Gate: `just check` green. Visual design is a later pass; this ticket is behaviour.

- [x] `chat::tool`: the kind of a tool call (`read`, `write`, `edit`, `list`, `search`, `shell`, other) and the one-line headline of its input (the command of a shell call, the path of a read), read through a typed input, never through `serde_json::Value`.
- [x] `chat::transcript`: `Transcript` applies `TurnEvent`s in order: consecutive text fragments make one answer, consecutive reasoning fragments one thought, a tool call goes `running`, `waiting` (an approval asks) and `ran`/`failed`/`refused`; a failure ends the turn with a failure entry. A result for a call nobody started is a typed error.
- [x] `chat::activity`: `rows` groups every run of thoughts and tool calls between two messages into one activity row, with its summary ("Ran 4 commands, read a file"), its step count, its state (waiting, running, done with how many failed or refused) and its total duration.
- [x] Tests through the public interface, with the mock's demo turn as one case, no window.
