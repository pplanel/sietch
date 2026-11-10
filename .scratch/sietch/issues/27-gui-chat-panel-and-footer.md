# 27: GUI chat activity panel, plain transcript and status footer

**What to build:** Bring the Chat closer to the p2 reference, on the kit's components alone: an activity is one row in the transcript and opens its steps in a right-hand panel; the transcript is a centred column without bubbles on the agent's side, each message with a footer (copy, time); under the composer a status footer shows the model, the cache hit rate, the cost and how full the context is.

**Blocked by:** 26.

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. No new crate, no new dependency. Gate: `just check` green. Every part is a kit component, styled only through the kit's theme; visual polish is a later pass.

- [x] An activity is a single row (`ListItem`): a check, a `Spinner` or a "needs approval" `Tag`, the summary, step count, duration and a chevron; a failure or a refusal is said in a `Tag` ("2 failed"), not only coloured.
- [x] Clicking the row opens the activity's steps in a panel beside the transcript (`h_resizable` with a second `resizable_panel`, in the screen); clicking it again, the close `Button` or Esc closes it. Which activity is open is kept per conversation (`Panel` in `screens::chat::model`, tested). The panel lists a slice of steps, so a panel of all the steps of a session is the same list.
- [x] A step row shows the kind glyph (`Icon`), the name, the headline (mono, truncated), the state with its duration, the time and a chevron; clicking it opens it in place (`Collapsible`): the reason beside the word "failed" or "refused", the Input (`$ command` or the path) and the Output in mono blocks on the `terminal_*` colours, cut at 40 lines.
- [x] A step that waits shows Approve, Approve always and Refuse in its opened body (open by default), and "needs approval" on the row.
- [x] The transcript is a centred column (`max_w(relative(0.8))`); the agent's answer is Markdown without a bubble; Pedro's message is a `Muted` `Bubble`; each message has a `MessageFooter` with a `Clipboard` copy button and the time of day.
- [x] The pure model keeps time: `Said { text, at }` on messages and `at` on `ToolEntry`, stamped by `say_at` / `apply_at` from the injected `Clock` (`Services::clock`); tested.
- [x] `Totals` (`chat::totals`): cost, tokens, cache hit rate `cache_read / (input + cache_read + cache_write)`, the latest model and the latest call's context size, fed from `TurnEvent::Call` in `Transcript::apply`; tested.
- [x] The status footer is a `StatusBar` with the model, `cache N%`, the cost and, when the session view says its window, a `Progress` with "N%/1.00M". `SessionView::context_window` is a `proposed` field (the mock supplies 1,000,000); without it there is no bar.
- [ ] The painted result and the interactions are not seen by eye (the binary stayed up for 8 s with no error logged): Pedro to click through opening and closing the panel (row, close button, Esc), expanding a step, approving `cargo test` from the panel, copying a message, and dragging the divider.
