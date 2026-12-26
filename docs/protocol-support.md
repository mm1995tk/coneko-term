# Protocol support and limits

[README](../README.md) · [日本語](protocol-support.ja.md)

This guide covers the `main` branch. For the JavaScript API, see [browser integration](browser.md). For screen snapshots and work budgets, see [architecture](architecture.md).

| Task | coneko-term | Host application |
| --- | --- | --- |
| Run a command | Interpret bytes, update cells, emit input and replies. | Start the program and connect its PTY. |
| Display images and animations | Track placements, decode images in the browser, draw frames. | Set resource limits and provide a rendering environment. |
| Access the desktop | Decode requests and encode responses. | Decide permissions and handle files, the clipboard, drag and drop and notifications. |
| Show program status | Maintain records from the shell. | Choose which records to display and how. |

## Input and screen

### Keyboard flags

The kitty keyboard protocol is in place: the mode flags (`CSI > u`, `CSI < u`, `CSI = u`, `CSI ? u`) and all five encoding flags (1 disambiguate escape codes, 2 report event types, 4 report alternate keys, 8 report all keys as escape codes, 16 report associated text).

The state of Caps Lock and Num Lock is reported as the protocol says: for every key with flag 8, and only for keys that do not produce text with flag 1.

Hyper, Meta and the media keys are reported. In a browser, two things cannot be told apart or read: the DOM calls the Windows and Command keys Meta, so they are reported as Super, and it has no name for the media reverse key.

#### Keys that differ from kitty on purpose

These keys are known to differ from kitty, and stay that way:

- Super with an arrow key, Shift+Page Up, Shift+Page Down, and Insert with Shift or Control are not sent, whatever the flags. kitty sends them unless they are mapped to a shortcut. coneko-term leaves them to the application, for scrolling, copying and pasting. With flag 1 or 8, Page Up, Page Down, Insert and the arrows of the numeric keypad are separate keys and are sent.
- F13 and above, Print Screen, Pause and the media keys are sent only with flag 1 or 8. The legacy encoding has no form for them. kitty sends them as `CSI u` even without flags, but the specification lets a terminal ignore them.

### Extra cursors

The kitty multiple cursors protocol (`CSI > ... SP q`) is in place: extra cursors are added, cleared and queried (by point, by rectangle or at the main cursor), with the shape (block, bar, underline or following the main cursor) and the shared cursor and text color pair (`CSI > 30` and `CSI > 40`), and the Canvas renderer draws them. They are kept in the screen model (`Screen::extra_cursors`, `Terminal.extraCursors()`), apart from the main cursor.

`CSI 2 J`, `CSI 3 J`, `CSI 22 J`, RIS and switching between the main and alternate screens remove them; scrolling does not move them. A resize drops the ones that fall outside the new screen. At most 1024 extra cursors are kept; more are not added. They blink like the main cursor and stay visible when the main cursor is hidden.

### Pointer shapes · OSC 22

The kitty mouse pointer shapes (OSC 22) are in place: setting, pushing, popping and querying (`?`, including `__current__`, `__default__` and `__grabbed__`) follow the spec, with separate stacks for the main and alternate screens, and the shape names are the CSS `cursor` values.

`Terminal.pointerShape()` gives the current shape, and the element made by `open` gets it as its `cursor` style, whether mouse reporting is on or not. Not done: the old xterm shape names (aliases).

### Unscrolling

The kitty unscrolling extension (`CSI n + T`) is in place: it moves the screen down by n lines and fills the freed lines at the top from the end of the scrollback, with their attributes. Lines the scrollback does not have are left blank.

On the alternate screen, which has no scrollback, it is the same as `CSI n T`. With a scroll region, it works inside the region, and the lines come from the scrollback of the main screen.

### Text sizing · OSC 66

The kitty text sizing protocol (OSC 66) is in place: `s`, `w`, `n`/`d` and `v`/`h` are read, and a character that spans several cells (`w * s` wide, `s` tall, growing right and down from the cursor) is kept in the screen model and drawn on the Canvas by its size and alignment. Overwriting or erasing any part of it removes the whole character, as the spec says.

A value out of range is brought into range, as kitty does. Text over 4096 bytes or with control characters discards the whole sequence. When the number of columns changes, such characters go back to normal-sized text.

The cells exported to TypeScript are now 7 values each (`CELL_STRIDE`), and the new one marks these cells (`RowView.sized`). Not done: adding a combining character to a character that is already placed (it is dropped).

### Rectangular attributes

The rectangular attribute change (DECCARA and DECRARA) is in place: `CSI Pt;Pl;Pb;Pr;Ps$ r` sets attributes and `CSI Pt;Pl;Pb;Pr;Ps$ t` reverses them. As in the kitty extension, DECCARA takes all of SGR (256 and RGB colors, and the underline style and color). DECRARA reverses bold, dim, italic, underline, blink, inverse, invisible and strikethrough, and does not reverse colors (`0` and no parameter mean the DEC four: bold, underline, blink and inverse).

DECSACE (`CSI Ps * x`) chooses the extent: `2` is a rectangle, and `0`, `1` or no parameter is the stream of lines (the default). In origin mode (DECOM) the position counts from the top left of the scroll region, and a bottom edge past the region is clamped to its last line. Left and right margins (DECLRMM) are not supported.

### Colors · OSC 21 and xterm

kitty color control (OSC 21) is in place: every key in the spec (`foreground`, `background`, `selection_background`, `selection_foreground`, `cursor`, `cursor_text`, `visual_bell`, `transparent_background_color1` to `7`, and 0 to 255 for the color table) can be read (`key=?`), set (`key=color`), made dynamic (`key=`) and reset to the default (the key alone), and the reply has the spec's form (`rgb:rr/gg/bb`, empty for an undefined color, `unknown=` plus unpadded base64 for an unknown key).

Colors are written as `rgb:`, `#`, `rgbi:` or an X11 color name; the opacity after `@` is not used. Forms that kitty accepts beyond the spec (spaces around the value, a comment starting with `#`, extra components, `oklch()` and `lab()`) are accepted too. A value that cannot be read is dropped. OSC 4, 10, 11 and 12 now set colors too (and OSC 104, 110, 111 and 112 reset them), on the same color table as OSC 21, so either can read what the other wrote.

The renderer draws the changed foreground, background, cursor, cursor text, selection background and the color table; `Terminal` checks for changes after each `write`. The core exposes them as `Terminal::colors`. Not drawn: `selection_foreground`, `visual_bell` and the transparent background colors (they are kept and can be read), and the selection background keeps the translucency of `theme.selectionBackground` (alpha `4d` when set by OSC 21) so the text stays visible.

### Color stack

The color stack is in place: `CSI # P` (XTPUSHCOLORS), `CSI # Q` (XTPOPCOLORS) and `CSI # R` (XTREPORTCOLORS, answered with `CSI Pi ; Pn # Q`), with 10 slots, plus OSC 30001 and OSC 30101. RIS puts the colors back to the theme and empties the stack.

### Protected characters · DECSCA

Characters written after DECSCA (`CSI 1 " q`) are not erased by DECSED (`CSI ? Ps J`) and DECSEL (`CSI ? Ps K`). `CSI 0 " q` and `CSI 2 " q` end it. ED, EL and ECH erase protected characters too. The protection is not an SGR attribute, so `CSI 0 m` does not end it (as DEC defines and xterm does; xterm.js 6.0.0 ends it). DECSC saves it, and DECSTR and RIS end it.

`Ps` of DECSED is the same as 0 to 3 of ED, and image placements and extra cursors are removed as ED does. The 22 that kitty adds to ED is not available.

### Soft reset · DECSTR

DECSTR (`CSI ! p`) resets the character attributes (with DECSCA), the cursor's shape, blinking and visibility, the character sets, the scroll region and the DECSC-saved cursor of the current screen, IRM, DECCKM, DECOM, DECAWM (wrapping on), reverse wraparound, the keypad, focus reports, bracketed paste and clipboard paste events, and synchronized output.

It keeps the contents of the screen and the scrollback, the cursor position, the alternate screen, the tab stops, mouse reporting, LNM, the colors, the kitty keyboard flags, the extra cursors and the pointer shapes. The program status records (OSC 7501) stay too. What it resets follows xterm.js 6.0.0 (clipboard paste events, which xterm.js does not have, go with bracketed paste).

## Images and animation

### Transmission and drawing

The core receives images sent with the kitty graphics protocol (APC `a=t`, `a=T` and `a=q`, chunked, direct transmission only), keeps them, places them on the cells (`a=p`, `a=T`) and deletes them (`a=d`), and lists the placements for the renderer. The renderer draws them on the Canvas: `f=24`, `f=32` and `f=100`, with or without `o=z` (PNG and zlib are decoded in the browser with `createImageBitmap` and `DecompressionStream`; an image that cannot be decoded is not drawn).

With `z` below 0 they go under the text, and with `z` below -1073741824 under the cell background colors. Unicode placeholders (`U=1` virtual placements and U+10EEEE, with the row and column diacritics) are drawn too, including the rules for omitted diacritics.

Feature queries (`a=q` with `e=`) are answered with the keys and values that are supported for that action. Keys that are only skipped, such as `N=` (usage hints), are not listed.

Relative placements (`P=`, `Q=`, `H=`, `V=`) are supported: they move with their parent and are deleted with it, and a virtual placement can be the parent. The parent is named by `P` and `Q`; with `P` alone, it is the oldest placement of that image. A chain can have up to 8 relative placements, and each screen up to 4096.

### Animation frames

Animation is in place: the core keeps the frames (`a=f`, with `x`/`y`/`s`/`v`, the base frame `c`, the edited frame `r`, `X`, `Y` and the gap `z`), the playback state (`a=a`: `s` stop/wait/run, `c` current frame, `v` loops, `r` and `z` gaps) and frame composition (`a=c`), and the renderer composes the frames in the browser and switches them on `requestAnimationFrame` after each frame's gap. The core has no clock.

Frame data counts toward the same storage quota as images. The core keeps at most 4096 images, 4096 placements on each screen and 4096 Unicode placeholder placements, dropping the oldest.

Deleting frames (`a=d` with `d=f` or `d=F`) works as in kitty: it deletes the one frame numbered `r` (the first frame without `r`), and `d=F` deletes the whole image when it has only one frame. The data of a deleted frame counts toward the quota until the image is deleted.

### Decoded pixels and memory

The decoded pixels are limited: an image with more than 4096 x 4096 pixels is not drawn, the images use at most 256 MiB in all, dropping the one used longest ago, and an animation uses at most 64 MiB for its frames and pictures (counted in the 256 MiB from the start, as much as it could use) and otherwise shows only its base image.

The operations that make an animation's frames handle at most 256 Mi pixels in all (each counts as the size of the base image), after which the animation also shows only its base image, and they are applied a few milliseconds at a time so that drawing and input are not held up.

## Desktop integration

### Notifications · OSC 99

Desktop notifications (kitty OSC 99) are read and become events (`onNotification`, with chunked `d=0` notifications joined into one, each chunk plain or Base64); the replies (clicked, closed, answers to `p=?` and `p=alive`) are written back by methods on `Terminal`.

Showing the notification on the OS is up to the application; icon images are not read.

### Clipboard · OSC 5522 and OSC 52

The kitty clipboard protocol (OSC 5522) is read and becomes events: a write is joined into one `onClipboardWrite` event (MIME types, chunked base64, aliases, main clipboard or primary selection), and a read request becomes `onClipboardRead`.

The application decides whether to allow it and answers with `replyClipboardWrite`, `replyClipboardReadTypes`, `replyClipboardReadData` or `replyClipboardReadError`; with no listener, coneko-term answers "not permitted" (`EPERM`). Connecting to the OS clipboard is up to the application. From Rust, pass an event the application does not handle to `Terminal::decline` for the same answer; taking events out never answers by itself.

xterm's OSC 52 becomes the same events: a write (`OSC 52 ; Pc ; base64`) is an `onClipboardWrite` with one `text/plain` item and gets no reply, and a read (`OSC 52 ; Pc ; ?`) is an `onClipboardRead` for `text/plain`, answered in the OSC 52 form; a refused or failed read, or one with no text, gets an empty reply.

In `Pc`, `c` (or an empty `Pc`) means the main clipboard and `p` or `s` the primary selection; the secondary selection (`q`) and the cut buffers (`0` to `7`) are not supported. Paste events (`CSI ? 5522 h`) and the `name` and `pw` keys are not handled.

### Drag and drop · OSC 72

The kitty drag and drop protocol (OSC 72) is read and becomes events: `onDnd` reports when the program accepts drops, its answers to a drag, the requests for the dropped data and the end of the drop, and when the program offers a drag (MIME types, data sent ahead, drag images), including the remote-machine forms (`text/uri-list` entries, symlinks and directory handles).

The application feeds in OS drops with `dropMove`, `dropDrop` and `dropLeave`, answers the data requests with `replyDropData` or `replyDropError`, reports a drag gesture with `dragGesture`, and reports a started drag's progress with `dragStarted`, `dragError`, `dragAccepted`, `dragAction`, `dragDropped`, `dragFinished`, `requestDragData` and `requestDragEntry`; coneko-term builds the escape codes (chunking, the support query, requests refused before the drop or out of range).

With no listener, coneko-term answers "not permitted" (`EPERM`). From Rust, pass an event the application does not handle to `Terminal::decline` for the same answer; taking events out never answers by itself. Connecting to the OS drag and drop, and reading and writing files, are up to the application. Computing and comparing the machine id (HMAC-SHA256) is also up to the application.

### File transfer · OSC 5113

The kitty file transfer protocol (OSC 5113) is read and becomes events (`onFileTransfer`): the start of a session (`send` and `receive`), file metadata and path requests, chunked data, the compression mark (`zip=zlib`), the end, and cancel.

The application decides whether to allow it and answers with `replyFileTransferOk`, `replyFileTransferStarted`, `replyFileTransferProgress`, `replyFileTransferError`, `refuseFileTransfer` or `replyFileTransferCanceled`, and sends the listing and the data of a receive session with `replyFileTransferListing` and `replyFileTransferData`; coneko-term builds the escape codes (4096-byte chunks, leaving replies out for `q`). Answers for a session that never started, that is from before a reset, or whose cancel has been answered are not sent.

With no listener, coneko-term refuses `send` and `receive` ("not permitted", `EPERM`) and answers a cancel with `CANCELED`. From Rust, pass an event the application does not handle to `Terminal::decline` for the same answer; taking events out never answers by itself. Reading and writing files, checking paths, compressing and decompressing data, making and reading rsync signatures and deltas, and checking `pw` are up to the application.

## Shell integration

### Program status · OSC 7501

The Program Status Protocol (OSC 7501, revision 0.4) is read and becomes events (`onProgramStatus`), and `Terminal.programStatus()` lists the records: the states (idle, working, done, blocked, error), `kind`, `progress`, `app` (inherited from the nearest parent), `title` and `msg`, the ids and `state=clear`, the limits (a report that breaks one is discarded whole), and the feature detection reply.

The records go away on RIS, `state=clear`, a new shell prompt (OSC 133 `A`; working, blocked and idle), the window gaining focus or a key press (done and error), and when the application calls `programStatusProcessExited` (working, blocked and idle). The records are not a GUI: what to show is up to the application.

If you register `term.registerOscHandler(133, handler)`, coneko-term still marks shell input lines, but a new prompt (OSC 133 `A`) no longer clears `working`, `blocked` or `idle` records. This applies even if the handler only logs the message.

A malformed `id` makes the whole report ignored, so that it cannot overwrite the root record. Not done: mapping OSC 9;4 to the records.

### Reflow at the prompt · OSC 133

When the number of columns changes while the cursor is on a prompt or input line (see `RowView.input`), the rows from the start of the prompt (OSC 133 `A`) down are not reflowed but kept as they are (each row is cut or padded to the new width, and the number of rows does not change, so the old contents stay visible until the shell repaints), and the cursor keeps its row counted from the start of the prompt, so that the shell redraws the prompt (shells repaint it on SIGWINCH, moving up by a row count that was decided before the reflow).

Rows above it are reflowed as before. When the prompt follows output that did not end with a newline on the same row, the row is split there and only the output is reflowed. A shell that sends no OSC 133, or sends `A` but never `C` (so the output cannot be told from the prompt), is reflowed as before; the first prompt, before the shell has sent a `C`, is also reflowed.

## Other kitty extensions

`CSI ? s` and `CSI ? r` save and restore terminal modes: with a list of modes (XTSAVE and XTRESTORE) only those, and with no list (the kitty extension) all the modes that have no side effects (so not DECOM and not the modes that switch screens). `CSI 221 m` and `CSI 222 m` reset bold and faint separately (`CSI 22 m` still resets both).

When mouse reporting is `CSI ? 1003 h` with `CSI ? 1016 h` (SGR pixels), the element made by `open` reports the mouse leaving the window as `CSI < 163 ; 0 ; 0 M` (`Terminal.handleMouse` with `type: "leave"`; it is not reported while a button is held).

`CSI 22 J` moves the text and the images of the screen into the scrollback and leaves the screen as `CSI 2 J` does; it moves only down to the last line that has something, so it adds no blank lines, and on the alternate screen it only clears.

The section "kitty specific private escape codes" is not done.
