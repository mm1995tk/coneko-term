//! アプリが送ったバイト列を Decoder に渡し、Handler に届く命令の種類・順序・引数を確かめる。
//! たとえば `CSI 2 J` が画面消去に振り分けられるところまでを扱う。画面の更新は端末本体のテストで扱う。
//!
//! 各機能の数値の解釈は src の単体テストで調べる。ここでは特に次の境界を検証する。
//! - 各機能のテストでは、入力を分割しても命令の区切りや振り分けが変わらないか。
//! - dispatch では、同じ構文を複数の機能が受理していないか。
//! - parser_consistency では、命令に変換したときに Parser が読んだ情報が失われないか。

mod controls;
mod dispatch;
mod input_and_cursors;
mod osc;
mod parser_consistency;
mod queries;
mod rendition_and_modes;
mod screen;
mod test_inputs;

use coneko_term::codec::command::colour;
use coneko_term::codec::command::colour::stack::Function as StackFunction;
use coneko_term::codec::command::input::keyboard;
use coneko_term::codec::command::mode::{AnsiMode, Keypad, Kind, Mode, PrivateMode};
use coneko_term::codec::command::report::{self, ModeKind, ModeQuery, PositionForm, Query};
use coneko_term::codec::command::screen::cursor::{Appearance, Motion};
use coneko_term::codec::command::screen::erase::{Function, InLine, InPage};
use coneko_term::codec::command::screen::{
    cursor, edit, erase, index, multi_cursor, repeat, scroll, tab,
};
use coneko_term::codec::command::shell::prompt::PromptMark;
use coneko_term::codec::command::shell::{program_status, prompt};
use coneko_term::codec::command::text::charset::{Designation, GraphicSet, LockingShift};
use coneko_term::codec::command::text::rendition::{Attribute, Colour};
use coneko_term::codec::command::text::{charset, rect, rendition, text_sizing};
use coneko_term::codec::command::transfer::clipboard;
use coneko_term::codec::command::window::{notification, pointer_shape, title};
use coneko_term::codec::command::{mode, terminal};
use coneko_term::terminal::decode::{Command, Decoder, Handler, Raw};
use coneko_term::vt::parser::{Params, Parser, Perform};
use terminal_control_functions::dec::{self, EscFinal};
use terminal_control_functions::ecma48::{ControlSequence, CsiKey, IndependentControl, C0, C1};
use terminal_control_functions::{kitty, xterm};

/// 命令が借用している引数や本文をコピーし、次の入力を処理した後でも命令列を比較できるようにする。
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
                colour::stack::Syntax::Csi(params) => Ev::ColourStackCsi {
                    function: c.function,
                    params: groups(params),
                },
                colour::stack::Syntax::Osc { bell_terminated } => Ev::ColourStackOsc {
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
