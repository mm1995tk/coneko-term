//! 文字集合、字の属性、字の大きさの指定。
//!
//! - [`charset`] は、文字集合の指定と使用枠の選択の命令。
//! - [`rendition`] は、SGR と、SGR のパラメーターの並びを属性に読む道具。
//! - [`text_sizing`] は、kitty の字の大きさの命令（OSC 66）。

pub mod charset;
pub mod rendition;
pub mod text_sizing;
