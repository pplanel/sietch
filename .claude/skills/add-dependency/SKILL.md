---
name: add-dependency
description: Add a third-party dependency to the sietch workspace the way CONVENTIONS section 14 and the hakari workspace-hack require. Use when a build step needs a new crate, after Pedro approved it.
---

Every new dependency needs a clear reason; avoid a crate for a few lines of code. Prefer well-maintained crates over hand-rolled equivalents for solved problems.

1. **Reason.** Write one line: what it is for and why not a few lines of code. Put it in the PR. If Pedro has not approved the dependency, stop and ask.
2. **Declare once** in `[workspace.dependencies]` of the root `Cargo.toml`. Use only that section; never touch `[workspace.lints*]` or `[lints]`.
3. **Use it** in the member crate as `dep = { workspace = true }`. Don't let logic crates depend on a client (SQLite, `rig`, HTTP); keep it behind a trait in the crate that owns the boundary.
4. **Re-wire the workspace-hack:** `cargo hakari generate`, and `cargo hakari manage-deps` if you added a member crate (or `just bootstrap`). Never hand-edit the `HAKARI SECTION` of `my-workspace-hack/Cargo.toml` and never remove its dependency line.
5. **Verify:** `just check`, which includes `cargo hakari generate --diff` and `cargo hakari verify`.

Run everything in the environment `.envrc` loads. A new crate in the workspace follows the same steps and needs a real boundary first (CONVENTIONS §1).
