use super::*;

/// パーサーが分けた CSI のパラメーターを写して持つ（機能の関数に `Params` を渡すため）。
#[derive(Default)]
struct CsiParams(Option<Params>);

impl Perform for CsiParams {
    fn csi_dispatch(&mut self, params: &Params, _: &[u8], _: Option<u8>, _: u8) {
        self.0 = Some(params.clone());
    }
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
