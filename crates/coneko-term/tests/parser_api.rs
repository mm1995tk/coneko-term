//! 低水準のパーサー（`coneko_term::codec::support::parser`）を、端末本体の利用者の側から使えること。
//!
//! `coneko_term::parser` は廃止した。低水準のパーサーが要る利用者は、`coneko_term::codec::support::parser` を
//! 使う（Issue #318 で置き場所が変わる）。ここでは、そのパスで名前が引けることと、読み分けた結果が
//! 再公開していたときと変わらないことを確かめる。期待値は、再公開を廃止する前のものをそのまま使う。

use coneko_term::codec::support::parser::{
    Params, ParamsIter, Parser, Perform, DEFAULT_MAX_STRING_LEN, MAX_INTERMEDIATES, MAX_PARAMS,
};

#[derive(Default)]
struct Rec {
    out: Vec<String>,
}

impl Perform for Rec {
    fn print(&mut self, c: char) {
        self.out.push(format!("print {c}"));
    }

    fn execute(&mut self, byte: u8) {
        self.out.push(format!("execute {byte:#04x}"));
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], byte: u8) {
        self.out
            .push(format!("esc {intermediates:?} {}", char::from(byte)));
    }

    fn csi_dispatch(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        marker: Option<u8>,
        action: u8,
    ) {
        let iter: ParamsIter<'_> = params.iter();
        let groups: Vec<&[u32]> = iter.collect();
        let by_ref: Vec<&[u32]> = params.into_iter().collect();
        assert_eq!(groups, by_ref);
        assert_eq!(params.len(), groups.len());
        assert_eq!(params.is_empty(), groups.is_empty());
        assert_eq!(params.get(0), groups.first().copied());
        self.out.push(format!(
            "csi {groups:?} {intermediates:?} {marker:?} {}",
            char::from(action)
        ));
    }

    fn osc_dispatch(&mut self, data: &[u8], bell_terminated: bool) {
        self.out.push(format!(
            "osc {} {bell_terminated}",
            String::from_utf8_lossy(data)
        ));
    }

    fn dcs_dispatch(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        marker: Option<u8>,
        action: u8,
        data: &[u8],
    ) {
        self.out.push(format!(
            "dcs {:?} {intermediates:?} {marker:?} {} {}",
            params.iter().collect::<Vec<_>>(),
            char::from(action),
            String::from_utf8_lossy(data)
        ));
    }

    fn apc_dispatch(&mut self, data: &[u8]) {
        self.out
            .push(format!("apc {}", String::from_utf8_lossy(data)));
    }
}

#[test]
fn public_parser_paths_work() {
    assert_eq!(MAX_PARAMS, 32);
    assert_eq!(MAX_INTERMEDIATES, 2);
    assert_eq!(DEFAULT_MAX_STRING_LEN, 2 * 1024 * 1024);

    let mut parser = Parser::new();
    let mut rec = Rec::default();
    parser.advance(
        &mut rec,
        b"a\r\x1b(0\x1b[?1;2:3$p\x1b]0;t\x07\x1bP1$qm\x1b\\\x1b_Gx\x1b\\",
    );
    assert_eq!(
        rec.out,
        [
            "print a",
            "execute 0x0d",
            "esc [40] 0",
            "csi [[1], [2, 3]] [36] Some(63) p",
            "osc 0;t true",
            "dcs [[1]] [36] None q m",
            "apc Gx",
        ]
    );

    // 既定の作り方と、上限を決めた作り方
    let mut parser = Parser::default();
    let mut rec = Rec::default();
    parser.advance(&mut rec, b"z");
    assert_eq!(rec.out, ["print z"]);

    let mut parser = Parser::with_max_string_len(2);
    let mut rec = Rec::default();
    parser.advance(&mut rec, b"\x1b]0;abc\x07");
    assert_eq!(rec.out, ["osc 0; true"]);
}

/// `Perform` は、使わないメソッドを書かなくても実装できる（既定の実装がある）。
#[test]
fn perform_methods_have_defaults() {
    struct OnlyPrint(String);
    impl Perform for OnlyPrint {
        fn print(&mut self, c: char) {
            self.0.push(c);
        }
    }
    let mut parser = Parser::new();
    let mut p = OnlyPrint(String::new());
    parser.advance(&mut p, b"a\x1b[1mb\x1b]0;t\x07c");
    assert_eq!(p.0, "abc");
}
