//! FinalTerm が決めたシェル連携の識別子と値（OSC 133 のプロンプトの印）。
//!
//! FinalTerm はもう開発されておらず、その制御機能は iTerm2 の文書「Proprietary Escape Codes」の
//! 「FinalTerm」の節（FTCS_PROMPT など）に書かれている。値と意味はその節で確かめた。kitty なども同じ値を使う。
//!
//! シェルの状態（入力中かどうか）や行への印は持たない。

use crate::spec::xterm::{write_osc, OscTerminator};

number_enum! {
    /// OSC（`ESC ] Ps ; Pt ST`）の Ps のうち、FinalTerm が決めたもの。
    pub enum OperatingSystemCommand {
        /// 133。プロンプトとコマンドの区切りの印（`133;印[;パラメーター]`）。印は [`PromptMark`]。
        SemanticPrompt = 133,
    }
}

byte_enum! {
    /// OSC 133 の最初の字（印）。
    ///
    /// 印の後の追加のパラメーター（`D` の終了コード、`aid=` など）は定義しない。
    pub enum PromptMark {
        /// `A`（FTCS_PROMPT）。シェルのプロンプトの始まりの直前。
        PromptStart = b'A',
        /// `B`（FTCS_COMMAND_START）。プロンプトの終わりの直後で、ユーザーが打つコマンドの前。
        CommandStart = b'B',
        /// `C`（FTCS_COMMAND_EXECUTED）。コマンドの出力の始まりの直前。
        CommandExecuted = b'C',
        /// `D`（FTCS_COMMAND_FINISHED）。コマンドの終わり。続けて終了コード（0〜255）を書くことがある。
        CommandFinished = b'D',
    }
}

/// プロンプトの印（`OSC 133 ; 印`）を、追加のパラメーター無しで書く。
pub fn write_prompt_mark(out: &mut impl Extend<u8>, mark: PromptMark, terminator: OscTerminator) {
    let number = OperatingSystemCommand::SemanticPrompt;
    write_osc(out, number, terminator, |out| out.extend([mark.into()]));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{check_numbers, written};

    #[test]
    fn prompt_marks_are_written() {
        let write = |terminator| {
            written(|out| write_prompt_mark(out, PromptMark::CommandExecuted, terminator))
        };
        assert_eq!(write(OscTerminator::Bel), b"\x1b]133;C\x07");
        assert_eq!(write(OscTerminator::St), b"\x1b]133;C\x1b\\");
    }

    #[test]
    fn prompt_mark_bytes() {
        let cases = [
            (b'A', PromptMark::PromptStart),
            (b'B', PromptMark::CommandStart),
            (b'C', PromptMark::CommandExecuted),
            (b'D', PromptMark::CommandFinished),
        ];
        for (byte, value) in cases {
            assert_eq!(u8::from(value), byte);
        }
        for byte in 0..=u8::MAX {
            let expected = cases
                .iter()
                .find(|(b, _)| *b == byte)
                .map(|&(_, value)| value);
            assert_eq!(
                PromptMark::try_from(byte),
                expected.ok_or(byte),
                "{byte:#04x}"
            );
        }
    }

    #[test]
    fn osc_numbers() {
        let numbers = [133];
        check_numbers::<OperatingSystemCommand>(&numbers);
    }
}
