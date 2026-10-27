# Lint and format config is not yours to change

`cargo fmt` and `cargo clippy -D warnings` are the source of truth for style. Run both on every
change and fix the code, never the rule.

Forbidden, to relax any formatting or lint rule:

- editing `rustfmt.toml` or `clippy.toml`;
- editing `[workspace.lints*]` or `[lints]` in any `Cargo.toml`;
- adding `#[allow(...)]` without a true invariant and a comment saying why (CONVENTIONS §6).

If a lint seems wrong, stop and tell Pedro. Settings and a hook block the config edits; the
invariant-reviewer checks the diff for the rest.
