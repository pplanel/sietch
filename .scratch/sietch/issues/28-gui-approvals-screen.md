# 28: GUI approvals screen (the guardrail queue and the rules)

**What to build:** The Approvals screen on the kit's components alone: the queue of what the agents ask Pedro to decide, with a pane to answer one, and the guardrails' rules in words. An approval is an action and the agent that asks for it; the answers are approve, deny (with an optional comment) and remember (an `allow` or a `deny` rule tied to that agent).

**Blocked by:** 27.

**Status:** done

**Conventions:** follow the "Working on a ticket" section of `CLAUDE.md` and `CONVENTIONS.md`. No new crate, no new dependency. Gate: `just check` green. Every part is a kit component, styled only through the kit's theme; visual polish is a later pass.

- [x] The queue is a `DataTable` (asked as an age in mono, agent, kind, what, session, status), pending first and oldest first within each group; a `TabBar` filters it (pending, answered, expired, all).
- [x] Selecting a row opens a pane beside the queue (`h_resizable`): the agent and the action front and centre, why, the call it belongs to, a denial's comment; for a pending one a `Textarea` for the comment, a `Checkbox` "also add a rule for the agent" that shows the rule each answer would add (an `allow`, a `deny`; a command reads as "commands starting with", never as exact), and Approve and Deny.
- [x] A persistent refusal is valid: `Answer::refuse_always`; the mock adds a `deny` rule tied to the asking agent, carrying the comment; `Invalid` remains for an approval with no agent or no action. The Chat's inline buttons gain "Refuse always".
- [x] A refused answer (not found, already answered, expired, invalid) is said inline with the Chat's wording (`approval_error_text`), and the list is read again after every answer.
- [x] The rules (base, per project, tied to an agent and the approval that added it) are a second tab, each in words: effect, action kinds, `under`, command prefix, reason. Read-only.
- [x] The queue and the rules are read again every 3 s while the screen is open (the task drops with the screen) and on the refresh button; a failed read keeps the last answer and says so.
- [x] `pending(&[ApprovalView]) -> usize` for the sidebar's badge (the shell is not touched yet).
- [x] Pure model with tests: order, filter, age from the injected clock, the wording of a remembered answer, rules in words.
- [ ] The painted result and the interactions are not seen by eye (the binary stayed up for 8 s with no error logged): Pedro to click through the filter, selecting a row, the checkbox and its wording, approving and denying (with a comment and remembered), the rules tab, the refresh, and the divider.
