{
  description = "Modern multi-crate Rust workspace using Nix Flakes, Crane, and Rust-Overlay";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";

    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };

    # Crane is a pure library flake and no longer takes a nixpkgs input
    crane.url = "github:ipetkov/crane";
    duckdb-nix.url = "github:pplanel/duckdb-nix";
  };

  outputs = {
    self,
    nixpkgs,
    flake-utils,
    rust-overlay,
    crane,
    duckdb-nix,
  }:
    (flake-utils.lib.eachDefaultSystem (
      system: let
        pkgs = import nixpkgs {
          inherit system;

          overlays = [(import rust-overlay) duckdb-nix.overlays.default];
        };
        inherit (pkgs) lib;

        # 1. Toolchain definition
        rustToolchain = pkgs.rust-bin.stable.latest.default.override {
          extensions = ["rust-src" "rust-analyzer" "clippy" "rustfmt"];
        };

        # Nightly toolchain, used only by the fmt and clippy checks below.
        # rustfmt.toml relies on nightly-only options (version, imports_granularity,
        # group_imports, wrap/normalize_comments), so those checks need nightly rustfmt.
        # Pinned to whatever nightly the locked rust-overlay ships, so it stays reproducible.
        rustNightlyToolchain = pkgs.rust-bin.nightly.latest.minimal.override {
          extensions = ["rustfmt" "clippy"];
        };

        # Coverage toolchain: same stable rustc as the default toolchain, plus
        # llvm-tools-preview. On macOS/aarch64 tarpaulin uses the LLVM coverage
        # engine (ptrace is x86_64-Linux only), which needs llvm-profdata/llvm-cov
        # from that component. Adding an extension does not change the rustc
        # version, so the `cargoArtifacts` dependency cache below is still reused.
        rustCoverageToolchain = pkgs.rust-bin.stable.latest.default.override {
          extensions = ["rust-src" "llvm-tools-preview"];
        };

        # 2. Initialize Crane
        craneLib = (crane.mkLib pkgs).overrideToolchain rustToolchain;
        craneLibNightly = (crane.mkLib pkgs).overrideToolchain rustNightlyToolchain;
        craneLibCoverage = (crane.mkLib pkgs).overrideToolchain rustCoverageToolchain;

        # 3. Base workspace source for dependency caching and workspace-wide checks
        # Non-Cargo files the crates embed with `include_str!` (the dashboard page);
        # crane's Cargo-only filters would drop them from the sandbox.
        embeddedFiles = lib.fileset.fileFilter (file: file.hasExt "html") ./crates;
        src = lib.fileset.toSource {
          root = ./.;
          fileset = lib.fileset.union (craneLib.fileset.commonCargoSources ./.) embeddedFiles;
        };

        # crane keys the dependency-only build (`cargoArtifacts`) on the cleaned
        # workspace manifests and Cargo.lock, and `package.version` is one of the
        # fields it keeps. Every `cog bump` release rewrites the workspace version
        # in Cargo.toml, crates/my-workspace-hack/Cargo.toml and the eight workspace
        # entries of Cargo.lock, which would otherwise invalidate the entire
        # third-party dependency cache and make CI recompile every dependency on
        # the first run after each release. A third-party artifact's fingerprint
        # does not depend on our crates' version, so we pin it to 0.0.0 for the
        # deps build only; the real builds below still use the true version and
        # reuse these cached dependencies.
        depsSrc = pkgs.runCommandLocal "sietch-deps-src" {} ''
          cp -r ${src} $out
          chmod -R u+w $out

          # Root [workspace.package] version (members inherit via
          # version.workspace = true) and the hakari crate's literal version.
          sed -i 's/^version = ".*"/version = "0.0.0"/' \
            "$out/Cargo.toml" \
            "$out/crates/my-workspace-hack/Cargo.toml"

          # Zero the version of every workspace member in Cargo.lock: paragraph
          # mode walks [[package]] blocks, and a member is a block with no
          # `source` line. External crates keep their real versions, as does the
          # lockfile's own `version = N` header (it is not a package block).
          awk 'BEGIN { RS = ""; FS = "\n"; ORS = "\n\n" }
            {
              if ($0 ~ /\[\[package\]\]/ && $0 !~ /\nsource = /)
                gsub(/\nversion = "[^"]*"/, "\nversion = \"0.0.0\"");
              print
            }' "$out/Cargo.lock" > "$out/Cargo.lock.tmp"
          mv "$out/Cargo.lock.tmp" "$out/Cargo.lock"
        '';

        commonArgs = {
          inherit src;
          strictDeps = true;

          buildInputs = with pkgs;
            [
              # Add C/system libs here (e.g., openssl)
            ]
            ++ lib.optionals pkgs.stdenv.hostPlatform.isDarwin [
              pkgs.libiconv
            ];

          nativeBuildInputs = with pkgs; [
            pkg-config
            # Local servers the storage backends' tests run against (no other network).
            valkey
            nats-server
          ];
        };

        # 4. Compile all workspace 3rd-party dependencies once, from the
        #    version-normalized source so release bumps don't bust the cache.
        cargoArtifacts = craneLib.buildDepsOnly (commonArgs // {src = depsSrc;});

        # clippy and fmt run on the nightly toolchain (rustfmt.toml uses
        # nightly-only options). A Rust artifact is fingerprinted by its compiler
        # version, so the stable `cargoArtifacts` above is useless to the nightly
        # clippy step: it would recompile every dependency on every run, not just
        # after a release. `cargo clippy` lints only the workspace crates and
        # compiles dependencies with plain rustc (RUSTC_WORKSPACE_WRAPPER), so a
        # plain nightly deps build is exactly what clippy can reuse.
        cargoArtifactsNightly = craneLibNightly.buildDepsOnly (commonArgs // {src = depsSrc;});

        # Shared args for individual workspace crates
        individualCrateArgs =
          commonArgs
          // {
            inherit cargoArtifacts;
            inherit (craneLib.crateNameFromCargoToml {inherit src;}) version;
            doCheck = false; # Tests run across workspace in `checks`
          };

        # Base shared sources: changes outside these won't trigger rebuilds for individual crates.
        # When you merge a new non-executable (library) crate, add its sources to this union so every
        # individual crate build can see it. See CONVENTIONS.md "Commits and merge workflow".
        fileSetForCrate = crateFiles:
          lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions ([
                ./Cargo.toml
                ./Cargo.lock
                (craneLib.fileset.commonCargoSources ./crates/my-workspace-hack)
                (craneLib.fileset.commonCargoSources ./crates/sietch_agents)
                (craneLib.fileset.commonCargoSources ./crates/sietch_approvals)
                (craneLib.fileset.commonCargoSources ./crates/sietch_auth)
                (craneLib.fileset.commonCargoSources ./crates/sietch_common)
                (craneLib.fileset.commonCargoSources ./crates/sietch_context)
                (craneLib.fileset.commonCargoSources ./crates/sietch_daemon)
                (craneLib.fileset.commonCargoSources ./crates/sietch_guardrails)
                (craneLib.fileset.commonCargoSources ./crates/sietch_history)
                (craneLib.fileset.commonCargoSources ./crates/sietch_identity)
                (craneLib.fileset.commonCargoSources ./crates/sietch_model)
                (craneLib.fileset.commonCargoSources ./crates/sietch_observability)
                (craneLib.fileset.commonCargoSources ./crates/sietch_secrets)
                (craneLib.fileset.commonCargoSources ./crates/sietch_sense)
                (craneLib.fileset.commonCargoSources ./crates/sietch_state)
                (craneLib.fileset.commonCargoSources ./crates/sietch_tools)
                (craneLib.fileset.commonCargoSources ./crates/sietch_storage)
                (craneLib.fileset.commonCargoSources ./crates/sietch_transport)
                (craneLib.fileset.commonCargoSources ./crates/test_support)
                embeddedFiles
              ]
              ++ crateFiles);
          };

        sietch = craneLib.buildPackage (individualCrateArgs
          // {
            pname = "sietch";
            cargoExtraArgs = "-p sietch";
            src = fileSetForCrate [
              (craneLib.fileset.commonCargoSources ./crates/sietch)
            ];
          });

        # Coverage report (lcov) for Codecov. Built with `nix build .#coverage`,
        # the report lands at `result/lcov.info`. Not a flake check: it runs the
        # whole test suite under instrumentation (a second compile with changed
        # RUSTFLAGS), so it stays off the blocking `nix flake check` gate and is
        # uploaded as an informational signal instead.
        coverage = craneLibCoverage.cargoTarpaulin (commonArgs
          // {
            inherit cargoArtifacts;
            # A coverage leaf: don't archive the ~775 MB instrumented target into
            # the store, nothing downstream reuses it.
            doInstallCargoArtifacts = false;
            cargoTarpaulinExtraArgs = "--skip-clean --workspace --all-features --engine llvm --out Lcov --output-dir $out";
            # tarpaulin records absolute sandbox paths
            # (/nix/var/nix/builds/.../source/crates/...). Rewrite the lcov SF:
            # lines to repo-relative paths (crates/...) so Codecov matches files
            # to the repository tree.
            postInstall = ''
              ${pkgs.gnused}/bin/sed -i 's#SF:.*/source/#SF:#' $out/lcov.info
            '';
          });
      in {
        formatter = pkgs.nixfmt-rfc-style;

        # Build checks run via `nix flake check`
        checks = {
          inherit sietch;

          workspace-clippy = craneLibNightly.cargoClippy (commonArgs
            // {
              cargoArtifacts = cargoArtifactsNightly;
              cargoClippyExtraArgs = "--all-targets -- --deny warnings";
            });

          workspace-fmt = craneLibNightly.cargoFmt {
            inherit src;
          };

          workspace-nextest = craneLib.cargoNextest (commonArgs
            // {
              inherit cargoArtifacts;
              partitions = 1;
              partitionType = "count";
              # Don't fail the gate while the workspace still has no tests.
              cargoNextestExtraArgs = "--no-tests=pass";
            });

          workspace-hakari = craneLib.mkCargoDerivation {
            inherit src;
            pname = "workspace-hakari";
            cargoArtifacts = null;
            doInstallCargoArtifacts = false;
            nativeBuildInputs = [pkgs.cargo-hakari];
            buildPhaseCargoCommand = ''
              cargo hakari generate --diff
              cargo hakari manage-deps --dry-run
              cargo hakari verify
            '';
          };
        };

        packages = {
          inherit sietch coverage;
          default = sietch;
        };

        devShells.default = craneLib.devShell {
          checks = self.checks.${system};

          # `just check` runs fmt and clippy on nightly to match the flake checks above.
          # cargo-fmt honours $RUSTFMT; the Justfile clippy recipe prepends $SIETCH_NIGHTLY_BIN
          # to PATH so clippy runs under nightly rustc while build/test stay on stable.
          RUSTFMT = "${rustNightlyToolchain}/bin/rustfmt";
          SIETCH_NIGHTLY_BIN = "${rustNightlyToolchain}/bin";

          packages = with pkgs; [
            valkey
            sd
            just
            cargo-edit
            cargo-watch
            cargo-nextest
            cargo-hakari
            cargo-release
            git-cliff
            cocogitto
            duckdb.core
            pkg-config
          ];
          # libduckdb-sys (default-features = false) links against a system
          # libduckdb: point it at the duckdb-core outputs. The dylib's install
          # name is its absolute /nix/store path, so no runtime DYLD var is needed.
          shellHook = ''
            export DUCKDB_LIB_DIR="${pkgs.duckdb.core}/lib"
            export DUCKDB_INCLUDE_DIR="${pkgs.duckdb.core.dev}/include"
            export CORGI_RUST_TOOLCHAIN="/nix/store/jhys5ypgyv77n2nya0xjplan95zqmyi5-rust-default-1.99.1" # dir com bin/rustc e bin/cargo
            export CORGI_CC="/nix/store/8z7gv889g2cxbvmwcibdzvmikllc51qv-clang-wrapper-21.1.8/bin/clang"  # tem que ser clang
            export CORGI_STORE="$HOME/.cache/corgi-trial"                                                 # em vez de /Users/Shared/corgi

          '';
        };
      }
    ))
    // {
      # Top-level (system-independent) output for `nix flake init -t`
      templates.default = {
        path = ./.;
        description = "Multi-crate Rust workspace with Crane, cargo-hakari, Cocogitto, and git-cliff";
        welcomeText = ''
          # Rust Workspace Template Initialized
          1. Run `direnv allow` (or `nix develop`) to enter the devShell.
          2. Run `just init <project-name> <github-owner>` to configure workspace identifiers and hooks.
        '';
      };
    };
}
