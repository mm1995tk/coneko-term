# coneko-term-wasm

This internal crate exposes the [Rust terminal core](../coneko-term/) to the
[TypeScript wrapper](../../src/terminal.ts) through `wasm-bindgen`. It ships
inside the `coneko-term` npm package. Cargo publishing is disabled.

## Build and test

From the repository root, enter the Nix development shell and run:

```sh
nix develop
npm ci --ignore-scripts
npm run build
npm test
```

[The WASM build script](../../scripts/build-wasm.sh) compiles the crate for
`wasm32-unknown-unknown` and regenerates `src/wasm/`. The TypeScript build
copies those files to `dist/wasm/`. Edit the Rust bindings or TypeScript
sources directly. Generated files are overwritten on the next build.

## When changing the bindings

- Keep terminal behavior in the Rust core and Canvas drawing in
  [the renderer](../../src/renderer.ts).
- The bindings follow the feature layout of the Rust core. Put a method of
  `WasmTerminal` in the module of its feature under
  [src/terminal/](src/terminal.rs) (for example, keys in
  `src/terminal/input/key_report.rs`). Host events are in
  [src/event.rs](src/event.rs).
- Keep the cell layout in [the row export](src/terminal/rows.rs) and
  `src/terminal.ts` in sync. `cells_ptr()` points to a reusable row buffer
  in WASM memory. Copy any data you need to keep before reading another row.
- Match the `wasm-bindgen` version in [Cargo.toml](Cargo.toml) to the
  `wasm-bindgen-cli` version in the Nix shell. A mismatch can stop the build.
