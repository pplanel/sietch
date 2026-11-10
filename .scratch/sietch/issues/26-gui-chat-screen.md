# 26: GUI chat screen

**What to build:** The Chat, the app's main screen, built on the transcript of ticket 25 and on the kit's components alone: an agent selector, the transcript as rows (messages, activity rows with their steps and tool cards, failures), the inline approval on a waiting tool, and a composer that sends a message and follows the turn as it streams.

**Blocked by:** 24, 25.

**Status:** in-progress

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. No new crate, no new dependency. Gate: `just check` green. Every part is a kit component, styled only through the kit's theme; visual polish is a later pass, this ticket is structure, behaviour and states.

- [x] `screens::chat` is registered in the binary as the first screen, so the window opens on it.
- [x] An agent selector (`TabBar`) over the agents; choosing one uses its latest open session (`Client::sessions`), else opens one with the objective "chat" and the project "/work" (a real picker is a later ticket); one `Transcript` is kept per session, so switching back finds it. A failure to open shows its text and a retry.
- [x] The transcript is a `MessageScroller` over `rows(...)`: the user's message as a `Message`/`Bubble` aligned end, the answer as Markdown (`TextView`), a failure as a destructive `Bubble`, an activity row as a `Collapsible` with its summary, step count, duration and state (waiting, running with a `Spinner`, done with failed and refused counts as `Tag`s that say the word).
- [x] Expanded, an activity lists its steps: a thought (collapsible) or a tool card (`GroupBox`: kind, headline, state, duration, the reason it failed or was refused, the output in a mono block on the `terminal_*` colours, cut at 40 lines with the rest counted).
- [x] A tool in `Waiting(approval)` shows Approve, Approve always and Refuse, which call `Client::answer`; a `ClientError` is shown under the card in an `Alert`, worded for Pedro.
- [x] The composer is a `Textarea` and a send `Button`: Enter sends, Shift+Enter breaks the line, both are disabled while a turn is open; the turn is driven as a stream, each event applied to the transcript (an `UnknownCall` is logged and skipped), the scroller told what grew; an error in the stream, or a stream that ends early, becomes a visible failure.
- [x] Tests of the pure part without a window: which session an agent talks in, what counts as a message, the wording of durations and refused answers, the cut of a long output.
- [ ] One headless render and interaction test: skipped, it needs `gpui-kit`'s `test-support` feature as a dev-dependency (a Cargo and hakari change that needs Pedro's word).
- [ ] The painted result and the interactions are not seen by eye (the binary stayed up for 8 s with no error logged): Pedro to click through sending a message, expanding an activity row, and approving the `cargo test`.

Note: ticket 27 replaced the expanding activity row and its tool cards with a single row and a side panel; the criteria above describe what 26 delivered.
