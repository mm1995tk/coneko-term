# Migrating from v0.2.5

[README](../README.md) · [日本語](migration.ja.md)

Upgrading from v0.3? See [Migrating from v0.3 to v0.4](#migrating-from-v03-to-v04) near the end of this page. Upgrading from v0.4? See [Migrating from v0.4 to v0.5](#migrating-from-v04-to-v05). Upgrading from v0.5? See [Migrating from v0.5 to v0.6](#migrating-from-v05-to-v06). Upgrading from v0.6? See [Migrating from v0.6 to v0.7](#migrating-from-v06-to-v07). Upgrading from v0.7? See [Migrating from v0.7 to v0.8](#migrating-from-v07-to-v08). Upgrading from v0.8? See [Migrating from v0.8 to the next version](#migrating-from-v08-to-the-next-version) at the end.

Upgrading from v0.2.5? Read this page in order to the end. In the sections before “Migrating from v0.3 to v0.4”, “now” means v0.3, and the `new Terminal()` in their npm examples became `createTerminal()` in v0.5.

After v0.2.5 (commit `6989d99`), `main` changed the public API of the Rust crate `coneko-term` and of the npm package `coneko-term`. Input (keys, paste, the wheel), the 256-color palette, URLs, selection and the default answers to unhandled requests moved into the Rust core, so a browser and a native application get the same results. The bytes exchanged with the PTY and the contents of the screen did not change.

If you only put a `Terminal` on a page with `open()` and use `write` and `onData` (npm), or only use `Terminal::write` and read the screen (Rust), you have nothing to change.

## Initialization

### npm

Create `new Terminal()` after `await init()`. The order is the same as in v0.2.5, but fewer things work before `init()`.

```ts
import { init, Terminal } from "coneko-term";

await init(); // loads the WebAssembly; in Node.js, pass the bytes of the .wasm
const term = new Terminal({ cols: 80, rows: 24 });
term.onData((bytes) => pty.write(bytes)); // keys, paste, mouse reports, replies to queries
pty.onData((bytes) => term.write(bytes)); // the output of the PTY, to the screen
term.open(document.getElementById("terminal"));
```

`pty` stands for a transport supplied by your app. [`test/quick-start.test.ts`](../test/quick-start.test.ts) runs the same flow without a DOM, as part of `npm test`.

These worked before `init()` in v0.2.5 and now work only after it. The computation moved from TypeScript to Rust (WASM), and no TypeScript implementation is kept just to run before `init()`.

| Worked before `init()` in v0.2.5 | Now (after `await init()`) |
| --- | --- |
| `new Palette(16 colors, …)` (TypeScript computed the other 240) | `new Palette(themePalette(16 colors), …)`. `Palette` takes exactly 256 colors, and `themePalette()` can only be called after `init()` |
| `evaluateKeyboardEvent(…)` | `term.encodeKey(keyEventFromDom(…))` |
| `bracketTextForPaste(…)`, `prepareTextForTerminal(…)` | `term.paste(text)` |
| `new SelectionModel(host)` | `getSelectionRange()`, `getSelection()` and so on of `Terminal` |

If you build a `Palette` when a module is loaded (at the top level), passing the colors through `themePalette()` is not enough: move the construction after `await init()`. `keyEventFromDom`, the constants and the types still work before `init()`.

### Rust

There is nothing to initialize. Call `Terminal::new(rows, cols)`. Pass input in and take the bytes for the PTY out like this:

```rust
use coneko_term::keyboard::{Key, KeyEvent};
use coneko_term::Terminal;

let mut terminal = Terminal::new(24, 80);
terminal.write(b"\x1b[?1h"); // bytes read from the PTY (here, the command that turns DECCKM on)
terminal.report_key(&KeyEvent::press(Key::Up));
assert_eq!(terminal.take_output(), b"\x1bOA"); // bytes to write to the PTY
```

[`crates/coneko-term/examples/pty_input.rs`](../crates/coneko-term/examples/pty_input.rs) goes on to paste, the wheel and answering events (`cargo run -p coneko-term --example pty_input`). It depends on no DOM, WASM or GUI toolkit.

## Changes in the npm package

### Removed

| v0.2.5 | Now | Why |
| --- | --- | --- |
| `new Palette(ansi16, fg, bg, cursor)` | `new Palette(themePalette(ansi16), fg, bg, cursor)` | The default 256 colors are computed in Rust only. Passing 16 colors throws instead of silently changing what is drawn |
| `evaluateKeyboardEvent(ev, applicationCursorMode, isMac, macOptionIsMeta, kittyFlags, eventType)` | `term.encodeKey(keyEventFromDom(ev, kind, { isMac, macOptionIsMeta }))` | The Rust core chooses the form. The terminal reads its own modes and flags |
| Types `KeyResult`, `KeyResultType`, `KeyEventType` | Type `KeyEncoding` (`form` and `data`), `KeyEvent["kind"]` | Same as above |
| `KeyHandlerHost.applicationCursorKeys()` | Implement `KeyHandlerHost.encodeKey(event)` (`(event) => term.encodeKey(event)`) | Same as above |
| `KeyHandlerHost.send(data: string)` | `send(data: string \| Uint8Array)` | The bytes of a key arrive as a `Uint8Array`. `term.input` takes both |
| `bracketTextForPaste`, `prepareTextForTerminal` | `term.paste(text)` | The newline conversion and the bracketing moved to Rust |
| `SelectionModel`, `SelectionHost` | `getSelectionRange`, `getSelection`, `hasSelection`, `selectAll`, `clearSelection`, `copySelection` and `onSelectionChange` of `Terminal` | The state of the selection moved to Rust. These seven did not change in shape or behavior |
| `Terminal.bracketedPaste` | `term.paste(text)` | The terminal decides whether to bracket, so nothing outside needs to read the mode |
| `Terminal.applicationCursorKeys` | `term.encodeKey(event)` | The terminal chooses the form, so nothing outside needs to read the mode |

The npm package has no function that builds the bytes of a key or a paste without a terminal. If you need one, use `coneko_term::keyboard::encode` and `coneko_term_codec::command::input::paste::write` in Rust.

### Added and unchanged

- Added: `themePalette`, `keyEventFromDom`, `Terminal.encodeKey`, the types `KeyEvent`, `Key`, `KeypadKey`, `ModifierKey`, `KeyEncoding` and `KeyPlatform`, and the eight modifier bit constants (`KEY_MODIFIER_SHIFT` and so on).
- Unchanged: `init`, `version`, the other methods and events of `Terminal` (`write`, `input`, `onData`, `handleMouse`, `handleWheel`, `getVisibleUrls`, `onUrlClick`, `keyboardFlags` and so on), `CanvasRenderer`, `ImageCache`, `KeyHandler`, `CompositionHelper`, the `KITTY_*` constants, and the types `BufferPosition`, `SelectionRange` and `SelectionKind`.
- The WASM bindings (`WasmTerminal` and so on) are still not part of the public API of the npm package.

### Example: sending a key yourself

```ts
// v0.2.5
const r = evaluateKeyboardEvent(ev, term.applicationCursorKeys, isMac, macOptionIsMeta, term.keyboardFlags, 1);
if (r.key) term.input(r.key);

// now
const event = keyEventFromDom(ev, "press", { isMac, macOptionIsMeta });
if (event) {
  const { form, data } = term.encodeKey(event);
  if (form !== "none") term.input(data);
}
```

For a character with no modifier or only Shift, `form` is `"text"` and `data` holds the character. The caller decides whether to send it on keydown or leave it to keypress and input (`KeyHandler` makes this decision for you).

### Example: paste

```ts
// v0.2.5
term.input(bracketTextForPaste(prepareTextForTerminal(text), term.bracketedPaste));

// now
term.paste(text);
```

## Changes in the Rust crate

### Removed

| v0.2.5 | Now | Why |
| --- | --- | --- |
| `coneko_term::parser::{Parser, Perform, Params, …}` | `coneko_term_codec::support::parser::{…}` (add `coneko-term-codec` as a dependency, at the same version as `coneko-term`) | The module only re-exported these names, and the core does not use this parser. The names and the behavior are the same |
| `Terminal::take_colors_changed()` | `Terminal::take_color_changes().any()` | It was a one-line forward to the newer method, which reports the 256-color palette and the other colors separately |
| `Terminal::application_keypad()` | `Terminal::modes().application_keypad` | There were two ways to read the same value |
| `terminal::KeyboardFlagStack`, `terminal::DISAMBIGUATE`, `terminal::KEYBOARD_STACK_DEPTH` | `Terminal::keyboard_flags()` for the current flags; `coneko_term_codec::command::input::keyboard::DISAMBIGUATE_ESCAPE_CODES` and so on for the values | They are types of the internal state of the terminal, and nothing outside could act on them |

No other public path or name moved (`coneko_term::{Terminal, Event, version}`, and the types and functions of `screen`, `mouse`, `selection`, `graphics` and `terminal`). The functions of `selection` (`total_rows`, `line_range`, `word_at`, `char_span`, `text`) and `Pos` work as before.

### Added

| Purpose | API |
| --- | --- |
| Send a key | `keyboard::{KeyEvent, Key, Modifiers, …}`, `Terminal::report_key` (queues the bytes), `Terminal::encode_key` (look at the bytes before deciding), `keyboard::encode` (without a terminal) |
| Paste | `Terminal::paste` |
| Send the wheel | `Terminal::report_wheel`, `Terminal::wheel_action`, `mouse::WheelAction`, `MouseButton::is_wheel` |
| Build the 256-color palette; tell which colors changed | `Theme::palette_table`, `Terminal::take_color_changes`, `terminal::ColorChanges` |
| Find URLs on the screen | `urls::{url_at, urls_around, urls_in_rows, FoundUrl, UrlSegment}` |
| Keep the state of a selection | `selection::{Selection, SelectionKind, CellSide, SelectionRange}`; one per view |
| Answer requests you do not handle | `Terminal::decline`, `Event::unhandled_reply`, `Terminal::send_unhandled_reply`, `terminal::UnhandledReply` |

Bytes your application builds itself, such as text committed by an IME, still go to the same outlet through `Terminal::queue_output`. Operating-system actions (opening a URL, reading the clipboard) and deciding whether to allow them stay in your application.

## Migrating kisui-terminal

In kisui-terminal, the GUI uses the npm package and the terminal emulator uses the Rust crate. The migration is tracked in [kisui-terminal #724](https://github.com/mm1995tk/kisui-terminal/issues/724).

### Finding the uses

Run these in the kisui-terminal repository to see whether it uses a removed name. If they print nothing, there is nothing to rewrite.

```sh
# GUI (npm)
grep -rnE "evaluateKeyboardEvent|bracketTextForPaste|prepareTextForTerminal|SelectionModel|SelectionHost|KeyResult|KeyEventType|applicationCursorKeys|bracketedPaste|new Palette\(" --include='*.ts' --include='*.tsx' --include='*.vue' .
# emulator (Rust)
grep -rnE "coneko_term::parser|take_colors_changed|application_keypad\(\)|KeyboardFlagStack|KEYBOARD_STACK_DEPTH|terminal::DISAMBIGUATE" --include='*.rs' .
```

### GUI (npm)

- Rewrite the names found as in the table under "Changes in the npm package".
- If `new Palette(` is found, check that it gets 256 colors and that it runs after `await init()` (see "Initialization").
- If you implement `KeyHandlerHost` yourself, remove `applicationCursorKeys()`, add `encodeKey(event)`, and let `send` take a `Uint8Array` too.

### Emulator (Rust)

- `Terminal` (`new`, `write`, `resize`, `serialize`, `take_output`, `take_events`, `modes`), the screen (`Terminal::screen`, `screen::{Screen, Line, Cell, Cursor}`), and the functions of `selection` with `Pos` need no rewriting.
- Rewrite the names found as in the table under "Changes in the Rust crate".
- The bytes `Terminal::serialize` writes, and the screen restored from them, are the same as in v0.2.5 (`crates/coneko-term/tests/public_api_compat.rs` checks this). A server and a GUI that are briefly on different versions still reproduce the screen.
- Moving to the new API (`Selection`, `urls`, `Terminal::paste` and so on) is optional.

### Release timing and automatic updates

- The next release contains breaking changes. Run `release.yml` with `bump` set to `minor` (0.3.0). If it goes out as a `patch` (0.2.6), users who wrote `^0.2.5` or `0.2` pick it up through `npm update`, `cargo update` or a regenerated lock file before they have migrated.
- crates.io and npm get the same version from the same workflow, but from separate jobs, so the two appear at different times. If only one job fails, only the other registry has the new version.
- Automatic dependency updates in kisui-terminal (Dependabot and the like) open separate pull requests for npm and for crates.io. The rewrites of the GUI and of the emulator are independent, so each builds alone, but check screen reproduction and reconnection (kisui-terminal #724) with both updated. If automatic merging is on, make sure the update to 0.3.0 is not merged automatically.
- To stay on v0.2.5 until the migration is done, keep the version range at `0.2` in `package.json` and `Cargo.toml`.

## Migrating from v0.3 to v0.4

v0.4 changes only the Rust crates. The npm package `coneko-term` has the same API as in v0.3.

The crate `coneko-term-codec` (the conversion between terminal bytes and typed commands) was merged into `coneko-term` and is no longer released. crates.io keeps it at 0.3.0. Remove it from your `Cargo.toml` and use the replacements below.

Some public paths of `coneko-term` moved too. Each feature (clipboard, drag and drop, file transfer, notifications, colors, program status) is now its own module beside `screen`, `keyboard`, `mouse` and `graphics`, and the module `terminal` is no longer public. The types are the same; only the paths change. The rows starting with `coneko_term::` in the table below list them.

| v0.3 | v0.4 |
| --- | --- |
| `coneko_term_codec::support::parser::{Parser, Perform, Params, ParamsIter, MAX_PARAMS, MAX_INTERMEDIATES, DEFAULT_MAX_STRING_LEN}` | No longer public. Pass the bytes to `Terminal::write`. If you only need the low-level syntax, use a VT parser crate such as `vte` |
| `coneko_term_codec::support::base64::{encode, decode, decode_unpadded, decode_chunked, Base64Decoder}` | No longer public. Use a Base64 crate such as `base64` (standard alphabet; `encode` adds padding) |
| `coneko_term_codec::command::input::keyboard::{DISAMBIGUATE_ESCAPE_CODES, REPORT_EVENT_TYPES, REPORT_ALTERNATE_KEYS, REPORT_ALL_KEYS_AS_ESCAPE_CODES, REPORT_ASSOCIATED_TEXT, SetMode}` | `terminal_control_functions::kitty::keyboard::{…}` (add `terminal-control-functions` as a dependency). `coneko-term-codec` only re-exported these values. For the flags a terminal has now, use `Terminal::keyboard_flags()` |
| `coneko_term_codec::command::input::paste::write(out, text, bracketed)` | `Terminal::paste(text)`. The terminal decides from its own mode (`CSI ? 2004 h`) whether to bracket the text, and puts the bytes in the outlet of `Terminal::take_output` |
| `coneko_term::terminal::{Terminal, Event}` | `coneko_term::{Terminal, Event}` (these paths already worked in v0.3) |
| `coneko_term::terminal::Modes` | `coneko_term::Modes` |
| `coneko_term::terminal::UnhandledReply` | `coneko_term::UnhandledReply` |
| `coneko_term::terminal::{MouseEncoding, MouseProtocol}` | `coneko_term::mouse::{MouseEncoding, MouseProtocol}`. They are now defined in `terminal_control_functions::xterm` and re-exported here (the same variants), and are no longer `#[non_exhaustive]` |
| `coneko_term::terminal::{ClipboardItem, ClipboardLocation, ClipboardReadError, ClipboardReadRequest, ClipboardWrite, ClipboardWriteError}` | `coneko_term::clipboard::{…}` |
| `coneko_term::terminal::{DndError, DndEvent, DndLocation, DndOperation, DndOperations, DragEntryForm, DragEntryKey, DragImage, DragImageFormat, DragOffer, DropForm, DropRequest}` | `coneko_term::dnd::{…}` |
| `coneko_term::terminal::{FileTransferData, FileTransferError, FileTransferEvent, FileTransferFile, FileTransferListing, FileTransferStart, FileType, FileCompression, FileTransmission}` | `coneko_term::file_transfer::{…}` |
| `coneko_term::terminal::{Notification, Actions, When, NotificationSupport}` | `coneko_term::notification::{…}` |
| `coneko_term::terminal::{Colors, ColorChanges, Rgb, Theme}` | `coneko_term::color::{…}` |
| `coneko_term::terminal::{ProgramStatus, ProgramKind, ProgramState, ProgramStatusChange}` | `coneko_term::shell::{…}` |
| `coneko_term::selection::*` | `coneko_term::screen::selection::*` |
| `coneko_term::urls::*` | `coneko_term::screen::urls::*` |
| `coneko_term::graphics::Placement` | `coneko_term::screen::Placement` (the same fields). `Terminal::placements()` still returns `graphics::PlacedImage`, whose `placement` field has this type |
| `coneko_term::screen::cell::{Cell, Color, Content, Attrs, AttrFlags, Underline, UnderlineStyle, Align, SizedBlock}` | `coneko_term::screen::{…}` (the module `screen::cell` is no longer public) |
| The module `coneko_term::terminal` | No longer public. Everything public in it is listed in the rows above |

The rest of the typed command API of `coneko-term-codec` is no longer public: `Command`, `Raw`, `Handler`, `Decoder`, and the command types, readers (`from_*`) and writers (`write_*`) of each feature. They are internal to `coneko-term` now and may change in any release. Use `coneko_term::Terminal` as the entry point: pass the output of the PTY to `Terminal::write`, pass input with `report_key`, `paste`, `report_mouse` and `report_wheel`, take the bytes for the PTY with `take_output` and the requests of the program with `take_events`. If you only need the low-level syntax, use a VT parser crate such as `vte`.

The other public paths of `coneko-term` v0.3 (`Terminal`, `Event`, `version`, and the modules `screen`, `mouse`, `keyboard` and `graphics`, except `graphics::Placement` above) are unchanged, and so are the bytes exchanged with the PTY and the bytes `Terminal::serialize` writes. What is public is listed in one place: the `pub mod` and `pub use` lines of `crates/coneko-term/src/lib.rs`.

kisui-terminal depends only on `coneko-term`, so it needs the version bump (`coneko-term = "0.4"`) and the new paths above for what it uses (for example `coneko_term::screen::selection` in place of `coneko_term::selection`).

## Migrating from v0.4 to v0.5

v0.5 changes only the npm package. A terminal is made with `createTerminal(options)` instead of `new Terminal(options)`, and what you read from it is a function (see [Making a terminal](#making-a-terminal)). The package exposes the terminal as its only part for drawing and input: the parts it is built from (the canvas renderer, the palette, the image cache and the keyboard and IME handlers) are internal now and may change in any release. If you only use the terminal, `init`, `version`, `proposeDimensions`, `keyEventFromDom` and the types of their options, results and events, the changes in [Making a terminal](#making-a-terminal) are all you have to make.

| v0.4 | v0.5 |
| --- | --- |
| `CanvasRenderer`, `RenderSource`, `RenderOptions`, `RenderEnv`, `browserEnv` | `term.open(host)`. The terminal makes its canvas and draws on it |
| `Palette`, `themePalette` | Pass the colors in `theme` of `createTerminal({ ... })`. The terminal gets the 256-color palette from the Rust core and follows OSC 4 and OSC 104 |
| `SCROLLBAR_WIDTH`, `resolveScrollbarWidth` | The `scrollbarWidth` option (14 by default, 0 when `scrollback` is 0). `term.fit()` and `term.proposeDimensions()` subtract it |
| `pixelSnapOffset` | The terminal aligns its canvas to the device pixels itself |
| `ImageCache`, `ImageLimits`, `DEFAULT_IMAGE_LIMITS`, `ImageDecoder`, `ImageSource`, `DrawableImage`, `browserImageDecoder`, `parsePlacements`, `Z_UNDER_BACKGROUND` | The terminal decodes and draws the images itself, with the limits in [Decoded pixels and memory](protocol-support.md#decoded-pixels-and-memory). The limits can no longer be changed |
| `KeyHandler`, `KeyHandlerHost`, `CompositionHelper`, `CompositionAnchor`, `CompositionViewLike`, `TextareaLike`, `HostMoveWatcher` | `term.open(host)` puts a hidden `textarea` in the element and handles keys, IME and paste. To send a key yourself, turn the DOM event into a `KeyEvent` with `keyEventFromDom` and pass it to `term.encodeKey` (both unchanged) |

`PLACEMENT_STRIDE` and the type `ImagePlacement` stay, for reading what `term.readPlacements()` returns. The other exports are unchanged, and so are the bytes exchanged with the PTY.

kisui-terminal uses none of the removed exports. It needs the changes in [Making a terminal](#making-a-terminal).

### Making a terminal

`Terminal` is no longer a class. `createTerminal(options)` makes a terminal, a plain object of functions, and `Terminal` stays as the type of that object, so `import type { Terminal }` keeps working. The options (`TerminalOptions`), the names and parameters of the methods, the events and the bytes exchanged with the PTY are unchanged. The methods do not use `this`, so they also work when passed on alone (for example `const { onData } = term; onData(listener)`). There is no class to check with `instanceof`.

```js
import { init, createTerminal } from "coneko-term";

await init();
const term = createTerminal({ cols: 80, rows: 24 });
console.log(term.cols(), term.cursor().x);
```

| v0.4 | v0.5 |
| --- | --- |
| `new Terminal(options)` | `createTerminal(options)` |
| `term.cols`, `term.rows`, `term.scrollbackLength` | `term.cols()`, `term.rows()`, `term.scrollbackLength()` |
| `term.cursor`, `term.extraCursors` | `term.cursor()`, `term.extraCursors()` |
| `term.isAlternateScreen`, `term.keyboardFlags`, `term.mouseReporting` | `term.isAlternateScreen()`, `term.keyboardFlags()`, `term.mouseReporting()` |
| `term.programStatus` | `term.programStatus()` |
| `term.dropAccepting`, `term.dropAcceptedMimes`, `term.dropMachineId` | `term.dropAccepting()`, `term.dropAcceptedMimes()`, `term.dropMachineId()` |
| `term.dragOffersEnabled`, `term.dragMachineId` | `term.dragOffersEnabled()`, `term.dragMachineId()` |
| `term.isFocused`, `term.cellSize`, `term.hostElement` | `term.isFocused()`, `term.cellSize()`, `term.hostElement()` |
| `term.viewportOffset`, `term.viewportY`, `term.isAtBottom` | `term.viewportOffset()`, `term.viewportY()`, `term.isAtBottom()` |
| `term.pointerShape`, `term.hoveringUrl` | `term.pointerShape()`, `term.hoveringUrl()` |
| `term.underlineUrls` (read) | `term.underlineUrls()` |
| `term.underlineUrls = on` | `term.setUnderlineUrls(on)` |

`term.options` stays a property. Every other member keeps its name and its parameters.

## Migrating from v0.5 to v0.6

v0.6 changes some of what the npm package lets you read, one method and one struct of the Rust crate (see [The Rust crate](#the-rust-crate) below), and some behavior through bug fixes (see [Behavior changes](#behavior-changes) below). The terminal no longer exposes the members that only its own renderer reads. The renderer now reads them inside the package, so nothing replaces them:

| Removed from `Terminal` | What they were for |
| --- | --- |
| `readViewportRow(y)` | The cells of a visible row, counting the scrollback position |
| `selectionSpan(y)`, `urlSpans(y)` | The columns to paint for the selection and the URL under the mouse |
| `readExtraCursors()`, `readExtraCursorColors()` | The extra cursors in the form the core hands them over |
| `imageSerials()`, `imageInfo(id)`, `imageData(id)` | The images the renderer decodes |
| `animationInfo(id)`, `animationStep(id)`, `frameOp(id, index)`, `frameOpData(id, index)` | The animation frames the renderer builds |

To read the screen without drawing it, use `term.takeDirtyRows()`, `term.readRow(y)`, `term.readScrollbackRow(i)`, `term.getRowText(y)` and `term.readPlacements()` (all still there). `term.extraCursors()` gives the extra cursors, with the shape that follows the main cursor already resolved, and `term.getSelectionRange()` and `term.getVisibleUrls()` give the selection and the URLs.

`SizedInfo` (what `row.sized(i)` returns for text sized with OSC 66) gives the alignment as words instead of numbers:

| Field | Before | Now |
| --- | --- | --- |
| `vertical` | `0`, `1`, `2` | `"top"`, `"bottom"`, `"center"` |
| `horizontal` | `0`, `1`, `2` | `"left"`, `"right"`, `"center"` |

kisui-terminal uses none of the removed members and does not read `SizedInfo`.

### The Rust crate

`Screen::backspace()` is removed. Nothing in the crate called it: the terminal moves the cursor for BS (`\x08`) itself, and that move also follows reverse wraparound (mode 45), which `backspace()` did not.

| v0.5 | v0.6 |
| --- | --- |
| `term.screen_mut().backspace()` | `term.write(b"\x08")` to move as the terminal does, or `screen.set_cursor(x.saturating_sub(1), y)` with the cursor's `x` and `y` to move one column left and stop at the left edge |

kisui-terminal does not call `backspace()`.

`screen::Placement` has a new private field. Code that reads its fields keeps working. Code that builds the value with `Placement { … }`, or takes every field apart without `..`, no longer compiles. Get placements from `Terminal::placements()`.

### Behavior changes

You only have something to change if one of these three applies:

- **You call `term.handleMouse()` yourself**: pass the released button as `button` in `up` events (the DOM `MouseEvent.button` as it is). `button` used to be ignored in `up`: whichever button went up, the button that was pressed counted as released. Now each button's press and release is reported to the PTY on its own, and `up` for a button that is not held is ignored. Pressing and releasing the right button while dragging a selection no longer ends the selection. A terminal placed with `open()` needs nothing.
- **You wrap calls such as `term.input()`, `term.paste()` or `term.reset()` in `try` to catch exceptions from `onData` and other listeners**: a listener's exception no longer reaches the caller. It is reported afterwards as an uncaught exception (the `error` event of `window` in browsers). When one listener throws, the other listeners, events and replies are still delivered. Catch exceptions inside the listener.
- **You draw images yourself**: placements made with only `c` (columns) or only `r` (rows) now carry a size in pixels that keeps the aspect ratio (`placement.dest_size` in Rust; in npm, indices 14 and 15 of the 16 numbers per placement from `term.readPlacements()`). It used to be `None` (0 in npm), and stretching the image over `cols` x `rows` cells distorted it. The size follows changes of the cell size. The npm renderer draws with it.

The rest changes what programs see, to match kitty and xterm. Your code needs no change:

- With only flag 1 (disambiguate) of the kitty keyboard protocol, the keypad's Enter, arrows, Home, End, Page Up, Page Down, Insert, Delete and middle key are sent as keys of their own, and so are the keypad's digits and symbols with Ctrl, Alt and so on (keypad Enter is `CSI 57414 u`, not `\r`). F13 and up, Print Screen, Pause and Menu are sent too. These used to need flag 8. kitty does the same.
- With flag 8, the letter combined with a dead key (an accent key) is sent (`á` is `CSI 225 u`). Nothing used to be sent.
- A delete (`a=d`) that arrives in the middle of a chunked image transmission drops the transmission and does the delete. A placement (`a=p`) or an animation command runs, and the transmission goes on. Both used to be read as more image data. A new image sent after a rejected chunked transmission is accepted.
- Uppercase deletes (`d=A` and so on) keep an image that still has a virtual placement (`U=1`). `d=I` and `d=N` with a placement ID keep the image if there is no such placement.
- The character sets saved by DECSC (`ESC 7`) are kept separately for the main and the alternate screen.
- When you are scrolled back, new output keeps the same lines in view even after the scrollback is full.
- `term.reset()` puts the colors changed by the program back to the theme's right away. They used to stay until the next write. When `reset()` is called inside a listener, the `done` of the data being written is not called.

## Migrating from v0.6 to v0.7

v0.7 only fixes bugs. The only types that change are the drop request of OSC 72 (`DropRequest`), the drag source side (`drag_*`, `DragOffer` and `UnhandledReply::DragStart`), the image (`Image`) and `ControlSequence` of `terminal-control-functions`. You only have something to change if one of these applies:

- **You answer drop requests of OSC 72** (`Terminal::drop_data_reply()` and `drop_error_reply()` in Rust, `replyDropData()` and `replyDropError()` in npm): each request is answered once. Answers to requests of a drop that has ended, and a second answer to the same request, are not sent.
  - `DropRequest` now carries `drop`, a number that tells which drop the request belongs to, so that a late answer is not taken for the answer to the same request of the next drop. If you pass back the request you received, the code that answers does not change. If you build the request yourself, put the `drop` you received in it.
  - In npm, this only adds one field. Code that reads the request does not change.
  - In Rust, `DropRequest` is now a struct, and what is requested is in its `kind` (`DropRequestKind`). Change `match request { DropRequest::Data { index } => … }` to `match request.kind { DropRequestKind::Data { index } => … }`.
  - A directory handle must be from 2 to 2147483647. The program cannot write a larger handle in a request, so it is answered with `EIO`, as 0 and 1 already are.
- **You start OSC 72 drags** (you answer the `dragStart` event): each drag now has a number, `drag`, so that a late report about a drag that has ended is not taken for one about the next drag. If the number is not that of the current drag, nothing is sent and the call returns false.
  - In npm, the `dragStart` event gains `drag`, and you can pass it as the last argument of `dragStarted()`, `dragError()`, `dragAccepted()`, `dragAction()`, `dragDropped()`, `dragFinished()`, `requestDragData()` and `requestDragEntry()` (for example `dragFinished(false, drag)`). If you leave it out, the report is about the current drag, as before.
  - In Rust, pass the `drag` of `DragOffer` as the first argument of the eight methods from `drag_started()` to `drag_entry_request()` (for example `drag_finished(drag, false)`). The new `Terminal::current_drag()` also returns the number of the current drag. `UnhandledReply::DragStart` is now `UnhandledReply::DragStart { drag }`.
- **You pass OSC 72 drops with a MIME type that has white space or a control character** (`Terminal::drop_move()` and `drop_drop()` in Rust, `dropMove()` and `dropDrop()` in npm): a type with white space is not told to the program, as is already the case for control characters (pass `text/plain; charset=utf-8` without the space). The `index` of a request is now always the position in the list you passed. It used to skip the types that were not told to the program.
- **You answer clipboard requests of OSC 5522** (`Terminal::clipboard_write_reply()`, `clipboard_read_reply_types()`, `clipboard_read_reply_data()` and `clipboard_read_reply_error()` in Rust, `replyClipboardWrite()`, `replyClipboardReadTypes()`, `replyClipboardReadData()` and `replyClipboardReadError()` in npm): each request is answered once, as OSC 52 reads already are. Answers to an `id` that was not requested, to a request that has been answered, and to a request made before a reset (RIS) are not sent. A read that arrives while 64 reads wait for an answer does not become an event and gets `EBUSY`. Always answer a read, also when you refuse it.
- **You answer file transfers of OSC 5113** (`Terminal::file_transfer_*()` in Rust, `replyFileTransferOk()` and the others in npm): answers are sent only for an open session. Answers for an `id` that never started, for a session from before a reset (RIS or `reset()`), and for a session whose cancel has been answered are not sent. Answers after `finish` are still sent. If you read the commands yourself with `register_osc(5113)`, no session opens, and these methods send nothing.
- **You draw images yourself** (Rust): if you call `Terminal::placements()` for every frame, use the new `Terminal::visible_placements(offset)` instead. It returns only the placements in view. To keep showing the earlier image while one sent again with the same ID is being decoded, look at the new field `first_serial` of `Image`: it stays the same when the image is sent again, and changes when the image is deleted and then sent. If you build an `Image` yourself, add this field.
- **You read `Screen::scrollback_trimmed()`**: on the alternate screen, and on a main screen with a scrollback of 0 rows, it now counts the rows that scroll off the top of the screen. It used to be always 0 there. On a main screen with a scrollback, nothing changes.
- **You use `Terminal::write_budgeted()`** (Rust): it returns, even with `budget` left, at a request the application answers (a clipboard read, `p=?` of a notification, and so on). If you advance by the number it returns and call it again, nothing changes. Take the events with `take_events()` after each call and answer them, and the answers come before the replies to what follows, such as DA1. `write()` still processes everything before it returns.
- **You write your cursor blink setting to `cursor_blinking` through `Terminal::screen_mut()`** (Rust): use `Screen::set_default_cursor_blinking(blinking)` instead. `cursor_blinking` only changes the current blinking, which is lost when a program returns the cursor to the default (`CSI 0 SP q`, DECSTR, RIS).
- **You `match` on every variant of `ecma48::ControlSequence` or `dec::ControlSequence` of the crate `terminal-control-functions`**: add arms for the variants of the eight sequences below.

The rest are fixes. Your code needs no change:

- Erasing the continuation of a wrapped line, or moving a row in between, cuts the link between the rows. When you replace a long command with a shorter one in the shell and run it, the command and its output are no longer joined into one line in copied text or after widening the screen.
- Copying a line that wrapped because a full-width character did not fit no longer adds a space, and a double-click selects the word across it.
- The selection is cleared when a program resets the terminal (RIS). The same goes for Rust apps that call `Selection::sync()`.
- On the alternate screen, and on a main screen with a scrollback of 0 rows, the selection follows the text as it scrolls, and is cleared when the text leaves the screen.
- Changing the width after restoring a saved screen (`Terminal::serialize()`) no longer leaves the prompt twice.
- An OSC longer than 2 MiB is dropped whole instead of being read up to the limit. A long OSC 52 copy no longer reaches the clipboard cut short.
- On macOS, text committed from an IME is sent correctly after a key pressed with Cmd.
- Arrows, Esc, Tab and so on are sent after AltGr is pressed and released alone.
- A block cursor on the right half of a full-width character covers the whole character.
- Large text of OSC 66 is no longer left in pieces, or erased, when a character widens afterwards or a full-width character wraps.
- An OSC 99 notification is shown when its last chunk is the icon.
- `term.write()` copies a Node `Buffer` too.
- An image sent again with the same ID keeps the earlier picture on the screen until the new one is decoded. An image that is sent again and again no longer blinks.
- Copying the selection works in a terminal opened inside a shadow root. The macOS input source indicator (あ / A) follows such a terminal when it moves, too.
- The first key is sent after a character typed with a dead key in Firefox, and after leaving the window with a dead key pending or a modifier key held and coming back. Text inserted without a key after coming back, such as from an emoji picker, is sent as well.
- Answers given inside a listener, and the default answers when there is no listener, reach `onData` before the replies to what follows in the same `term.write()`, such as DA1. Programs that pair a query with DA1 to detect OSC 99 now get it right.
- Eight sequences that xterm.js 6.0.0 supports, and that used to be ignored, now work: DECSTR (`CSI ! p`), DECSCA (`CSI Ps " q`) with DECSED (`CSI ? Ps J`) and DECSEL (`CSI ? Ps K`), SL (`CSI Ps SP @`), SR (`CSI Ps SP A`), DECIC (`CSI Ps ' }`) and DECDC (`CSI Ps ' ~`). [Protocol support](protocol-support.md) lists what DECSTR resets. In Rust, `Attrs::flags` of characters protected by DECSCA has `AttrFlags::PROTECTED` (they look the same).
- `CSI 0 SP q` (and `CSI SP q`), DECSTR, RIS and `reset()` return the cursor's blinking to the default your app chose (`cursorBlink` in npm, `Screen::set_default_cursor_blinking` in Rust), which is not blinking if you chose none. `CSI 0 SP q` used to always start the blinking, and RIS and `reset()` used to always stop it.
- When a prompt follows output that did not end with a newline on the same row, changing the width moves the prompt to a row of its own. The output is not lost when the shell redraws the prompt. The output of earlier commands is also reflowed for shells that do not send the prompt mark each time they redraw.
- When rows scroll above fixed rows at the bottom (such as the progress row of `apt`), the selection stays on the text that moved and on the fixed rows alike. When scrollback rows return to the screen (kitty unscrolling) next to fixed rows, the selection is cleared.
- A blank at the right end of a row, such as one left by a tab or by erasing a character, is kept in copied text and when the width changes, even if the next row starts with a full-width character.
- A tab after the last column is written does nothing, and the next character goes to the next row, as in xterm.
- Changing the number of columns on the alternate screen releases the pending wrap of the cursor and of the saved cursor (DECSC).
- A saved screen (`Terminal::serialize()`) also restores the background color of wrapped rows, the link between the scrollback and the screen in a wrapped line, the pending wrap after OSC 66 text, the keyboard flags of the alternate screen, and characters that end in ZWJ. REP (`CSI n b`) after restoring repeats the same character as before.
- After text that ends exactly at the right edge, the commands that erase to the right (EL and DECSEL 0, ED and DECSED 0) no longer erase the last character, as in xterm.js and kitty. The last character of a line is no longer missing in the output of `grep --color`. ED and DECSED 0 still erase the rows below.
- In insert mode (IRM), a character that joins the previous one (a combining mark, an emoji joined with ZWJ, a variation selector) no longer opens a gap. When it widens the previous character to two cells, the text on the right moves by one. After wrapping, the text on the next row is pushed to the right too, instead of being overwritten.
- Each chunk of an OSC 99 notification is read by its own `e` (whether it is Base64). A notification that mixes plain and Base64 chunks is no longer lost or shown as raw Base64.
- When a program accepts drops again (`t=a` of OSC 72) while a drag is over the window, the next move carries the list of MIME types again.
- Text you are converting with an IME is no longer lost when you move to another window or element: what the browser confirms is sent, and the report of the lost focus (`CSI O`) follows it. Calling `term.paste()` during a conversion, or right after it is confirmed, does not lose the text either.
- Pressing Enter, Esc, Backspace or Ctrl+C right after a dead key sends the character of the dead key and then the key (for example with the US-International layout on Windows). Keys such as Tab and the arrows are sent too.
- In Firefox on macOS, a character composed with a dead key (`é` from Option+E, E) is sent once. It used to be sent as `´é`.
- In WebKit, leaving with Cmd+Tab during an IME conversion and coming back no longer sends the text twice. Pressing Cmd alone during a conversion does not end it.
- Characters taller than their row (emoji, stacked combining marks) are drawn only inside the row. Erasing the row no longer leaves parts of them in the rows above and below.
- `term.focus()`, and the focus given by clicking the terminal, no longer scroll the page when the cursor is out of view.
- Mouse reports in pixels (1016) are clamped to the last pixel of the screen on the right and at the bottom, as columns and rows are. The same goes for the `x` and `y` you pass to `term.handleMouse()` and `term.handleWheel()`, once the terminal is opened with `term.open()`.
- A row with a long OSC 66 text no longer leaves the screen half drawn.
- In the npm package, `Infinity` or a huge number as `scrollback` keeps as many lines as memory allows. A negative number or `NaN` becomes the default of 1000 lines (as with `scrollbarWidth`). All of these used to give a scrollback of 0 lines. Pass `0` for no scrollback. In Rust, `Screen::with_scrollback()` takes `usize::MAX` too.

## Migrating from v0.7 to v0.8

v0.8 brings the bytes exchanged with programs in line with the specifications and with kitty. The crate that holds the values of the standards was renamed from `terminal-control-functions` to `terminal-specs`. You have something to change only if one of these applies.

### Keys

- **Your app uses Ctrl+Shift+letter or Super+character keys, such as Ctrl+Shift+C to copy and Ctrl+Shift+V to paste** (npm): handle them first in `attachCustomKeyEventHandler` and return `false`. These keys are now sent as `CSI u` even when the program has not enabled the kitty keyboard protocol, and the browser's default action is stopped. They used to send nothing. A Rust app should also handle its own keys before calling `encode_key` or `report_key`.
- **You open the context menu with the Menu key** (npm): return `false` for the `ContextMenu` key in `attachCustomKeyEventHandler`. The Menu key now sends `CSI 29~`. It used to send nothing.
- **You read the bytes of modified keys yourself, or compare them in tests**: they changed as follows.

| Key (with no kitty keyboard protocol flags) | v0.7 | v0.8 |
| --- | --- | --- |
| F3 with modifiers (Shift+F3) | `CSI 1;2R` | `CSI 13;2~` |
| Page Up, Page Down and Insert with only Alt or Super (Alt+Page Up) | `CSI 5~` | `CSI 5;3~` |
| Alt+Tab, Alt+Shift+Tab | `\t`, `CSI Z` | `ESC \t`, `ESC CSI Z` |
| Keypad 5 with Num Lock off | nothing | `CSI E` (`SS3 E` with DECCKM) |
| Keypad digits and symbols with Ctrl, Alt and so on | nothing | the same as the main key with the same character |
| Arrows, Home, F1 and so on with Hyper or Meta | Hyper and Meta dropped | 16 and 32 added to the modifier value |
| Alt+ü on a German layout | `ESC ü` | `ESC [` (the character at the same position on a US layout) |
| Alt+& on a French layout | `ESC 1` | `ESC &` |

- **You build `KeyEvent` yourself**: put Caps Lock and Num Lock in `modifiers` while they are on. They are reported for every key with flag 8 of the kitty keyboard protocol, and only for keys that produce no text with flag 1 (↑ with Num Lock on is `CSI 1;129A` with flag 1). `keyEventFromDom()` of the npm package reads them for you.
- **You `switch` on every `type` of the npm type `Key`**: add a case for the new `media` (13 media keys such as play and volume). In Rust it is `Key::Media(MediaKey)`. They are sent only with flag 1 or 8.

The keys that differ from kitty on purpose are listed in [Protocol support and limits](protocol-support.md#keys-that-differ-from-kitty-on-purpose).

### Images

- **You draw images yourself** (Rust): read the column of a placement from the new `placed.col` of `PlacedImage`, not from `placed.placement.col`. For an image placed relative to another placement, `placement.col` is always 0, and `placed.col` can be off the left edge of the screen (negative).
- **You build animation frames yourself**: `FrameOp` has a new variant `Delete { target }`. Remove the frame `target` and lower the numbers of the frames after it by one. If you read `frame_op()` of the WASM directly, it is `[2, frame number]`.

### Notifications, clipboard, file transfer, drops

- **You answer OSC 72 drop requests with an error** (`drop_error_reply()` in Rust, `replyDropError()` in npm): the drop ends there. When `DropFinished` arrives (with `operation` `None`, or `null` in npm), tell the OS that the drop was cancelled. Other requests that were waiting for an answer can no longer be answered.
- **You handle directories of an OSC 72 drag** (Rust): the program chooses the directory number and it can be negative, so `DragEntryForm::Directory` and `DragEntryKey::parent` are now `i64`. The argument of `from_code` is `i64` too. `DragEntryForm::from_code` returns a value, not an `Option`. The npm types did not change.
- **You answer OSC 5522 reads**: requests with an empty list of types now arrive too (an empty `ClipboardReadRequest::Mimes` in Rust, an empty `mimes` in npm). A request you do not answer stays pending.
- **You answer OSC 5113 file transfers**: nothing is sent when `id` or `file_id` is empty or has characters that are not allowed. If you pass back the values from the event, you have nothing to change.
- **You show OSC 99 notifications**: a notification without a title now arrives with its body as the title. You no longer need to make up a title when it is empty.

### The crate `terminal-control-functions` (now `terminal-specs`)

Change the name in `Cargo.toml` to `terminal-specs`, and `use terminal_control_functions::…` to `use terminal_specs::spec::…`. There will be no new versions under the old name.

| v0.7 (`terminal_control_functions::`) | v0.8 (`terminal_specs::`) |
| --- | --- |
| `ecma48`, `dec`, `xterm`, `kitty` and so on | `spec::ecma48`, `spec::dec`, `spec::xterm`, `spec::kitty` and so on |
| `charset::Charset94` | `registry` and `spec::iso646` for ASCII and the UK version, `spec::dec::SPECIAL_GRAPHICS` for the DEC line drawing set |
| `ecma35::GraphicSet::designator_94`, `from_designator_94` | `spec::ecma35::Designator94` |
| `kitty::keyboard::FunctionalKey::KeypadBegin` | `spec::kitty::keyboard::LegacyFinalKey::KeypadBegin` |

`xterm::CursorKey`, `xterm::TildeKey`, `xterm::Report` and `kitty::keyboard::FunctionalKey` have new variants. If you `match` on every variant, add arms for them.

### Changes in behavior

These changes bring what programs see in line with the specifications and with kitty. Your code needs no change.

- Images can be placed relative to another placement (`P=`, `Q=`, `H=`, `V=`). Deleting images by a range of IDs (`d=r`, `d=R`), deleting animation frames (`d=f`, `d=F`) and asking for the supported features (`e=` with `a=q`) work too.
- An ID that is not a number, and values of a deletion (`a=d`) that are not numbers, are refused with `EINVAL`. They used to be treated as if they were not written, which could delete the wrong image. A PNG with a width or height of 0 is refused too.
- All 753 X11 color names are read, and so are `oklch()`, `lab()`, spaces around a color and comments that start with `#`.
- Values separated by `:` count the same as values separated by `;` in a CSI that only takes numbers. An underline style `4:n` above 5 becomes a dashed underline.
- An OSC number may have leading zeros (`OSC 02 ; title` is the same as `OSC 2`).
- Out-of-range values of OSC 66 are clamped to the range. The text used to be dropped with them.
- The values of OSC 5522, 5113, 72 and 99 are accepted in the same range as kitty (for example an unknown clipboard location means the main clipboard, and characters that are not allowed in an `id` are removed).
- When a program names a number outside the types it offered in an OSC 72 drag, the drag ends with `DragCanceled`. Data requests before the drop are refused with `EPERM`, and unknown directory numbers with `EINVAL`.
- An item of a program status report (OSC 7501) that is not UTF-8 drops only that item.

## Migrating from v0.8 to the next version

There is nothing to change in the npm package. In Rust, there is something to change only if you use `Terminal::screen_mut()`.

### The Rust crate

`Terminal::screen_mut()` is removed. Changing only the screen left it out of step with what the terminal remembers besides the screen, such as the last character that REP repeats. `Terminal::screen()`, which reads the screen, and the methods of a `Screen` you use on its own stay the same.

| v0.8 | Next version |
| --- | --- |
| `term.screen_mut().take_dirty_rows()` | `term.take_dirty_rows()` |
| `term.screen_mut().set_default_cursor_blinking(blinking)` | `term.set_default_cursor_blinking(blinking)` |
| `term.screen_mut().resize(rows, cols)` | `term.resize(rows, cols)` |
| Other methods of `term.screen_mut()` that write, move the cursor or erase | Pass the sequence that does the same to `term.write()` (`term.write(b"text")` for text, `CSI row ; column H` to move the cursor) |

kisui-terminal does not use `screen_mut()`.

### Changes in behavior

- An emoji with a skin tone (👍🏽) and a flag (🇯🇵) are placed as one character in two cells. The skin tone used to be a separate square emoji (two cells), and a flag used to be split into two one-cell characters. An emoji with a skin tone now takes two cells instead of four (three when the emoji itself takes one cell).
