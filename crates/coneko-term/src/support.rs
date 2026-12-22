//! 端末の機能が共有する下回り。公開しない。
//!
//! - [`vt`] は、バイト列の読み書き（VT の構文）: パーサー・base64・OSC と CSI の共通処理。
//! - [`work`] は、予算つきの書き込みが使う仕事量の数え方と計器、その検査の道具。
//!
//! 下回りは端末の機能と本体（[`crate::terminal`]）を使わない。使ってよいのは、このモジュールの中と外部規格の
//! 定義 `terminal-control-functions` だけ（`scripts/check-crate-deps.mjs` が検査する。テストの中は除く）。
//! このファイルは状態を持たず、子の宣言と説明だけを持つ（置き方の決まりの例外）。

pub(crate) mod vt;
pub(crate) mod work;
