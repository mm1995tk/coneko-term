//! kitty graphics の読み取りと返事のテスト。期待値はバイトのリテラルで書き、テストする側のコードから作らない。

use super::*;

fn cmd(data: &[u8]) -> Command<'_> {
    from_apc(data).expect("G で始まる")
}

#[test]
fn only_g_is_graphics() {
    assert_eq!(from_apc(b""), None);
    assert_eq!(from_apc(b"g"), None);
    assert_eq!(from_apc(b"Xa=t;AAAA"), None);
    let c = cmd(b"G");
    assert_eq!((c.control(), c.payload()), (&b""[..], None));
}

#[test]
fn control_and_payload_split_at_first_semicolon() {
    let c = cmd(b"Ga=T,f=100;iVBO;RW0=");
    assert_eq!(c.control(), b"a=T,f=100");
    assert_eq!(c.payload(), Some(&b"iVBO;RW0="[..]));
    let c = cmd(b"Ga=t;");
    assert_eq!(c.payload(), Some(&b""[..]));
    let c = cmd(b"Ga=p,i=1");
    assert_eq!(c.payload(), None);
    assert_eq!(c.body_len(), 8);
    assert_eq!(cmd(b"Ga=t;").body_len(), 5);
    assert_eq!(cmd(b"G").body_len(), 1);
}

#[test]
fn actions() {
    let kind = |data: &[u8]| match cmd(data).request() {
        Request::Transmit { .. } => "t",
        Request::TransmitAndDisplay { .. } => "T",
        Request::Query { .. } => "q",
        Request::Frame { .. } => "f",
        Request::Put { .. } => "p",
        Request::Delete(_) => "d",
        Request::Animate(_) => "a",
        Request::Compose(_) => "c",
        Request::Unknown => "?",
    };
    assert_eq!(kind(b"G"), "t");
    assert_eq!(kind(b"Gi=1;AAAA"), "t");
    assert_eq!(kind(b"Ga=t"), "t");
    assert_eq!(kind(b"Ga=T"), "T");
    assert_eq!(kind(b"Ga=q"), "q");
    assert_eq!(kind(b"Ga=f"), "f");
    assert_eq!(kind(b"Ga=p"), "p");
    assert_eq!(kind(b"Ga=d"), "d");
    assert_eq!(kind(b"Ga=a"), "a");
    assert_eq!(kind(b"Ga=c"), "c");
    // 規格に無い値、2 字以上、空
    assert_eq!(kind(b"Ga=x"), "?");
    assert_eq!(kind(b"Ga=tt"), "?");
    assert_eq!(kind(b"Ga="), "?");
    // 最後の `a` が勝つ
    assert_eq!(kind(b"Ga=p,a=d"), "d");
    // `key=value` の形でない欄は飛ばす
    assert_eq!(kind(b"Ga=p,a,ad,=d"), "p");
}

#[test]
fn keys_are_read_by_category() {
    // `s` は、送信では幅、アニメーションの操作では再生の状態
    let Request::Transmit { transmission } = cmd(b"Ga=t,s=3").request() else {
        panic!()
    };
    assert_eq!(transmission.number(TransmissionKey::Width), Ok(Some(3)));
    let Request::Animate(animation) = cmd(b"Ga=a,s=3").request() else {
        panic!()
    };
    assert_eq!(
        animation.state(),
        Ok(Some(Numbered::Known(AnimationState::Run)))
    );
    // `c` は、表示では列の数、合成では書き換えるコマ
    let Request::Put { display } = cmd(b"Ga=p,c=4").request() else {
        panic!()
    };
    assert_eq!(display.number(DisplayKey::Columns), Ok(Some(4)));
    let Request::Compose(compose) = cmd(b"Ga=c,c=4").request() else {
        panic!()
    };
    assert_eq!(
        compose.number(CompositionKey::DestinationFrame),
        Ok(Some(4))
    );
}

#[test]
fn numbers() {
    let Request::Put { display } =
        cmd(b"Ga=p,x=4294967295,y=4294967296,w=01234567890,h=,X=+1,Y=1a,c=7,c=8,r=0").request()
    else {
        panic!()
    };
    assert_eq!(display.number(DisplayKey::SourceLeft), Ok(Some(u32::MAX)));
    assert_eq!(display.number(DisplayKey::SourceTop), Err(InvalidValue));
    // 11 桁は読めない
    assert_eq!(display.number(DisplayKey::SourceWidth), Err(InvalidValue));
    assert_eq!(display.number(DisplayKey::SourceHeight), Err(InvalidValue));
    assert_eq!(display.number(DisplayKey::CellOffsetX), Err(InvalidValue));
    assert_eq!(display.number(DisplayKey::CellOffsetY), Err(InvalidValue));
    assert_eq!(display.number(DisplayKey::Columns), Ok(Some(8)));
    assert_eq!(display.number(DisplayKey::Rows), Ok(Some(0)));
    assert_eq!(display.number(DisplayKey::ZIndex), Ok(None));
}

#[test]
fn signed_numbers() {
    let read = |data: &[u8]| {
        let Request::Put { display } = cmd(data).request() else {
            panic!()
        };
        display.signed(DisplayKey::ZIndex)
    };
    assert_eq!(read(b"Ga=p"), Ok(None));
    assert_eq!(read(b"Ga=p,z=-5"), Ok(Some(-5)));
    assert_eq!(read(b"Ga=p,z=2147483647"), Ok(Some(i32::MAX)));
    assert_eq!(read(b"Ga=p,z=-2147483648"), Ok(Some(i32::MIN)));
    assert_eq!(read(b"Ga=p,z=2147483648"), Err(InvalidValue));
    // 負の側は、10 桁までなら i32 の下限に収める（端末本体の前からの読み方）
    assert_eq!(read(b"Ga=p,z=-2147483649"), Ok(Some(i32::MIN)));
    assert_eq!(read(b"Ga=p,z=-4294967295"), Ok(Some(i32::MIN)));
    assert_eq!(read(b"Ga=p,z=-4294967296"), Err(InvalidValue));
    assert_eq!(read(b"Ga=p,z=-01234567890"), Err(InvalidValue));
    assert_eq!(read(b"Ga=p,z=-"), Err(InvalidValue));
    assert_eq!(read(b"Ga=p,z=--1"), Err(InvalidValue));
    assert_eq!(read(b"Ga=p,z=+1"), Err(InvalidValue));
}

#[test]
fn transmission_values() {
    let read = |data: &[u8]| {
        let (Request::Transmit { transmission }
        | Request::Query { transmission }
        | Request::TransmitAndDisplay { transmission, .. }
        | Request::Frame { transmission, .. }) = cmd(data).request()
        else {
            panic!()
        };
        (
            transmission.medium(),
            transmission.format(),
            transmission.compression(),
        )
    };
    assert_eq!(read(b"Ga=t"), (Ok(None), Ok(None), Ok(None)));
    assert_eq!(
        read(b"Ga=T,t=d,f=100,o=z"),
        (
            Ok(Some(Medium::Direct)),
            Ok(Some(Numbered::Known(Format::Png))),
            Ok(Some(Compression::Zlib))
        )
    );
    assert_eq!(
        read(b"Ga=q,t=s,f=8"),
        (
            Ok(Some(Medium::SharedMemory)),
            Ok(Some(Numbered::Known(Format::Palette))),
            Ok(None)
        )
    );
    assert_eq!(
        read(b"Ga=f,t=x,f=33,o=y"),
        (
            Err(InvalidValue),
            Ok(Some(Numbered::Other(33))),
            Err(InvalidValue)
        )
    );
    assert_eq!(
        read(b"Ga=t,t=dd,f=png,o="),
        (Err(InvalidValue), Err(InvalidValue), Err(InvalidValue))
    );
}

#[test]
fn numbers_outside_the_standard_are_not_errors() {
    let Request::TransmitAndDisplay { display, .. } = cmd(b"Ga=T,C=2,U=2").request() else {
        panic!()
    };
    assert_eq!(display.cursor_movement(), Ok(Some(Numbered::Other(2))));
    assert_eq!(display.placement_kind(), Ok(Some(Numbered::Other(2))));
    let Request::Put { display } = cmd(b"Ga=p,C=1,U=1").request() else {
        panic!()
    };
    assert_eq!(
        display.cursor_movement(),
        Ok(Some(Numbered::Known(CursorMovement::Stay)))
    );
    assert_eq!(
        display.placement_kind(),
        Ok(Some(Numbered::Known(PlacementKind::Virtual)))
    );
    let Request::Put { display } = cmd(b"Ga=p,C=x,U=-1").request() else {
        panic!()
    };
    assert_eq!(display.cursor_movement(), Err(InvalidValue));
    assert_eq!(display.placement_kind(), Err(InvalidValue));

    let Request::Frame { frame, .. } = cmd(b"Ga=f,X=2").request() else {
        panic!()
    };
    assert_eq!(frame.composition_mode(), Ok(Some(Numbered::Other(2))));
    let Request::Compose(compose) = cmd(b"Ga=c,C=1").request() else {
        panic!()
    };
    assert_eq!(
        compose.composition_mode(),
        Ok(Some(Numbered::Known(CompositionMode::Overwrite)))
    );
    let state = |data: &[u8]| {
        let Request::Animate(a) = cmd(data).request() else {
            panic!()
        };
        a.state()
    };
    assert_eq!(state(b"Ga=a,s=0"), Ok(Some(Numbered::Other(0))));
    assert_eq!(state(b"Ga=a,s=7"), Ok(Some(Numbered::Other(7))));
    assert_eq!(
        state(b"Ga=a,s=1"),
        Ok(Some(Numbered::Known(AnimationState::Stop)))
    );
    assert_eq!(state(b"Ga=a,s=on"), Err(InvalidValue));
}

#[test]
fn delete_values() {
    let delete = |data: &[u8]| {
        let Request::Delete(d) = cmd(data).request() else {
            panic!()
        };
        d.delete()
    };
    let d = |target, free| Some(Delete { target, free });
    assert_eq!(delete(b"Ga=d"), d(DeleteTarget::All, false));
    assert_eq!(delete(b"Ga=d,d=a"), d(DeleteTarget::All, false));
    assert_eq!(delete(b"Ga=d,d=I"), d(DeleteTarget::Image, true));
    assert_eq!(delete(b"Ga=d,d=n"), d(DeleteTarget::Number, false));
    assert_eq!(delete(b"Ga=d,d=Q"), d(DeleteTarget::CellZIndex, true));
    assert_eq!(delete(b"Ga=d,d=f"), d(DeleteTarget::Frames, false));
    assert_eq!(delete(b"Ga=d,d=R"), d(DeleteTarget::IdRange, true));
    assert_eq!(delete(b"Ga=d,d=b"), None);
    assert_eq!(delete(b"Ga=d,d=1"), None);
    assert_eq!(delete(b"Ga=d,d=ii"), None);
    assert_eq!(delete(b"Ga=d,d="), None);
}

#[test]
fn target_and_image_keys() {
    let c = cmd(b"Ga=p,i=7,I=8,p=abc,q=2");
    assert_eq!(
        c.target(),
        Target {
            id: 7,
            number: 8,
            placement: 0,
            quiet: 2
        }
    );
    assert_eq!(c.image().number(ImageKey::ImageId), Ok(Some(7)));
    assert_eq!(c.image().number(ImageKey::PlacementId), Err(InvalidValue));
    assert_eq!(cmd(b"G").target(), Target::default());
    assert_eq!(cmd(b"Gi=x,q=-1").target(), Target::default());
}

#[test]
fn more() {
    assert!(cmd(b"Gm=1;AAAA").more());
    assert!(cmd(b"Gm=0,m=1").more());
    assert!(!cmd(b"Gm=1,m=0").more());
    assert!(!cmd(b"G;AAAA").more());
    assert!(!cmd(b"Gm=2").more());
    assert!(!cmd(b"Gm=x").more());
    assert!(cmd(b"Gm=01").more());
}

fn response(target: Target, assigned_id: u32, body: Result<(), (&str, &str)>) -> Vec<u8> {
    let mut out = Vec::new();
    Response {
        target,
        assigned_id,
        body,
    }
    .write(&mut out);
    out
}

#[test]
fn responses() {
    let t = |id, number, placement, quiet| Target {
        id,
        number,
        placement,
        quiet,
    };
    assert_eq!(response(t(5, 0, 0, 0), 0, Ok(())), b"\x1b_Gi=5;OK\x1b\\");
    assert_eq!(
        response(t(5, 6, 7, 0), 99, Err(("ENOENT", "image not found"))),
        b"\x1b_Gi=5,I=6,p=7;ENOENT:image not found\x1b\\"
    );
    // `i` も `I` も無ければ、端末が ID を決めても返事をしない
    assert_eq!(response(t(0, 0, 3, 0), 0x8000_0001, Ok(())), b"");
    // 番号で引いた画像の ID を `i=` に書く
    assert_eq!(
        response(t(0, 5, 0, 0), 12, Ok(())),
        b"\x1b_Gi=12,I=5;OK\x1b\\"
    );
    // 番号で引けなかったときは `i=` を書かない
    assert_eq!(
        response(t(0, 5, 0, 0), 0, Err(("ENOENT", "x"))),
        b"\x1b_GI=5;ENOENT:x\x1b\\"
    );
    // q=1 は成功だけ、q=2 以上は失敗も抑える
    assert_eq!(response(t(1, 0, 0, 1), 0, Ok(())), b"");
    assert_eq!(
        response(t(1, 0, 0, 1), 0, Err(("EINVAL", "x"))),
        b"\x1b_Gi=1;EINVAL:x\x1b\\"
    );
    assert_eq!(response(t(1, 0, 0, 2), 0, Err(("EINVAL", "x"))), b"");
    assert_eq!(response(t(1, 0, 0, 9), 0, Err(("EINVAL", "x"))), b"");
    assert_eq!(
        response(t(u32::MAX, 0, 0, 0), 0, Ok(())),
        b"\x1b_Gi=4294967295;OK\x1b\\"
    );
}

/// 全部をつなげて 1 度に戻す（比べる相手）。
fn decode_whole(src: &[u8]) -> Option<Vec<u8>> {
    let mut src = src;
    while let Some(rest) = src.strip_suffix(b"=") {
        src = rest;
    }
    if src.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in src {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

#[test]
fn base64_fixed_values() {
    let mut d = Base64Decoder::default();
    assert!(d.is_empty());
    d.push(b"QUJD");
    d.push(b"RA==");
    assert_eq!(d.len(), 8);
    assert_eq!(d.finish(), Some(b"ABCD".to_vec()));
}

#[test]
fn every_byte_in_each_position_of_a_group() {
    // 先頭の塊の端数を処理してから、中央の 4 文字に入る。
    for pos in 4..8 {
        for byte in 0..=255 {
            let mut input = *b"QUJDabcd+/09";
            input[pos] = byte;
            let mut decoder = Base64Decoder::default();
            decoder.push(&input[..1]);
            decoder.push(&input[1..]);
            assert_eq!(decoder.finish(), decode_whole(&input), "{pos} {byte}");
        }
    }
}

#[test]
fn multiple_groups_between_partial_groups() {
    let input = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/QQ==";
    for size in 1..=input.len() {
        let mut decoder = Base64Decoder::default();
        for chunk in input.chunks(size) {
            decoder.push(chunk);
        }
        assert_eq!(decoder.len(), input.len());
        assert_eq!(decoder.finish(), decode_whole(input), "chunk size {size}");
    }
}

#[test]
fn any_split_decodes_to_the_same_bytes_as_the_whole() {
    let inputs: [&[u8]; 14] = [
        b"",
        b"=",
        b"QQ==",
        b"QUI=",
        b"QUJD",
        b"QUJDRA",
        b"QUJDREVGRw==",
        b"+/+/AAECAwQFBgc=",
        // 長さを 4 で割って 1 余る
        b"QUJDR",
        b"Q",
        // 途中の `=`
        b"QQ==QUJD",
        b"QUI=Q",
        // base64 に無い字
        b"QUJD!A==",
        b"QU JD",
    ];
    for input in inputs {
        let expected = decode_whole(input);
        for a in 0..=input.len() {
            for b in a..=input.len() {
                let mut d = Base64Decoder::default();
                d.push(&input[..a]);
                d.push(&input[a..b]);
                d.push(&input[b..]);
                assert_eq!(d.len(), input.len());
                assert_eq!(
                    d.finish(),
                    expected,
                    "{:?} split at {a} and {b}",
                    String::from_utf8_lossy(input)
                );
            }
        }
    }
}
