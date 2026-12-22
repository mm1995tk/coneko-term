//! 端末の線の上の形（VT の構文）。公開しない。
//!
//! [`parser`] は文字と制御シーケンスを切り分ける。[`osc`] と [`sequence`] は OSC と CSI の共通処理を持つ。
//! 個別の命令の解釈は各プロトコルのモジュールで行う。
//!
//! VT の構文は画面（[`crate::screen`]）と端末の機能を知らない。使ってよいのは、このモジュールの中と道具
//! （[`crate::support`]）、外部規格の定義 `terminal-control-functions` だけ（`scripts/check-crate-deps.mjs` が検査する。
//! テストの中も見る）。このファイルは状態を持たず、子の宣言と説明だけを持つ（置き方の決まりの例外）。

pub(crate) mod osc;
pub(crate) mod parser;
pub(crate) mod sequence;
