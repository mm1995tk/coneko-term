# terminal-control-functions

Look up identifiers and values defined by terminal specifications, including
ECMA-48, DEC, xterm and kitty. This `no_std` crate has no dependencies.
Definitions are grouped by the source that specifies them.

## Identify an erase-in-line command

Run `cargo add terminal-control-functions` in a Rust application. Once a parser
has recognized a control sequence introducer (CSI), the private marker,
intermediate byte and final byte identify the command.

```rust
use terminal_control_functions::ecma48::{ControlSequence, CsiKey};

fn main() {
    // ESC [ K has no private marker or intermediate byte.
    let key = CsiKey::new(None, None, b'K');
    assert_eq!(ControlSequence::from_key(key), Some(ControlSequence::El));
    assert_eq!(ControlSequence::El.key(), key);
}
```

Both `ESC [ K` and `ESC [ 2 K` have this key. The parameter `2` changes the
range to erase. In the [coneko-term workspace](https://github.com/mm1995tk/coneko-term),
`coneko-term-codec` parses the bytes and interprets that parameter.
`coneko-term` clears the affected cells.

[Published Rust API](https://docs.rs/terminal-control-functions/latest/terminal_control_functions/) ·
[Current definitions](https://github.com/mm1995tk/coneko-term/blob/main/crates/terminal-control-functions/src/lib.rs)
