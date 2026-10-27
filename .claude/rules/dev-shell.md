# The environment comes from `.envrc`

`.envrc` runs `use flake`, so direnv loads the flake dev shell when you are in this directory. The
toolchain (pinned Rust, `just`, `cargo-nextest`, `cargo-hakari`, `cargo-edit`) comes only from
there. Do not use a toolchain from anywhere else, and do not install software outside the flake;
if a tool is missing, stop and say so.

- Run `cargo`, `just` and hakari commands from the repo root, in the environment direnv loaded.
- If a command is not found, your shell did not load it. Run it as `direnv exec . <command>` rather than reaching for another toolchain.
- Tests and builds never reach the network; the hermetic check is `just check-nix`.
