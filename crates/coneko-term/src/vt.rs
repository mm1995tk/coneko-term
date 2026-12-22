//! 複数の端末機能で共有する、バイト列の読み書き（VT の構文）。
//!
//! [`parser`] は文字と制御シーケンスを切り分ける。`base64` はペイロードを符号化・復号する（crate の中だけで使う）。
//! OSC や CSI の共通処理もここに置く。個別の命令の解釈は各機能のモジュールで行う。
//!
//! 端末の機能のモジュールを使わない。使ってよいのは、このモジュールの中と外部規格の定義
//! `terminal-control-functions` だけ（`scripts/check-crate-deps.mjs` が検査する）。

pub(crate) mod base64;
pub(crate) mod osc;
pub mod parser;
pub(crate) mod sequence;
