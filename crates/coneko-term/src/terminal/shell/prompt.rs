//! シェル連携のプロンプトの印（OSC 133）: 命令の読み取りと書き出し、その実行。
//!
//! 値の定義は `terminal-control-functions` の `finalterm` のものを使う。シェルの入力の状態の進め方は
//! [`super::shell_input`] にある（画面には触らない）。ここは、印を読むことと書き出すこと、印を記録して行に
//! 付けること、新しいプロンプトで古いプログラムの状態の記録を消すことをする。呼ぶ側が OSC を拾うかどうかの
//! 登録は端末本体が持つ。

pub(in crate::terminal) use terminal_control_functions::finalterm::PromptMark;

use super::program_status::{self, Records};
use super::shell_input::ShellInput;
use crate::screen::Screen;
use crate::support::vt::sequence::write_decimal;
use crate::terminal::outbox::Outbox;
use crate::terminal::text::text_writer;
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
pub(in crate::terminal) fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let end = data.iter().position(|&b| b == b';').unwrap_or(data.len());
    let number = crate::support::vt::osc::number(&data[..end])?;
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
pub(in crate::terminal) fn write_prompt_mark(out: &mut Vec<u8>, mark: PromptMark) {
    crate::support::vt::osc::write_start(out);
    write_decimal(
        out,
        u64::from(u32::from(OperatingSystemCommand::SemanticPrompt)),
    );
    out.extend_from_slice(&[SEPARATOR, u8::from(mark)]);
    crate::support::vt::osc::Terminator::Bel.write(out);
}

// ---- 実行 ----

/// 印を見て、シェルが入力を受けている間かどうかを覚え、カーソルのある行に印を付ける。呼ぶ側が 133 を拾う
/// （`register_osc`）ときも、これは呼ぶ。`A`・`B` で始まり、`C`・`D` で終わる。
pub(in crate::terminal) fn mark(shell: &mut ShellInput, screen: &mut Screen, command: Command<'_>) {
    if let Some(mark) = command.mark {
        if let Some(line) = shell.mark(mark) {
            text_writer::apply_line_mark(screen, line);
        }
    }
}

/// 呼ぶ側が 133 を拾わないときの処理。新しいシェルのプロンプト（`A`）なら、動いている・待っている状態の
/// 記録は、もう古いので消す。
pub(in crate::terminal) fn prompt(
    records: &mut Records,
    outbox: &mut Outbox,
    command: Command<'_>,
) {
    if command.mark == Some(PromptMark::PromptStart) {
        program_status::drop_running(records, outbox);
    }
}

#[cfg(test)]
mod tests {
    //! 印の読み取りと書き出しの検査と、リセットでプロンプトの印（行の `prompt`）を忘れるかの検査。行の印は
    //! 公開しないため、ここで確かめる。OSC 133 のほかの動きは `tests/terminal/prompt.rs` にある。

    use super::PromptMark;
    use crate::terminal::decode::testing::{bytes, check_one, decode_all_splits, Ev};
    use crate::terminal::decode::Command;
    use crate::terminal::*;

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

    fn prompt(mark: Option<PromptMark>, data: &[u8], bell: bool) -> Ev {
        Ev::Prompt {
            mark,
            data: data.to_vec(),
            bell,
        }
    }

    /// 同じプロンプト開始命令を BEL と ST で続けて送る。
    /// 型付き命令になっても各終端の違いを区別できる。
    #[test]
    fn prompt_terminator_is_kept() {
        assert_eq!(
            decode_all_splits(b"\x1b]133;A\x07\x1b]133;A\x1b\\"),
            vec![
                prompt(Some(PromptMark::PromptStart), b"133;A", true),
                prompt(Some(PromptMark::PromptStart), b"133;A", false),
            ]
        );
    }

    /// OSC 133 の印を認識した後も、終了コードやプロンプトの追加情報を元のバイト列のまま渡す。
    #[test]
    fn prompt_extra_params_are_kept_as_is() {
        let evs = decode_all_splits(b"\x1b]133;D;0\x07\x1b]133;A;aid=1;cl=m\x07");
        assert_eq!(
            evs,
            vec![
                prompt(Some(PromptMark::CommandFinished), b"133;D;0", true),
                prompt(Some(PromptMark::PromptStart), b"133;A;aid=1;cl=m", true),
            ]
        );
    }

    /// OSC 133 に似た番号や不正な番号をシェル連携の命令に誤分類せず、元のデータを返す。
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
            let mut input = b"\x1b]".to_vec();
            input.extend_from_slice(data);
            input.push(0x07);
            assert_eq!(
                decode_all_splits(&input),
                vec![Ev::Osc(data.to_vec(), true)],
                "{data:?}"
            );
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
            check_one(&b, |cmd| {
                let Command::Prompt(p) = cmd else {
                    panic!("想定外の命令: {cmd:?}")
                };
                assert_eq!(p.mark, Some(mark));
            });
        }
    }

    fn term(rows: usize, cols: usize) -> Terminal {
        Terminal::new(rows, cols)
    }

    fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
    }

    // ---- リセットのあと ----

    /// OSC 133 の `C` を受け取らせ、入力中にしてから、`reset` で初期状態へ戻す。
    fn shell_state_after(reset: impl Fn(&mut Terminal)) -> Terminal {
        let mut t = term(5, 10);
        w(
            &mut t,
            "\x1b]133;A\x07$ \x1b]133;C\x07\r\n\x1b]133;D\x07\x1b]133;A\x07\x1b]133;B\x07",
        );
        reset(&mut t);
        t
    }

    fn ris(t: &mut Terminal) {
        w(t, "\x1bc");
    }

    #[test]
    fn reset_forgets_that_the_shell_marks_output() {
        for reset in [ris, Terminal::reset] {
            let mut t = shell_state_after(reset);
            w(&mut t, "\x1b]133;A\x07$ ");
            assert!(!t.screen().row(0).prompt);
            let s = String::from_utf8(t.serialize(0)).unwrap();
            assert!(!s.contains("133;C"), "{s:?}");
        }
    }
}
