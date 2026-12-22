//! 色の積み上げ（xterm の XTPUSHCOLORS・XTPOPCOLORS・XTREPORTCOLORS と、kitty の OSC 30001・30101）の
//! 読み取りと返答の書き出し、命令の実行。
//!
//! 値の定義は `terminal-control-functions` の `xterm` と `kitty` のものを使う。積んだ色と積み具合は
//! 色の状態（[`ColorState`]）が持ち、ここでは命令をその出し入れにする（[`colour_stack`]）。
//! 色の積み上げの OSC の形を呼ぶ側へ転送するかは、振り分け（[`crate::terminal::dispatch`]）が決める。

use super::color_control::ColorState;
use crate::support::vt::parser::Params;
use crate::support::vt::sequence::{first_param, single_intermediate, write_csi};
use crate::terminal::state::Sink;
use terminal_control_functions::ecma48::CsiKey;
use terminal_control_functions::kitty::OperatingSystemCommand;
use terminal_control_functions::xterm::ControlSequence;

/// 色の積み上げの命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何をするか。
    pub function: Function,
    /// 書かれた形（元の構文に戻すため）。
    pub syntax: Syntax<'a>,
}

/// 色の積み上げでする操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// 色を積む。XTPUSHCOLORS（`CSI Pm # P`）と OSC 30001。
    Push {
        /// 最初のパラメーター（無ければ 0）。0 は一番上に積む。OSC 30001 は 0。
        index: u32,
    },
    /// 積んだ色を戻す。XTPOPCOLORS（`CSI Pm # Q`）と OSC 30101。
    Pop {
        /// 最初のパラメーター（無ければ 0）。0 は一番上から戻す。OSC 30101 は 0。
        index: u32,
    },
    /// 積み具合を問い合わせる。XTREPORTCOLORS（`CSI # R`）。返答は [`Reply`]。
    Report,
}

/// 命令が書かれた形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax<'a> {
    /// CSI。書かれたままのパラメーター。
    Csi(&'a Params),
    /// OSC。中身は番号だけ。
    Osc {
        /// BEL で終わったとき真。
        bell_terminated: bool,
    },
}

impl Function {
    /// CSI の形のキー（印・中間バイト・終端バイト）。
    #[cfg(test)]
    pub const fn csi_key(self) -> CsiKey {
        match self {
            Function::Push { .. } => ControlSequence::Xtpushcolors.key(),
            Function::Pop { .. } => ControlSequence::Xtpopcolors.key(),
            Function::Report => ControlSequence::Xtreportcolors.key(),
        }
    }

    /// OSC の形の番号。OSC の形の無いもの（[`Function::Report`]）は `None`。
    pub const fn osc_number(self) -> Option<u32> {
        match self {
            Function::Push { .. } => Some(OperatingSystemCommand::PushColours as u32),
            Function::Pop { .. } => Some(OperatingSystemCommand::PopColours as u32),
            Function::Report => None,
        }
    }
}

/// CSI を色の積み上げの命令にする。そうでなければ `None`。中間バイトが 2 つ以上なら `None`。
#[inline]
pub fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let function = match ControlSequence::from_key(key)? {
        ControlSequence::Xtpushcolors => Function::Push {
            index: first_param(params),
        },
        ControlSequence::Xtpopcolors => Function::Pop {
            index: first_param(params),
        },
        ControlSequence::Xtreportcolors => Function::Report,
        _ => return None,
    };
    Some(Command {
        function,
        syntax: Syntax::Csi(params),
    })
}

/// OSC の中身を色の積み上げの命令にする。中身がちょうど `30001` か `30101` でなければ `None`
/// （`;` の付いたもの、先頭に `0` の付いたものは `None`）。
#[inline]
pub fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'static>> {
    let function =
        match OperatingSystemCommand::try_from(crate::support::vt::osc::number(data)?).ok()? {
            OperatingSystemCommand::PushColours => Function::Push { index: 0 },
            OperatingSystemCommand::PopColours => Function::Pop { index: 0 },
            _ => return None,
        };
    Some(Command {
        function,
        syntax: Syntax::Osc { bell_terminated },
    })
}

/// XTREPORTCOLORS への返答（`CSI Pt;Pc # Q`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reply {
    /// 一番上の位置（Pt）。
    pub index: usize,
    /// 積んである色の数（Pc）。
    pub count: usize,
}

impl Reply {
    /// 返答のバイト列を `out` の後ろに書く。
    pub fn write(self, out: &mut Vec<u8>) {
        write_csi(
            out,
            ControlSequence::Xtpopcolors.key(),
            [self.index as u64, self.count as u64],
        );
    }
}

/// XTPUSHCOLORS・XTPOPCOLORS・XTREPORTCOLORS と OSC 30001・30101。
pub(in crate::terminal) fn colour_stack(
    colours: &mut ColorState,
    mut sink: Sink<'_>,
    command: Command<'_>,
) {
    match command.function {
        Function::Push { index } => colours.push(index as usize),
        Function::Pop { index } => colours.pop(index as usize),
        Function::Report => {
            let (index, count) = colours.stack_report();
            sink.reply_with(|out| Reply { index, count }.write(out));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Function as StackFunction;
    use crate::terminal::decode::testing::{decode_all_splits, Ev};
    use crate::terminal::Terminal;

    fn term() -> Terminal {
        Terminal::new(3, 10)
    }

    /// OSC の形の色の積み上げは、ほかの OSC と同じく、中身（番号だけ）の長さで仕事量を数える。
    /// 仕事量は公開しないため、ここで確かめる。色の OSC のほかの動きは `tests/terminal/color.rs` にある。
    #[test]
    fn colour_stack_osc_work_counts_its_number_like_other_oscs() {
        let spent = |input: &[u8]| {
            let mut t = term();
            assert_eq!(t.write_budgeted(input, u64::MAX), input.len());
            t.work_spent()
        };
        // 39999 は型の無い OSC（何もしない）。中身の長さは同じ 5
        assert_eq!(spent(b"\x1b]30001\x07"), spent(b"\x1b]39999\x07"));
        assert_eq!(spent(b"\x1b]30101\x1b\\"), spent(b"\x1b]39999\x1b\\"));
    }

    #[test]
    fn rejects_other_osc_numbers_and_extra_parameters() {
        for data in [&b"30001;x"[..], b"030001", b"30101;", b"3000", b"30002"] {
            assert_eq!(super::from_osc(data, true), None, "{data:?}");
        }
    }

    #[test]
    fn colour_stack_reply() {
        let reply = super::Reply {
            index: 2,
            count: 10,
        };
        let mut out = b"x".to_vec();
        reply.write(&mut out);
        assert_eq!(out, b"x\x1b[2;10#Q");
    }

    /// CSI と OSC のどちらで色を保存・復元しても同じ種類の操作になり、元の引数や終端も区別できる。
    #[test]
    fn colour_stack_commands() {
        assert_eq!(
            decode_all_splits(b"\x1b[#P\x1b[3;1#Q\x1b[2#R\x1b]30001\x07\x1b]30101\x1b\\"),
            vec![
                Ev::ColourStackCsi {
                    function: StackFunction::Push { index: 0 },
                    params: vec![],
                },
                Ev::ColourStackCsi {
                    function: StackFunction::Pop { index: 3 },
                    params: vec![vec![3], vec![1]],
                },
                Ev::ColourStackCsi {
                    function: StackFunction::Report,
                    params: vec![vec![2]],
                },
                Ev::ColourStackOsc {
                    function: StackFunction::Push { index: 0 },
                    bell: true,
                },
                Ev::ColourStackOsc {
                    function: StackFunction::Pop { index: 0 },
                    bell: false,
                },
            ]
        );
    }

    /// 終端だけが色の積み上げの報告（`CSI # R`）と一致しても、印や中間バイトが違えば命令にせず、生の CSI を渡す。
    #[test]
    fn other_colour_stack_like_csi_stay_raw() {
        for input in [&b"\x1b[?#R"[..], b"\x1b[!#R", b"\x1b[#$R", b"\x1b[1R"] {
            let evs = decode_all_splits(input);
            assert!(
                matches!(evs.as_slice(), [Ev::Csi { .. }]),
                "{input:?}: {evs:?}"
            );
        }
    }
}
