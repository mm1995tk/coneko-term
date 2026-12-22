//! クリップボード、ドラッグとドロップ、ファイル転送。
//!
//! - [`clipboard`] は、クリップボードの命令（OSC 52・5522）と、その返答の書き出し。
//! - [`dnd`] は、kitty のドラッグとドロップの命令（OSC 72）と、PTY へ出すパケットの書き出し。
//! - [`file_transfer`] は、kitty のファイルの転送の命令（OSC 5113）と、返事の書き出し。

pub mod clipboard;
pub mod dnd;
pub mod file_transfer;
