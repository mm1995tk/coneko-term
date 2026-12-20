//! FinalTerm が決めたシェル連携の識別子と値（OSC 133 のプロンプトの印）。
//!
//! FinalTerm はもう開発されておらず、その制御機能は iTerm2 の文書「Proprietary Escape Codes」の
//! 「FinalTerm」の節（FTCS_PROMPT など）に書かれている。値と意味はその節で確かめた。kitty なども同じ値を使う。
//!
//! シェルの状態（入力中かどうか）や行への印は持たない。

/// OSC（`ESC ] Ps ; Pt ST`）の Ps のうち、FinalTerm が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum OperatingSystemCommand {
    /// 133。プロンプトとコマンドの区切りの印（`133;印[;パラメーター]`）。印は [`PromptMark`]。
    SemanticPrompt = 133,
}

impl OperatingSystemCommand {
    /// Ps の番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるコマンド。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            133 => Some(Self::SemanticPrompt),
            _ => None,
        }
    }
}

/// OSC 133 の最初の字（印）。
///
/// 印の後の追加のパラメーター（`D` の終了コード、`aid=` など）は定義しない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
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

impl PromptMark {
    /// 印の字。
    pub const fn byte(self) -> u8 {
        self as u8
    }

    /// 字に当たる印。ここで定義していない値なら `None`。
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            b'A' => Some(Self::PromptStart),
            b'B' => Some(Self::CommandStart),
            b'C' => Some(Self::CommandExecuted),
            b'D' => Some(Self::CommandFinished),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;

    #[test]
    fn prompt_mark_bytes() {
        let cases = [
            (b'A', PromptMark::PromptStart),
            (b'B', PromptMark::CommandStart),
            (b'C', PromptMark::CommandExecuted),
            (b'D', PromptMark::CommandFinished),
        ];
        for (byte, value) in cases {
            assert_eq!(value.byte(), byte);
        }
        for byte in 0..=u8::MAX {
            let expected = cases
                .iter()
                .find(|(b, _)| *b == byte)
                .map(|&(_, value)| value);
            assert_eq!(PromptMark::from_byte(byte), expected, "{byte:#04x}");
        }
    }

    #[test]
    fn osc_numbers() {
        let numbers = [133];
        check_numbers(
            |n| OperatingSystemCommand::from_number(n).is_some(),
            &numbers,
        );
        for n in numbers {
            assert_eq!(OperatingSystemCommand::from_number(n).unwrap().number(), n);
        }
    }
}
