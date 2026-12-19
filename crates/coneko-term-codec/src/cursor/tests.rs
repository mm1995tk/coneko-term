//! カーソルの命令のテスト。入力と期待値はバイトと数のリテラルで書き、規格の定義の crate の定数を使わない。

use super::*;
use crate::command::{Command as Any, Decoder, Handler};

/// 受け取った命令を、比べやすい形にしたもの。
#[derive(Debug, PartialEq, Eq)]
enum Got {
    /// 移動と位置指定。解釈した移動と、元の機能の終端バイト。
    Move(Motion, u8),
    /// 移動と位置指定を除くカーソルの命令。
    Other(Command<'static>),
    /// 形の命令（DECSCUSR）。
    Style,
    /// カーソルの命令でないもの。
    NotCursor,
}

#[derive(Default)]
struct Rec(Vec<Got>);

impl Handler for Rec {
    fn command(&mut self, command: Any<'_>) {
        self.0.push(match command {
            Any::Cursor(Command::Move(m)) => Got::Move(m.motion, m.function.key().final_byte),
            Any::Cursor(Command::Save) => Got::Other(Command::Save),
            Any::Cursor(Command::Restore) => Got::Other(Command::Restore),
            Any::Cursor(Command::SaveSco) => Got::Other(Command::SaveSco),
            Any::Cursor(Command::RestoreSco) => Got::Other(Command::RestoreSco),
            Any::Cursor(Command::Style(_)) => Got::Style,
            Any::Cursor(Command::Backspace) => Got::Other(Command::Backspace),
            Any::Cursor(Command::Tab) => Got::Other(Command::Tab),
            Any::Cursor(Command::CarriageReturn) => Got::Other(Command::CarriageReturn),
            _ => Got::NotCursor,
        });
    }
}

/// 1 つの命令になる入力を読んだ結果。
fn one(input: &[u8]) -> Got {
    let mut rec = Rec::default();
    Decoder::new().advance(&mut rec, input);
    assert_eq!(rec.0.len(), 1, "{input:?}");
    rec.0.pop().unwrap()
}

#[test]
fn counts_default_to_one_and_keep_large_values() {
    use Motion::*;
    let cases: &[(&[u8], Motion, u8)] = &[
        (b"\x1b[A", Up(1), b'A'),
        (b"\x1b[0A", Up(1), b'A'),
        (b"\x1b[7A", Up(7), b'A'),
        (b"\x1b[4294967295A", Up(4294967295), b'A'),
        (b"\x1b[99999999999A", Up(4294967295), b'A'),
        (b"\x1b[B", Down(1), b'B'),
        (b"\x1b[0B", Down(1), b'B'),
        (b"\x1b[3B", Down(3), b'B'),
        (b"\x1b[e", Down(1), b'e'),
        (b"\x1b[0e", Down(1), b'e'),
        (b"\x1b[3e", Down(3), b'e'),
        (b"\x1b[C", Forward(1), b'C'),
        (b"\x1b[0C", Forward(1), b'C'),
        (b"\x1b[5C", Forward(5), b'C'),
        (b"\x1b[a", Forward(1), b'a'),
        (b"\x1b[5a", Forward(5), b'a'),
        (b"\x1b[D", Backward(1), b'D'),
        (b"\x1b[0D", Backward(1), b'D'),
        (b"\x1b[2D", Backward(2), b'D'),
        (b"\x1b[E", NextLine(1), b'E'),
        (b"\x1b[0E", NextLine(1), b'E'),
        (b"\x1b[2E", NextLine(2), b'E'),
        (b"\x1b[F", PrecedingLine(1), b'F'),
        (b"\x1b[0F", PrecedingLine(1), b'F'),
        (b"\x1b[2F", PrecedingLine(2), b'F'),
        (b"\x1b[G", Column(1), b'G'),
        (b"\x1b[0G", Column(1), b'G'),
        (b"\x1b[8G", Column(8), b'G'),
        (b"\x1b[`", Column(1), b'`'),
        (b"\x1b[0`", Column(1), b'`'),
        (b"\x1b[8`", Column(8), b'`'),
        (b"\x1b[d", Row(1), b'd'),
        (b"\x1b[0d", Row(1), b'd'),
        (b"\x1b[4d", Row(4), b'd'),
        (b"\x1b[I", ForwardTab(1), b'I'),
        (b"\x1b[0I", ForwardTab(1), b'I'),
        (b"\x1b[3I", ForwardTab(3), b'I'),
        (b"\x1b[Z", BackwardTab(1), b'Z'),
        (b"\x1b[0Z", BackwardTab(1), b'Z'),
        (b"\x1b[3Z", BackwardTab(3), b'Z'),
        // サブパラメーターは先頭だけ、余分なパラメーターは読み捨て
        (b"\x1b[2:5A", Up(2), b'A'),
        (b"\x1b[1;2A", Up(1), b'A'),
        (b"\x1b[;9A", Up(1), b'A'),
        (b"\x1b[3;4;5G", Column(3), b'G'),
    ];
    for &(input, motion, final_byte) in cases {
        assert_eq!(one(input), Got::Move(motion, final_byte), "{input:?}");
    }
}

#[test]
fn position_reads_row_then_column() {
    let at = |row, column| Motion::Position { row, column };
    let cases: &[(&[u8], Motion, u8)] = &[
        (b"\x1b[H", at(1, 1), b'H'),
        (b"\x1b[0;0H", at(1, 1), b'H'),
        (b"\x1b[3;7H", at(3, 7), b'H'),
        (b"\x1b[;7H", at(1, 7), b'H'),
        (b"\x1b[3H", at(3, 1), b'H'),
        (b"\x1b[3;H", at(3, 1), b'H'),
        (b"\x1b[3;7;1H", at(3, 7), b'H'),
        (b"\x1b[3:9;7:1H", at(3, 7), b'H'),
        (
            b"\x1b[4294967295;99999999999H",
            at(4294967295, 4294967295),
            b'H',
        ),
        (b"\x1b[f", at(1, 1), b'f'),
        (b"\x1b[3;7f", at(3, 7), b'f'),
        (b"\x1b[;7f", at(1, 7), b'f'),
    ];
    for &(input, motion, final_byte) in cases {
        assert_eq!(one(input), Got::Move(motion, final_byte), "{input:?}");
    }
}

#[test]
fn controls() {
    assert_eq!(one(b"\x08"), Got::Other(Command::Backspace));
    assert_eq!(one(b"\x09"), Got::Other(Command::Tab));
    assert_eq!(one(b"\x0d"), Got::Other(Command::CarriageReturn));
    // 画面をスクロールさせる行送り（LF・VT・FF）と、ほかの C0 は、カーソルの命令にしない
    for input in [&b"\x0a"[..], b"\x0b", b"\x0c", b"\x07", b"\x0e", b"\x00"] {
        assert_eq!(one(input), Got::NotCursor, "{input:?}");
    }
}

#[test]
fn save_and_restore() {
    assert_eq!(one(b"\x1b7"), Got::Other(Command::Save));
    assert_eq!(one(b"\x1b8"), Got::Other(Command::Restore));
}

#[test]
fn save_and_restore_by_csi_only_without_params() {
    assert_eq!(one(b"\x1b[s"), Got::Other(Command::SaveSco));
    assert_eq!(one(b"\x1b[u"), Got::Other(Command::RestoreSco));
    for input in [
        &b"\x1b[1s"[..],
        b"\x1b[0u",
        b"\x1b[;s",
        b"\x1b[?s",
        b"\x1b[>u",
        b"\x1b[ s",
        b"\x1b[$u",
    ] {
        assert_eq!(one(input), Got::NotCursor, "{input:?}");
    }
}

#[test]
fn style_is_only_for_a_space_intermediate_without_a_marker() {
    assert_eq!(one(b"\x1b[2 q"), Got::Style);
    for input in [
        &b"\x1b[>2 q"[..],
        b"\x1b[?2 q",
        b"\x1b[2q",
        b"\x1b[2$q",
        b"\x1b[2! q",
        b"\x1b[2 !q",
    ] {
        assert_eq!(one(input), Got::NotCursor, "{input:?}");
    }
}

/// 前置きの印・中間バイトの付いたもの、ほかの終端バイト、行送りやスクロールの ESC は、カーソルの命令にしない。
#[test]
fn others_are_not_cursor_commands() {
    for input in [
        &b"\x1b[?5A"[..],
        b"\x1b[>2H",
        b"\x1b[=3d",
        b"\x1b[5$A",
        b"\x1b[2 C",
        b"\x1b[3;7!H",
        b"\x1b[J",
        b"\x1b[2S",
        b"\x1b[m",
        b"\x1bD",
        b"\x1bE",
        b"\x1bM",
    ] {
        assert_eq!(one(input), Got::NotCursor, "{input:?}");
    }
}
