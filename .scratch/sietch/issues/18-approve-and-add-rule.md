# 18: Approve and add a rule

**Status:** todo

**What to build:** When an approval comes in, Pedro has a third answer besides approve and refuse
with a reason: approve and add a rule to the base, so the same kind of action no longer waits for
him.

**Decided by Pedro, 2026-11-06** (outside the v1 spec):
- The dashboard pre-fills a suggested rule from the action and Pedro edits it before saving.
- By default the rule names only the agent that asked (`agents`, from commit `db3cc63`).

**Notes:**
- The approval must carry the action itself (kind, path or directory, command), not only its
  description, so the dashboard can build the suggestion.
- An `allow` rule never matches a command holding `; & | $ > < ( )` or a newline. For such a
  command, the suggestion has to say that the rule will not cover it again.

## Acceptance criteria

- [ ] An approval carries its action.
- [ ] `POST /approvals/{id}` can approve and add a rule in one answer.
- [ ] The dashboard shows a third button with the suggested rule, editable before saving.
- [ ] Tests through the approvals and guardrails interfaces.

**Blocked by:** none.
