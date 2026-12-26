# coneko-term

[日本語](https://github.com/mm1995tk/coneko-term/blob/main/README.ja.md) · [npm](https://www.npmjs.com/package/coneko-term)

Embed a terminal in a web page. Give coneko-term the output of a program and it interprets escape sequences, updates the screen and draws it on a canvas. Your app connects the terminal to a running program.

- Render text, colors, images and animations with Canvas 2D.
- Handle keyboard input, IME composition, paste, mouse events and text selection.
- Keep scrollback and switch between the main and alternate screens.

coneko-term is an independent project with no affiliation to kitty. It supports a [subset of kitty’s protocol extensions](https://github.com/mm1995tk/coneko-term/blob/main/docs/protocol-support.md).

## Display your first message

With Node.js and npm installed, create a new, empty directory for the demo. This example displays a message without starting a shell or creating a pseudoterminal (PTY).

```sh
mkdir coneko-demo
cd coneko-demo
npm init -y
npm install coneko-term
```

Save this as `index.html` in `coneko-demo`. The package includes the compiled WebAssembly (WASM) file, so `npm install --ignore-scripts` works too.

```html
<!doctype html>
<meta charset="utf-8">
<title>coneko-term</title>
<div id="terminal" style="height: 180px"></div>
<script type="module">
  import { init, createTerminal } from "./node_modules/coneko-term/dist/index.js";

  await init();
  const term = createTerminal({ cols: 40, rows: 6 });
  term.open(document.getElementById("terminal"));
  term.write("Hello, \x1b[32mconeko-term\x1b[0m!\r\n");
</script>
```

Serve only this fresh demo directory on localhost. The server makes the entire directory accessible, so keep private files out of it. If npm asks to install `http-server`, confirm the installation.

```sh
npx http-server . -a 127.0.0.1 -p 8080 -c-1
```

Open [http://127.0.0.1:8080/](http://127.0.0.1:8080/). You should see **Hello, coneko-term!** with “coneko-term” in green. Press Ctrl+C in the terminal running the server to stop it.

`init()` loads WASM over HTTP. `open()` attaches the canvas to the page. `write()` sends text and control sequences to the terminal. In a bundled app, import `{ init, createTerminal }` from `"coneko-term"` and make sure the bundler serves the WASM file. The direct path into `node_modules` is for this local demo only.

## Connect a shell

To run a shell, your app starts it on a PTY and supplies a connection to the browser, for example over a WebSocket. The demo has no process to receive or echo keystrokes.

| Direction | What your app does |
| --- | --- |
| Program → screen | Pass the bytes read from the PTY to `term.write(bytes)`. |
| Terminal → program | Register `term.onData((bytes) => …)` and forward the bytes to the PTY. These include keyboard input, paste, mouse reports and replies to queries. |

## Packages and guides

The Rust crates and guides below describe the `main` branch. Published versions may differ.

| Package | Role |
| --- | --- |
| [coneko-term on npm](https://www.npmjs.com/package/coneko-term) | Browser API, TypeScript types, Canvas renderer and WASM. |
| [coneko-term-wasm](https://github.com/mm1995tk/coneko-term/blob/main/crates/coneko-term-wasm/README.md) | Internal bindings between JavaScript and Rust. Distributed in the npm package. |
| [coneko-term](https://github.com/mm1995tk/coneko-term/blob/main/crates/coneko-term/README.md) | Browser-independent Rust terminal, screen and scrollback. |
| [terminal-specs](https://github.com/mm1995tk/coneko-term/blob/main/crates/terminal-specs/README.md) | Identifiers and values of ECMA-48, DEC, xterm, kitty and other standards, with the reading, writing and computations they define. Dependency-free `no_std` Rust. |

- [Browser API](https://github.com/mm1995tk/coneko-term/blob/main/docs/browser.md) covers rendering, URLs, selection, input and host integration.
- [Architecture](https://github.com/mm1995tk/coneko-term/blob/main/docs/architecture.md) follows the data through the crates, draws the layers of the core and the flow of one write, and explains work budgets and saving a screen.
- [Protocol support](https://github.com/mm1995tk/coneko-term/blob/main/docs/protocol-support.md) lists features, limits, unsupported cases and host responsibilities.
- [Migrating from v0.2.5](https://github.com/mm1995tk/coneko-term/blob/main/docs/migration.md) maps the removed Rust and npm API to its replacements, with the initialization steps and examples.
- [Migrating from v0.3 to v0.4](https://github.com/mm1995tk/coneko-term/blob/main/docs/migration.md#migrating-from-v03-to-v04) maps the Rust paths that moved in v0.4 to their replacements. The npm package is unchanged.
- [Migrating from v0.4 to v0.5](https://github.com/mm1995tk/coneko-term/blob/main/docs/migration.md#migrating-from-v04-to-v05) shows how to replace `new Terminal(options)` with `createTerminal(options)` in the npm package, and what to use instead of the rendering and input parts that are no longer public. The Rust crate is unchanged.

## Development

Everything runs in the Nix devShell (Rust with the `wasm32-unknown-unknown` target, wasm-bindgen, Node.js).

```sh
nix develop          # or: direnv allow
cargo test           # Rust tests
npm ci --ignore-scripts && npm run build && npm test   # WASM, package, TypeScript tests
nix fmt              # format
nix flake check      # formatting, cargo test, npm package build and tests (what CI runs)
nix build .#npm      # the npm tarball, with the .wasm and the .d.ts
```

See [AGENTS.md](https://github.com/mm1995tk/coneko-term/blob/main/AGENTS.md) for the rules. For publishing to crates.io and npm, see [RELEASING.md](https://github.com/mm1995tk/coneko-term/blob/main/RELEASING.md).

## License

[MIT](https://github.com/mm1995tk/coneko-term/blob/main/LICENSE)
