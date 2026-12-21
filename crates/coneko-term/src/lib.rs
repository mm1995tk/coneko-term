//! coneko-term の本体。ブラウザーに依存しない。
#![warn(missing_docs)]

pub mod screen;

pub mod parser;

pub mod mouse;

pub mod keyboard;

pub mod selection;

pub mod urls;

pub mod graphics;

pub mod terminal;

mod work;

pub use terminal::{Event, Terminal};

/// このライブラリの版を返す。
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_cargo_version() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }
}
