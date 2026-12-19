//! [`super::Decoder`] のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

use super::*;
use crate::parser::{Params, Parser, Perform};
use crate::test_inputs;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Ev {
    Print(char),
    Control(u8),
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
            Ev::Control(0x0D),
            Ev::Control(0x0A),
            Ev::Control(0x07),
        ]
    );
}

#[test]
fn escape_and_shift_controls() {
    assert_eq!(
        decode_all_splits(b"\x1b)0\x0ex\x0fx"),
        vec![
            Ev::Esc(b")".to_vec(), b'0'),
            Ev::Control(0x0E),
            Ev::Print('x'),
            Ev::Control(0x0F),
            Ev::Print('x'),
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
        decode_all_splits(b"\x1b[?1$p"),
        vec![Ev::Csi {
            params: vec![vec![1]],
            inter: b"$".to_vec(),
            marker: Some(b'?'),
            action: b'p',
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

// すべてのシーケンスが Raw の間は、Parser の結果と 1 対 1 で一致する。
// 後で命令に型を割り当てる変更では、その対象のケースを、その機能のテストに置き換える。
#[test]
fn fixed_inputs_match_parser() {
    for input in test_inputs::fixed() {
        let mut parser = Parser::new();
        let mut rec = PerformRec::default();
        parser.advance(&mut rec, input);
        assert_eq!(decode(input), rec.0, "Parser と一致: {input:?}");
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
        assert_eq!(whole, whole_rec.0, "Parser と一致: seed={seed:#x}");

        let mut split = Decoder::new();
        let mut split_rec = Rec::default();
        split.advance(&mut split_rec, &input[..cut]);
        split.advance(&mut split_rec, &input[cut..]);
        assert_eq!(split_rec.0, whole, "{cut} で分割: seed={seed:#x}");

        // 同じ Decoder と Parser を使い続け、前の入力の途中の状態も引き継ぐ。
        decoder.advance(&mut rec, &input[..cut]);
        decoder.advance(&mut rec, &input[cut..]);
        parser.advance(&mut perform_rec, &input);
        assert_eq!(rec.0, perform_rec.0, "状態を引き継ぐ: seed={seed:#x}");
        rec.0.clear();
        perform_rec.0.clear();
    }
}
