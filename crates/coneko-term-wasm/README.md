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
- The bindings follow the feature layout of the Rust core, one file per
  feature. [src/terminal.rs](src/terminal.rs) holds the `WasmTerminal`
  state and the basic methods, and [src/event.rs](src/event.rs) holds
  `WasmEvent` and the event kinds. A feature file (for example
  [src/clipboard.rs](src/clipboard.rs)) holds both the `WasmTerminal`
  methods of the feature and the `WasmEvent` methods that read its events.
- When you add or change a code that TypeScript passes in or reads back
  (an event kind, a key, a mouse button, a cursor shape and so on), make it
  a `#[wasm_bindgen]` enum. TypeScript imports the enum from the generated
  `src/wasm/` module, so the numbers are written only in Rust. A list of
  numbers that packs several values (such as `dnd_ints`) keeps its layout,
  and the codes inside it are values of an enum.
- Keep the cell layout in [the row export](src/rows.rs) and
  [`src/rows.ts`](../../src/rows.ts) in sync. The layout stays plain
  numbers, because TypeScript reads it straight from WASM memory.
  `cells_ptr()` points to a reusable row buffer in WASM memory. Copy any
  data you need to keep before reading another row.
- Match the `wasm-bindgen` version in [Cargo.toml](Cargo.toml) to the
  `wasm-bindgen-cli` version in the Nix shell. A mismatch can stop the build.
