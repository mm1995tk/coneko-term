//! 機能のモジュールが共有する、構文の読み方と書き方。

use super::parser::Params;
pub(crate) use terminal_specs::spec::ecma48::write_csi;
use terminal_specs::spec::ecma48::CsiKey;

/// CSI の中間バイトを、規格の crate の [`terminal_specs::spec::ecma48::CsiKey`] が持てる形（0 個か 1 個）にする。2 つ以上なら `None`。
#[inline]
pub(crate) fn single_intermediate(intermediates: &[u8]) -> Option<Option<u8>> {
    match intermediates {
        [] => Some(None),
        &[byte] => Some(Some(byte)),
        _ => None,
    }
}

/// パラメーターが `;` 区切りの数だけの CSI のキー。中間バイトが 2 つ以上のものと、`:` で区切ったサブパラメーターの
/// あるものは `None`。
///
/// サブパラメーターの意味は、それを使う機能の仕様（SGR と kitty の拡張）だけが決めている。ほかの機能では、決まった
/// 意味の無い書き方なので読まない。
#[inline]
pub(crate) fn plain_csi_key(
    params: &Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<CsiKey> {
    if params.has_subparameters() {
        return None;
    }
    Some(CsiKey::new(
        marker,
        single_intermediate(intermediates)?,
        action,
    ))
}

/// 最初のパラメーター（サブパラメーターの先頭）。無ければ 0。
#[inline]
pub(crate) fn first_param(params: &Params) -> u32 {
    params.get(0).and_then(|p| p.first().copied()).unwrap_or(0)
}

/// `index` 番目のパラメーターの最初の値（サブパラメーターの先頭）。無ければ `None`。
#[inline]
pub(crate) fn param(params: &Params, index: usize) -> Option<u32> {
    params.get(index).and_then(|p| p.first().copied())
}

/// 数を表す最初のパラメーター（サブパラメーターの先頭）。無いか 0 なら 1。
#[inline]
pub(crate) fn count(params: &Params) -> u32 {
    match first_param(params) {
        0 => 1,
        n => n,
    }
}

/// 単体テスト用。`f` が書き出したバイト列。
#[cfg(test)]
pub(crate) fn bytes(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = Vec::new();
    f(&mut out);
    out
}
