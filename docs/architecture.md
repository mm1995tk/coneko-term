# How a terminal write reaches the screen

[README](../README.md) · [日本語](architecture.ja.md)

Follow a single write, `term.write("A\x1b[2CB")`. On a blank line, it draws `A`, advances the cursor by two more columns and draws `B`. The two columns between them stay blank.

| Step | Responsibility |
| --- | --- |
| 1. [TypeScript](../src/terminal.ts) | Queue the input and pass it to the [WASM bindings](../crates/coneko-term-wasm/README.md) in slices. |
| 2. [Rust driver](../crates/coneko-term/src/driver.rs) | `Terminal::run` feeds the bytes to the decoder and supplies the terminal state as its handler. |
| 3. [VT parser](../crates/coneko-term/src/vt/parser.rs) | The VT parser (`vt::parser`, not public) recognizes characters and control sequences. |
| 4. [Decoding](../crates/coneko-term/src/driver/decode.rs) | `Decoder` turns each sequence into a typed `Command` with the readers (`from_*`) that each feature file keeps next to its state, and delivers it to the handler. |
| 5. [Execution](../crates/coneko-term/src/driver/dispatch.rs) | `dispatch.rs` passes each command to its feature, which updates its own state (here the screen and cursor) and returns its output, a value that says what happened, such as a typed reply that writes itself or something to tell the host. The terminal writes the reply to the outlet for the PTY or turns the output into an `Event`. A cursor movement changes where the next character lands. |
| 6. [Canvas](../src/renderer.ts) | The browser draws changed rows using system fonts. |

The dependency order is `coneko-term-wasm → coneko-term → terminal-specs`. The leaf crate supplies the constants and types of the standards, reads and writes the forms they define, and does the computations whose answer they decide (standards in `spec`, the registry of character sets in `registry`). It never sees terminal state. What a standard leaves to the terminal, and the looser values that kitty accepts, are decided by `semantics` in the core; when a computation of a standard needs such a choice, the core passes a value or a function. The Rust core has no browser dependency, so a native renderer such as one built on wgpu could use it, too.

## Inside the core

Five modules sit directly under `crates/coneko-term/src/`. An arrow points from a module to the module it uses.

```mermaid
flowchart TB
  wasm["coneko-term-wasm"]
  subgraph core["coneko-term"]
    lib["lib.rs<br/>public table of contents"]
    driver["driver<br/>decode, dispatch, side effects"]
    semantics["semantics<br/>input, display, external<br/>never use each other"]
    subgraph terminal["terminal<br/>pure state, children never use each other"]
      screen["screen<br/>cells, cursor, scrollback"]
      states["charsets, modes, colors, images, ...<br/>one state and its operations each"]
    end
    vt["vt<br/>VT syntax"]
    support["support<br/>base64, blocks, UTF-8, work count"]
  end
  tcf["terminal-specs<br/>values of the standards"]

  wasm --> lib
  lib --> driver
  lib --> terminal
  driver --> semantics
  driver --> terminal
  semantics --> terminal
  semantics --> vt
  terminal --> support
  vt --> support
  core -.->|every layer| tcf
```

- `support`: tools that are useful outside terminals too (`base64`, `blocks`, which collects bytes in 64 KiB blocks, `utf8`, which checks UTF-8 that arrives in pieces, and `work`, which counts the work of budgeted writes). It uses only itself, in tests too.
- `vt`: the formats on the terminal's wire. `vt::parser` splits bytes into characters and control sequences, and `vt::osc` and `vt::sequence` are the helpers for OSC and CSI. It uses only `support` and itself, in tests too.
- `terminal`: the terminal's state, a package of pure computation. Each child module holds one state and the pure operations on it: the screen `terminal::screen` (cells, cursor, scrollback, the alternate screen, `screen::selection` and `screen::urls`; published as `coneko_term::screen`), `charsets`, `last_char`, `shell_input`, `modes`, `keyboard_flags`, `colors`, `images`, `pointer_shapes`, `file_transfer`, `program_status` and `drag_and_drop`. A child uses only `support` and itself, never another child nor the parent, in tests too (the screen's tests write with the public methods of `Screen`); there is no exception (`images` keeps the virtual placements of kitty graphics `U=1` in its own type `images::VirtualPlacement`, not the screen's `screen::Placement`). The parent `terminal.rs` holds `State`, the children side by side, and RIS on it. `terminal` uses only `support` and itself, never `vt`, `semantics` or `driver`. `vt` and `terminal` never use each other.
- `semantics`: one module per protocol, in three groups by what the protocol does: `input` turns host input into bytes for the PTY (`keyboard`, `mouse` and `paste`); `display` changes the screen (`text`, `editing`, `graphics`, `multi_cursor` and `prompt`); `external` talks to the outside without changing the screen (`clipboard`, `notification`, `file_transfer`, `window`, `dnd`, `color`, `report` and `program_status`). `modes` and `device` (BEL, RIS and DECSTR, the commands to the terminal as a whole) sit directly under `semantics`. A group is only a folder: a protocol never uses another protocol in the same group either. Each keeps its command types, readers (`from_*`), writers (`write_*`) and `apply`, which applies a command to the modules of `terminal` and combines them where a command touches several (writing a character with the charsets, the last character, the shell's input state and the screen; saving the charsets with the cursor; switching, saving and restoring modes). A protocol uses `support`, `vt`, `terminal` and itself, never `driver` and never another protocol (values that two protocols share, such as the mouse-reporting modes `MouseProtocol` and `MouseEncoding`, live in `terminal-specs`). Notifications (OSC 99), the clipboard (OSC 52 and 5522), drag and drop (OSC 72) and an image upload in chunks stay protocol types that `driver` keeps: each is the rest of a command sent in several sequences or a wait for an answer, bound to reading and writing the protocol (of drag and drop, the lasting state, accepting drops and offering drags until cancelled, lives in `terminal::drag_and_drop`, and `dnd` combines it with the state in progress). A protocol's tests call its own `from_*`, `write_*` and `apply` directly.
- `driver`: the I/O side (the imperative shell). It may use anything. It takes the bytes from the PTY and the host's input, turns them into commands, applies them to the protocols, writes replies to the outlet, turns outputs into `Event`s and does the conversions between protocols (a protocol never uses another one). The public `Terminal` lives here. What it may do with the terminal's state (`terminal::State`) is limited to three rules.
  1. Keep the state, lend it to a protocol, read it: allowed.
  2. Change a single state for an operation of the host app (a resize, a new theme and so on): allowed.
  3. Change two or more states together: not allowed. That belongs in `semantics`. So does the code that advances the rest of a command carried over to the next write: the protocol owns the type and the step function, and `driver` only keeps the value and passes it on (for example `print::Repeat` and `print::repeat_step` for REP).

[`lib.rs`](../crates/coneko-term/src/lib.rs) is the table of contents of the public API: `driver`, `semantics`, `support`, `terminal` and `vt` are private; `screen` is re-exported from `terminal`; and the public protocol modules and `Terminal`, `Event`, `Modes` and `UnhandledReply` are re-exported from `driver`, so public paths such as `coneko_term::clipboard` stay the same. `scripts/check-crate-deps.mjs` checks the direction. It also limits the operations by which `driver` changes the terminal's state directly to a list (`DRIVER_MAY_CHANGE`); it cannot tell whether two of them are combined.

Bytes from the PTY and input from the host app take the same path. Each public method of `Terminal` that changes something builds a command, and dispatch applies it to the protocols.

```mermaid
flowchart LR
  pty(["PTY"])
  app(["App"])
  parser["vt::parser"]
  subgraph term["driver"]
    decode["decode"]
    input["input"]
    dispatch["dispatch"]
    effects["write replies,<br/>make Event"]
  end
  protocol["protocol<br/>apply"]
  output["output value<br/>what happened,<br/>typed reply"]
  ptyOut(["PTY"])
  appOut(["App"])

  pty -- "bytes" --> parser
  parser --> decode
  decode -- "Command" --> dispatch
  app -- "keys, mouse,<br/>host answers" --> input
  input -- "Input" --> dispatch
  dispatch -- "apply(state, …, command)" --> protocol
  protocol --> output
  output --> effects
  effects -- "replies" --> ptyOut
  effects -- "Event" --> appOut
```

Under `driver/`, `decode` turns bytes into commands, `input` turns host input (keys, mouse, paste, focus, the host's answers) into commands, `dispatch` calls each protocol's `apply` and sends the output to the outlet or turns it into an `Event` (and does the conversions between protocols), `state` holds the terminal's state (`terminal::State`) as one field, beside the outlet, the OSC numbers the host takes, the work meter, what is half written and the protocols' conversations in progress, `outbox` keeps the reply budget and the events, `pending` carries what is half written to the next write, `serialize` saves and restores the screen, and `budget` holds the test-only checks of budgeted writes.

`Command` describes incoming commands. It is internal to the core; `Terminal` is the public entry point. For outgoing data, the core calls the writers (`write_*`) of each feature to build replies, mouse reports or sequences for saving the screen. The host owns the PTY and transport. See [browser integration](browser.md) and [protocol support](protocol-support.md).

## Writing with a work budget (Rust crate)

`Terminal::write(bytes)` in the crate returns after it has processed all the bytes. To process output a little at a time on a thread that has other things to do, use `Terminal::write_budgeted(bytes, budget)`, which limits the work of one call. Work counts the bytes read (1 each) and the cells and lines moved, and so on. The call returns when the work reaches `budget`, and gives the number of bytes it processed. Call it again with the rest.

```rust
let mut rest: &[u8] = &bytes;
while !rest.is_empty() || term.write_pending() {
    let read = term.write_budgeted(rest, 16 * 1024);
    rest = &rest[read..];
    for event in term.take_events() {
        term.decline(&event); // answer the ones you handle here
    }
    pty.write_all(&term.take_output())?;
    // do other work here
}
```

The call also returns, even with `budget` left, at a request the application answers (clipboard reads and writes, `p=?` and `p=alive` of notifications, requests for dropped data, a request to start a drag, file transfer commands, and an OSC taken with `register_osc`). Answer it before writing the rest, and the answer comes before the automatic replies to what follows, such as DA1. `write` does not return in the middle, so answers come after the automatic replies. `term.write()` in npm works this way: answers given inside a listener, and the default answers when there is no listener, reach `onData` in the order of the requests.

One call takes at least one step (one byte, or one character) even when `budget` is 0. The work goes over `budget` by at most one step, and the size of a step is set by the size of the screen and the number of scrollback rows (the byte that ends a collected string costs in proportion to the length of that string).

REP and OSC 66 write their characters one at a time after the sequence has been read, and a kitty graphics placement that moves the cursor down feeds its lines a screen at a time. While characters or lines are left, `write_pending()` is `true` and no more bytes are read (a call with an empty slice does more of them). `write` finishes them first, `reset` and RIS drop them, and `resize` keeps them (the lines left are fed on the resized screen, as that many line feeds). Clearing the scrollback (ED 3, `CSI 3 J`) and RIS also free the old lines a screen of cells at a time, and the end of a kitty clipboard write (OSC 5522) joins the data it received and copies it to the aliases a block at a time, as does the end of a kitty graphics image sent in chunks when it joins its data; `write_pending()` is `true` while that is left, and `reset` drops it (a clipboard write left half-finished is not reported, and an image left half-joined is not stored). `serialize` does not include them. However the calls are cut, the screen is the same as after one `write`.

## Saving the screen state (Rust crate)

`Terminal::serialize(max_scrollback)` in the crate returns bytes that, written to a new `Terminal` of the same size, give the same screen. It is the same idea as xterm.js's `SerializeAddon`: a server can keep a headless `Terminal`, and a client that connects later gets the state instead of a replay of the old output (a replay answers old queries such as DECRQM a second time, and the answers reach the shell as input).

```rust
let bytes = term.serialize(5000); // the newest 5000 scrollback rows
let mut other = coneko_term::Terminal::new(rows, cols);
other.write(&bytes);
assert!(other.take_output().is_empty()); // the bytes contain no queries
```

| Restored state | Details |
| --- | --- |
| Screens | Visible content and the newest `max_scrollback` rows of the main screen, including characters, SGR, DECSCA protection and wrapped lines (also from the last scrollback row to the top row of the screen). If the alternate screen is active, both screens are saved. |
| Cursor and layout | Position, pending wrap, shape, blinking, visibility, DECSC-saved cursor, scroll region, tab stops, and the last character, which REP repeats. |
| Input and modes | Both kitty keyboard flag stacks, DEC modes including mouse reporting, bracketed paste, focus reports, DECCKM, DECOM and auto-wrap, plus IRM and LNM. Shell input marks and the start of a prompt use OSC 133. |
| Colors | Foreground, background, cursor and palette changes relative to `Theme`. Both terminals must use the same theme. |
| Graphics | Images and placements on the saved screens and scrollback, including Unicode placeholders. Image IDs and numbers are preserved. |

Only images that a written placement uses are sent, up to 32 MiB of image data in total, counted after base64 encoding (placements on the alternate screen and the visible main screen first, then Unicode placeholder placements, then the scrollback from the newest row); animations come back as their first frame.

Not included: character sets (G0 to G3), modes saved with `CSI ? s`, extra cursors, the color stack, colors only OSC 21 changes, the title, and the half-finished state of notifications, clipboard, drag and drop and file transfer. OSC 66 text taller than one row is not written inside the scrollback. The last character is not restored, and REP does nothing, when the cursor is waiting to wrap and that character is not at the cursor, or when the alternate screen has neither a blank nor the same character. When the cursor is waiting to wrap and the character to its left ends in ZWJ, that ZWJ is not written. The npm package does not expose this yet.

## Compatibility goals

The first target is the GUI of [shijimi-editor](https://github.com/mm1995tk/shijimi-editor). The reference for replacing xterm.js is its [6.0.0 feature table](https://xtermjs.org/docs/api/vtfeatures/) and source. The longer-term goal is to cover all 14 [kitty protocol extensions](https://sw.kovidgoyal.net/kitty/protocol-extensions/). coneko-term is independent of kitty.
