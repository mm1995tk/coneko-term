//! 色の値の書き方を読む関数（[`parse_spec`]）の、前の置き場所。
//!
//! 色の命令の型・読み取り・書き出しは端末本体の色のファイル（`src/terminal/color.rs` とその下）へ移した
//! （Issue #318）。結合テスト（`tests/terminal/color.rs`）がこの道で [`parse_spec`] を使うので、
//! `src/codec/` を消す最後の PR まで、ここで公開し続ける。

pub use crate::terminal::color::parse_spec;
