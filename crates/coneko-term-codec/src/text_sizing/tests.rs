//! 字の大きさの命令のテスト。期待値はリテラルで書く。

use super::*;

fn read(data: &'static [u8]) -> Option<SizedText<'static>> {
    from_osc(data, true).expect("OSC 66").sized_text()
}

fn sized(
    (scale, width, numerator, denominator): (u8, u8, u8, u8),
    vertical: VerticalAlignment,
    horizontal: HorizontalAlignment,
    text: &'static str,
) -> Option<SizedText<'static>> {
    Some(SizedText {
        scale,
        width,
        numerator,
        denominator,
        vertical,
        horizontal,
        text,
    })
}

use HorizontalAlignment as H;
use VerticalAlignment as V;

#[test]
fn number_must_be_exactly_66() {
    assert!(from_osc(b"66;;a", true).is_some());
    assert!(from_osc(b"66", true).is_some());
    for data in [&b"066;;a"[..], b"6;;a", b"660;;a", b""] {
        assert_eq!(from_osc(data, true), None, "{data:?}");
    }
    let c = from_osc(b"66;s=2;ab", false).unwrap();
    assert_eq!(c.number(), 66);
    assert_eq!(c.text(), b"s=2;ab");
    assert_eq!(c.data(), b"66;s=2;ab");
    assert_eq!(c.terminator(), Terminator::St);
}

#[test]
fn defaults_and_each_key() {
    assert_eq!(
        read(b"66;;abc"),
        sized((1, 0, 0, 0), V::Top, H::Left, "abc")
    );
    assert_eq!(
        read(b"66;s=7:w=7:n=1:d=15:v=2:h=1;x"),
        sized((7, 7, 1, 15), V::Centre, H::Right, "x")
    );
    assert_eq!(
        read(b"66;v=1:h=2;x"),
        sized((1, 0, 0, 0), V::Bottom, H::Centre, "x")
    );
    // 最後が勝つ
    assert_eq!(read(b"66;s=2:s=3;x").unwrap().scale, 3);
    // 空の対は読み飛ばす
    assert_eq!(read(b"66;:s=2::;x").unwrap().scale, 2);
    // 先頭の `+` と先頭の `0` は今の読み方のまま受ける
    assert_eq!(read(b"66;s=+2;x").unwrap().scale, 2);
    assert_eq!(read(b"66;s=007;x").unwrap().scale, 7);
}

#[test]
fn fraction_is_normalised() {
    assert_eq!(
        read(b"66;n=1;a").map(|t| (t.numerator, t.denominator)),
        Some((0, 0))
    );
    assert_eq!(
        read(b"66;n=0:d=2;a").map(|t| (t.numerator, t.denominator)),
        Some((0, 0))
    );
    assert_eq!(
        read(b"66;n=1:d=2;a").map(|t| (t.numerator, t.denominator)),
        Some((1, 2))
    );
    assert_eq!(
        read(b"66;n=14:d=15;a").map(|t| (t.numerator, t.denominator)),
        Some((14, 15))
    );
}

#[test]
fn unknown_keys_are_ignored() {
    assert_eq!(read(b"66;s=2:z=9;a").unwrap().scale, 2);
    assert_eq!(read(b"66;ss=x:S=9:z=;a").unwrap().scale, 1);
}

#[test]
fn invalid_input_is_dropped() {
    for bad in [
        &b"66;s=0;a"[..],
        b"66;s=8;a",
        b"66;w=8;a",
        b"66;n=16:d=1;a",
        b"66;d=16;a",
        b"66;n=2:d=2;a",
        b"66;n=3:d=2;a",
        b"66;v=3;a",
        b"66;h=3;a",
        b"66;v=3:v=1;a",
        b"66;s=x;a",
        b"66;s=256;a",
        b"66;s=-1;a",
        b"66;s;a",
        b"66;z;a",
        b"66;s=2",
        b"66;s=2;",
        b"66",
        b"66;",
        b"66;s=2;a\x07b",
        b"66;s=2;a\x1bb",
        b"66;s=2;a\x7f",
        "66;s=2;a\u{85}".as_bytes(),
        b"66;s=2;\xff",
        b"66;s=\xff;a",
    ] {
        assert_eq!(read(bad), None, "{bad:?}");
    }
}

#[test]
fn text_length_limit() {
    let mut ok = b"66;;".to_vec();
    ok.extend(std::iter::repeat_n(b'a', 4096));
    let ok: &'static [u8] = ok.leak();
    assert_eq!(read(ok).unwrap().text.len(), 4096);
    let mut long = b"66;;".to_vec();
    long.extend(std::iter::repeat_n(b'a', 4097));
    let long: &'static [u8] = long.leak();
    assert_eq!(read(long), None);
}

#[test]
fn max_scale_matches_the_standard() {
    assert_eq!(MAX_SCALE, 7);
}
