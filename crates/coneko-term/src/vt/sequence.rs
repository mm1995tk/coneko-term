//! 機能のモジュールが共有する、構文の読み方と書き方。

use super::parser::Params;
pub(crate) use terminal_specs::spec::ecma48::write_csi;
use terminal_specs::spec::ecma48::{numeric_parameter, CsiKey};

/// CSI の中間バイトを、規格の crate の [`terminal_specs::spec::ecma48::CsiKey`] が持てる形（0 個か 1 個）にする。2 つ以上なら `None`。
#[inline]
pub(crate) fn single_intermediate(intermediates: &[u8]) -> Option<Option<u8>> {
    match intermediates {
        [] => Some(None),
        &[byte] => Some(Some(byte)),
        _ => None,
    }
}

/// CSI のキー。中間バイトが 2 つ以上なら `None`。
#[inline]
pub(crate) fn csi_key(intermediates: &[u8], marker: Option<u8>, action: u8) -> Option<CsiKey> {
    Some(CsiKey::new(
        marker,
        single_intermediate(intermediates)?,
        action,
    ))
}

/// 最初の値。無ければ 0。
#[inline]
pub(crate) fn first_param(params: &Params) -> u32 {
    param(params, 0).unwrap_or(0)
}

/// `index` 番目の値。無ければ `None`。
///
/// 数だけを取る命令では、kitty と同じく、`:` で区切った値も `;` で区切った値と同じに数える。
#[inline]
pub(crate) fn param(params: &Params, index: usize) -> Option<u32> {
    params.values().get(index).copied()
}

/// 数を表す最初のパラメーター。無いか 0 なら 1。
#[inline]
pub(crate) fn count(params: &Params) -> u32 {
    numeric_parameter(param(params, 0))
}

/// 単体テスト用。`f` が書き出したバイト列。
#[cfg(test)]
pub(crate) fn bytes(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = Vec::new();
    f(&mut out);
    out
}
