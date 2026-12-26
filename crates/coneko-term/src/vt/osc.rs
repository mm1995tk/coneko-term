//! OSC の中身を機能ごとの命令にするときと、返答を書くときに、どの機能でも使うもの。

/// OSC の終わり。パーサー（[`super::parser`]）が読んだ終わりの字を、そのまま各機能の読み取りへ渡す。
/// 返答も、頼みと同じ終わりで出す。
pub use terminal_specs::spec::xterm::OscTerminator as Terminator;

pub(crate) use terminal_specs::spec::xterm::split_osc as split;

use crate::support::decimal;

/// OSC の Ps を数にする。xterm の仕様は、Ps を 1 つ以上の数字と決めている（先頭の `0` もよい）。数字でないものと、
/// `u32` に収まらない数は `None`。
pub(crate) fn number(ps: &[u8]) -> Option<u32> {
    decimal::unsigned(std::str::from_utf8(ps).ok()?)
}
