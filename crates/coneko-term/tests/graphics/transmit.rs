//! 画像の転送（`a=t`・`a=q`）の検査。
//!
//! APC の構文解析・base64 の読み解き・形式ごとの長さの確認・分割転送の組み立て・返信の生成が
//! つながって、画像が保持されるか、決まった誤りが返るかを、[`Terminal::image`] と
//! [`Terminal::take_output`] から確かめる。

use super::*;
use coneko_term::graphics::ImageFormat;

#[test]
fn transmit_rgb_and_lookup() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, &format!("a=t,f=24,s=1,v=2,i=31;{RGB_1X2}"));
    assert_eq!(reply(&mut t), ok("i=31"));
    let img = t.image(31).unwrap();
    assert_eq!(img.format, ImageFormat::Rgb);
    assert_eq!((img.width, img.height), (1, 2));
    assert_eq!(img.data, vec![0; 6]);
    assert!(!img.compressed);
}

#[test]
fn default_action_and_format() {
    let mut t = Terminal::new(5, 20);
    // f 既定は 32、a 既定は t。
    apc(&mut t, "s=1,v=1,i=1;/wAA/w==");
    assert_eq!(reply(&mut t), ok("i=1"));
    let img = t.image(1).unwrap();
    assert_eq!(img.format, ImageFormat::Rgba);
    assert_eq!(img.data, vec![0xff, 0, 0, 0xff]);
}

#[test]
fn query_does_not_store() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, &format!("i=31,s=1,v=2,t=d,f=24,a=q;{RGB_1X2}"));
    assert_eq!(reply(&mut t), ok("i=31"));
    assert!(t.image(31).is_none());
    assert_eq!(t.images().count(), 0);
}

#[test]
fn chunked_transmission() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, "a=t,f=24,s=1,v=2,i=7,m=1;AAAA");
    assert_eq!(reply(&mut t), "");
    assert!(t.image(7).is_none());
    apc(&mut t, "m=1;AAA");
    apc(&mut t, "m=0;A");
    assert_eq!(reply(&mut t), ok("i=7"));
    assert_eq!(t.image(7).unwrap().data, vec![0; 6]);
}

#[test]
fn no_reply_without_id() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, &format!("a=t,f=24,s=1,v=2;{RGB_1X2}"));
    assert_eq!(reply(&mut t), "");
    assert_eq!(t.images().count(), 1);
    apc(&mut t, "a=t,f=24,s=1,v=2;AAAA");
    assert_eq!(reply(&mut t), "");
}

#[test]
fn image_number_assigns_id() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, &format!("f=24,s=1,v=2,I=13;{RGB_1X2}"));
    let r = reply(&mut t);
    let first = t.image_by_number(13).unwrap().id;
    assert_eq!(r, format!("\x1b_Gi={first},I=13;OK\x1b\\"));
    assert!(t.image(first).is_some());
    // 同じ番号でもう一度送ると、新しい画像が番号で引ける。
    apc(&mut t, &format!("f=24,s=1,v=2,I=13;{RGB_1X2}"));
    let second = t.image_by_number(13).unwrap().id;
    assert_ne!(second, first);
}

/// `i` か `I` が数として読めない命令は断り、名前の無い画像にもしない。続きの塊も読み捨てる。
#[test]
fn an_unreadable_id_or_number_is_an_error() {
    let mut t = Terminal::new(5, 20);
    let invalid = "EINVAL:invalid image id or number\x1b\\";
    for (keys, expected) in [
        ("i=abc", String::new()),
        ("i=4294967296,I=2", format!("\x1b_GI=2;{invalid}")),
        ("i=3,I=x", format!("\x1b_Gi=3;{invalid}")),
    ] {
        apc(&mut t, &format!("a=T,f=24,s=1,v=2,{keys};{RGB_1X2}"));
        assert_eq!(reply(&mut t), expected, "{keys}");
    }
    apc(&mut t, "f=24,s=1,v=2,i=abc,m=1;AAAA");
    apc(&mut t, "m=0;AAAA");
    assert_eq!(reply(&mut t), "");
    assert_eq!(t.images().count(), 0);
}

#[test]
fn i_and_big_i_together_is_error() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, &format!("f=24,s=1,v=2,i=1,I=2;{RGB_1X2}"));
    assert!(reply(&mut t).starts_with("\x1b_Gi=1,I=2;EINVAL:"));
    assert_eq!(t.images().count(), 0);
}

#[test]
fn i_and_big_i_together_in_the_terminal_id_range() {
    let mut t = Terminal::new(5, 20);
    // ターミナルが決める ID の範囲（2147483648 から）の手前は、今までどおり誤り。
    apc(&mut t, &format!("f=24,s=1,v=2,i=2147483647,I=1;{RGB_1X2}"));
    assert!(reply(&mut t).starts_with("\x1b_Gi=2147483647,I=1;EINVAL:"));
    assert_eq!(t.images().count(), 0);
    // その範囲なら受け入れ、ID と番号の両方が付く（書き出した画面を書き戻すため）。
    apc(&mut t, &format!("f=24,s=1,v=2,i=2147483648,I=1;{RGB_1X2}"));
    assert_eq!(reply(&mut t), ok("i=2147483648,I=1"));
    let image = t.image(2147483648).unwrap();
    assert_eq!(image.number, Some(1));
    assert_eq!(t.image_by_number(1).unwrap().id, 2147483648);
    // 次にターミナルが決める ID は、名指しで入れた ID の次になる。
    apc(&mut t, &format!("a=T,f=24,s=1,v=2,C=1;{RGB_1X2}"));
    assert_eq!(reply(&mut t), "");
    let mut ids: Vec<u32> = t.images().map(|i| i.id).collect();
    ids.sort_unstable();
    assert_eq!(ids, vec![2147483648, 2147483649]);
}

#[test]
fn quiet_levels() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, &format!("f=24,s=1,v=2,i=1,q=1;{RGB_1X2}"));
    assert_eq!(reply(&mut t), "");
    assert!(t.image(1).is_some());
    // q=1 でもエラーは返す。
    apc(&mut t, "f=24,s=1,v=2,i=2,q=1;AAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=2;EINVAL:"));
    // q=2 はエラーも返さない。
    apc(&mut t, "f=24,s=1,v=2,i=3,q=2;AAAA");
    assert_eq!(reply(&mut t), "");
    assert!(t.image(3).is_none());
}

#[test]
fn unsupported_transmission_media() {
    for m in ["f", "t", "s"] {
        let mut t = Terminal::new(5, 20);
        apc(&mut t, &format!("a=t,t={m},f=100,i=5;L3RtcC9hLnBuZw=="));
        assert!(reply(&mut t).starts_with("\x1b_Gi=5;EBADF:"), "t={m}");
        assert!(t.image(5).is_none());
    }
    // 分割されていても、続きは読み捨てる。
    let mut t = Terminal::new(5, 20);
    apc(&mut t, "t=f,i=5,m=1;AAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=5;EBADF:"));
    apc(&mut t, "m=0;AAAA");
    assert_eq!(reply(&mut t), "");
    assert_eq!(t.images().count(), 0);
}

#[test]
fn a_new_image_after_a_rejected_chunked_one_is_kept() {
    let mut t = Terminal::new(5, 20);
    // 断られた送信を、アプリが最後の塊（m=0）を送らずにやめて、次の画像を送る。
    apc(&mut t, "t=f,i=5,m=1;AAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=5;EBADF:"));
    // 宛先を書いた続きの塊も、読み捨てる。
    apc(&mut t, "i=5,q=1,m=1;AAAA");
    assert_eq!(reply(&mut t), "");
    apc(&mut t, &format!("a=t,f=24,s=1,v=2,i=6;{RGB_1X2}"));
    assert_eq!(reply(&mut t), ok("i=6"));
    // 分割した画像でも同じ。
    apc(&mut t, "t=f,i=5,m=1;AAAA");
    reply(&mut t);
    apc(&mut t, "f=24,s=1,v=2,i=7,m=1;AAAA");
    apc(&mut t, "m=0;AAAA");
    assert_eq!(reply(&mut t), ok("i=7"));
    assert_eq!(t.images().count(), 2);
}

#[test]
fn placing_another_image_during_a_chunked_transmission_works() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, &format!("a=t,f=24,s=1,v=2,i=1;{RGB_1X2}"));
    reply(&mut t);
    apc(&mut t, "a=t,f=24,s=1,v=2,i=2,m=1;AAAA");
    apc(&mut t, "a=p,i=1,p=3");
    assert_eq!(reply(&mut t), ok("i=1,p=3"));
    assert_eq!(spots(&t), [(0, 0, 1, 3)]);
    // 送信は続いている。
    apc(&mut t, "m=0;AAAA");
    assert_eq!(reply(&mut t), ok("i=2"));
    assert_eq!(t.image(2).unwrap().data, vec![0; 6]);
}

#[test]
fn malformed_data() {
    let mut t = Terminal::new(5, 20);
    // base64 でない。
    apc(&mut t, "f=24,s=1,v=2,i=1;!!!!");
    assert!(reply(&mut t).starts_with("\x1b_Gi=1;EINVAL:"));
    // 長さが s・v と合わない。
    apc(&mut t, "f=24,s=2,v=2,i=2;AAAAAAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=2;EINVAL:"));
    // s・v が無い。
    apc(&mut t, "f=32,i=3;AAAAAAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=3;EINVAL:"));
    // データが無い。
    apc(&mut t, "f=24,s=1,v=1,i=4");
    assert!(reply(&mut t).starts_with("\x1b_Gi=4;ENODATA:"));
    // 規格にある未対応のパレット形式（8・16）も、未知の形式（99）も同じエラーで返す。
    for format in [8, 16, 99] {
        apc(&mut t, &format!("f={format},s=1,v=1,i=5;AAAA"));
        assert_eq!(
            reply(&mut t),
            "\x1b_Gi=5;EINVAL:unknown format\x1b\\",
            "f={format}"
        );
    }
    // 知らない圧縮・数でない値。
    apc(&mut t, "f=24,s=1,v=1,o=x,i=6;AAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=6;EINVAL:"));
    apc(&mut t, "f=24,s=abc,v=1,i=7;AAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=7;EINVAL:"));
    // 大きすぎる寸法。
    apc(&mut t, "f=24,s=10001,v=1,o=z,i=8;AAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=8;EINVAL:"));
    assert_eq!(t.images().count(), 0);
}

fn png_1x1() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend_from_slice(&[0, 0, 0, 13]);
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&3u32.to_be_bytes());
    v.extend_from_slice(&5u32.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0]);
    v
}

#[test]
fn png_is_kept_as_is_with_ihdr_size() {
    let mut t = Terminal::new(5, 20);
    let png = png_1x1();
    apc(&mut t, &format!("f=100,i=9;{}", b64(&png)));
    assert_eq!(reply(&mut t), ok("i=9"));
    let img = t.image(9).unwrap();
    assert_eq!(img.format, ImageFormat::Png);
    assert_eq!((img.width, img.height), (3, 5));
    assert_eq!(img.data, png);
    // PNG でないデータ。
    apc(&mut t, "f=100,i=10;AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=10;EINVAL:"));
    // 幅が 0 の PNG は無い。
    let mut empty = png_1x1();
    empty[16..20].fill(0);
    apc(&mut t, &format!("f=100,i=11;{}", b64(&empty)));
    assert!(reply(&mut t).starts_with("\x1b_Gi=11;EINVAL:"));
}

#[test]
fn compressed_data_is_kept_as_is() {
    let mut t = Terminal::new(5, 20);
    // 圧縮されたデータは、長さを確かめず、読み解かない。
    apc(&mut t, "f=24,s=10,v=10,o=z,i=1;eJxjYAAAAAIAAQ==");
    assert_eq!(reply(&mut t), ok("i=1"));
    let img = t.image(1).unwrap();
    assert!(img.compressed);
    assert_eq!((img.width, img.height), (10, 10));
    assert_eq!(img.data[..2], [0x78, 0x9c]);
    // 圧縮された PNG は、送られた s・v をそのまま持つ。
    apc(&mut t, "f=100,o=z,s=4,v=6,i=2;eJxjYAAAAAIAAQ==");
    assert_eq!(reply(&mut t), ok("i=2"));
    assert_eq!(
        (t.image(2).unwrap().width, t.image(2).unwrap().height),
        (4, 6)
    );
}

#[test]
fn resend_replaces_image() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, "f=24,s=1,v=1,i=1;AAAA");
    apc(&mut t, "f=24,s=1,v=1,i=1;/wAA");
    t.take_output();
    assert_eq!(t.images().count(), 1);
    assert_eq!(t.image(1).unwrap().data, vec![0xff, 0, 0]);
    assert_eq!(t.image_bytes(), 3);
}

#[test]
fn resending_gives_the_image_a_new_serial() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, "f=24,s=1,v=1,i=1;AAAA");
    apc(&mut t, "f=24,s=1,v=1,i=2;AAAA");
    let (a, b) = (t.image(1).unwrap().serial, t.image(2).unwrap().serial);
    assert!(a > 0 && b > a);
    apc(&mut t, "f=24,s=1,v=1,i=1;/wAA");
    t.take_output();
    assert!(t.image(1).unwrap().serial > b);
    // 初めの通し番号は、送り直しても引き継ぎ、消してから送ると新しくなる。
    assert_eq!(t.image(1).unwrap().first_serial, a);
    apc(&mut t, "a=d,d=I,i=1");
    apc(&mut t, "f=24,s=1,v=1,i=1;AAAA");
    let again = t.image(1).unwrap();
    assert_eq!(again.first_serial, again.serial);
}

#[test]
fn unsupported_actions_are_dropped() {
    let mut t = Terminal::new(5, 20);
    for a in ["x", "z"] {
        apc(&mut t, &format!("a={a},f=24,s=1,v=1,i=1;AAAA"));
        assert_eq!(reply(&mut t), "", "a={a}");
    }
    assert_eq!(t.images().count(), 0);
    // 分割された知らない動作の続きも、画像にならない。
    apc(&mut t, "a=x,f=24,s=1,v=1,i=1,m=1;AAAA");
    apc(&mut t, "m=0;");
    assert_eq!(t.images().count(), 0);
    assert_eq!(reply(&mut t), "");
}

#[test]
fn other_apc_and_garbage_are_ignored() {
    let mut t = Terminal::new(5, 20);
    t.write(b"\x1b_hello\x1b\\\x1b_G\x1b\\\x1b_G,,=,;;;\x1b\\\x1b_Gzzz\x1b\\");
    assert_eq!(reply(&mut t), "");
    assert_eq!(t.images().count(), 0);
    t.write(b"ok");
    assert_eq!(t.screen().row(0).cells()[0].text(), "o");
}

#[test]
fn reset_clears_images() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, "f=24,s=1,v=1,i=1;AAAA");
    t.write(b"\x1bc");
    t.take_output();
    assert_eq!(t.images().count(), 0);
    assert_eq!(t.image_bytes(), 0);
}

#[test]
fn missing_padding_is_accepted() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, "f=24,s=1,v=1,i=1;AAAA");
    apc(&mut t, "f=32,s=1,v=1,i=2;/wAA/w");
    assert_eq!(t.image(2).unwrap().data, vec![0xff, 0, 0, 0xff]);
}

// ---- 機能の問い合わせ（`a=q` に `e=`） ----

/// 対応しているキーと値だけを、`e` と一緒に返す。
#[test]
fn feature_query_reports_supported_keys() {
    let mut t = Terminal::new(5, 20);
    // 返事のキーは順番が決まっていないので、並べ替えて比べる
    let mut query = |keys: &str| {
        apc(&mut t, &format!("a=q,i=31,{keys}"));
        let r = reply(&mut t);
        let control = r
            .strip_prefix("\x1b_G")
            .and_then(|r| r.strip_suffix(";OK\x1b\\"))
            .expect("成功の返事");
        let mut items: Vec<_> = control.split(',').map(str::to_string).collect();
        items.sort_unstable();
        items.join(",")
    };
    assert_eq!(query("e=T,U=1,C=1"), "C=1,U=1,e=T,i=31");
    assert_eq!(query("e=T,U=2,C=9,z=-3,p=4"), "e=T,i=31,p=4,z=-3");
    assert_eq!(query("e=f,r=1,X=1"), "X=1,e=f,i=31,r=1");
    assert_eq!(query("e=p,P=1,Q=2,H=-1,V=3"), "H=-1,P=1,Q=2,V=3,e=p,i=31");
    assert_eq!(
        query("e=t,f=100,o=z,s=10000,v=10001"),
        "e=t,f=100,i=31,o=z,s=10000"
    );
    // 送り方は直接だけ。読み飛ばすキーも並べない
    assert_eq!(query("e=t,t=f,S=1,O=1,N=1,f=8"), "e=t,i=31");
    assert_eq!(query("e=d,d=R,x=1,y=5"), "d=R,e=d,i=31,x=1,y=5");
    assert_eq!(query("e=a,s=3,v=1"), "e=a,i=31,s=3,v=1");
    assert_eq!(query("e=a,s=4"), "e=a,i=31");
    assert_eq!(query("e=c,C=1,r=1,c=2"), "C=1,c=2,e=c,i=31,r=1");
    assert_eq!(query("e=q,f=24"), "e=q,f=24,i=31");
    // 同じキーは最後のもの
    assert_eq!(query("e=p,c=1,c=2"), "c=2,e=p,i=31");
    // 規格に無い動作には、`e` もほかのキーも付けない
    assert_eq!(query("e=Z,U=1"), "i=31");
}

/// 問い合わせは `i` で指す。`q=1` は成功の返事を抑える。
#[test]
fn feature_query_needs_an_image_id() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, "a=q,e=T,U=1");
    assert_eq!(reply(&mut t), "");
    apc(&mut t, "a=q,i=1,I=2,e=T,p=3");
    assert!(reply(&mut t).starts_with("\x1b_Gi=1,I=2;EINVAL:"));
    apc(&mut t, "a=q,i=1,e=T,q=1");
    assert_eq!(reply(&mut t), "");
    // 問い合わせのほかに付いていたら読み飛ばす
    apc(&mut t, "a=T,f=24,s=1,v=2,i=1,e=T;AAAAAAAA");
    assert_eq!(reply(&mut t), ok("i=1"));
    assert_eq!(t.placements().len(), 1);
}

/// 機能の問い合わせは、分割送信の途中に来ても、続きの塊として扱わない。
#[test]
fn feature_query_during_a_chunked_transmission() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, "a=t,f=24,s=1,v=2,i=7,m=1;AAAA");
    apc(&mut t, "a=q,i=31,e=T;AAAA");
    assert_eq!(reply(&mut t), "\x1b_Gi=31,e=T;OK\x1b\\");
    apc(&mut t, "m=0;AAAA");
    assert_eq!(reply(&mut t), ok("i=7"));
    assert_eq!(t.image(7).unwrap().data, vec![0; 6]);
}
