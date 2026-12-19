//! [`super::Decoder`] のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

use super::*;
use crate::charset::{Designation, GraphicSet, LockingShift};
use crate::colour_stack::{self, Function as StackFunction};
use crate::cursor::{Appearance, Motion};
use crate::erase::{Function, InLine, InPage};
use crate::mode::{AnsiMode, Keypad, Kind, Mode, PrivateMode};
use crate::parser::{Params, Parser, Perform};
use crate::prompt::PromptMark;
use crate::rendition::{Attribute, Colour, UnderlineStyle};
use crate::report::{self, ModeKind, ModeQuery, PositionForm, Query};
use crate::{
    charset, clipboard, colour, cursor, edit, erase, index, keyboard, mode, mouse, multi_cursor,
    notification, pointer_shape, program_status, prompt, rect, rendition, repeat, scroll, tab,
    terminal, test_inputs, text_sizing, title,
};
use terminal_control_functions::dec::{self, EscFinal};
use terminal_control_functions::ecma48::{ControlSequence, CsiKey, IndependentControl, C0, C1};
use terminal_control_functions::{kitty, xterm};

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
    CursorStyle {
        appearance: Option<Appearance>,
        params: Vec<Vec<u32>>,
    },
    Index(index::Command),
    Tab {
        op: TabOp,
        params: Vec<Vec<u32>>,
    },
    Edit {
        function: edit::Function,
        params: Vec<Vec<u32>>,
    },
    Repeat {
        count: u32,
        params: Vec<Vec<u32>>,
    },
    Terminal(terminal::Command),
    Prompt {
        mark: Option<PromptMark>,
        data: Vec<u8>,
        bell: bool,
    },
    /// クリップボードの命令。中身は `Debug` の書き方で比べる。
    Clipboard {
        data: Vec<u8>,
        bell: bool,
        request: String,
    },
    /// 題名・ポインターの形・字の大きさ・プログラムの状態の命令。`kind` は命令の種類、`value` は読んだ値の `Debug` の書き方。
    TypedOsc {
        kind: &'static str,
        data: Vec<u8>,
        bell: bool,
        value: String,
    },
    /// 通知の命令。中身は `Debug` の書き方で比べる。
    Notification {
        data: Vec<u8>,
        bell: bool,
        chunk: String,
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
    Rendition {
        attributes: Vec<Attribute>,
        params: Vec<Vec<u32>>,
    },
    Rect {
        op: RectOp,
        params: Vec<Vec<u32>>,
    },
    Mode {
        op: ModeOp,
        params: Vec<Vec<u32>>,
    },
    MultiCursor {
        function: multi_cursor::Function,
        targets: Vec<multi_cursor::Target>,
        params: Vec<Vec<u32>>,
    },
    Scroll {
        function: scroll::Function,
        params: Vec<Vec<u32>>,
    },
    Keyboard {
        function: keyboard::Function,
        params: Vec<Vec<u32>>,
    },
    /// kitty graphics の命令（制御データと、`;` の後のペイロード）。
    Graphics(Vec<u8>, Option<Vec<u8>>),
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

/// タブ位置の命令。
#[derive(Debug, Clone, PartialEq, Eq)]
enum TabOp {
    Set,
    Clear(tab::Scope),
}

/// 矩形の範囲の属性の命令（属性の並びは読んだもの）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum RectOp {
    Change(rect::Area, Vec<Attribute>),
    Reverse(rect::Area, Vec<Attribute>),
    Extent(rect::Extent),
}

/// モードの命令（モードの並びは読んだもの。`None` は番号の無い XTSAVE・XTRESTORE）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum ModeOp {
    Set(Kind, Vec<Mode>),
    Reset(Kind, Vec<Mode>),
    Save(Option<Vec<Mode>>),
    Restore(Option<Vec<Mode>>),
    Keypad(Keypad),
}

fn selection(s: mode::Selection<'_>) -> (Option<Vec<Mode>>, Vec<Vec<u32>>) {
    match s {
        mode::Selection::All => (None, vec![]),
        mode::Selection::Listed(m) => (Some(m.into_iter().collect()), groups(m.params())),
    }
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
            Command::Index(c) => Ev::Index(c),
            Command::Tab(c) => match c {
                tab::Command::Set => Ev::Tab {
                    op: TabOp::Set,
                    params: vec![],
                },
                tab::Command::Clear(c) => Ev::Tab {
                    op: TabOp::Clear(c.scope),
                    params: groups(c.params),
                },
            },
            Command::Edit(c) => Ev::Edit {
                function: c.function,
                params: groups(c.params),
            },
            Command::Repeat(c) => Ev::Repeat {
                count: c.count,
                params: groups(c.params),
            },
            Command::Terminal(c) => Ev::Terminal(c),
            Command::Cursor(c) => match c {
                cursor::Command::Move(m) => Ev::CursorMove {
                    motion: m.motion,
                    function: m.function,
                    params: groups(m.params),
                },
                cursor::Command::Save => Ev::Cursor(cursor::Command::Save),
                cursor::Command::Restore => Ev::Cursor(cursor::Command::Restore),
                cursor::Command::SaveSco => Ev::Cursor(cursor::Command::SaveSco),
                cursor::Command::RestoreSco => Ev::Cursor(cursor::Command::RestoreSco),
                cursor::Command::Style(s) => Ev::CursorStyle {
                    appearance: s.appearance,
                    params: groups(s.params),
                },
                cursor::Command::Backspace => Ev::Cursor(cursor::Command::Backspace),
                cursor::Command::Tab => Ev::Cursor(cursor::Command::Tab),
                cursor::Command::CarriageReturn => Ev::Cursor(cursor::Command::CarriageReturn),
            },
            Command::Prompt(c) => Ev::Prompt {
                mark: c.mark,
                data: c.data.to_vec(),
                bell: c.bell_terminated,
            },
            Command::Clipboard(c) => Ev::Clipboard {
                data: c.data().to_vec(),
                bell: c.terminator() == colour::Terminator::Bel,
                request: format!("{:?}", c.request()),
            },
            Command::DragAndDrop(c) => Ev::TypedOsc {
                kind: "dnd",
                data: c.data().to_vec(),
                bell: c.terminator() == colour::Terminator::Bel,
                value: format!("{:?}", c.packet()),
            },
            Command::FileTransfer(c) => Ev::TypedOsc {
                kind: "file transfer",
                data: c.data().to_vec(),
                bell: c.terminator() == colour::Terminator::Bel,
                value: format!("{:?}", c.request()),
            },
            Command::Notification(c) => Ev::Notification {
                data: c.data().to_vec(),
                bell: c.terminator() == colour::Terminator::Bel,
                chunk: format!("{:?}", c.chunk()),
            },
            Command::Title(c) => Ev::TypedOsc {
                kind: "title",
                data: c.data().to_vec(),
                bell: c.terminator() == colour::Terminator::Bel,
                value: format!("{:?} {:?}", c.function(), c.title()),
            },
            Command::PointerShape(c) => Ev::TypedOsc {
                kind: "pointer",
                data: c.data().to_vec(),
                bell: c.terminator() == colour::Terminator::Bel,
                value: format!("{:?}", c.request()),
            },
            Command::TextSizing(c) => Ev::TypedOsc {
                kind: "text sizing",
                data: c.data().to_vec(),
                bell: c.terminator() == colour::Terminator::Bel,
                value: format!("{:?}", c.sized_text()),
            },
            Command::ProgramStatus(c) => Ev::TypedOsc {
                kind: "status",
                data: c.data().to_vec(),
                bell: c.terminator() == colour::Terminator::Bel,
                value: format!("{:?}", c.report()),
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
            Command::Rendition(c) => Ev::Rendition {
                attributes: c.attributes().into_iter().collect(),
                params: groups(c.params),
            },
            Command::Rect(c) => Ev::Rect {
                op: match c.function {
                    rect::Function::Change { area, attributes } => {
                        RectOp::Change(area, attributes.into_iter().collect())
                    }
                    rect::Function::Reverse { area, attributes } => {
                        RectOp::Reverse(area, attributes.into_iter().collect())
                    }
                    rect::Function::SelectExtent(e) => RectOp::Extent(e),
                },
                params: groups(c.params),
            },
            Command::Mode(c) => {
                let (op, params) = match c {
                    mode::Command::Set(m) => (
                        ModeOp::Set(m.kind(), m.into_iter().collect()),
                        groups(m.params()),
                    ),
                    mode::Command::Reset(m) => (
                        ModeOp::Reset(m.kind(), m.into_iter().collect()),
                        groups(m.params()),
                    ),
                    mode::Command::Save(s) => {
                        let (modes, params) = selection(s);
                        (ModeOp::Save(modes), params)
                    }
                    mode::Command::Restore(s) => {
                        let (modes, params) = selection(s);
                        (ModeOp::Restore(modes), params)
                    }
                    mode::Command::Keypad(k) => (ModeOp::Keypad(k), vec![]),
                };
                Ev::Mode { op, params }
            }
            Command::MultiCursor(c) => Ev::MultiCursor {
                function: c.function,
                targets: c.targets().collect(),
                params: groups(c.params),
            },
            Command::Scroll(c) => Ev::Scroll {
                function: c.function,
                params: groups(c.params),
            },
            Command::Keyboard(c) => Ev::Keyboard {
                function: c.function,
                params: groups(c.params),
            },
            Command::Graphics(c) => {
                Ev::Graphics(c.control().to_vec(), c.payload().map(<[u8]>::to_vec))
            }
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
            Ev::Index(index::Command::LineFeed(index::Control::Lf)),
            Ev::Terminal(terminal::Command::Bell),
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
            Ev::Terminal(terminal::Command::AlignmentTest),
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
            Ev::Terminal(terminal::Command::FullReset),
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
            Ev::Cursor(cursor::Command::SaveSco) => {
                csi_syntax(xterm::ControlSequence::Scosc.key(), vec![])
            }
            Ev::Cursor(cursor::Command::RestoreSco) => {
                csi_syntax(xterm::ControlSequence::Scorc.key(), vec![])
            }
            Ev::CursorStyle { params, .. } => {
                csi_syntax(dec::ControlSequence::Decscusr.key(), params)
            }
            Ev::Index(index::Command::Index) => Ev::Esc(vec![], dec::C1::Ind.esc_final()),
            Ev::Index(index::Command::NextLine) => Ev::Esc(vec![], C1::Nel.esc_final()),
            Ev::Index(index::Command::ReverseIndex) => Ev::Esc(vec![], C1::Ri.esc_final()),
            Ev::Index(index::Command::LineFeed(c)) => Ev::Control(match c {
                index::Control::Lf => C0::Lf.byte(),
                index::Control::Vt => C0::Vt.byte(),
                index::Control::Ff => C0::Ff.byte(),
            }),
            Ev::Tab { op: TabOp::Set, .. } => Ev::Esc(vec![], C1::Hts.esc_final()),
            Ev::Tab { params, .. } => csi_syntax(ControlSequence::Tbc.key(), params),
            Ev::Edit { function, params } => csi_syntax(function.key(), params),
            Ev::Repeat { params, .. } => csi_syntax(ControlSequence::Rep.key(), params),
            Ev::Terminal(terminal::Command::Bell) => Ev::Control(C0::Bel.byte()),
            Ev::Terminal(terminal::Command::FullReset) => {
                Ev::Esc(vec![], IndependentControl::Ris.byte())
            }
            Ev::Terminal(terminal::Command::AlignmentTest) => Ev::Esc(
                vec![dec::HashFinal::INTERMEDIATE],
                dec::HashFinal::Decaln.byte(),
            ),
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
            Ev::Clipboard { data, bell, .. } => Ev::Osc(data, bell),
            Ev::Notification { data, bell, .. } => Ev::Osc(data, bell),
            Ev::TypedOsc { data, bell, .. } => Ev::Osc(data, bell),
            Ev::Erase { function, params } => Ev::Csi {
                params,
                inter: vec![],
                marker: None,
                action: match function {
                    Function::InPage(_) => ControlSequence::Ed.key().final_byte,
                    Function::InLine(_) => ControlSequence::El.key().final_byte,
                    Function::Characters(_) => ControlSequence::Ech.key().final_byte,
                },
            },
            Ev::Report { query, params } => csi_syntax(query.key(), params),
            Ev::ColourStackCsi { function, params } => csi_syntax(function.csi_key(), params),
            Ev::ColourStackOsc { function, bell } => {
                let number = function.osc_number().expect("OSC の形のある操作");
                Ev::Osc(number.to_string().into_bytes(), bell)
            }
            Ev::Rendition { params, .. } => csi_syntax(ControlSequence::Sgr.key(), params),
            Ev::Rect { op, params } => csi_syntax(
                match op {
                    RectOp::Change(..) => dec::ControlSequence::Deccara.key(),
                    RectOp::Reverse(..) => dec::ControlSequence::Decrara.key(),
                    RectOp::Extent(_) => dec::ControlSequence::Decsace.key(),
                },
                params,
            ),
            Ev::Mode {
                op: ModeOp::Keypad(k),
                ..
            } => Ev::Esc(
                vec![],
                match k {
                    Keypad::Application => EscFinal::Deckpam.byte(),
                    Keypad::Numeric => EscFinal::Deckpnm.byte(),
                },
            ),
            Ev::Mode { op, params } => csi_syntax(
                match op {
                    ModeOp::Set(Kind::Ansi, _) => ControlSequence::Sm.key(),
                    ModeOp::Reset(Kind::Ansi, _) => ControlSequence::Rm.key(),
                    ModeOp::Set(Kind::Private, _) => dec::ControlSequence::Decset.key(),
                    ModeOp::Reset(Kind::Private, _) => dec::ControlSequence::Decrst.key(),
                    ModeOp::Save(_) => xterm::ControlSequence::Xtsave.key(),
                    ModeOp::Restore(_) => xterm::ControlSequence::Xtrestore.key(),
                    ModeOp::Keypad(_) => unreachable!(),
                },
                params,
            ),
            Ev::MultiCursor { params, .. } => {
                csi_syntax(kitty::ControlSequence::MultipleCursors.key(), params)
            }
            Ev::Scroll { function, params } => csi_syntax(function.key(), params),
            Ev::Keyboard { function, params } => csi_syntax(function.key(), params),
            Ev::Graphics(control, payload) => {
                let mut data = vec![b'G'];
                data.extend(control);
                if let Some(payload) = payload {
                    data.push(b';');
                    data.extend(payload);
                }
                Ev::Apc(data)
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
                mode::from_esc(intermediates, final_byte).is_some(),
                index::from_esc(intermediates, final_byte).is_some(),
                tab::from_esc(intermediates, final_byte).is_some(),
                terminal::from_esc(intermediates, final_byte).is_some(),
            ];
            assert!(
                claims.iter().filter(|&&c| c).count() <= 1,
                "{intermediates:?} {final_byte:#x}"
            );
        }
    }
    // CSI の機能の関数。CSI に型を割り当てる機能を足したら、ここにも足す。
    let mut params = Vec::new();
    for input in [
        &b"\x1b[0m"[..],
        b"\x1b[5m",
        b"\x1b[6m",
        b"\x1b[0;5m",
        b"\x1b[2m",
        b"\x1b[30m",
        b"\x1b[1;2m",
    ] {
        let mut parser = Parser::new();
        let mut rec = CsiParams::default();
        parser.advance(&mut rec, input);
        params.push(rec.0.expect("CSI"));
    }
    params.push(Params::default());
    for marker in [None, Some(b'?'), Some(b'>'), Some(b'<'), Some(b'=')] {
        for intermediates in [&b""[..], b"$", b"#", b" ", b"*", b"+", b"!$", b"$$", b"!#"] {
            for action in 0x40..=0x7E {
                for p in &params {
                    let claims = [
                        erase::from_csi(p, intermediates, marker, action).is_some(),
                        report::from_csi(p, intermediates, marker, action).is_some(),
                        colour_stack::from_csi(p, intermediates, marker, action).is_some(),
                        cursor::from_csi(p, intermediates, marker, action).is_some(),
                        rendition::from_csi(p, intermediates, marker, action).is_some(),
                        rect::from_csi(p, intermediates, marker, action).is_some(),
                        mode::from_csi(p, intermediates, marker, action).is_some(),
                        multi_cursor::from_csi(p, intermediates, marker, action).is_some(),
                        scroll::from_csi(p, intermediates, marker, action).is_some(),
                        edit::from_csi(p, intermediates, marker, action).is_some(),
                        tab::from_csi(p, intermediates, marker, action).is_some(),
                        repeat::from_csi(p, intermediates, marker, action).is_some(),
                        keyboard::from_csi(p, intermediates, marker, action).is_some(),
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
            index::from_control(byte).is_some(),
            terminal::from_control(byte).is_some(),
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
        b"1;x",
        b"2",
        b"22;?text",
        b"66;s=2;a",
        b"99;;x",
        b"5522",
        b"",
    ] {
        let claims = [
            prompt::from_osc(data, true).is_some(),
            colour::from_osc(data, true).is_some(),
            colour_stack::from_osc(data, true).is_some(),
            clipboard::from_osc(data, true).is_some(),
            notification::from_osc(data, true).is_some(),
            title::from_osc(data, true).is_some(),
            pointer_shape::from_osc(data, true).is_some(),
            text_sizing::from_osc(data, true).is_some(),
            program_status::from_osc(data, true).is_some(),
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
                    edit::from_csi(&params, intermediates, marker, action).is_some(),
                    tab::from_csi(&params, intermediates, marker, action).is_some(),
                    repeat::from_csi(&params, intermediates, marker, action).is_some(),
                    scroll::from_csi(&params, intermediates, marker, action).is_some(),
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
    // 型の無い構文（中間バイト付きの SGR）
    assert_eq!(
        decode_all_splits(b"\x1b[1;38:5:196$m"),
        vec![Ev::Csi {
            params: vec![vec![1], vec![38, 5, 196]],
            inter: b"$".to_vec(),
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
        decode_all_splits(b"\x1b]9;t\x07"),
        vec![Ev::Osc(b"9;t".to_vec(), true)]
    );
    assert_eq!(
        decode_all_splits(b"\x1b]9;t\x1b\\x"),
        vec![Ev::Osc(b"9;t".to_vec(), false), Ev::Print('x')]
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
        decode_all_splits(b"\x1b_Xa=q\x1b\\\x1b_\x1b\\"),
        vec![Ev::Apc(b"Xa=q".to_vec()), Ev::Apc(vec![])]
    );
}

#[test]
fn kitty_graphics_is_typed() {
    assert_eq!(
        decode_all_splits(b"\x1b_Ga=q\x1b\\\x1b_Ga=T,f=100;iVBO;Rw==\x1b\\\x1b_G\x1b\\"),
        vec![
            Ev::Graphics(b"a=q".to_vec(), None),
            Ev::Graphics(b"a=T,f=100".to_vec(), Some(b"iVBO;Rw==".to_vec())),
            Ev::Graphics(vec![], None),
        ]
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
    decoder.advance(&mut rec, b"\x1b]9;abcdefgh\x07");
    assert_eq!(rec.0, vec![Ev::Osc(b"9;ab".to_vec(), true)]);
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

// ---- SGR・矩形・モード・追加のカーソル・unscroll ----

fn ps(params: &[&[u32]]) -> Vec<Vec<u32>> {
    params.iter().map(|p| p.to_vec()).collect()
}

fn raw_csi(params: &[&[u32]], inter: &[u8], marker: Option<u8>, action: u8) -> Ev {
    Ev::Csi {
        params: ps(params),
        inter: inter.to_vec(),
        marker,
        action,
    }
}

#[test]
fn rendition_attributes() {
    use Attribute as A;
    assert_eq!(
        decode_all_splits(b"\x1b[m\x1b[;1m\x1b[38;9;1;4:7;21;4:0;4m"),
        vec![
            Ev::Rendition {
                attributes: vec![A::Reset],
                params: vec![],
            },
            Ev::Rendition {
                attributes: vec![A::Reset, A::Bold],
                params: ps(&[&[0], &[1]]),
            },
            Ev::Rendition {
                // `38;9` は 9 を読み捨てる
                attributes: vec![
                    A::Bold,
                    A::Underline(UnderlineStyle::Other(7)),
                    A::Underline(UnderlineStyle::Double),
                    A::Underline(UnderlineStyle::None),
                    A::Underline(UnderlineStyle::Single),
                ],
                params: ps(&[&[38], &[9], &[1], &[4, 7], &[21], &[4, 0], &[4]]),
            },
        ]
    );
    assert_eq!(
        decode_all_splits(b"\x1b[38:2::1:2:3;48;5;300;58;5;9;3m\x1b[91;107;59;39;49;221;222;99m"),
        vec![
            Ev::Rendition {
                attributes: vec![
                    A::Foreground(Colour::Rgb(1, 2, 3)),
                    A::UnderlineColour(Colour::Indexed(9)),
                    A::Italic,
                ],
                params: ps(&[
                    &[38, 2, 0, 1, 2, 3],
                    &[48],
                    &[5],
                    &[300],
                    &[58],
                    &[5],
                    &[9],
                    &[3]
                ]),
            },
            Ev::Rendition {
                attributes: vec![
                    A::Foreground(Colour::Indexed(9)),
                    A::Background(Colour::Indexed(15)),
                    A::UnderlineColour(Colour::Default),
                    A::Foreground(Colour::Default),
                    A::Background(Colour::Default),
                    A::NotBold,
                    A::NotFaint,
                ],
                params: ps(&[&[91], &[107], &[59], &[39], &[49], &[221], &[222], &[99]]),
            },
        ]
    );
    // `;` 形式の数が足りない色・`:` 形式の 4 つの RGB・番号の色
    assert_eq!(
        decode_all_splits(b"\x1b[38:2:4:5:6;48:5:7;38;2;1;2m"),
        vec![Ev::Rendition {
            attributes: vec![
                A::Foreground(Colour::Rgb(4, 5, 6)),
                A::Background(Colour::Indexed(7)),
            ],
            params: ps(&[&[38, 2, 4, 5, 6], &[48, 5, 7], &[38], &[2], &[1], &[2]]),
        }]
    );
}

#[test]
fn rendition_with_marker_or_intermediate_stays_raw() {
    assert_eq!(
        decode_all_splits(b"\x1b[>4m\x1b[1$m\x1b[1!$m"),
        vec![
            raw_csi(&[&[4]], b"", Some(b'>'), b'm'),
            raw_csi(&[&[1]], b"$", None, b'm'),
            raw_csi(&[&[1]], b"!$", None, b'm'),
        ]
    );
}

#[test]
fn rect_commands() {
    use rect::{Area, Extent};
    use Attribute as A;
    let area = |top, left, bottom, right| Area {
        top,
        left,
        bottom,
        right,
    };
    assert_eq!(
        decode_all_splits(
            b"\x1b[1;2;3;4;7;38;9;1$r\x1b[0;0;0;0$t\x1b[1;1;1;1;38;9;1$t\x1b[*x\x1b[2*x\x1b[3*x"
        ),
        vec![
            Ev::Rect {
                op: RectOp::Change(area(1, 2, Some(3), Some(4)), vec![A::Inverse, A::Bold]),
                params: ps(&[&[1], &[2], &[3], &[4], &[7], &[38], &[9], &[1]]),
            },
            Ev::Rect {
                op: RectOp::Reverse(area(1, 1, None, None), vec![A::Reset]),
                params: ps(&[&[0], &[0], &[0], &[0]]),
            },
            Ev::Rect {
                // DECRARA は `38;9` の 9 を読み捨てない
                op: RectOp::Reverse(area(1, 1, Some(1), Some(1)), vec![A::CrossedOut, A::Bold]),
                params: ps(&[&[1], &[1], &[1], &[1], &[38], &[9], &[1]]),
            },
            Ev::Rect {
                op: RectOp::Extent(Extent::Stream),
                params: vec![],
            },
            Ev::Rect {
                op: RectOp::Extent(Extent::Rectangle),
                params: ps(&[&[2]]),
            },
            raw_csi(&[&[3]], b"*", None, b'x'),
        ]
    );
    assert_eq!(
        decode_all_splits(b"\x1b[?1$r\x1b[1!$t\x1b[$x"),
        vec![
            raw_csi(&[&[1]], b"$", Some(b'?'), b'r'),
            raw_csi(&[&[1]], b"!$", None, b't'),
            raw_csi(&[], b"$", None, b'x'),
        ]
    );
}

#[test]
fn mode_commands() {
    use PrivateMode as P;
    assert_eq!(
        decode_all_splits(b"\x1b[?1;25:1;9999h\x1b[4;20;25l\x1b[?s\x1b[?1000;1049r\x1b=\x1b>"),
        vec![
            Ev::Mode {
                op: ModeOp::Set(
                    Kind::Private,
                    vec![
                        Mode::Private(P::CursorKeys),
                        Mode::Private(P::CursorVisible),
                        Mode::Private(P::Other(9999)),
                    ]
                ),
                params: ps(&[&[1], &[25, 1], &[9999]]),
            },
            Ev::Mode {
                op: ModeOp::Reset(
                    Kind::Ansi,
                    vec![
                        Mode::Ansi(AnsiMode::Insert),
                        Mode::Ansi(AnsiMode::LinefeedNewline),
                        Mode::Ansi(AnsiMode::Other(25)),
                    ]
                ),
                params: ps(&[&[4], &[20], &[25]]),
            },
            Ev::Mode {
                op: ModeOp::Save(None),
                params: vec![],
            },
            Ev::Mode {
                op: ModeOp::Restore(Some(vec![
                    Mode::Private(P::NormalMouse),
                    Mode::Private(P::AlternateScreenSaveCursor),
                ])),
                params: ps(&[&[1000], &[1049]]),
            },
            Ev::Mode {
                op: ModeOp::Keypad(Keypad::Application),
                params: vec![],
            },
            Ev::Mode {
                op: ModeOp::Keypad(Keypad::Numeric),
                params: vec![],
            },
        ]
    );
    // 印・中間バイトの違うもの、中間バイト付きの ESC（SCOSC・DECSTBM は、型を割り当てた別の機能）
    assert_eq!(
        decode_all_splits(b"\x1b[>1h\x1b[?1!h\x1b[?1$h\x1b[s\x1b[r\x1b[>s\x1b#="),
        vec![
            raw_csi(&[&[1]], b"", Some(b'>'), b'h'),
            raw_csi(&[&[1]], b"!", Some(b'?'), b'h'),
            raw_csi(&[&[1]], b"$", Some(b'?'), b'h'),
            Ev::Cursor(cursor::Command::SaveSco),
            Ev::Scroll {
                function: scroll::Function::SetRegion(scroll::Region {
                    top: 1,
                    bottom: None,
                }),
                params: vec![],
            },
            raw_csi(&[], b"", Some(b'>'), b's'),
            Ev::Esc(b"#".to_vec(), b'='),
        ]
    );
}

/// モードの番号の表。番号はリテラルで書く（規格の値を誤って変えたら見つけられるように）。
#[test]
fn mode_numbers() {
    use PrivateMode as P;
    let private = [
        (1, P::CursorKeys),
        (6, P::Origin),
        (7, P::AutoWrap),
        (9, P::X10Mouse),
        (12, P::BlinkingCursor),
        (25, P::CursorVisible),
        (45, P::ReverseWraparound),
        (47, P::AlternateScreen),
        (66, P::Keypad),
        (1000, P::NormalMouse),
        (1002, P::ButtonEventMouse),
        (1003, P::AnyEventMouse),
        (1004, P::FocusEvent),
        (1005, P::Utf8Mouse),
        (1006, P::SgrMouse),
        (1015, P::UrxvtMouse),
        (1016, P::SgrPixelsMouse),
        (1047, P::AlternateScreenClear),
        (1048, P::SaveCursor),
        (1049, P::AlternateScreenSaveCursor),
        (2004, P::BracketedPaste),
        (2026, P::SynchronizedOutput),
        (5522, P::ClipboardPasteEvents),
    ];
    for (n, m) in private {
        assert_eq!(P::from_number(n), m, "{n}");
        assert_eq!(m.number(), n, "{m:?}");
        assert_eq!(Mode::from_number(Kind::Private, n), Mode::Private(m));
    }
    for (n, m) in [(4, AnsiMode::Insert), (20, AnsiMode::LinefeedNewline)] {
        assert_eq!(AnsiMode::from_number(n), m);
        assert_eq!(m.number(), n);
    }
    for n in [0, 2, 4, 20, 1001, 4294967295] {
        assert_eq!(P::from_number(n), P::Other(n));
        assert_eq!(P::Other(n).number(), n);
    }
    for n in [0, 1, 25, 4294967295] {
        assert_eq!(AnsiMode::from_number(n), AnsiMode::Other(n));
    }
}

#[test]
fn multi_cursor_commands() {
    use multi_cursor::{ColourTarget, CursorColour, Function as F, Shape, Target as T};
    assert_eq!(
        decode_all_splits(b"\x1b[> q\x1b[>1;2:1:2:3;0;4;4:1:1:2:2:9;7:1 q\x1b[>29:5 q"),
        vec![
            Ev::MultiCursor {
                function: F::QuerySupport,
                targets: vec![],
                params: vec![],
            },
            Ev::MultiCursor {
                function: F::Place(Some(Shape::Block)),
                targets: vec![
                    T::Point { row: 1, column: 2 },
                    T::MainCursor,
                    T::Screen,
                    T::Rectangle {
                        top: 1,
                        left: 1,
                        bottom: 2,
                        right: 2
                    },
                ],
                params: ps(&[
                    &[1],
                    &[2, 1, 2, 3],
                    &[0],
                    &[4],
                    &[4, 1, 1, 2, 2, 9],
                    &[7, 1]
                ]),
            },
            Ev::MultiCursor {
                function: F::Place(Some(Shape::FollowMain)),
                targets: vec![],
                params: ps(&[&[29, 5]]),
            },
        ]
    );
    assert_eq!(
        decode_all_splits(b"\x1b[>0;2:1:1 q\x1b[>30;2:1:2:3 q\x1b[>40;1 q\x1b[>100 q\x1b[>101;4 q"),
        vec![
            Ev::MultiCursor {
                function: F::Place(None),
                targets: vec![T::Point { row: 1, column: 1 }],
                params: ps(&[&[0], &[2, 1, 1]]),
            },
            Ev::MultiCursor {
                function: F::SetColour {
                    target: ColourTarget::Text,
                    colour: CursorColour::Rgb(1, 2, 3),
                },
                targets: vec![],
                params: ps(&[&[30], &[2, 1, 2, 3]]),
            },
            Ev::MultiCursor {
                function: F::SetColour {
                    target: ColourTarget::Cursor,
                    colour: CursorColour::Special,
                },
                targets: vec![],
                params: ps(&[&[40], &[1]]),
            },
            Ev::MultiCursor {
                function: F::QueryCursors,
                targets: vec![],
                params: ps(&[&[100]]),
            },
            Ev::MultiCursor {
                // 問い合わせの後の欄は座標として読まない
                function: F::QueryColours,
                targets: vec![],
                params: ps(&[&[101], &[4]]),
            },
        ]
    );
    // 知らない値・読めない色・印の無いもの（DECSCUSR）・中間バイトが 2 つ
    assert_eq!(
        decode_all_splits(b"\x1b[>7 q\x1b[>40;5:300 q\x1b[>30 q\x1b[2 q\x1b[>! q"),
        vec![
            raw_csi(&[&[7]], b" ", Some(b'>'), b'q'),
            raw_csi(&[&[40], &[5, 300]], b" ", Some(b'>'), b'q'),
            raw_csi(&[&[30]], b" ", Some(b'>'), b'q'),
            Ev::CursorStyle {
                appearance: Some(Appearance {
                    shape: cursor::Shape::Block,
                    blinking: false,
                }),
                params: ps(&[&[2]]),
            },
            raw_csi(&[], b"! ", Some(b'>'), b'q'),
        ]
    );
}

#[test]
fn multi_cursor_replies() {
    use multi_cursor::{Capability as C, CursorColour, Shape};
    let mut out = Vec::new();
    multi_cursor::write_support(
        &mut out,
        &[
            C::Block,
            C::Beam,
            C::Underline,
            C::FollowMain,
            C::TextColour,
            C::CursorColour,
            C::QueryCursors,
            C::QueryColours,
        ],
    );
    assert_eq!(out, b"\x1b[>1;2;3;29;30;40;100;101 q");
    out.clear();
    multi_cursor::write_cursors(&mut out, [(Shape::Block, 1, 2), (Shape::FollowMain, 3, 4)]);
    assert_eq!(out, b"\x1b[>100;1:2:1:2;29:2:3:4 q");
    out.clear();
    multi_cursor::write_cursors(&mut out, [(Shape::Beam, 1, 1), (Shape::Underline, 2, 2)]);
    assert_eq!(out, b"\x1b[>100;2:2:1:1;3:2:2:2 q");
    out.clear();
    multi_cursor::write_cursors(&mut out, []);
    assert_eq!(out, b"\x1b[>100 q");
    out.clear();
    multi_cursor::write_colours(
        &mut out,
        CursorColour::Rgb(1, 2, 3),
        CursorColour::Indexed(9),
    );
    assert_eq!(out, b"\x1b[>101;30:2:1:2:3;40:5:9 q");
    out.clear();
    multi_cursor::write_colours(&mut out, CursorColour::Special, CursorColour::Unset);
    assert_eq!(out, b"\x1b[>101;30:1;40:0 q");
}

#[test]
fn unscroll_commands() {
    use scroll::Function::Unscroll;
    assert_eq!(
        decode_all_splits(b"\x1b[+T\x1b[0+T\x1b[5:1+T\x1b[1;2+T\x1b[1$T\x1b[?1+T"),
        vec![
            Ev::Scroll {
                function: Unscroll(1),
                params: vec![],
            },
            Ev::Scroll {
                function: Unscroll(1),
                params: ps(&[&[0]]),
            },
            Ev::Scroll {
                function: Unscroll(5),
                params: ps(&[&[5, 1]]),
            },
            raw_csi(&[&[1], &[2]], b"+", None, b'T'),
            raw_csi(&[&[1]], b"$", None, b'T'),
            raw_csi(&[&[1]], b"+", Some(b'?'), b'T'),
        ]
    );
}

// ---- kitty のキーボードのフラグ・マウスの報告 ----

#[test]
fn keyboard_commands() {
    use keyboard::{Function as F, SetMode};
    let k = |function, params| Ev::Keyboard { function, params };
    assert_eq!(
        decode_all_splits(
            b"\x1b[>u\x1b[>1;2u\x1b[>3:5u\x1b[<u\x1b[<0u\x1b[<7u\x1b[=5u\x1b[=5;0u\x1b[=5;2u\x1b[=5:9;3:1u\x1b[=1;4u\x1b[=u\x1b[?u\x1b[?5u\x1b[>1 u\x1b[u\x1b[>4294967295u"
        ),
        vec![
            k(F::Push { flags: 0 }, vec![]),
            k(F::Push { flags: 1 }, ps(&[&[1], &[2]])),
            k(F::Push { flags: 3 }, ps(&[&[3, 5]])),
            k(F::Pop { count: 1 }, vec![]),
            k(F::Pop { count: 1 }, ps(&[&[0]])),
            k(F::Pop { count: 7 }, ps(&[&[7]])),
            k(
                F::Set {
                    flags: 5,
                    mode: SetMode::Replace
                },
                ps(&[&[5]])
            ),
            k(
                F::Set {
                    flags: 5,
                    mode: SetMode::Replace
                },
                ps(&[&[5], &[0]])
            ),
            k(
                F::Set {
                    flags: 5,
                    mode: SetMode::Set
                },
                ps(&[&[5], &[2]])
            ),
            k(
                F::Set {
                    flags: 5,
                    mode: SetMode::Reset
                },
                ps(&[&[5, 9], &[3, 1]])
            ),
            // 定義に無い mode は型にしない
            raw_csi(&[&[1], &[4]], b"", Some(b'='), b'u'),
            k(
                F::Set {
                    flags: 0,
                    mode: SetMode::Replace
                },
                vec![]
            ),
            k(F::Query, vec![]),
            k(F::Query, ps(&[&[5]])),
            // 中間バイトが付いたものと、印の無い `CSI u`（SCORC）は別のもの
            raw_csi(&[&[1]], b" ", Some(b'>'), b'u'),
            Ev::Cursor(cursor::Command::RestoreSco),
            // 対応しないビットも書かれたまま渡す（捨てるのは端末本体）
            k(F::Push { flags: 4294967295 }, ps(&[&[4294967295]])),
        ]
    );
}

#[test]
fn keyboard_flags_reply() {
    let mut out = Vec::new();
    keyboard::write_flags(&mut out, 0);
    keyboard::write_flags(&mut out, 31);
    assert_eq!(out, b"\x1b[?0u\x1b[?31u");
}

#[test]
fn mouse_reports() {
    use mouse::{Action, Button, Format, Modifiers, Report};
    let r = |button, action, x, y| Report {
        button,
        action,
        modifiers: Modifiers::default(),
        x,
        y,
    };
    let write = |format, report: Report| {
        let mut out = Vec::new();
        let ok = mouse::write_report(&mut out, format, &report);
        assert_eq!(ok, !out.is_empty());
        out
    };
    use Action::*;
    use Button::{Button1, Button2, Button3, Button4, Button5, Button7, Button8, Button9};
    use Format::*;
    // 既定の書き方
    assert_eq!(write(Normal, r(Button1, Press, 1, 1)), b"\x1b[M !!");
    assert_eq!(write(Normal, r(Button3, Press, 10, 5)), b"\x1b[M\"*%");
    assert_eq!(write(Normal, r(Button2, Release, 1, 1)), b"\x1b[M#!!");
    // 離したときは下位の 2 ビットを 3 にし、128 は残す
    assert_eq!(write(Normal, r(Button8, Release, 1, 1)), b"\x1b[M\xa3!!");
    assert_eq!(write(Normal, r(Button9, Release, 1, 1)), b"\x1b[M\xa3!!");
    assert_eq!(write(Normal, r(Button9, Press, 1, 1)), b"\x1b[M\xa1!!");
    assert_eq!(
        write(Normal, r(Button::Release, Motion, 4, 2)),
        b"\x1b[MC$\""
    );
    assert_eq!(write(Normal, r(Button5, Release, 1, 1)), b"\x1b[Ma!!");
    // 1 バイトに収まる最後の位置は 223。あふれる値も書かない
    assert_eq!(
        write(Normal, r(Button1, Press, 223, 223)),
        b"\x1b[M \xff\xff"
    );
    assert_eq!(write(Normal, r(Button1, Press, 224, 1)), b"");
    assert_eq!(write(Normal, r(Button1, Press, 1, 224)), b"");
    assert_eq!(write(Normal, r(Button1, Press, u64::MAX - 31, 1)), b"");
    assert_eq!(write(Normal, r(Button1, Press, u64::MAX, 1)), b"");
    // SGR
    assert_eq!(write(Sgr, r(Button1, Press, 5, 3)), b"\x1b[<0;5;3M");
    assert_eq!(write(Sgr, r(Button3, Release, 5, 3)), b"\x1b[<2;5;3m");
    assert_eq!(write(Sgr, r(Button9, Release, 1, 1)), b"\x1b[<129;1;1m");
    assert_eq!(write(Sgr, r(Button1, Motion, 4, 2)), b"\x1b[<32;4;2M");
    assert_eq!(
        write(Sgr, r(Button::Release, Motion, 4, 2)),
        b"\x1b[<35;4;2M"
    );
    // ホイールは、起きたことを見ない
    assert_eq!(write(Sgr, r(Button4, Release, 1, 1)), b"\x1b[<64;1;1M");
    assert_eq!(write(Sgr, r(Button7, Motion, 1, 1)), b"\x1b[<67;1;1M");
    assert_eq!(
        write(Sgr, r(Button1, Press, 0, u64::MAX)),
        b"\x1b[<0;0;18446744073709551615M"
    );
    // 修飾キー
    let mut m = r(Button8, Motion, 3, 2);
    m.modifiers = Modifiers {
        shift: true,
        meta: true,
        control: true,
    };
    assert_eq!(write(Sgr, m), b"\x1b[<188;3;2M");
    assert_eq!(write(Normal, m), b"\x1b[M\xdc#\"");
    m.modifiers = Modifiers {
        shift: false,
        meta: true,
        control: false,
    };
    assert_eq!(write(Sgr, m), b"\x1b[<168;3;2M");
}

#[test]
fn mouse_leave_report() {
    let mut out = Vec::new();
    mouse::write_leave(&mut out);
    assert_eq!(out, b"\x1b[<163;0;0M");
}
#[test]
fn clipboard_and_notification_osc_are_typed() {
    let events = decode_all_splits(
        b"\x1b]52;c;?\x07\x1b]5522;type=read;Lg==\x1b\\\x1b]99;i=1;hi\x07\x1b]052;c;?\x07\x1b]5522\x07",
    );
    let kinds: Vec<(&str, Vec<u8>, bool)> = events
        .iter()
        .map(|e| match e {
            Ev::Clipboard { data, bell, .. } => ("clipboard", data.clone(), *bell),
            Ev::Notification { data, bell, .. } => ("notification", data.clone(), *bell),
            Ev::Osc(data, bell) => ("raw", data.clone(), *bell),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("clipboard", b"52;c;?".to_vec(), true),
            ("clipboard", b"5522;type=read;Lg==".to_vec(), false),
            ("notification", b"99;i=1;hi".to_vec(), true),
            // 先頭が `0` の Ps は型を割り当てない
            ("raw", b"052;c;?".to_vec(), true),
            ("clipboard", b"5522".to_vec(), true),
        ]
    );
}

#[test]
fn title_pointer_text_sizing_and_program_status_osc_are_typed() {
    let events = decode_all_splits(
        b"\x1b]0;a\x07\x1b]1;b\x1b\\\x1b]2\x07\x1b]02;x\x07\x1b]22;>wait\x07\x1b]022;x\x07\x1b]66;s=2;ab\x1b\\\x1b]66\x07\x1b]7501;?\x07\x1b]07501;?\x07\x1b]3;x\x07\x1b]9999;x\x07",
    );
    let kinds: Vec<(&str, Vec<u8>, bool, String)> = events
        .iter()
        .map(|e| match e {
            Ev::TypedOsc {
                kind,
                data,
                bell,
                value,
            } => (*kind, data.clone(), *bell, value.clone()),
            Ev::Osc(data, bell) => ("raw", data.clone(), *bell, String::new()),
            other => panic!("{other:?}"),
        })
        .collect();
    let s = |v: &str| v.to_string();
    assert_eq!(
        kinds,
        vec![
            (
                "title",
                b"0;a".to_vec(),
                true,
                s("IconNameAndWindowTitle Some([97])")
            ),
            ("title", b"1;b".to_vec(), false, s("IconName Some([98])")),
            ("title", b"2".to_vec(), true, s("WindowTitle None")),
            // 先頭が `0` の Ps は型を割り当てない
            ("raw", b"02;x".to_vec(), true, s("")),
            (
                "pointer",
                b"22;>wait".to_vec(),
                true,
                s("Some(Push(Names { rest: \"wait\" }))")
            ),
            ("raw", b"022;x".to_vec(), true, s("")),
            (
                "text sizing",
                b"66;s=2;ab".to_vec(),
                false,
                s("Some(SizedText { scale: 2, width: 0, numerator: 0, denominator: 0, vertical: Top, horizontal: Left, text: \"ab\" })")
            ),
            ("text sizing", b"66".to_vec(), true, s("None")),
            ("status", b"7501;?".to_vec(), true, s("Some(Query)")),
            ("raw", b"07501;?".to_vec(), true, s("")),
            ("raw", b"3;x".to_vec(), true, s("")),
            ("raw", b"9999;x".to_vec(), true, s("")),
        ]
    );
}

#[test]
fn drag_and_drop_and_file_transfer_osc_are_typed() {
    let events = decode_all_splits(
        b"\x1b]72;t=q\x07\x1b]72\x1b\\\x1b]5113;ac=finish;id=a\x07\x1b]072;t=q\x07\x1b]5113\x1b\\",
    );
    let kinds: Vec<(Vec<u8>, bool, String)> = events
        .iter()
        .map(|e| match e {
            Ev::TypedOsc {
                data, bell, value, ..
            } => (data.clone(), *bell, value.clone()),
            Ev::Osc(data, bell) => (data.clone(), *bell, "raw".into()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(kinds.len(), 5);
    assert_eq!(kinds[0].0, b"72;t=q");
    assert!(kinds[0].1);
    assert!(kinds[0].2.starts_with("Some(Packet"));
    // `;` が無いものも型を割り当て、中身は読まない
    assert_eq!(
        (kinds[1].0.as_slice(), kinds[1].1, kinds[1].2.as_str()),
        (&b"72"[..], false, "None")
    );
    assert_eq!(kinds[2].2, r#"Some(Finish { id: "a" })"#);
    // 先頭が `0` の Ps は型を割り当てない
    assert_eq!(kinds[3], (b"072;t=q".to_vec(), true, "raw".to_string()));
    assert_eq!(kinds[4], (b"5113".to_vec(), false, "None".to_string()));
}

// ---- 挿入・削除・消去の文字・スクロール・余白・タブ・繰り返し・カーソルの形・行送り・端末そのもの ----

/// 数を取る機能の、省略・0・大きい値・複数指定・サブパラメーターの読み方。
///
/// `single_only` は、パラメーターが 2 つ以上のものを命令にしない機能（SU・SD）。
fn count_cases(final_byte: u8, single_only: bool, make: impl Fn(u32, Vec<Vec<u32>>) -> Ev) {
    let f = char::from(final_byte);
    // 省略したパラメーターは、パーサーが 0 にして渡す
    let cases: &[(String, u32, &[&[u32]])] = &[
        (format!("\x1b[{f}"), 1, &[]),
        (format!("\x1b[0{f}"), 1, &[&[0]]),
        (format!("\x1b[;{f}"), 1, &[&[0], &[0]]),
        (format!("\x1b[3{f}"), 3, &[&[3]]),
        (format!("\x1b[4294967295{f}"), 4294967295, &[&[4294967295]]),
        (format!("\x1b[99999999999{f}"), 4294967295, &[&[4294967295]]),
        // 2 つ目以降のパラメーターとサブパラメーターは読み捨てる
        (format!("\x1b[2;9{f}"), 2, &[&[2], &[9]]),
        (format!("\x1b[0;9{f}"), 1, &[&[0], &[9]]),
        (format!("\x1b[5:7{f}"), 5, &[&[5, 7]]),
        (format!("\x1b[;5{f}"), 1, &[&[0], &[5]]),
    ];
    for (input, count, params) in cases {
        if single_only && params.len() > 1 {
            continue;
        }
        assert_eq!(
            decode_all_splits(input.as_bytes()),
            vec![make(*count, ps(params))],
            "{input:?}"
        );
    }
}

#[test]
fn insert_and_delete_values() {
    use edit::Function as F;
    let edit = |function, params| Ev::Edit { function, params };
    count_cases(b'@', false, |n, p| edit(F::InsertCharacters(n), p));
    count_cases(b'P', false, |n, p| edit(F::DeleteCharacters(n), p));
    count_cases(b'L', false, |n, p| edit(F::InsertLines(n), p));
    count_cases(b'M', false, |n, p| edit(F::DeleteLines(n), p));
}

#[test]
fn erase_characters_values() {
    count_cases(b'X', false, |n, params| Ev::Erase {
        function: Function::Characters(n),
        params,
    });
}

#[test]
fn scroll_up_and_down_values() {
    use scroll::Function as F;
    let scroll = |function, params| Ev::Scroll { function, params };
    count_cases(b'S', true, |n, p| scroll(F::Up(n), p));
    count_cases(b'T', true, |n, p| scroll(F::Down(n), p));
}

/// パラメーターが 2 つ以上の SU・SD・unscroll は、型を割り当てない（端末は何もしない）。
#[test]
fn scroll_with_more_than_one_param_stays_raw() {
    assert_eq!(
        decode_all_splits(b"\x1b[2;9S\x1b[1;2T\x1b[;S\x1b[5;T\x1b[1;2+T"),
        vec![
            raw_csi(&[&[2], &[9]], b"", None, b'S'),
            raw_csi(&[&[1], &[2]], b"", None, b'T'),
            raw_csi(&[&[0], &[0]], b"", None, b'S'),
            raw_csi(&[&[5], &[0]], b"", None, b'T'),
            raw_csi(&[&[1], &[2]], b"+", None, b'T'),
        ]
    );
}

#[test]
fn scroll_region_values() {
    use scroll::{Function::SetRegion, Region};
    let region = |top, bottom| SetRegion(Region { top, bottom });
    type Case = (&'static [u8], scroll::Function, &'static [&'static [u32]]);
    let cases: &[Case] = &[
        (b"\x1b[r", region(1, None), &[]),
        (b"\x1b[0;0r", region(1, None), &[&[0], &[0]]),
        (b"\x1b[;r", region(1, None), &[&[0], &[0]]),
        (b"\x1b[3r", region(3, None), &[&[3]]),
        (b"\x1b[;4r", region(1, Some(4)), &[&[0], &[4]]),
        (b"\x1b[2;5r", region(2, Some(5)), &[&[2], &[5]]),
        (b"\x1b[5;2r", region(5, Some(2)), &[&[5], &[2]]),
        (b"\x1b[2;0r", region(2, None), &[&[2], &[0]]),
        (
            b"\x1b[2;99999999999r",
            region(2, Some(4294967295)),
            &[&[2], &[4294967295]],
        ),
        // 3 つ目以降のパラメーターとサブパラメーターは読み捨てる
        (b"\x1b[2;5;7r", region(2, Some(5)), &[&[2], &[5], &[7]]),
        (b"\x1b[2:9;5:9r", region(2, Some(5)), &[&[2, 9], &[5, 9]]),
    ];
    for &(input, function, params) in cases {
        assert_eq!(
            decode_all_splits(input),
            vec![Ev::Scroll {
                function,
                params: ps(params),
            }],
            "{input:?}"
        );
    }
}

#[test]
fn tab_stop_commands() {
    use tab::Scope;
    let clear = |scope, params: &[&[u32]]| Ev::Tab {
        op: TabOp::Clear(scope),
        params: ps(params),
    };
    assert_eq!(
        decode_all_splits(
            b"\x1bH\x1b[g\x1b[0g\x1b[3g\x1b[1g\x1b[2g\x1b[4g\x1b[5g\x1b[99g\x1b[4294967295g\x1b[3;1g\x1b[0:3g\x1b[;3g"
        ),
        vec![
            Ev::Tab {
                op: TabOp::Set,
                params: vec![]
            },
            clear(Scope::AtCursor, &[]),
            clear(Scope::AtCursor, &[&[0]]),
            clear(Scope::All, &[&[3]]),
            clear(Scope::Other(1), &[&[1]]),
            clear(Scope::Other(2), &[&[2]]),
            clear(Scope::Other(4), &[&[4]]),
            clear(Scope::Other(5), &[&[5]]),
            clear(Scope::Other(99), &[&[99]]),
            clear(Scope::Other(4294967295), &[&[4294967295]]),
            // 2 つ目以降のパラメーターとサブパラメーターは使わない
            clear(Scope::All, &[&[3], &[1]]),
            clear(Scope::AtCursor, &[&[0, 3]]),
            clear(Scope::AtCursor, &[&[0], &[3]]),
        ]
    );
}

#[test]
fn repeat_values() {
    count_cases(b'b', false, |count, params| Ev::Repeat { count, params });
}

#[test]
fn cursor_style_values() {
    use cursor::Shape::{Bar, Block, Underline};
    let style = |appearance: Option<(cursor::Shape, bool)>, params: &[&[u32]]| Ev::CursorStyle {
        appearance: appearance.map(|(shape, blinking)| Appearance { shape, blinking }),
        params: ps(params),
    };
    assert_eq!(
        decode_all_splits(
            b"\x1b[ q\x1b[0 q\x1b[1 q\x1b[2 q\x1b[3 q\x1b[4 q\x1b[5 q\x1b[6 q\x1b[7 q\x1b[99 q\x1b[4294967295 q\x1b[2;9 q\x1b[3:1 q\x1b[;2 q"
        ),
        vec![
            style(Some((Block, true)), &[]),
            style(Some((Block, true)), &[&[0]]),
            style(Some((Block, true)), &[&[1]]),
            style(Some((Block, false)), &[&[2]]),
            style(Some((Underline, true)), &[&[3]]),
            style(Some((Underline, false)), &[&[4]]),
            style(Some((Bar, true)), &[&[5]]),
            style(Some((Bar, false)), &[&[6]]),
            style(None, &[&[7]]),
            style(None, &[&[99]]),
            style(None, &[&[4294967295]]),
            // 2 つ目以降のパラメーターとサブパラメーターは使わない
            style(Some((Block, false)), &[&[2], &[9]]),
            style(Some((Underline, true)), &[&[3, 1]]),
            style(Some((Block, true)), &[&[0], &[2]]),
        ]
    );
}

#[test]
fn cursor_save_and_restore_by_csi() {
    assert_eq!(
        decode_all_splits(b"\x1b[s\x1b[u\x1b7\x1b8"),
        vec![
            Ev::Cursor(cursor::Command::SaveSco),
            Ev::Cursor(cursor::Command::RestoreSco),
            Ev::Cursor(cursor::Command::Save),
            Ev::Cursor(cursor::Command::Restore),
        ]
    );
    // パラメーターが 1 つでもあるものは、命令にしない
    assert_eq!(
        decode_all_splits(b"\x1b[1s\x1b[0u\x1b[;s\x1b[:u"),
        vec![
            raw_csi(&[&[1]], b"", None, b's'),
            raw_csi(&[&[0]], b"", None, b'u'),
            raw_csi(&[&[0], &[0]], b"", None, b's'),
            raw_csi(&[&[0, 0]], b"", None, b'u'),
        ]
    );
}

#[test]
fn index_and_terminal_commands() {
    use index::{Command as I, Control};
    assert_eq!(
        decode_all_splits(b"\x1bD\x1bE\x1bM\x0a\x0b\x0c\x1bH\x1bc\x1b#8\x07"),
        vec![
            Ev::Index(I::Index),
            Ev::Index(I::NextLine),
            Ev::Index(I::ReverseIndex),
            Ev::Index(I::LineFeed(Control::Lf)),
            Ev::Index(I::LineFeed(Control::Vt)),
            Ev::Index(I::LineFeed(Control::Ff)),
            Ev::Tab {
                op: TabOp::Set,
                params: vec![]
            },
            Ev::Terminal(terminal::Command::FullReset),
            Ev::Terminal(terminal::Command::AlignmentTest),
            Ev::Terminal(terminal::Command::Bell),
        ]
    );
}

/// 印や中間バイトの付いたもの、中間バイトの付いた ESC、ほかの終端バイトは、型を割り当てない。
#[test]
fn remaining_commands_with_marker_or_intermediate_stay_raw() {
    assert_eq!(
        decode_all_splits(
            b"\x1b[?2@\x1b[$P\x1b[>1L\x1b[2 M\x1b[?3X\x1b[?2S\x1b[2$T\x1b[>2;4r\x1b[2;4 r\x1b[?3g\x1b[3$g\x1b[?2b\x1b[2 b\x1b[=1 q\x1b[?2 q\x1b[2!q\x1b[2$q\x1b[>s\x1b[ s\x1b[$u\x1b D\x1b#E\x1b#D\x1b!c"
        ),
        vec![
            raw_csi(&[&[2]], b"", Some(b'?'), b'@'),
            raw_csi(&[], b"$", None, b'P'),
            raw_csi(&[&[1]], b"", Some(b'>'), b'L'),
            raw_csi(&[&[2]], b" ", None, b'M'),
            raw_csi(&[&[3]], b"", Some(b'?'), b'X'),
            raw_csi(&[&[2]], b"", Some(b'?'), b'S'),
            raw_csi(&[&[2]], b"$", None, b'T'),
            raw_csi(&[&[2], &[4]], b"", Some(b'>'), b'r'),
            raw_csi(&[&[2], &[4]], b" ", None, b'r'),
            raw_csi(&[&[3]], b"", Some(b'?'), b'g'),
            raw_csi(&[&[3]], b"$", None, b'g'),
            raw_csi(&[&[2]], b"", Some(b'?'), b'b'),
            raw_csi(&[&[2]], b" ", None, b'b'),
            raw_csi(&[&[1]], b" ", Some(b'='), b'q'),
            raw_csi(&[&[2]], b" ", Some(b'?'), b'q'),
            raw_csi(&[&[2]], b"!", None, b'q'),
            raw_csi(&[&[2]], b"$", None, b'q'),
            raw_csi(&[], b"", Some(b'>'), b's'),
            raw_csi(&[], b" ", None, b's'),
            raw_csi(&[], b"$", None, b'u'),
            Ev::Esc(b" ".to_vec(), b'D'),
            Ev::Esc(b"#".to_vec(), b'E'),
            Ev::Esc(b"#".to_vec(), b'D'),
            Ev::Esc(b"!".to_vec(), b'c'),
        ]
    );
}

#[test]
fn raw_osc_ident_reads_the_number_like_register_osc() {
    let osc = |data: &'static [u8]| Raw::Osc {
        data,
        bell_terminated: true,
    };
    assert_eq!(osc(b"777;a;b").osc_ident(), Some((777, &b"a;b"[..])));
    assert_eq!(osc(b"777").osc_ident(), Some((777, &b""[..])));
    assert_eq!(osc(b"777;").osc_ident(), Some((777, &b""[..])));
    // 型を割り当てる OSC と違い、先頭の 0 を許す
    assert_eq!(osc(b"07;x").osc_ident(), Some((7, &b"x"[..])));
    assert_eq!(
        osc(b"4294967295;x").osc_ident(),
        Some((u32::MAX, &b"x"[..]))
    );
    assert_eq!(osc(b"4294967296;x").osc_ident(), None);
    assert_eq!(osc(b";x").osc_ident(), None);
    assert_eq!(osc(b"").osc_ident(), None);
    assert_eq!(osc(b"+7;x").osc_ident(), None);
    assert_eq!(osc(b"7a;x").osc_ident(), None);
    assert_eq!(Raw::Apc { data: b"7;x" }.osc_ident(), None);
}
