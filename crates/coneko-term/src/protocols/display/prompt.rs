//! シェル連携のプロンプトの印（OSC 133）: 命令の読み取りと書き出し、シェルの入力の状態とその実行。
//!
//! 値の定義は `terminal-control-functions` の `finalterm` のものを使う。ここは、シェルの入力の状態（`ShellInput`）を
//! 持つ。OSC 133 の印を受け取って状態を進め、画面の行に付ける印（`LineMark`）を決める。印を付けるのは
//! [`crate::screen::Screen`] の行で、字を書くとき（端末の字の書き込み）と OSC 133 の実行（`apply`）が
//! `LineMark::apply` で付ける。外へ知らせるものは無い。
//!
//! 呼ぶ側が OSC を拾うかどうかの登録と、新しいプロンプト（`A`）でプログラムの状態（OSC 7501）の古い記録を消すことは
//! 入出力の係（`crate::driver`）がする。

pub(crate) use terminal_control_functions::finalterm::PromptMark;

use crate::terminal::screen::Screen;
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

// ---- シェルの入力の状態 ----

/// 画面の行に付ける印。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineMark {
    /// シェルが入力を受けている行（`Screen::mark_input`）。
    Input,
    /// プロンプトの始まりの行（`Screen::mark_prompt_start`）。幅が変わったときの組み直しに使う。
    PromptStart,
}

impl LineMark {
    /// 画面のカーソルのある行に印を付ける。
    pub(crate) fn apply(self, screen: &mut Screen) {
        match self {
            LineMark::Input => screen.mark_input(),
            LineMark::PromptStart => screen.mark_prompt_start(),
        }
    }
}

/// シェルの入力の状態。既定値は、入力を受けておらず、`C` もまだ受け取っていない。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShellInput {
    /// シェルが入力を受けている間（OSC 133 の `A`・`B` から `C`・`D` まで）。この間に書いた行に印をつける。
    input: bool,
    /// シェルが OSC 133 の `C` を一度でも出したか。出していないシェル（`A` だけ、`A` と `D` だけ）では、入力の行と
    /// 出力の行を区別できないので、プロンプトの始まりの印をつけない（幅が変わっても、今まで通り組み直す）。
    marks_output: bool,
}

impl ShellInput {
    /// OSC 133 の印を受け取って状態を進め、カーソルのある行に付ける印を返す。`A`・`B` で入力が
    /// 始まり、`C`・`D` で終わる。
    fn mark(&mut self, mark: PromptMark) -> Option<LineMark> {
        match mark {
            PromptMark::PromptStart => {
                self.input = true;
                if self.marks_output {
                    return Some(LineMark::PromptStart);
                }
            }
            PromptMark::CommandStart => self.input = true,
            PromptMark::CommandExecuted => {
                self.input = false;
                self.marks_output = true;
            }
            PromptMark::CommandFinished => self.input = false,
        }
        None
    }

    /// 字を 1 つ書いたとき、その行に付ける印。
    pub(crate) fn line_mark_for_text(&self) -> Option<LineMark> {
        self.input.then_some(LineMark::Input)
    }

    /// シェルが入力を受けている間か（画面の書き出しが使う）。
    pub(crate) fn is_taking_input(&self) -> bool {
        self.input
    }

    /// シェルが `C` を一度でも出したか（画面の書き出しが使う）。
    pub(crate) fn marks_output(&self) -> bool {
        self.marks_output
    }

    /// 既定値に戻す（RIS）。
    pub(crate) fn reset(&mut self) {
        *self = ShellInput::default();
    }
}

// ---- 実行 ----

/// OSC 133 の実行。印を見て、シェルが入力を受けている間かどうかを覚え、カーソルのある行に印を付ける。呼ぶ側が
/// 133 を拾う（`register_osc`）ときも、これは呼ぶ。`A`・`B` で始まり、`C`・`D` で終わる。外へ知らせるものは無い。
pub(crate) fn apply(shell: &mut ShellInput, screen: &mut Screen, command: Command<'_>) {
    if let Some(mark) = command.mark {
        if let Some(line) = shell.mark(mark) {
            line.apply(screen);
        }
    }
}

#[cfg(test)]
mod tests {
    //! 印の読み取りと書き出しと、シェルの入力の状態（`ShellInput`）の動きの検査。端末や画面を作らずに確かめる。
    //! 端末に OSC 133 を書いたときの動きは `tests/terminal/prompt.rs` にある。

    use super::{LineMark, PromptMark, ShellInput, Terminator};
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

    #[test]
    fn default_is_not_taking_input() {
        let s = ShellInput::default();
        assert!(!s.is_taking_input());
        assert!(!s.marks_output());
        assert_eq!(s.line_mark_for_text(), None);
    }

    #[test]
    fn prompt_start_and_command_start_begin_input() {
        for mark in [PromptMark::PromptStart, PromptMark::CommandStart] {
            let mut s = ShellInput::default();
            s.mark(mark);
            assert!(s.is_taking_input(), "{mark:?}");
            assert_eq!(s.line_mark_for_text(), Some(LineMark::Input));
        }
    }

    #[test]
    fn command_executed_ends_input_and_is_remembered() {
        let mut s = ShellInput::default();
        s.mark(PromptMark::PromptStart);
        assert_eq!(s.mark(PromptMark::CommandExecuted), None);
        assert!(!s.is_taking_input());
        assert!(s.marks_output());
        assert_eq!(s.line_mark_for_text(), None);
    }

    #[test]
    fn command_finished_ends_input_without_marking_output() {
        let mut s = ShellInput::default();
        s.mark(PromptMark::PromptStart);
        assert_eq!(s.mark(PromptMark::CommandFinished), None);
        assert!(!s.is_taking_input());
        assert!(!s.marks_output());
    }

    #[test]
    fn prompt_start_marks_the_line_only_after_command_executed() {
        let mut s = ShellInput::default();
        // `C` を受け取る前の `A` は、行に印を付けない
        assert_eq!(s.mark(PromptMark::PromptStart), None);
        s.mark(PromptMark::CommandExecuted);
        s.mark(PromptMark::CommandFinished);
        assert_eq!(s.mark(PromptMark::PromptStart), Some(LineMark::PromptStart));
        // `B` は、`C` の後でも行に印を付けない
        assert_eq!(s.mark(PromptMark::CommandStart), None);
    }

    #[test]
    fn reset_returns_to_default() {
        let mut s = ShellInput::default();
        s.mark(PromptMark::CommandExecuted);
        s.mark(PromptMark::PromptStart);
        s.reset();
        assert_eq!(s, ShellInput::default());
    }
}
