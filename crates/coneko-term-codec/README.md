# coneko-term-codec

Use the codec to inspect terminal output as typed commands or to encode
replies, input reports and commands for screen restoration. It depends only on
`terminal-control-functions`. The [terminal core](https://github.com/mm1995tk/coneko-term/tree/main/crates/coneko-term)
executes the commands and owns the screen.

## Recognize a command split across two reads

The example uses the API in this source tree. The crates.io release 0.2.5
does not expose `Decoder`. To try the current API in a Rust application, run:

```sh
cargo add coneko-term-codec --git https://github.com/mm1995tk/coneko-term --branch main
```

Keep one decoder per stream. Here the first read ends halfway through
`ESC [ K`, the command that erases from the cursor to the end of a line.

```rust
use coneko_term_codec::command::screen::erase::{Function, InLine};
use coneko_term_codec::command::{Command, Decoder, Handler};

#[derive(Default)]
struct Erasures(Vec<Function>);

impl Handler for Erasures {
    fn command(&mut self, command: Command<'_>) {
        if let Command::Erase(erase) = command {
            self.0.push(erase.function);
        }
    }
}

fn main() {
    let mut decoder = Decoder::new();
    let mut erasures = Erasures::default();
    decoder.advance(&mut erasures, b"9%\x1b[");
    assert!(erasures.0.is_empty());
    decoder.advance(&mut erasures, b"K");
    assert_eq!(erasures.0, [Function::InLine(InLine::ToEnd)]);
}
```

The handler receives printable characters too. It keeps only the erase
operations, so the example needs no screen or cursor state.

See [command](https://github.com/mm1995tk/coneko-term/blob/main/crates/coneko-term-codec/src/command.rs)
for dispatch and [support](https://github.com/mm1995tk/coneko-term/blob/main/crates/coneko-term-codec/src/support.rs)
for the parser and shared encoding utilities. To browse the API for a checkout,
run `cargo doc -p coneko-term-codec --no-deps --open` from the repository root.
