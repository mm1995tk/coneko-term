//! OSC の中身を機能ごとの命令にするときと、返答を書くときに、どの機能でも使うもの。

use terminal_control_functions::ecma48::{C0, C1};

/// OSC の中身を、Ps（最初の `;` の前）と、その後ろ（`;` が無ければ空）に分ける。
#[inline]
pub(crate) fn split(data: &[u8]) -> (&[u8], &[u8]) {
    match data.iter().position(|&b| b == b';') {
        Some(sep) => (&data[..sep], &data[sep + 1..]),
        None => (data, &[]),
    }
}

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

/// OSC の終わり。返答も、頼みと同じ終わりで出す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminator {
    /// BEL（xterm の慣習）。
    Bel,
    /// ST（`ESC \`）。
    St,
}

impl Terminator {
    /// パーサーの「BEL で終わったか」から。
    #[inline]
    pub(crate) fn from_bell(bell_terminated: bool) -> Terminator {
        if bell_terminated {
            Terminator::Bel
        } else {
            Terminator::St
        }
    }

    /// 終わりの字を `out` の後ろに書く。
    pub(crate) fn write(self, out: &mut Vec<u8>) {
        match self {
            Terminator::Bel => out.push(u8::from(C0::Bel)),
            Terminator::St => out.extend_from_slice(&[u8::from(C0::Esc), C1::St.esc_final()]),
        }
    }
}

/// OSC の始まり（`ESC ]`）を `out` の後ろに書く。
pub(crate) fn write_start(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Esc), C1::Osc.esc_final()]);
}
