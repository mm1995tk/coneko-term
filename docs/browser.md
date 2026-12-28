# Browser integration

[README](../README.md) · [日本語](browser.ja.md)

## Supported browsers

Testing focuses on the WebKit web views that [kisui-terminal](https://github.com/mm1995tk/kisui-terminal) uses (WKWebView on macOS and WebKitGTK on Linux). On Chrome and Firefox, bugs are fixed as they are found. Other browsers are not supported.

## Connect input and output

After `await init()`, use the terminal from the [quick start](../README.md). Here `pty` stands for a transport supplied by your app. Adapt `write` and `onData` to your transport’s API.

```ts
term.onData((bytes) => pty.write(bytes));
pty.onData((bytes) => term.write(bytes));
```

`Terminal` has no DOM dependency until you call `open(host)`. A `write` is processed in small slices, and `done` is called when that data has been processed. The slices are cut by the amount of work (cells and lines moved, and so on), not by the number of bytes, so drawing and input keep running even for data that is short but slow to process (such as REP repeating a character tens of thousands of times). `takeDirtyRows()` and `readRow(y)` give the changed rows as cells in WASM memory.

## Automatic reply limits

The amount of answers the terminal sends back by itself (replies to queries such as DSR and DA, and the answers of OSC 72, OSC 5522, OSC 52 and kitty graphics) is set by the amount of input: up to 16 bytes for each input byte, and what is not used carries over up to 64 KiB. An answer that does not fit is not sent at all (it is never cut in the middle).

Keys and paste (`input()`, the crate's `Terminal::queue_output`), mouse and focus reports, and the data the application answers with (clipboard, drag and drop, file transfer, notifications, including the answers coneko-term gives when there is no listener) are not counted.

The crate's output (`Terminal::take_output`) has no limit of its own: take it after every write, because what is not taken keeps growing in proportion to the input.

## Drawing

For a new terminal, use an existing DOM element as `pane` after `await init()`.

```ts
const term = createTerminal({ fontFamily: "'JetBrains Mono', monospace", fontSize: 15, lineHeight: 1 });
await document.fonts.load("15px 'JetBrains Mono'"); // optional: the cell size is measured again when fonts finish loading
term.open(pane); // creates an element with a canvas, a scrollbar and a hidden textarea (it takes the focus)
term.fit(); // cols and rows from the size of `pane` (minus the scrollbar width, as xterm.js's FitAddon)
term.onCellSizeChange(() => term.fit()); // fonts loaded, devicePixelRatio changed
```

The scrollbar is 14 CSS pixels wide by default. Pass `scrollbarWidth` to `createTerminal({ ... })` to change it (for example `scrollbarWidth: 8`); `fit()` subtracts that width. `scrollbarWidth: 0` shows no scrollbar and subtracts nothing. A negative or non-numeric value falls back to 14.

Drawing uses Canvas 2D with the browser's fonts (fallback fonts work for CJK), is crisp at any `devicePixelRatio`, and is batched with `requestAnimationFrame`: only changed rows are redrawn. Characters taller than their row (such as stacked combining marks) are drawn only inside the row. `viewportY()`, `scrollLines(n)`, `scrollToTop()`, `scrollToBottom()`, `scrollToLine(n)` and `onScroll` move the viewport into the scrollback; at the bottom it follows new output. Try it with `npm run build && node demo/serve.mjs` (open `/demo/`).

The 256-color palette (the 16 theme colors, the 6x6x6 cube and the 24 grays) is computed by the Rust core from the `theme` option, and `Terminal` reads it only when a program changes it (OSC 4, OSC 104 and so on).

## URLs and shell input lines

URLs on screen: `http://` and `https://` URLs (also ones wrapped over several rows; text up to the first space, non-ASCII character or URL-unsafe symbol, minus trailing `.,;:!?*` and unmatched closing brackets) get an undercurl while the mouse is over them (not on URLs the mouse is not over; as in kitty). If a URL wraps over several rows, the whole URL gets it whichever row the mouse is on. Turn it off with `underlineUrls: false` (or `term.setUnderlineUrls(false)` later); the default is `true`, which now means "only under the mouse".

`term.onUrlClick(({ url, shiftKey, altKey, ctrlKey, metaKey }) => ...)` fires when the left button is pressed and released on the same cell of a URL (not after a drag); opening the URL is up to the listener. With mouse reporting on, hold Shift (the same as selecting). Pass `metaKey: e.metaKey` in `handleMouse` if you call it yourself.

`term.getVisibleUrls()` returns the visible URLs as `{ url, segments: [{ row, startCol, endCol }] }` (`endCol` is exclusive; a wrapped URL has one segment per row).

Lines the shell is taking input on (the prompt and the command being typed, from OSC 133 `A` or `B` to `C` or `D`; `RowView.input`) get no undercurl even when the mouse is over them (this holds after the command has run, too), and are not clicked or listed; a shell that sends no OSC 133 treats every line as output. A shell that sends `A` and `D` but never `C` cannot tell where the output begins, so its output lines are treated as input lines too (no undercurl); send `C` (the start of the output) to avoid this.

While Cmd (`metaKey`) is held over a URL that a click would open, `term.hoveringUrl()` is true and the element made by `open` gets `cursor: pointer` (this wins over OSC 22); if you do not use `open`, call `hoveringUrl()` after each `handleMouse`. OSC 8 hyperlinks are not supported.

URL detection (reading the cells, trimming the tail, leaving out input lines) runs in Rust, in `coneko_term::screen::urls`, so a native application gets the same URLs. The undercurl, clicks and the pointer stay in TypeScript.

## Mouse and selection

`open()` binds the mouse for you. When the app asks for mouse reporting (modes 9, 1000, 1002, 1003 with the default, SGR 1006 or SGR-pixels 1016 encoding), presses, releases, motion and the wheel go out through `onData` (the wheel sends one report per line scrolled; a move of less than a line sends none and carries over to the next), the same way as xterm.js 6.0.0 (positions outside the screen are clamped to its edge, in cells and in pixels; the default encoding drops positions beyond column or row 223; 1005 and 1015 are treated as the default encoding, as xterm.js does not support them).

Unlike xterm.js, the trackpad's sideways motion goes out as the horizontal wheel (SGR 66 and 67, one report per cell width), and during one continuous motion the axis chosen by the first event is kept and the other axis is dropped until the events stop for 150ms (unless the other axis is clearly larger, more than twice the current one, in 3 events in a row: then the axis switches).

Holding Shift forces selection instead. Without reporting, the wheel moves the viewport; on the alternate screen it sends Up/Down arrow keys (the legacy form, following DECCKM; the kitty keyboard flags do not change them). The terminal core (Rust) decides between a report and arrow keys and writes the bytes, so a native application gets the same (`Terminal::report_wheel` and `Terminal::wheel_action` in the crate; the host counts the lines and passes the count).

Drag selects a range, double click a word (`wordSeparator` option), triple click a line; wrapped lines are joined without a newline. The state of the selection (anchor, range, the correction when lines drop out of the scrollback) is kept in Rust, in `coneko_term::screen::selection::Selection`, so a native application gets the same ranges; one `Terminal` owns one selection. Erasing the whole screen (`clear`, Ctrl+L) clears a selection that touches it; one that lies only in the scrollback stays. Click counting, dragging, copying and the highlight stay in TypeScript. The package no longer exports `SelectionModel` and `SelectionHost`: use `getSelectionRange`, `getSelection`, `selectAll`, `clearSelection` and `onSelectionChange` of `Terminal`.

The ends of a dragged range fall between characters, by which half of a character the mouse is on (as in xterm and Terminal.app), so a drag from the left half of a character to its right half selects that one character; a wide character counts as one. If you call `handleMouse` yourself, pass `rightHalf` (whether the mouse is on the right half of the cell) to get this; without it, a drag selects the cells from the pressed one to the current one, both included.

`getSelection()`, `hasSelection()`, `getSelectionRange()`, `selectAll()`, `clearSelection()` and `onSelectionChange` are available, and the element answers the `copy` event with the selection (as xterm.js does). The selection color is `theme.selectionBackground`. Without a DOM, call `handleMouse()` and `handleWheel()` yourself.

## Keyboard, IME and paste

`open(host)` puts a hidden `textarea` in the element; `focus()` focuses it, without scrolling the page even when the cursor is out of view. Keys, IME text and pastes go out through `onData`, the same outlet as the replies. The terminal core (Rust) chooses the bytes for a key from its current modes, so a native application sends the same bytes: `keyEventFromDom(event, kind, platform)` turns a DOM keyboard event into a `KeyEvent`, and `term.encodeKey(keyEvent)` returns the bytes for DECCKM and the kitty keyboard flags of the current screen (`Terminal::encode_key` and `Terminal::report_key` in the crate). The bytes follow the kitty specification ([some keys differ on purpose](protocol-support.md#keys-that-differ-from-kitty-on-purpose)):

- Enter, Backspace, Tab, Shift+Tab, Esc, arrows (`CSI` or `SS3` by DECCKM), Home, End, PageUp, PageDown, Insert, Delete, F1 to F12, Menu, modifiers (`CSI 1;m X`), Ctrl+letter, Alt as an ESC prefix. Shift+PageUp and Shift+PageDown scroll the viewport.
- Ctrl and Alt with a character key follow the character the key types on the current layout, not `keyCode`: Alt+# on a German layout is `ESC #`. When that character is not ASCII, the US-layout key at the same position decides, as in kitty: Ctrl+с on a Russian layout is `^C`, and Alt+ü on a German layout is `ESC [`. Caps Lock and Num Lock are reported as modifiers only when the program turns on the kitty keyboard protocol (for every key with flag 8, and only for keys that do not produce text with flag 1).
- On macOS, Option types a character (`macOptionIsMeta: false`, as xterm.js); set `macOptionIsMeta: true` to send ESC-prefixed keys. Keys with Cmd are not sent (left to the app's shortcuts).
- IME: nothing is sent while converting; the confirmed text is sent. The text being converted is shown at the cursor. When the focus leaves during a conversion, the text the browser confirms is sent.
- `paste` events are handled; `term.paste(text)` does the same. Newlines become `\r`; with bracketed paste (2004) the text is wrapped in `ESC [200~` and `ESC [201~`, and those markers (also in the 8-bit form starting with U+009B) are removed from the text. The conversion runs in Rust (`Terminal::paste` of the crate), so a native application gets the same bytes. `term.input(data)` sends its data as is.
- With focus reporting (1004), `CSI I` and `CSI O` are sent when the `textarea` gains and loses focus (`CSI O` after any text confirmed by losing it).
- With the kitty keyboard protocol on (flags set by the app), keys go out as `CSI ... u` as the spec says. The element made by `open` also listens to `keyup` for flag 2: a release is sent only for a key whose press it sent, so the Enter that ends an IME conversion does not produce a stray release. While converting, nothing changes: no escape codes, and the confirmed text is sent as plain text. Where the key is on the layout (flag 4) comes from `KeyboardEvent.code`, assuming a US PC-101 base layout.
- `attachCustomKeyEventHandler(fn)` sees key events first; return `false` to skip a key. Combinations that the legacy encoding cannot write (Ctrl+Shift+letter, Super with a character) are sent as `CSI u` even when the program has not turned on the kitty keyboard protocol, and the browser's default action is stopped. If your app copies with Ctrl+Shift+C or pastes with Ctrl+Shift+V, handle those keys here. `scrollOnUserInput` (default true) returns to the bottom when you type.

[Protocol support and limits](protocol-support.md) · [Rust architecture](architecture.md) · [Migrating from v0.2.5](migration.md)
