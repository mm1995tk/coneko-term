//! OSC の中身を機能ごとの命令にするときと、返答を書くときに、どの機能でも使うもの。

use terminal_specs::spec::ecma48::{C0, C1};

/// OSC の終わり。パーサー（[`super::parser`]）が読んだ終わりの字を、そのまま各機能の読み取りへ渡す。
/// 返答も、頼みと同じ終わりで出す。
pub use terminal_specs::spec::xterm::OscTerminator as Terminator;

pub(crate) use terminal_specs::spec::xterm::split_osc as split;

/// OSC の Ps を数にする。先頭が `0` で 2 桁以上のものは、別の書き方として `None` にする
/// （`0133` は 133 として扱わない）。空・数字以外を含む・`u32` に収まらないものも `None`。
pub(crate) fn number(ps: &[u8]) -> Option<u32> {
    if ps.is_empty() || (ps.len() > 1 && ps[0] == b'0') {
        return None;
    }
    let mut n: u32 = 0;
    for &b in ps {
        if !b.is_ascii_digit() {
            return None;
        }
        n = n.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
    }
    Some(n)
}

/// OSC の始まり（`ESC ]`）を `out` の後ろに書く。
pub(crate) fn write_start(out: &mut impl Extend<u8>) {
    out.extend([u8::from(C0::Esc), C1::Osc.esc_final()].iter().copied());
}
