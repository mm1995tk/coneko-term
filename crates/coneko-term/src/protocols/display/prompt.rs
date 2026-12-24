//! シェル連携のプロンプトの印（OSC 133）: 命令の読み取りと書き出し、その実行。
//!
//! 値の定義は `terminal-control-functions` の `finalterm` のものを使う。シェルの入力の状態（`ShellInput`）と、
//! 印を受け取って状態を進め、画面の行に付ける印（`LineMark`）を決めることは、端末の状態（[`crate::terminal::shell_input`]）
//! が持つ。印を付けるのは [`crate::screen::Screen`] の行で、字を書くときは字の書き込み（`super::text::print` の
//! `put`）が、OSC 133 では実行（`apply`）が [`mark_line`] で付ける。外へ知らせるものは無い。
//!
//! 呼ぶ側が OSC を拾うかどうかの登録と、新しいプロンプト（`A`）でプログラムの状態（OSC 7501）の古い記録を消すことは
//! 入出力の係（`crate::driver`）がする。

pub(crate) use terminal_control_functions::finalterm::PromptMark;

use crate::terminal::screen::Screen;
use crate::terminal::shell_input::{LineMark, ShellInput};
use crate::vt::osc::Terminator;
use crate::vt::sequence::write_decimal;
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
    /// 終わりの字（BEL か ST）。
    pub terminator: Terminator,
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
pub(crate) fn from_osc(data: &[u8], terminator: Terminator) -> Option<Command<'_>> {
    let end = data.iter().position(|&b| b == b';').unwrap_or(data.len());
    let number = crate::vt::osc::number(&data[..end])?;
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
        terminator,
    })
}

/// シェル連携の印（`OSC 133 ; 印 BEL`）。
pub(crate) fn write_prompt_mark(out: &mut Vec<u8>, mark: PromptMark) {
    crate::vt::osc::write_start(out);
    write_decimal(
        out,
        u64::from(u32::from(OperatingSystemCommand::SemanticPrompt)),
    );
    out.extend_from_slice(&[SEPARATOR, u8::from(mark)]);
    Terminator::Bel.write(out);
}

// ---- 実行 ----

/// 画面のカーソルのある行に印を付ける。
#[inline]
pub(crate) fn mark_line(screen: &mut Screen, mark: LineMark) {
    match mark {
        LineMark::Input => screen.mark_input(),
        LineMark::PromptStart => screen.mark_prompt_start(),
    }
}

/// OSC 133 の実行。印を見て、シェルが入力を受けている間かどうかを覚え、カーソルのある行に印を付ける。呼ぶ側が
/// 133 を拾う（`register_osc`）ときも、これは呼ぶ。`A`・`B` で始まり、`C`・`D` で終わる。外へ知らせるものは無い。
pub(crate) fn apply(shell: &mut ShellInput, screen: &mut Screen, command: Command<'_>) {
    if let Some(mark) = command.mark {
        if let Some(line) = shell.mark(mark) {
            mark_line(screen, line);
        }
    }
}

#[cfg(test)]
mod tests {
    //! 印の読み取りと書き出しの検査。シェルの入力の状態の動きは `crate::terminal::shell_input` で確かめる。
    //! 端末に OSC 133 を書いたときの動きは `tests/terminal/prompt.rs` にある。

    use super::{PromptMark, Terminator};
    use crate::vt::parser::read_osc;
    use crate::vt::sequence::bytes;

    #[test]
    fn prompt_text_is_after_first_separator() {
        let text = |data: &'static [u8]| {
            super::from_osc(data, Terminator::Bel)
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
        let cmd = super::from_osc(b"133;Ax", Terminator::Bel).unwrap();
        assert_eq!(cmd.mark, Some(super::PromptMark::PromptStart));
    }

    #[test]
    fn unknown_prompt_marks_have_no_mark() {
        for data in [&b"133;E"[..], b"133;a", b"133;", b"133"] {
            let cmd = super::from_osc(data, Terminator::Bel).unwrap();
            assert_eq!(cmd.mark, None);
            assert_eq!(cmd.data, data);
        }
    }

    /// 読んだ印・中身・終わりの字。シェル連携の命令でなければ `None`。
    type Read = Option<(Option<PromptMark>, Vec<u8>, Terminator)>;

    fn read(bytes: &[u8]) -> Vec<Read> {
        read_osc(bytes, |d, terminator| {
            super::from_osc(d, terminator).map(|c| (c.mark, c.data.to_vec(), c.terminator))
        })
    }

    fn prompt(mark: Option<PromptMark>, data: &[u8], terminator: Terminator) -> Read {
        Some((mark, data.to_vec(), terminator))
    }

    /// 同じプロンプト開始命令を BEL と ST で続けて送る。
    /// 型付き命令になっても各終端の違いを区別できる。
    #[test]
    fn prompt_terminator_is_kept() {
        assert_eq!(
            read(b"\x1b]133;A\x07\x1b]133;A\x1b\\"),
            [
                prompt(Some(PromptMark::PromptStart), b"133;A", Terminator::Bel),
                prompt(Some(PromptMark::PromptStart), b"133;A", Terminator::St),
            ]
        );
    }

    /// OSC 133 の印を認識した後も、終了コードやプロンプトの追加情報を元のバイト列のまま渡す。
    #[test]
    fn prompt_extra_params_are_kept_as_is() {
        assert_eq!(
            read(b"\x1b]133;D;0\x07\x1b]133;A;aid=1;cl=m\x07"),
            [
                prompt(
                    Some(PromptMark::CommandFinished),
                    b"133;D;0",
                    Terminator::Bel
                ),
                prompt(
                    Some(PromptMark::PromptStart),
                    b"133;A;aid=1;cl=m",
                    Terminator::Bel
                ),
            ]
        );
    }

    /// OSC 133 に似た番号や不正な番号をシェル連携の命令に誤分類しない。
    #[test]
    fn other_osc_numbers_stay_raw() {
        for data in [
            &b"0133;A"[..],
            b"00133;A",
            b"1330;A",
            b"13;A",
            b"133A",
            b"4294967296133;A",
            b";133;A",
            b"02;t",
            b"",
        ] {
            assert_eq!(super::from_osc(data, Terminator::Bel), None, "{data:?}");
        }
    }

    /// OSC 133 の終端が BEL であり、コマンドの開始・実行・終了を区別できる。
    #[test]
    fn prompt_marks() {
        for (mark, want) in [
            (PromptMark::CommandStart, b"\x1b]133;B\x07"),
            (PromptMark::CommandExecuted, b"\x1b]133;C\x07"),
            (PromptMark::CommandFinished, b"\x1b]133;D\x07"),
        ] {
            let b = bytes(|o| super::write_prompt_mark(o, mark));
            assert_eq!(b, want);
            assert_eq!(
                read(&b),
                [prompt(Some(mark), &b[2..b.len() - 1], Terminator::Bel)]
            );
        }
    }
}
