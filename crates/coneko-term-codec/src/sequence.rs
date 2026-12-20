//! 機能のモジュールが共有する、構文の読み方と返答の書き方。

use crate::parser::Params;
use terminal_control_functions::ecma48::sequence_byte::{DIGIT_FIRST, SEPARATOR, SUB_SEPARATOR};
use terminal_control_functions::ecma48::{CsiKey, C0, C1};

/// CSI の中間バイトを、規格の crate の [`CsiKey`] が持てる形（0 個か 1 個）にする。2 つ以上なら `None`。
#[inline]
pub(crate) fn single_intermediate(intermediates: &[u8]) -> Option<Option<u8>> {
    match intermediates {
        [] => Some(None),
        &[byte] => Some(Some(byte)),
        _ => None,
    }
}

/// 最初のパラメーター（サブパラメーターの先頭）。無ければ 0。
#[inline]
pub(crate) fn first_param(params: &Params) -> u32 {
    params.get(0).and_then(|p| p.first().copied()).unwrap_or(0)
}

/// 返答の CSI を書く。`params` を `;` で区切って並べる。
pub(crate) fn write_csi(out: &mut Vec<u8>, key: CsiKey, params: impl IntoIterator<Item = u64>) {
    out.extend_from_slice(&[C0::Esc.byte(), C1::Csi.esc_final()]);
    if let Some(marker) = key.private_marker {
        out.push(marker);
    }
    for (i, p) in params.into_iter().enumerate() {
        if i > 0 {
            out.push(SEPARATOR);
        }
        write_decimal(out, p);
    }
    if let Some(intermediate) = key.intermediate {
        out.push(intermediate);
    }
    out.push(key.final_byte);
}

/// 10 進で書く。
pub(crate) fn write_decimal(out: &mut Vec<u8>, mut n: u64) {
    let mut digits = [0u8; 20];
    let mut i = digits.len();
    loop {
        i -= 1;
        digits[i] = DIGIT_FIRST + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[i..]);
}

/// `index` 番目のパラメーターの最初の値（サブパラメーターの先頭）。無ければ `None`。
#[inline]
pub(crate) fn param(params: &Params, index: usize) -> Option<u32> {
    params.get(index).and_then(|p| p.first().copied())
}

/// 返答の CSI を書く。`groups` を `;` で区切り、各グループの中の値を `:` で区切って並べる。
pub(crate) fn write_csi_groups<G: AsRef<[u64]>>(
    out: &mut Vec<u8>,
    key: CsiKey,
    groups: impl IntoIterator<Item = G>,
) {
    out.extend_from_slice(&[C0::Esc.byte(), C1::Csi.esc_final()]);
    if let Some(marker) = key.private_marker {
        out.push(marker);
    }
    for (i, group) in groups.into_iter().enumerate() {
        if i > 0 {
            out.push(SEPARATOR);
        }
        for (j, &v) in group.as_ref().iter().enumerate() {
            if j > 0 {
                out.push(SUB_SEPARATOR);
            }
            write_decimal(out, v);
        }
    }
    if let Some(intermediate) = key.intermediate {
        out.push(intermediate);
    }
    out.push(key.final_byte);
}

/// 数を表す最初のパラメーター（サブパラメーターの先頭）。無いか 0 なら 1。
#[inline]
pub(crate) fn count(params: &Params) -> u32 {
    match first_param(params) {
        0 => 1,
        n => n,
    }
}

/// 回数を取る CSI 命令の共通のテスト入力。元の欄を保持したまま先頭の値を回数に読み替える。
#[cfg(test)]
pub(crate) fn count_cases() -> impl Iterator<Item = (Params, u32)> {
    const CASES: &[(&[&[u32]], u32)] = &[
        (&[], 1),
        (&[&[0]], 1),
        (&[&[0], &[0]], 1),
        (&[&[3]], 3),
        (&[&[u32::MAX]], u32::MAX),
        (&[&[2], &[9]], 2),
        (&[&[0], &[9]], 1),
        (&[&[5, 7]], 5),
        (&[&[0], &[5]], 1),
    ];
    CASES
        .iter()
        .map(|&(groups, expected)| (Params::from_groups(groups), expected))
}
