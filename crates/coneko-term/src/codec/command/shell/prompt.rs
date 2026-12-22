//! シェル連携のプロンプトの印（OSC 133）。
//!
//! 値の定義は `terminal-control-functions` の `finalterm` のものを使う。シェルの入力状態、行への印、
//! 呼ぶ側が OSC を拾うかどうかの登録は端末本体が持つ。

pub use terminal_control_functions::finalterm::PromptMark;

use crate::codec::support::sequence::write_decimal;
use terminal_control_functions::ecma48::sequence_byte::SEPARATOR;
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
    pub const NUMBER: u32 = OperatingSystemCommand::SemanticPrompt as u32;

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
    let number = crate::codec::support::osc::number(&data[..end])?;
    match OperatingSystemCommand::try_from(number) {
        Ok(OperatingSystemCommand::SemanticPrompt) => {}
        _ => return None,
    }
    let mark = data
        .get(end + 1)
        .and_then(|&b| PromptMark::try_from(b).ok());
    Some(Command {
        mark,
        data,
        bell_terminated,
    })
}

/// シェル連携の印（`OSC 133 ; 印 BEL`）。
pub fn write_prompt_mark(out: &mut Vec<u8>, mark: PromptMark) {
    crate::codec::support::osc::write_start(out);
    write_decimal(
        out,
        u64::from(u32::from(OperatingSystemCommand::SemanticPrompt)),
    );
    out.extend_from_slice(&[SEPARATOR, u8::from(mark)]);
    crate::codec::support::osc::Terminator::Bel.write(out);
}

#[cfg(test)]
mod tests {
    #[test]
    fn prompt_text_is_after_first_separator() {
        let text = |data: &'static [u8]| {
            super::from_osc(data, true)
                .expect("OSC 133")
                .text()
                .to_vec()
        };
        assert_eq!(text(b"133;A;x=1"), b"A;x=1");
        assert_eq!(text(b"133;D;0"), b"D;0");
        assert_eq!(text(b"133;"), b"");
        assert_eq!(text(b"133"), b"");
    }

    #[test]
    fn mark_uses_only_the_first_byte_after_the_separator() {
        let cmd = super::from_osc(b"133;Ax", true).unwrap();
        assert_eq!(cmd.mark, Some(super::PromptMark::PromptStart));
    }

    #[test]
    fn unknown_prompt_marks_have_no_mark() {
        for data in [&b"133;E"[..], b"133;a", b"133;", b"133"] {
            let cmd = super::from_osc(data, true).unwrap();
            assert_eq!(cmd.mark, None);
            assert_eq!(cmd.data, data);
        }
    }
}
