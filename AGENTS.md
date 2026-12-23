# AGENTS.md

Instructions for coding agents working in this repository. Humans: see the "Development" section of the [README](README.md).

## Project

- coneko-term is a library of terminal building blocks. The VT parser and the screen (cells, cursor, scrollback) are written in Rust and compiled to WebAssembly. Drawing is TypeScript on Canvas 2D.
- It is a separate project from kitty. Call it **coneko-term** in user-facing text.
- Layout:
  - `crates/coneko-term`: the core. It must not depend on the browser (no `wasm-bindgen`, no `web-sys`), so a native GPU renderer can use it too.
  - `crates/coneko-term-wasm`: the `wasm-bindgen` bindings. Keep it thin.
  - `crates/terminal-control-functions`: the identifiers and values of the external standards (ECMA-48, DEC, xterm, kitty). It is `no_std` and depends on no other crate (no dev or build dependencies either). No terminal state.
  - `crates/coneko-term/src/lib.rs` is the table of contents of the public API: `driver`, `protocols`, `support`, `terminal` and `vt` are private `mod`s; `screen` (a child of `terminal`) is re-exported from `terminal`; the public protocol modules (`keyboard`, `mouse`, `clipboard`, `dnd`, `file_transfer`, `notification`, `color`, `graphics`), `shell` (a small module in `driver.rs` that gathers the public types of the `program_status` protocol) and `Terminal`, `Event`, `Modes`, `UnhandledReply` are re-exported from `driver`, which picks the types that appear in `Terminal`'s arguments, return values and `Event`. Public paths such as `coneko_term::clipboard::ClipboardItem` stay the same.
  - Directly under `crates/coneko-term/src` sit five modules: `support` (tools that are useful outside terminals too), `vt` (the formats on the terminal's wire), `protocols` (one module per protocol, not public, grouped by what the protocol does: `input` turns host input into bytes for the PTY (`keyboard`, `mouse`, `paste`); `display` changes the screen (`text`, `editing`, `graphics`, `multi_cursor`, `prompt`); `external` talks to the outside without changing the screen (`clipboard`, `notification`, `file_transfer`, `window`, `dnd`, `color`, `report`, `program_status`); `modes` sits directly under `protocols`. The group files `protocols/input.rs`, `display.rs` and `external.rs` only declare and describe their children), `terminal` (the whole pure state of the terminal: the screen and every protocol's state side by side in one `State`; each child module holds one state and the pure operations on it (the screen `terminal::screen` with `screen::selection` and `screen::urls`, `charsets`, `last_char`, `shell_input`, `modes`, `keyboard_flags`, `colors`, `images`, `pointer_shapes`, `file_transfer`, `program_status`); notifications, the clipboard, drag and drop and an image upload in chunks stay protocol types that the driver keeps (each is the rest of a command sent in several sequences or a wait for an answer); it does what reads or writes several protocols' state at once and has no side effects, such as writing a character and marking the shell's input line, saving the charsets with the cursor, switching, saving and restoring modes, looking up DECRQM and RIS, and returns what happened as a value; it also keeps the terminal's own commands, BEL and RIS) and `driver` (the imperative shell: it takes the bytes and the host's input, decodes, dispatches and does the side effects; the public `Terminal` lives here). The diagrams in [docs/architecture.md](docs/architecture.md) show the layers and the flow of one write.
  - `crates/coneko-term/src/support`: tools that do not depend on terminals, not public. `support/base64` reads and writes Base64; `support/work` is the work count and meter of budgeted writes. It uses only itself and `terminal-control-functions`, in tests too (`scripts/check-crate-deps.mjs` checks `support`'s test modules as well); the checks of budgeted writes test `Terminal`, so they live in `driver/budget.rs`.
  - `crates/coneko-term/src/vt`: the VT syntax, not public. `vt/parser` splits bytes into characters and control sequences; `vt/osc` and `vt/sequence` are the helpers for OSC and CSI. It uses only itself, `support` and `terminal-control-functions`, in tests too. It knows nothing of the screen, and the screen knows nothing of it.
  - Each protocol keeps its conversion next to its state: one file (for example `src/protocols/display/prompt.rs`, `src/protocols/input/mouse.rs`) holds the command types, the readers (`from_*`), the writers (`write_*`), the state, the execution and the unit tests. A feature is split into files only when it holds two or more concerns; the parent file keeps the state and each child is named after its concern (for example `external/clipboard/osc52.rs`). No `codec/` folders, no layer names such as `state.rs`, and no folder with a single file.
  - A protocol's execution is a free function `apply(state, …, command)` (not a method on the state): it takes its own state first, then only what else it reads or writes (for example `&mut Screen`), and the command last, and returns its own output type, a value that says what happened (nothing to do is an empty value). A reply for the PTY is a typed value that writes itself (`write(&self, out: &mut Vec<u8>)`); several replies come back as an iterator, so the driver checks the reply budget one reply at a time. A protocol never uses `Terminal`, `Event`, the outlet or either `State` (neither `terminal::State` nor the driver's). The driver does the side effects. Under `crates/coneko-term/src/driver/`: `decode.rs` turns bytes into commands (`Command`, `Decoder`, crate-internal); `input.rs` turns input from the host app (keys, mouse, wheel, paste, focus, resize, the host's answers for clipboard, drag and drop, file transfer and notifications, `decline`) into one command type, `Input`; `dispatch.rs` applies both kinds of command the same way: it calls `apply`, writes replies to the outlet through the reply budget, turns outputs into `Event`s and does the conversions between protocols; `state.rs` holds the driver's `State`: the terminal's state (`terminal::State`) as one field, beside the outlet, the OSC numbers the host takes, the work meter and what is half written, and RIS, which resets the terminal's state and turns what happened into events; `outbox.rs` is the outlet (the reply budget, the events, `Sink` and the helpers that turn protocol outputs into events); `pending.rs` carries what is half written over to the next write; `serialize/` saves and restores the screen; `budget.rs` and `budget/` are test-only (the checks of budgeted writes, and the before/after and timing tools that are `#[ignore]`). Every public method of `Terminal` lives in `driver.rs`: a method that only reads state returns it, and every other method is one line that builds an `Input` and runs it. There are no per-feature glue files under `driver/` (never a file with the same name as a feature).
  - Dependencies inside the core point one way: `support` ← `vt` and `terminal::screen` ← `protocols` ← `terminal` ← `driver` (while the state types move into `terminal`, the parent `terminal.rs` still composes the ones in `protocols`). `support` uses only itself; `vt` uses only `support` and itself; a child module of `terminal` (such as `terminal::screen`) uses only `support` and itself, never another child nor the parent `terminal.rs` (`vt` and `terminal` never use each other's children; the image placement type `screen::Placement` lives in `screen`, and `protocols::display::graphics` decides where to place and builds it); a protocol uses `support`, `vt`, `terminal` (`terminal::screen`) and itself, never another protocol (the mouse-reporting values `MouseProtocol` and `MouseEncoding`, which both `modes` and `mouse` use, live in `terminal-control-functions::xterm`; `coneko_term::mouse` re-exports them); a protocol returns "what happened" in its own output type, and only `terminal` and `driver` turn one protocol's output into another protocol's call (`terminal` when it is pure: for example, `editing` says the cursor was saved and `terminal` saves the charsets; `driver` when it has side effects: for example, wheel turns on the alternate screen come back from `mouse` as a direction and a count, and `driver` writes them as arrow keys with `keyboard`); the parent `terminal.rs` uses `support`, `vt`, `protocols` and its children, never `driver` (nor `crate::Terminal`); `driver` may use anything.
  - Dependencies point one way: WASM bindings → core → `terminal-control-functions`. The crate of the external standards is not named `coneko-term-...` because it holds only standard protocols, nothing specific to coneko-term. It is published to crates.io with the core (issue #191).
  - Dependencies between the crates of the workspace are written once, in `[workspace.dependencies]` of the root `Cargo.toml`, with `path` and `version = "=X.Y.Z"` (the same version as `[workspace.package]`; `scripts/set-version.sh` rewrites both). In a crate, write `<name>.workspace = true`.
  - `release.yml` publishes every crate that is not `publish = false` with `scripts/publish-crates.mjs`, in dependency order. The WASM bindings are never published as a crate (the script stops if they are publishable). See [RELEASING.md](RELEASING.md).
  - `src/`, `test/`, `package.json`: the npm package `coneko-term` (WASM and TypeScript types). `src/wasm/` is generated by `scripts/build-wasm.sh` and is not committed.
- The npm package ships the built `.wasm` in `dist/wasm/`. Do not rely on install scripts (`postinstall` and so on): shijimi-editor builds it with `npm --ignore-scripts`.

## Before you finish a change

Run these from the Nix devShell (`nix develop`, or `direnv allow`). Do not install Rust or Node by other means.

```sh
cargo test           # must pass
npm ci --ignore-scripts && npm run build && npm test   # builds the WASM and the package, runs the TypeScript tests
nix fmt              # must leave no changes (nixfmt / rustfmt / taplo / prettier)
nix flake check      # what CI runs: formatting, cargo test, clippy and cargo doc, the dependency checks, and the npm package build with its tests
```

Run every command from the root of the repository.

## Rules that CI or tests enforce

- **Dependencies**: after changing `Cargo.toml`, commit the updated `Cargo.lock`. The `wasm-bindgen` crate version must equal the `wasm-bindgen-cli` version in nixpkgs (the build fails with a schema version error otherwise).
  After adding or changing a `uses:` in `.github/workflows/`, update `.github/workflows/actions.lock` (`gh actions-lock`).
- **Direction of the dependencies**: `scripts/check-crate-deps.mjs` (the `crate-deps` check of `nix flake check`) fails when:
  - `terminal-control-functions` has any dependency: its `dependencies` in `cargo metadata --no-deps` must be empty. Every kind of dependency counts: normal, dev, build, target-specific (`[target.'cfg(...)'.dependencies]`) and optional.
  - a file of `crates/coneko-term/src/support` uses another module of the core (`vt`, `terminal`, a protocol, `crate::driver`, `crate::{...}`, or `super::` up to the crate root).
  - a file of `crates/coneko-term/src/vt` uses anything but `support` and `vt` (`terminal`, a protocol, `crate::driver`, `crate::{...}`, or `super::` up to the crate root).
  - a file of `protocols` or `terminal` uses anything outside the modules allowed above (a child of `terminal` using `vt`, a protocol, another child or the parent, a protocol using `crate::driver`, `crate::Terminal`, `crate::{...}`, or `super::` up to the crate root).
  - a file of a protocol (`src/protocols/<group>/<name>.rs` or under `src/protocols/<group>/<name>/`; for `modes`, `src/protocols/modes.rs`) uses another protocol, even one in the same group, through `crate::protocols::<group>::<other>`, `super::` up to the group's folder or `src/protocols`, or a grouped `{...}` there. There is no allowance.
  - `crates/coneko-term/src` has a top-level module without a rule (only `support`, `vt`, `terminal`, `protocols` and `driver` may sit there). It looks at the `mod` lines of `lib.rs` and the `.rs` files directly under `src`.

  In these checks, `#[cfg(test)]` modules and files loaded by a `#[cfg(test)] mod` are checked too (in `support`, `vt`, `protocols` and `terminal`; `driver` may use anything). The screen's tests write with the public methods of `Screen` (`print_str`, `carriage_return`, `index`, `set_cursor` and so on) and never use `vt`, a protocol or the terminal; a protocol's tests call its own `from_*`, `write_*` and `apply` directly (building inputs with the `#[cfg(test)]` helpers of `vt::parser` and `vt::sequence`) and never use `crate::driver`, the public `crate::Terminal` and `crate::Event`, or another protocol. Tests that drive the public `Terminal` go in `crates/coneko-term/tests` (or, when they need items the crate does not publish, in `src/driver`).
  - a file of `crates/coneko-term/tests` uses `terminal_control_functions`. Write the values of the standards as fixed bytes. Unit tests in `src` (the `#[cfg(test)]` modules) are not checked.
  - under `crates/*/src`, a folder holds only one `.rs` file and no subfolder (merge it into the parent file; split a file only when it holds two or more concerns), a file has a layer name (`model`, `types`, `codec`, `util(s)`, `helper(s)`, `common`, `mod`), or a file holds only tests (`tests.rs`, `*_tests.rs`; keep unit tests in a `#[cfg(test)]` module beside the code). Name a child file by what it contains.

  It reads the source without comments and strings. When you rename or add one of these crates or modules, update the rules in the script.

  A convention that no check enforces (watch for it in review): a protocol's readers (`from_*`) and writers (`write_*`) take neither `State` nor `Screen` as an argument, only bytes and command types. Protocols may use `screen`, so nothing catches a `Screen` argument.
- **Warnings**: warnings fail the pull request.
  - Rust: the `clippy` check of `nix flake check` runs `cargo clippy --workspace --all-targets -- -D warnings` (the default clippy lints and the rustc warnings) and `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` (for example a public doc linking to a private item). The lint levels live in `[workspace.lints]` of the root `Cargo.toml` (`missing_docs` for every crate); each crate has `[lints] workspace = true`, so do not put `#![warn(...)]` in a `lib.rs`.
  - TypeScript: `tsconfig.json` (and `tsconfig.test.json`, which extends it) has `noUnusedLocals` and `noUnusedParameters`, so `tsc` in the `npm` check fails on an unused declaration, import or parameter. Prefix a parameter with `_` only when the signature must stay.
- **Hints of the language servers**: `.github/workflows/autofix.yml` runs `scripts/autofix.sh` on `main` every day and commits what it fixes: the unused Nix bindings (deadnix), then `nix fmt`. Pull requests do not wait for it. Run it yourself in the devShell (`scripts/autofix.sh`), and prefer fixing the hints in your change over leaving them for the daily run.

## Conventions

- `README.md` and `README.ja.md` describe the same things. When you change one, change the other.
- One pull request is one change. Describe what changed and why, and link the issue if there is one.
- Commit messages and pull request text may be in Japanese or English.

## Releasing

- Before you release anything (run `release.yml`), read [RELEASING.md](RELEASING.md) and follow it.
- `release.yml` needs the input `ref` and stops unless it is on the `diagnosed` branch (where the security review, skill `release-gate`, has finished). Do not push to `diagnosed` yourself; to release something sooner, run the release-gate morning, which reviews and then releases.
- A request such as "release it" does not override the procedure. If the request and the procedure disagree, tell the owner before releasing and ask which to follow.

## リリース

main に入れることと、外に出すことを分けている（skill `release-setup`）。

- 形: タグ
- 重い CI: 無し
- リリースのやり方:
  - 安定版: ワークフロー `release.yml`（入力 `bump`）・週に 1 回・承認なし
- 外に出る経路: `release.yml`（版のコミットを main に入れ、タグ `vX.Y.Z`・GitHub Release・`release` ブランチ・crates.io の crate・npm のパッケージを出す）
- main から直接出る経路: 無し
