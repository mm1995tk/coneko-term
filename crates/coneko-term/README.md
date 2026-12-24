# coneko-term

Use this Rust crate to turn terminal output into a screen you can inspect or
render. It tracks cells, cursor position, scrollback and terminal modes. Your
application supplies the bytes, typically from a pseudoterminal (PTY), and
chooses how to draw the result.

## Update a progress indicator

Add the crate to a Rust application with `cargo add coneko-term`. This example
uses literal bytes, so you can run it without a PTY.

```rust
use coneko_term::Terminal;

fn main() {
    let mut terminal = Terminal::new(2, 10); // rows, columns
    terminal.write(b"100%");
    terminal.write(b"\r9%\x1b[K");

    let cells = terminal.screen().row(0).cells();
    assert_eq!(cells[0].text(), "9");
    assert_eq!(cells[1].text(), "%");
    assert!(cells[2].is_empty());
    assert!(cells[3].is_empty());
}
```

The carriage return (`\r`) moves the cursor back to column zero. Writing
`9%` replaces the first two cells. The erase-in-line sequence (`\x1b[K`)
clears the leftover `0%` from the cursor to the end of the line.

## Find URLs on the screen

`coneko_term::screen::urls` finds `http://` and `https://` URLs in the screen, the
same way the browser package does. Rows are counted from the oldest
scrollback row, a URL wrapped over several rows has one segment per row, and
rows the shell marked as input with OSC 133 are left out. Opening a URL is up
to your application.

```rust
use coneko_term::screen::urls;
use coneko_term::Terminal;

fn main() {
    let mut terminal = Terminal::new(3, 40);
    terminal.write(b"see https://example.com/docs.");

    let found = urls::url_at(terminal.screen(), 0, 8).unwrap();
    assert_eq!(found.url, "https://example.com/docs");
    assert_eq!((found.segments[0].start_col, found.segments[0].end_col), (4, 28));
}
```

Use `urls::urls_in_rows` to list the URLs in a range of rows, such as the
rows on screen.

## Send input to the PTY

Pass keys, pastes and wheel motion to the terminal, and it chooses the bytes
from its current modes. Take them with `take_output` and write them to the
PTY. Nothing needs to be initialized first.

```rust
use coneko_term::keyboard::{Key, KeyEvent};
use coneko_term::Terminal;

fn main() {
    let mut terminal = Terminal::new(24, 80);
    terminal.write(b"\x1b[?1h"); // the program turned application cursor keys on
    terminal.report_key(&KeyEvent::press(Key::Up));
    terminal.paste("ls\n");
    assert_eq!(terminal.take_output(), b"\x1bOAls\r"); // bytes for the PTY
}
```

`examples/pty_input.rs` in the source tree goes on to the wheel and to
answering requests from the program
(`cargo run -p coneko-term --example pty_input`). If you are upgrading from
an earlier version, see the
[migration guide](https://github.com/mm1995tk/coneko-term/blob/main/docs/migration.md).

## Where it fits

`coneko-term` decodes the byte stream into commands and applies them to the
screen. The core also uses
`unicode-width` to determine how many cells text occupies. It has no browser
dependency. For a browser renderer, see the
[TypeScript package](https://github.com/mm1995tk/coneko-term).

[Published Rust API](https://docs.rs/coneko-term/latest/coneko_term/) ·
[Current source](https://github.com/mm1995tk/coneko-term/tree/main/crates/coneko-term/src)
