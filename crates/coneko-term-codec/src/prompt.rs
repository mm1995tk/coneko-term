//! シェル連携のプロンプトの印（OSC 133）。
//!
//! 値の定義は `terminal-control-functions` の `finalterm` のものを使う。シェルの入力状態、行への印、
//! 呼ぶ側が OSC を拾うかどうかの登録は端末本体が持つ。

pub use terminal_control_functions::finalterm::PromptMark;

use terminal_control_functions::finalterm::OperatingSystemCommand;

/// OSC 133 の命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 中身の `133;` の直後の 1 字の印。定義に無い字、または字が無いときは `None`。
    ///
    /// 印の後ろに `;` が無くても（`133;Ax`）、最初の字だけで決める。
    pub mark: Option<PromptMark>,
    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`133;A;aid=1` など）。
    pub data: &'a [u8],
    /// BEL で終わったとき真。
    pub bell_terminated: bool,
}

impl<'a> Command<'a> {
    /// OSC の番号（Ps）。133。
    pub const NUMBER: u32 = OperatingSystemCommand::SemanticPrompt.number();

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。印と追加のパラメーター（`D;0`・`A;aid=1` など）を含む。
    pub fn text(self) -> &'a [u8] {
        match self.data.iter().position(|&b| b == b';') {
            Some(sep) => &self.data[sep + 1..],
            None => &[],
        }
    }
}

/// OSC の中身を OSC 133 の命令にする。Ps（最初の `;` の前）がちょうど 133 でなければ `None`。
///
/// Ps は 10 進の数として読む。空・数字以外を含む・`u32` に収まらない・先頭が `0` で 2 桁以上のものは `None`
/// （`0133` は 133 として扱わない）。
#[inline]
pub fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let end = data.iter().position(|&b| b == b';').unwrap_or(data.len());
    let number = osc_number(&data[..end])?;
    match OperatingSystemCommand::from_number(number) {
        Some(OperatingSystemCommand::SemanticPrompt) => {}
        _ => return None,
    }
    let mark = data.get(end + 1).and_then(|&b| PromptMark::from_byte(b));
    Some(Command {
        mark,
        data,
        bell_terminated,
    })
}

/// OSC の Ps を数にする。先頭が `0` で 2 桁以上のものは、別の書き方として `None` にする。
fn osc_number(ps: &[u8]) -> Option<u32> {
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
