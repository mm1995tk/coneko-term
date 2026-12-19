//! [`super::Decoder`] のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

use super::*;
use crate::charset::{Designation, GraphicSet, LockingShift};
use crate::colour_stack::{self, Function as StackFunction};
use crate::cursor::Motion;
use crate::erase::{Function, InLine, InPage};
use crate::parser::{Params, Parser, Perform};
use crate::prompt::PromptMark;
use crate::report::{self, ModeKind, ModeQuery, PositionForm, Query};
use crate::{charset, colour, cursor, erase, prompt, test_inputs};
use terminal_control_functions::dec::EscFinal;
use terminal_control_functions::ecma48::{ControlSequence, CsiKey, IndependentControl, C0};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Ev {
    Print(char),
    Control(u8),
    Charset(charset::Command),
    /// 移動と位置指定を除くカーソルの命令（保存・復元・BS・HT・CR）。
    Cursor(cursor::Command<'static>),
    CursorMove {
        motion: Motion,
        function: ControlSequence,
        params: Vec<Vec<u32>>,
    },
    Prompt {
        mark: Option<PromptMark>,
        data: Vec<u8>,
        bell: bool,
    },
    /// 色の命令。要求の並びは `Debug` の書き方で比べる（借りた領域を持ち出さないため）。
    Colour {
        function: colour::Function,
        data: Vec<u8>,
        bell: bool,
        requests: String,
    },
    Erase {
        function: Function,
        params: Vec<Vec<u32>>,
    },
    Report {
        query: Query,
        params: Vec<Vec<u32>>,
    },
    ColourStackCsi {
        function: StackFunction,
        params: Vec<Vec<u32>>,
    },
    ColourStackOsc {
        function: StackFunction,
        bell: bool,
    },
    Esc(Vec<u8>, u8),
    Csi {
        params: Vec<Vec<u32>>,
        inter: Vec<u8>,
        marker: Option<u8>,
        action: u8,
    },
    Osc(Vec<u8>, bool),
    Dcs {
        params: Vec<Vec<u32>>,
        inter: Vec<u8>,
        marker: Option<u8>,
        action: u8,
        data: Vec<u8>,
    },
    Apc(Vec<u8>),
}

#[derive(Default)]
struct Rec(Vec<Ev>);

fn groups(p: &Params) -> Vec<Vec<u32>> {
    p.iter().map(|g| g.to_vec()).collect()
}

impl Handler for Rec {
    fn command(&mut self, command: Command<'_>) {
        let ev = match command {
            Command::Print(c) => Ev::Print(c),
            Command::Control(byte) => Ev::Control(byte),
            Command::Charset(c) => Ev::Charset(c),
            Command::Cursor(c) => match c {
                cursor::Command::Move(m) => Ev::CursorMove {
                    motion: m.motion,
                    function: m.function,
                    params: groups(m.params),
                },
                cursor::Command::Save => Ev::Cursor(cursor::Command::Save),
                cursor::Command::Restore => Ev::Cursor(cursor::Command::Restore),
                cursor::Command::Backspace => Ev::Cursor(cursor::Command::Backspace),
                cursor::Command::Tab => Ev::Cursor(cursor::Command::Tab),
                cursor::Command::CarriageReturn => Ev::Cursor(cursor::Command::CarriageReturn),
            },
            Command::Prompt(c) => Ev::Prompt {
                mark: c.mark,
                data: c.data.to_vec(),
                bell: c.bell_terminated,
            },
            Command::Colour(c) => Ev::Colour {
                function: c.function(),
                data: c.data().to_vec(),
                bell: c.terminator() == colour::Terminator::Bel,
                requests: format!("{:?}", c.requests().collect::<Vec<_>>()),
            },
            Command::Erase(c) => Ev::Erase {
                function: c.function,
                params: groups(c.params),
            },
            Command::Report(c) => Ev::Report {
                query: c.query,
                params: groups(c.params),
            },
            Command::ColourStack(c) => match c.syntax {
                colour_stack::Syntax::Csi(params) => Ev::ColourStackCsi {
                    function: c.function,
                    params: groups(params),
                },
                colour_stack::Syntax::Osc { bell_terminated } => Ev::ColourStackOsc {
                    function: c.function,
                    bell: bell_terminated,
                },
            },
            Command::Raw(raw) => match raw {
                Raw::Esc {
                    intermediates,
                    final_byte,
                } => Ev::Esc(intermediates.to_vec(), final_byte),
                Raw::Csi {
                    params,
                    intermediates,
                    marker,
                    action,
                } => Ev::Csi {
                    params: groups(params),
                    inter: intermediates.to_vec(),
                    marker,
                    action,
                },
                Raw::Osc {
                    data,
                    bell_terminated,
                } => Ev::Osc(data.to_vec(), bell_terminated),
                Raw::Dcs {
                    params,
                    intermediates,
                    marker,
                    action,
                    data,
                } => Ev::Dcs {
                    params: groups(params),
                    inter: intermediates.to_vec(),
                    marker,
                    action,
                    data: data.to_vec(),
                },
                Raw::Apc { data } => Ev::Apc(data.to_vec()),
            },
        };
        self.0.push(ev);
    }
}

#[derive(Default)]
struct PerformRec(Vec<Ev>);

impl Perform for PerformRec {
    fn print(&mut self, c: char) {
        self.0.push(Ev::Print(c));
    }
    fn execute(&mut self, byte: u8) {
        self.0.push(Ev::Control(byte));
    }
    fn esc_dispatch(&mut self, inter: &[u8], byte: u8) {
        self.0.push(Ev::Esc(inter.to_vec(), byte));
    }
    fn csi_dispatch(&mut self, params: &Params, inter: &[u8], marker: Option<u8>, action: u8) {
        self.0.push(Ev::Csi {
            params: groups(params),
            inter: inter.to_vec(),
            marker,
            action,
        });
    }
    fn osc_dispatch(&mut self, data: &[u8], bell: bool) {
        self.0.push(Ev::Osc(data.to_vec(), bell));
    }
    fn dcs_dispatch(
        &mut self,
        params: &Params,
        inter: &[u8],
        marker: Option<u8>,
        action: u8,
        data: &[u8],
    ) {
        self.0.push(Ev::Dcs {
            params: groups(params),
            inter: inter.to_vec(),
            marker,
            action,
            data: data.to_vec(),
        });
    }
    fn apc_dispatch(&mut self, data: &[u8]) {
        self.0.push(Ev::Apc(data.to_vec()));
    }
}

fn decode(input: &[u8]) -> Vec<Ev> {
    let mut decoder = Decoder::new();
    let mut rec = Rec::default();
    decoder.advance(&mut rec, input);
    rec.0
}

/// 全部を 1 回で渡す。1 バイトずつ渡す。どの位置で 2 つに割っても同じ結果になる。
fn decode_all_splits(input: &[u8]) -> Vec<Ev> {
    let whole = decode(input);
    let mut decoder = Decoder::new();
    let mut rec = Rec::default();
    for &byte in input {
        decoder.advance(&mut rec, &[byte]);
    }
    assert_eq!(rec.0, whole, "1 バイトずつ: {input:?}");

    let mut decoder = Decoder::new();
    let mut rec = Rec::default();
    for &byte in input {
        decoder.advance_byte(&mut rec, byte);
    }
    assert_eq!(rec.0, whole, "advance_byte で 1 バイトずつ: {input:?}");

    for at in 0..=input.len() {
        let mut decoder = Decoder::new();
        let mut rec = Rec::default();
        decoder.advance(&mut rec, &input[..at]);
        decoder.advance(&mut rec, &input[at..]);
        assert_eq!(rec.0, whole, "{at} で分割: {input:?}");
    }
    whole
}

#[test]
fn prints_ascii_and_utf8() {
    assert_eq!(
        decode_all_splits(b"abc"),
        vec![Ev::Print('a'), Ev::Print('b'), Ev::Print('c')]
    );
    assert_eq!(
        decode_all_splits("aé日😀".as_bytes()),
        vec![
            Ev::Print('a'),
            Ev::Print('é'),
            Ev::Print('日'),
            Ev::Print('😀')
        ]
    );
}

#[test]
fn invalid_utf8_becomes_replacement_char() {
    assert_eq!(
        decode_all_splits(b"\xe6\x97a"),
        vec![Ev::Print('\u{FFFD}'), Ev::Print('a')]
    );
}

#[test]
fn c0_is_control() {
    assert_eq!(
        decode_all_splits(b"a\r\n\x07"),
        vec![
            Ev::Print('a'),
            Ev::Cursor(cursor::Command::CarriageReturn),
            Ev::Control(0x0A),
            Ev::Control(0x07),
        ]
    );
}

fn designate(set: GraphicSet, final_byte: u8) -> Ev {
    Ev::Charset(charset::Command::Designate(Designation { set, final_byte }))
}

fn select(shift: LockingShift) -> Ev {
    Ev::Charset(charset::Command::Select(shift))
}

#[test]
fn designation_and_shift_controls() {
    assert_eq!(
        decode_all_splits(b"\x1b)0\x0ex\x0fx"),
        vec![
            designate(GraphicSet::G1, b'0'),
            select(LockingShift::Ls1),
            Ev::Print('x'),
            select(LockingShift::Ls0),
            Ev::Print('x'),
        ]
    );
}

#[test]
fn designation_to_each_set() {
    assert_eq!(
        decode_all_splits(b"\x1b(B\x1b)A\x1b*0\x1b+B"),
        vec![
            designate(GraphicSet::G0, b'B'),
            designate(GraphicSet::G1, b'A'),
            designate(GraphicSet::G2, b'0'),
            designate(GraphicSet::G3, b'B'),
        ]
    );
}

#[test]
fn designated_charset() {
    let charset_of = |input: &[u8]| match decode(input).as_slice() {
        [Ev::Charset(charset::Command::Designate(d))] => d.charset(),
        other => panic!("指定ではない: {other:?}"),
    };
    assert_eq!(
        charset_of(b"\x1b)0"),
        Some(charset::Charset94::DecSpecialGraphics)
    );
    assert_eq!(charset_of(b"\x1b(A"), Some(charset::Charset94::Uk));
    assert_eq!(charset_of(b"\x1b(B"), Some(charset::Charset94::Ascii));
    assert_eq!(charset_of(b"\x1b(C"), None);
}

#[test]
fn unsupported_designation_keeps_final_byte() {
    assert_eq!(
        decode_all_splits(b"\x1b(C\x1b)Z"),
        vec![
            designate(GraphicSet::G0, b'C'),
            designate(GraphicSet::G1, b'Z')
        ]
    );
}

#[test]
fn other_designations_stay_raw() {
    // 中間バイトが 2 つの指定と、96 文字集合の指定は、型を割り当てない
    assert_eq!(
        decode_all_splits(b"\x1b(%5\x1b-A\x1b#8"),
        vec![
            Ev::Esc(b"(%".to_vec(), b'5'),
            Ev::Esc(b"-".to_vec(), b'A'),
            Ev::Esc(b"#".to_vec(), b'8'),
        ]
    );
}

#[test]
fn locking_shifts_by_escape() {
    assert_eq!(
        decode_all_splits(b"\x1bn\x1bo\x1bc"),
        vec![
            select(LockingShift::Ls2),
            select(LockingShift::Ls3),
            Ev::Esc(vec![], b'c'),
        ]
    );
}

#[test]
fn cursor_save_and_restore() {
    assert_eq!(
        decode_all_splits(b"\x1b7a\x1b8\x1b(7"),
        vec![
            Ev::Cursor(cursor::Command::Save),
            Ev::Print('a'),
            Ev::Cursor(cursor::Command::Restore),
            designate(GraphicSet::G0, b'7'),
        ]
    );
}

/// キーとパラメーターから、パーサーが分けたときの CSI の構文に戻す。
fn csi_syntax(key: CsiKey, params: Vec<Vec<u32>>) -> Ev {
    Ev::Csi {
        params,
        inter: key.intermediate.into_iter().collect(),
        marker: key.private_marker,
        action: key.final_byte,
    }
}

/// 型を割り当てた命令を、パーサーが分けたときの構文に戻す（[`Parser`] の結果と比べるため）。
/// 値は規格定義の crate から作る（バイトのリテラルの期待値は、上の各テストに書く）。
/// 型を割り当てた命令は、元の構文に戻せる形（元の終端バイト・中身・パラメーター）を持つので、
/// 戻したものはパーサーの結果と 1 対 1 で一致する。
fn syntax(evs: Vec<Ev>) -> Vec<Ev> {
    evs.into_iter()
        .map(|ev| match ev {
            Ev::Charset(charset::Command::Designate(d)) => {
                Ev::Esc(vec![d.set.designator_94()], d.final_byte)
            }
            Ev::Charset(charset::Command::Select(shift)) => match shift {
                LockingShift::Ls0 => Ev::Control(C0::Si.byte()),
                LockingShift::Ls1 => Ev::Control(C0::So.byte()),
                LockingShift::Ls2 => Ev::Esc(vec![], IndependentControl::Ls2.byte()),
                LockingShift::Ls3 => Ev::Esc(vec![], IndependentControl::Ls3.byte()),
            },
            Ev::Cursor(cursor::Command::Save) => Ev::Esc(vec![], EscFinal::Decsc.byte()),
            Ev::Cursor(cursor::Command::Restore) => Ev::Esc(vec![], EscFinal::Decrc.byte()),
            Ev::Cursor(cursor::Command::Backspace) => Ev::Control(C0::Bs.byte()),
            Ev::Cursor(cursor::Command::Tab) => Ev::Control(C0::Ht.byte()),
            Ev::Cursor(cursor::Command::CarriageReturn) => Ev::Control(C0::Cr.byte()),
            Ev::CursorMove {
                function, params, ..
            } => Ev::Csi {
                params,
                inter: vec![],
                marker: None,
                action: function.key().final_byte,
            },
            Ev::Prompt { data, bell, .. } => Ev::Osc(data, bell),
            Ev::Colour { data, bell, .. } => Ev::Osc(data, bell),
            Ev::Erase { function, params } => Ev::Csi {
                params,
                inter: vec![],
                marker: None,
                action: match function {
                    Function::InPage(_) => ControlSequence::Ed.key().final_byte,
                    Function::InLine(_) => ControlSequence::El.key().final_byte,
                },
            },
            Ev::Report { query, params } => csi_syntax(query.key(), params),
            Ev::ColourStackCsi { function, params } => csi_syntax(function.csi_key(), params),
            Ev::ColourStackOsc { function, bell } => {
                let number = function.osc_number().expect("OSC の形のある操作");
                Ev::Osc(number.to_string().into_bytes(), bell)
            }
            ev => ev,
        })
        .collect()
}

/// 構文が 1 つの機能の命令にしかならないこと（機能のモジュールの関数のうち、`Some` を返すのは高々 1 つ）。
#[test]
fn at_most_one_feature_claims_a_sequence() {
    for intermediates in [&b""[..], b"(", b")", b"*", b"+", b"-", b"#", b"(%", b" "] {
        for final_byte in 0x30..=0x7E {
            let claims = [
                charset::from_esc(intermediates, final_byte).is_some(),
                cursor::from_esc(intermediates, final_byte).is_some(),
            ];
            assert!(
                claims.iter().filter(|&&c| c).count() <= 1,
                "{intermediates:?} {final_byte:#x}"
            );
        }
    }
    // CSI の機能の関数。CSI に型を割り当てる機能を足したら、ここにも足す。
    let mut params = Vec::new();
    for input in [&b"\x1b[0m"[..], b"\x1b[5m", b"\x1b[6m", b"\x1b[0;5m"] {
        let mut parser = Parser::new();
        let mut rec = CsiParams::default();
        parser.advance(&mut rec, input);
        params.push(rec.0.expect("CSI"));
    }
    params.push(Params::default());
    for marker in [None, Some(b'?'), Some(b'>'), Some(b'<'), Some(b'=')] {
        for intermediates in [&b""[..], b"$", b"#", b" ", b"!$", b"$$", b"!#"] {
            for action in 0x40..=0x7E {
                for p in &params {
                    let claims = [
                        erase::from_csi(p, intermediates, marker, action).is_some(),
                        report::from_csi(p, intermediates, marker, action).is_some(),
                        colour_stack::from_csi(p, intermediates, marker, action).is_some(),
                        cursor::from_csi(p, intermediates, marker, action).is_some(),
                    ];
                    assert!(
                        claims.iter().filter(|&&c| c).count() <= 1,
                        "{marker:?} {intermediates:?} {action:#x} {p:?}"
                    );
                }
            }
        }
    }
    // C0 の機能の関数。
    for byte in 0x00..=0x1F {
        let claims = [
            charset::from_control(byte).is_some(),
            cursor::from_control(byte).is_some(),
        ];
        assert!(claims.iter().filter(|&&c| c).count() <= 1, "{byte:#x}");
    }
    // OSC の機能の関数。OSC に型を割り当てる機能を足したら、ここにも足す。
    for data in [
        &b"133;A"[..],
        b"133",
        b"0133;A",
        b"0;t",
        b"4;1;?",
        b"52;c;?",
        b"104",
        b"110;x",
        b"21;foreground=?",
        b"10",
        b"0004;?",
        b"30001",
        b"30101",
        b"30001;133",
        b"7501;x",
        b"",
    ] {
        let claims = [
            prompt::from_osc(data, true).is_some(),
            colour::from_osc(data, true).is_some(),
            colour_stack::from_osc(data, true).is_some(),
        ];
        assert!(claims.iter().filter(|&&c| c).count() <= 1, "{data:?}");
    }
    // CSI の機能の関数。CSI に型を割り当てる機能を足したら、ここにも足す。
    let params = Params::default();
    for marker in [None, Some(b'?'), Some(b'>')] {
        for intermediates in [&b""[..], b" ", b"$"] {
            for action in 0x40..=0x7E {
                let claims = [
                    erase::from_csi(&params, intermediates, marker, action).is_some(),
                    cursor::from_csi(&params, intermediates, marker, action).is_some(),
                ];
                assert!(
                    claims.iter().filter(|&&c| c).count() <= 1,
                    "{marker:?} {intermediates:?} {action:#x}"
                );
            }
        }
    }
}

fn erase_ev(function: Function, params: &[&[u32]]) -> Ev {
    Ev::Erase {
        function,
        params: params.iter().map(|p| p.to_vec()).collect(),
    }
}

#[test]
fn erase_in_page_values() {
    let page = Function::InPage;
    assert_eq!(
        decode_all_splits(b"\x1b[J\x1b[0J\x1b[1J\x1b[2J\x1b[3J\x1b[22J\x1b[4J"),
        vec![
            erase_ev(page(InPage::ToEnd), &[]),
            erase_ev(page(InPage::ToEnd), &[&[0]]),
            erase_ev(page(InPage::FromStart), &[&[1]]),
            erase_ev(page(InPage::All), &[&[2]]),
            erase_ev(page(InPage::SavedLines), &[&[3]]),
            erase_ev(page(InPage::ScrollbackThenAll), &[&[22]]),
            erase_ev(page(InPage::Other(4)), &[&[4]]),
        ]
    );
}

#[test]
fn erase_in_line_values() {
    let line = Function::InLine;
    assert_eq!(
        decode_all_splits(b"\x1b[K\x1b[0K\x1b[1K\x1b[2K\x1b[3K\x1b[22K"),
        vec![
            erase_ev(line(InLine::ToEnd), &[]),
            erase_ev(line(InLine::ToEnd), &[&[0]]),
            erase_ev(line(InLine::FromStart), &[&[1]]),
            erase_ev(line(InLine::All), &[&[2]]),
            erase_ev(line(InLine::Other(3)), &[&[3]]),
            erase_ev(line(InLine::Other(22)), &[&[22]]),
        ]
    );
}

/// 値は最初のパラメーターの最初の値だけで決まる。元のパラメーターはそのまま残る。
#[test]
fn erase_uses_first_value_and_keeps_params() {
    let page = Function::InPage;
    assert_eq!(
        decode_all_splits(b"\x1b[;J\x1b[2;5J\x1b[2:1J\x1b[99999999999J\x1b[;2K"),
        vec![
            erase_ev(page(InPage::ToEnd), &[&[0], &[0]]),
            erase_ev(page(InPage::All), &[&[2], &[5]]),
            erase_ev(page(InPage::All), &[&[2, 1]]),
            erase_ev(page(InPage::Other(u32::MAX)), &[&[u32::MAX]]),
            erase_ev(Function::InLine(InLine::ToEnd), &[&[0], &[2]]),
        ]
    );
}

/// 私用の印か中間バイトのあるもの（DECSED・DECSEL など）は、型を割り当てない。
#[test]
fn erase_with_marker_or_intermediate_stays_raw() {
    let csi = |params: Vec<Vec<u32>>, inter: &[u8], marker, action| Ev::Csi {
        params,
        inter: inter.to_vec(),
        marker,
        action,
    };
    assert_eq!(
        decode_all_splits(b"\x1b[?2J\x1b[?2K\x1b[2$J\x1b[>K"),
        vec![
            csi(vec![vec![2]], b"", Some(b'?'), b'J'),
            csi(vec![vec![2]], b"", Some(b'?'), b'K'),
            csi(vec![vec![2]], b"$", None, b'J'),
            csi(vec![], b"", Some(b'>'), b'K'),
        ]
    );
}

#[test]
fn csi_preserves_params_intermediates_and_marker() {
    assert_eq!(
        decode_all_splits(b"\x1b[1;38:5:196m"),
        vec![Ev::Csi {
            params: vec![vec![1], vec![38, 5, 196]],
            inter: vec![],
            marker: None,
            action: b'm',
        }]
    );
    assert_eq!(
        decode_all_splits(b"\x1b[?1$w"),
        vec![Ev::Csi {
            params: vec![vec![1]],
            inter: b"$".to_vec(),
            marker: Some(b'?'),
            action: b'w',
        }]
    );
}

#[test]
fn osc_terminated_by_bel_and_st() {
    assert_eq!(
        decode_all_splits(b"\x1b]0;t\x07"),
        vec![Ev::Osc(b"0;t".to_vec(), true)]
    );
    assert_eq!(
        decode_all_splits(b"\x1b]0;t\x1b\\x"),
        vec![Ev::Osc(b"0;t".to_vec(), false), Ev::Print('x')]
    );
}

fn prompt(mark: Option<PromptMark>, data: &[u8], bell: bool) -> Ev {
    Ev::Prompt {
        mark,
        data: data.to_vec(),
        bell,
    }
}

#[test]
fn prompt_marks() {
    assert_eq!(
        decode_all_splits(b"\x1b]133;A\x07"),
        vec![prompt(Some(PromptMark::PromptStart), b"133;A", true)]
    );
    assert_eq!(
        decode_all_splits(b"\x1b]133;B\x1b\\"),
        vec![prompt(Some(PromptMark::CommandStart), b"133;B", false)]
    );
    assert_eq!(
        decode_all_splits(b"\x1b]133;C\x07"),
        vec![prompt(Some(PromptMark::CommandExecuted), b"133;C", true)]
    );
    assert_eq!(
        decode_all_splits(b"\x1b]133;D\x07"),
        vec![prompt(Some(PromptMark::CommandFinished), b"133;D", true)]
    );
}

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
    // 印の後ろに `;` が無くても、最初の字で決める
    assert_eq!(
        decode_all_splits(b"\x1b]133;Ax\x07"),
        vec![prompt(Some(PromptMark::PromptStart), b"133;Ax", true)]
    );
}

#[test]
fn prompt_text_is_after_first_separator() {
    let text = |data: &'static [u8]| {
        prompt::from_osc(data, true)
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
fn unknown_prompt_marks_have_no_mark() {
    for (input, data) in [
        (&b"\x1b]133;E\x07"[..], &b"133;E"[..]),
        (b"\x1b]133;a\x07", b"133;a"),
        (b"\x1b]133;\x07", b"133;"),
        (b"\x1b]133\x07", b"133"),
    ] {
        assert_eq!(
            decode_all_splits(input),
            vec![prompt(None, data, true)],
            "{input:?}"
        );
    }
}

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
        b"2;t",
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

#[test]
fn dcs_preserves_header_and_data() {
    assert_eq!(
        decode_all_splits(b"\x1bP1;2$qm\x1b\\"),
        vec![Ev::Dcs {
            params: vec![vec![1], vec![2]],
            inter: b"$".to_vec(),
            marker: None,
            action: b'q',
            data: b"m".to_vec(),
        }]
    );
}

#[test]
fn apc_preserves_data() {
    assert_eq!(
        decode_all_splits(b"\x1b_Ga=q\x1b\\"),
        vec![Ev::Apc(b"Ga=q".to_vec())]
    );
}

#[test]
fn sos_and_pm_are_discarded() {
    assert_eq!(
        decode_all_splits(b"\x1bXsecret\x1b\\a"),
        vec![Ev::Print('a')]
    );
    assert_eq!(decode_all_splits(b"\x1b^pm\x1b\\a"), vec![Ev::Print('a')]);
}

#[test]
fn can_cancels_sequence() {
    assert_eq!(
        decode_all_splits(b"\x1b[1\x18a"),
        vec![Ev::Control(0x18), Ev::Print('a')]
    );
}

#[test]
fn string_length_is_capped() {
    let mut decoder = Decoder::with_max_string_len(4);
    let mut rec = Rec::default();
    decoder.advance(&mut rec, b"\x1b]0;abcdefgh\x07");
    assert_eq!(rec.0, vec![Ev::Osc(b"0;ab".to_vec(), true)]);
}

#[test]
fn fixed_inputs_are_split_invariant() {
    for input in test_inputs::fixed() {
        decode_all_splits(input);
    }
}

// 型を割り当てた命令を構文に戻せば（`syntax`）、Parser の結果と 1 対 1 で一致する。
// 命令に型を割り当てる変更では、`syntax` にその命令の戻し方を足す。
#[test]
fn fixed_inputs_match_parser() {
    for input in test_inputs::fixed() {
        let mut parser = Parser::new();
        let mut rec = PerformRec::default();
        parser.advance(&mut rec, input);
        assert_eq!(syntax(decode(input)), rec.0, "Parser と一致: {input:?}");
    }
}

#[test]
fn random_inputs_match_parser_and_are_split_invariant() {
    let mut rng = test_inputs::XorShift(0x9E37_79B9_7F4A_7C15);
    let mut decoder = Decoder::new();
    let mut parser = Parser::new();
    let mut rec = Rec::default();
    let mut perform_rec = PerformRec::default();
    for _ in 0..2000 {
        let seed = rng.next();
        let len = (rng.next() % 301) as usize;
        let input = test_inputs::random(seed, len);
        let cut = (rng.next() % (input.len() as u64 + 1)) as usize;

        let whole = decode(&input);
        let mut whole_parser = Parser::new();
        let mut whole_rec = PerformRec::default();
        whole_parser.advance(&mut whole_rec, &input);
        assert_eq!(
            syntax(whole.clone()),
            whole_rec.0,
            "Parser と一致: seed={seed:#x}"
        );

        let mut split = Decoder::new();
        let mut split_rec = Rec::default();
        split.advance(&mut split_rec, &input[..cut]);
        split.advance(&mut split_rec, &input[cut..]);
        assert_eq!(split_rec.0, whole, "{cut} で分割: seed={seed:#x}");

        // 同じ Decoder と Parser を使い続け、前の入力の途中の状態も引き継ぐ。
        decoder.advance(&mut rec, &input[..cut]);
        decoder.advance(&mut rec, &input[cut..]);
        parser.advance(&mut perform_rec, &input);
        assert_eq!(
            syntax(std::mem::take(&mut rec.0)),
            perform_rec.0,
            "状態を引き継ぐ: seed={seed:#x}"
        );
        perform_rec.0.clear();
    }
}

#[test]
fn colour_osc_is_typed() {
    use colour::{Dynamic, Function, Query, Request, Target, XtermTarget};
    let ev = |function, data: &[u8], bell, requests: Vec<Request<'_>>| Ev::Colour {
        function,
        data: data.to_vec(),
        bell,
        requests: format!("{requests:?}"),
    };
    assert_eq!(
        decode_all_splits(b"\x1b]4;1;?\x07\x1b]10;?;red\x1b\\\x1b]104\x07"),
        vec![
            ev(
                Function::Palette,
                b"4;1;?",
                true,
                vec![Request::Query(Query::Xterm(XtermTarget::Palette(1)))]
            ),
            ev(
                Function::Dynamic(Dynamic::Foreground),
                b"10;?;red",
                false,
                vec![
                    Request::Query(Query::Xterm(XtermTarget::Dynamic(Dynamic::Foreground))),
                    Request::Set {
                        target: Target::Background,
                        colour: [255, 0, 0]
                    },
                ]
            ),
            ev(
                Function::ResetPalette,
                b"104",
                true,
                vec![Request::ResetPalette]
            ),
        ]
    );
    assert_eq!(
        decode_all_splits(b"\x1b]21;cursor=?;x\x1b\\"),
        vec![ev(
            Function::Control,
            b"21;cursor=?;x",
            false,
            vec![
                Request::Query(Query::Control {
                    target: Target::Cursor,
                    key: b"cursor"
                }),
                Request::Unknown { key: b"x" },
            ]
        )]
    );
}

#[test]
fn other_colour_like_osc_stay_raw() {
    for data in [&b"0004;1;?"[..], b"04;?", b"4?", b"0104", b"13;?"] {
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
/// パーサーが分けた CSI のパラメーターを写して持つ（機能の関数に `Params` を渡すため）。
#[derive(Default)]
struct CsiParams(Option<Params>);

impl Perform for CsiParams {
    fn csi_dispatch(&mut self, params: &Params, _: &[u8], _: Option<u8>, _: u8) {
        self.0 = Some(params.clone());
    }
}

fn report(query: Query, params: Vec<Vec<u32>>) -> Ev {
    Ev::Report { query, params }
}

#[test]
fn device_attributes_queries() {
    assert_eq!(
        decode_all_splits(b"\x1b[c\x1b[0c\x1b[0;5c\x1b[>c\x1b[>0c"),
        vec![
            report(Query::PrimaryDeviceAttributes, vec![]),
            report(Query::PrimaryDeviceAttributes, vec![vec![0]]),
            report(Query::PrimaryDeviceAttributes, vec![vec![0], vec![5]]),
            report(Query::SecondaryDeviceAttributes, vec![]),
            report(Query::SecondaryDeviceAttributes, vec![vec![0]]),
        ]
    );
}

#[test]
fn device_status_queries() {
    assert_eq!(
        decode_all_splits(b"\x1b[5n\x1b[6n\x1b[6:1n\x1b[?6n"),
        vec![
            report(Query::DeviceStatus, vec![vec![5]]),
            report(Query::CursorPosition(PositionForm::Cpr), vec![vec![6]]),
            report(Query::CursorPosition(PositionForm::Cpr), vec![vec![6, 1]]),
            report(Query::CursorPosition(PositionForm::Decxcpr), vec![vec![6]]),
        ]
    );
}

#[test]
fn mode_queries_keep_the_number() {
    let mode = |kind, number| Query::Mode(ModeQuery { kind, number });
    assert_eq!(
        decode_all_splits(b"\x1b[$p\x1b[4$p\x1b[?2004$p\x1b[?4294967295$p"),
        vec![
            report(mode(ModeKind::Ansi, 0), vec![]),
            report(mode(ModeKind::Ansi, 4), vec![vec![4]]),
            report(mode(ModeKind::Private, 2004), vec![vec![2004]]),
            report(mode(ModeKind::Private, u32::MAX), vec![vec![u32::MAX]]),
        ]
    );
}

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

#[test]
fn other_queries_stay_raw() {
    for input in [
        &b"\x1b[1c"[..],
        b"\x1b[>1c",
        b"\x1b[?c",
        b"\x1b[0n",
        b"\x1b[7n",
        b"\x1b[?5n",
        b"\x1b[>6n",
        b"\x1b[?1!$p",
        b"\x1b[1$$p",
        b"\x1b[>1$p",
        b"\x1b[?#R",
        b"\x1b[!#R",
        b"\x1b[#$R",
        b"\x1b[1R",
    ] {
        let evs = decode_all_splits(input);
        assert!(
            matches!(evs.as_slice(), [Ev::Csi { .. }]),
            "{input:?}: {evs:?}"
        );
    }
    for data in [&b"30001;x"[..], b"030001", b"30101;", b"3000", b"30002"] {
        assert_eq!(colour_stack::from_osc(data, true), None, "{data:?}");
    }
}

fn written(reply: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut out = b"x".to_vec();
    reply(&mut out);
    // 前に書いてあるものは残す
    assert_eq!(out[0], b'x');
    out.split_off(1)
}

#[test]
fn report_replies() {
    use report::{DeviceStatus, ModeStatus, Reply};
    let cases: [(Reply, &[u8]); 9] = [
        (Reply::PrimaryDeviceAttributes(&[1, 2]), b"\x1b[?1;2c"),
        (Reply::PrimaryDeviceAttributes(&[]), b"\x1b[?c"),
        (
            Reply::SecondaryDeviceAttributes {
                terminal_type: 0,
                version: 276,
                rom: 0,
            },
            b"\x1b[>0;276;0c",
        ),
        (Reply::DeviceStatus(DeviceStatus::Ready), b"\x1b[0n"),
        (
            Reply::CursorPosition {
                form: PositionForm::Cpr,
                row: 3,
                column: 40,
            },
            b"\x1b[3;40R",
        ),
        (
            Reply::CursorPosition {
                form: PositionForm::Decxcpr,
                row: 1,
                column: 1,
            },
            b"\x1b[?1;1R",
        ),
        (
            Reply::Mode {
                query: ModeQuery {
                    kind: ModeKind::Ansi,
                    number: 0,
                },
                status: ModeStatus::NotRecognized,
            },
            b"\x1b[0;0$y",
        ),
        (
            Reply::Mode {
                query: ModeQuery {
                    kind: ModeKind::Private,
                    number: 2004,
                },
                status: ModeStatus::Set,
            },
            b"\x1b[?2004;1$y",
        ),
        (
            Reply::Mode {
                query: ModeQuery {
                    kind: ModeKind::Private,
                    number: u32::MAX,
                },
                status: ModeStatus::Reset,
            },
            b"\x1b[?4294967295;2$y",
        ),
    ];
    for (reply, expected) in cases {
        assert_eq!(written(|out| reply.write(out)), expected, "{reply:?}");
    }
}

#[test]
fn colour_stack_reply() {
    let reply = colour_stack::Reply {
        index: 2,
        count: 10,
    };
    assert_eq!(written(|out| reply.write(out)), b"\x1b[2;10#Q");
}
