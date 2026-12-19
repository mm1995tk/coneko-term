//! OSC の中身を機能ごとの命令にするときに、どの機能でも使う読み方。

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
