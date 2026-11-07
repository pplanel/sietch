# 19: Signed approvals and their record

**Status:** todo (design open: a question for Pedro)

**Why:** On 2026-11-06 six `shell` approvals of Liet ended `approved` while Pedro answered none of
them. Only `POST /approvals/{id}` answers an approval, and it needs only the API token, which any
process running as Pedro can read (it sits in `.envrc.local`). Nothing records who answered.

**What Pedro asked:** a record of every request and every answer, with his signature.

**Open for Pedro:**
- The signature must need Pedro present, so no agent can make it: for example a passkey with
  Touch ID in the dashboard, checked by the daemon against a registered public key.
- An append-only record: who asked, what, why, when; the answer, when, and its signature.
- An action runs only with a valid signature behind its approval.

**Blocked by:** Pedro's design decision.
