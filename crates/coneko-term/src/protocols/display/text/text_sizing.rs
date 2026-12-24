//! kitty の字の大きさの命令（OSC 66）: メタデータと字の読み取りと書き出し、字をどのセルにどう置くか。
//! <https://sw.kovidgoyal.net/kitty/text-sizing-protocol/>
//!
//! キー・範囲・区切りの定義は `terminal-control-functions` の `kitty::text_sizing` のものを使う。
//!
//! 受信時はメタデータと字を読み、規格の範囲に収まるかを確かめる（[`Command::sized_text`]）。知っているキーの値が
//! 範囲の外なら、列全体を捨てる（規格は決めていないので、描いてはいけないものを描くより捨てる）。知らないキーは
//! 読み飛ばす。読んだ字は、ふつうの字として書くか、複数のセルにまたがる四角に分けるかを決め、四角の幅を字の幅
//! から決める（[`layout`]）。字はその場では書かず、まだ書いていない分（[`Rest`]）を返し、[`step`] が 1 つずつ書く。
//! 復元時は [`write_sized_text`] がメタデータと字を書き出す。

use terminal_control_functions::kitty::text_sizing::{
    MetadataKey, KEY_SEPARATOR, KEY_VALUE_SEPARATOR, MAX_FRACTION, MAX_TEXT_BYTES, MAX_WIDTH,
    METADATA_END, MIN_SCALE,
};
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;

use super::print::put;
use crate::terminal::last_char::LastChar;
use crate::terminal::screen::{Align, Screen, SizedBlock, MAX_SCALE};
use crate::terminal::shell_input::ShellInput;
use std::collections::VecDeque;
use unicode_width::UnicodeWidthStr;

use crate::vt::osc;
pub use crate::vt::osc::Terminator;
use crate::vt::sequence::write_decimal;
use terminal_control_functions::ecma48::sequence_byte::SEPARATOR;
/// `v`・`h` の値（[`SizedText::vertical`]・[`SizedText::horizontal`]）。
pub use terminal_control_functions::kitty::text_sizing::{HorizontalAlignment, VerticalAlignment};

/// 字の大きさの OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    data: &'a [u8],
    terminator: Terminator,
}

/// 読んだメタデータと字。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizedText<'a> {
    /// `s`。全体の倍率（1〜[`MAX_SCALE`]）。
    pub scale: u8,
    /// `w`。幅のセルの数（0〜7）。0 は端末が字から決める。
    pub width: u8,
    /// `n`。分数の倍率の分子。分子か分母が 0 なら、両方 0 にしてある（分数の倍率は無い）。
    pub numerator: u8,
    /// `d`。分数の倍率の分母。0 でなければ `numerator` より大きい。
    pub denominator: u8,
    /// `v`。縦の寄せ方。
    pub vertical: VerticalAlignment,
    /// `h`。横の寄せ方。
    pub horizontal: HorizontalAlignment,
    /// 字。空でなく、制御文字を含まない。
    pub text: &'a str,
}

impl<'a> Command<'a> {
    /// OSC の番号（Ps）。66。
    pub const NUMBER: u32 = KittyOsc::TextSizing as u32;

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        Self::NUMBER
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`66;s=2;ab` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        osc::split(self.data).1
    }

    /// OSC の終わり。
    #[cfg(test)]
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// メタデータと字を読む。次のときは `None`（列全体を捨てる）。
    ///
    /// - Ps の後に `;` が無い・メタデータの後に `;` が無い。
    /// - メタデータか字が UTF-8 でない。
    /// - 字が空・[`MAX_TEXT_BYTES`] を超える・制御文字（C0・DEL・C1）を含む。
    /// - `=` の無い `キー=値` がある。
    /// - 知っているキーの値が数でない・範囲の外。`d` が 0 でなく `n` 以下。
    pub fn sized_text(self) -> Option<SizedText<'a>> {
        // Ps の後に `;` が無ければ `body` は空で、次の行で `None` になる
        let (_, body) = osc::split(self.data);
        let sep = body.iter().position(|&b| b == METADATA_END)?;
        let meta = std::str::from_utf8(&body[..sep]).ok()?;
        let text = std::str::from_utf8(&body[sep + 1..]).ok()?;
        if text.is_empty() || text.len() > MAX_TEXT_BYTES || text.chars().any(char::is_control) {
            return None;
        }
        let (mut s, mut w, mut n, mut d) = (1u8, 0u8, 0u8, 0u8);
        let (mut v, mut h) = (VerticalAlignment::Top, HorizontalAlignment::Left);
        for pair in meta
            .split(char::from(KEY_SEPARATOR))
            .filter(|p| !p.is_empty())
        {
            let (key, value) = pair.split_once(char::from(KEY_VALUE_SEPARATOR))?;
            let key = match key.as_bytes() {
                &[b] => MetadataKey::try_from(b).ok(),
                _ => None,
            };
            let Some(key) = key else { continue };
            // 今の読み方（`str::parse::<u8>`。先頭の `+` を受ける）のまま
            let value: u8 = value.parse().ok()?;
            let within = |min: u32, max: u32| (min..=max).contains(&u32::from(value));
            match key {
                MetadataKey::Scale if within(MIN_SCALE, u32::from(MAX_SCALE)) => s = value,
                MetadataKey::Width if within(0, MAX_WIDTH) => w = value,
                MetadataKey::Numerator if within(0, MAX_FRACTION) => n = value,
                MetadataKey::Denominator if within(0, MAX_FRACTION) => d = value,
                MetadataKey::VerticalAlignment => {
                    v = VerticalAlignment::try_from(u32::from(value)).ok()?
                }
                MetadataKey::HorizontalAlignment => {
                    h = HorizontalAlignment::try_from(u32::from(value)).ok()?
                }
                MetadataKey::Scale
                | MetadataKey::Width
                | MetadataKey::Numerator
                | MetadataKey::Denominator => return None,
            }
        }
        if d != 0 && d <= n {
            return None;
        }
        // 分母が 0 か分子が 0 なら、分数の大きさは無いのと同じ（字が見えなくなるのを避ける）
        if d == 0 || n == 0 {
            n = 0;
            d = 0;
        }
        Some(SizedText {
            scale: s,
            width: w,
            numerator: n,
            denominator: d,
            vertical: v,
            horizontal: h,
            text,
        })
    }
}

/// OSC の中身を字の大きさの命令にする。Ps（最初の `;` の前）がちょうど 66 でなければ `None`
/// （`066` のような先頭が `0` の 2 桁以上のものも `None`）。中身が読めない形でも `Some` を返す
/// （読めないことは [`Command::sized_text`] が表す）。
#[inline]
pub(crate) fn from_osc(data: &[u8], terminator: Terminator) -> Option<Command<'_>> {
    match KittyOsc::try_from(osc::number(osc::split(data).0)?) {
        Ok(KittyOsc::TextSizing) => Some(Command { data, terminator }),
        _ => None,
    }
}

/// kitty の字の大きさ（`OSC 66 ; s=…:w=…[:n=…:d=…:v=…:h=…] ; 字 ST`）。分母が 0 なら、分数の倍率の
/// キーは書かない。
pub(crate) fn write_sized_text(out: &mut Vec<u8>, text: &SizedText<'_>) {
    osc::write_start(out);
    write_decimal(out, u64::from(u32::from(KittyOsc::TextSizing)));
    out.push(SEPARATOR);
    let fraction = [
        (MetadataKey::Numerator, u32::from(text.numerator)),
        (MetadataKey::Denominator, u32::from(text.denominator)),
        (MetadataKey::VerticalAlignment, u32::from(text.vertical)),
        (MetadataKey::HorizontalAlignment, u32::from(text.horizontal)),
    ];
    let size = [
        (MetadataKey::Scale, u32::from(text.scale)),
        (MetadataKey::Width, u32::from(text.width)),
    ];
    let fraction = if text.denominator != 0 {
        &fraction[..]
    } else {
        &[]
    };
    for (i, &(key, v)) in size.iter().chain(fraction).enumerate() {
        if i > 0 {
            out.push(KEY_SEPARATOR);
        }
        out.extend_from_slice(&[u8::from(key), KEY_VALUE_SEPARATOR]);
        write_decimal(out, u64::from(v));
    }
    out.push(METADATA_END);
    out.extend_from_slice(text.text.as_bytes());
    Terminator::St.write(out);
}

/// 置き方に分けた字（[`layout`]）の、まだ書いていない分（[`apply`] の出力）。入出力の係が持ち越しに置き、[`step`] で
/// 1 つずつ書く。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Rest {
    /// ふつうの大きさ・幅の字（`s=1`、`w` なし、分数なし）。`text` の `at` バイト目から先を、ふつうに書く。
    Plain { text: String, at: usize },
    /// 複数のセルにまたがる字。左から順に書く。
    Blocks(VecDeque<SizedBlock>),
}

fn vertical(v: VerticalAlignment) -> Align {
    match v {
        VerticalAlignment::Top => Align::Start,
        VerticalAlignment::Bottom => Align::End,
        VerticalAlignment::Centre => Align::Center,
    }
}

fn horizontal(h: HorizontalAlignment) -> Align {
    match h {
        HorizontalAlignment::Left => Align::Start,
        HorizontalAlignment::Right => Align::End,
        HorizontalAlignment::Centre => Align::Center,
    }
}

/// 読んだ字（[`Command::sized_text`]）を、置き方に分ける。
fn layout(sized: SizedText<'_>) -> Rest {
    let SizedText {
        scale: s,
        width: w,
        numerator: n,
        denominator: d,
        vertical: v,
        horizontal: h,
        text,
    } = sized;
    let (vertical, horizontal) = (vertical(v), horizontal(h));
    if s == 1 && w == 0 && d == 0 {
        return Rest::Plain {
            text: text.to_string(),
            at: 0,
        };
    }
    let block = |text: &str, cols: usize| SizedBlock {
        text: text.into(),
        cols: cols as u8,
        scale: s,
        numerator: n,
        denominator: d,
        vertical,
        horizontal,
    };
    if w > 0 {
        return Rest::Blocks([block(text, usize::from(w) * usize::from(s))].into());
    }
    // 幅が 0 なら、ふつうの字と同じに幅を決めて、1 つずつの四角に分ける。
    let mut clusters: Vec<String> = Vec::new();
    for c in text.chars() {
        let join = clusters.last().is_some_and(|l| l.ends_with('\u{200D}'))
            || unicode_width::UnicodeWidthChar::width(c) == Some(0);
        match clusters.last_mut() {
            Some(last) if join => last.push(c),
            _ if join => {}
            _ => clusters.push(c.to_string()),
        }
    }
    let blocks = clusters
        .iter()
        .map(|c| {
            block(
                c,
                UnicodeWidthStr::width(c.as_str()).clamp(1, 2) * usize::from(s),
            )
        })
        .collect();
    Rest::Blocks(blocks)
}

/// OSC 66。字はここでは書かず、書く字を返す（[`step`] が 1 つずつ書く）。
/// 大きさを変えた字が空なら、直前の字（`last`）を忘れて `None` を返す。読めない命令も `None`。
pub(crate) fn apply(last: &mut LastChar, command: Command<'_>) -> Option<Rest> {
    match command.sized_text().map(layout)? {
        Rest::Blocks(blocks) if blocks.is_empty() => {
            last.forget();
            None
        }
        rest => Some(rest),
    }
}

/// 残りの字を 1 つ（ふつうの字は 1 字、大きさを変えた字は四角 1 つ）書き、まだ残りがあるかを返す。ふつうの字は
/// 入力の字と同じに書く（[`put`]。REP のために覚え、シェルが入力を受けている間なら行に印を付ける）。大きさを変えた
/// 字は REP で繰り返せないので、書き終えたら直前の字（`last`）を忘れる。
#[inline]
pub(crate) fn step(
    last: &mut LastChar,
    shell: &ShellInput,
    screen: &mut Screen,
    rest: &mut Rest,
) -> bool {
    match rest {
        Rest::Plain { text, at } => {
            if let Some(c) = text[*at..].chars().next() {
                put(last, shell, screen, c);
                *at += c.len_utf8();
            }
            *at < text.len()
        }
        Rest::Blocks(blocks) => {
            if let Some(block) = blocks.pop_front() {
                screen.print_sized(block);
            }
            let more = !blocks.is_empty();
            if !more {
                last.forget();
            }
            more
        }
    }
}

#[cfg(test)]
mod tests {
    //! 字の大きさの命令のテスト。期待値はリテラルで書く。

    use super::*;
    use crate::vt::parser::{read_one, read_osc, Sequence};
    use crate::vt::sequence::bytes;

    fn read(data: &'static [u8]) -> Option<SizedText<'static>> {
        from_osc(data, Terminator::Bel)
            .expect("OSC 66")
            .sized_text()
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
        assert!(from_osc(b"66;;a", Terminator::Bel).is_some());
        assert!(from_osc(b"66", Terminator::Bel).is_some());
        for data in [&b"066;;a"[..], b"6;;a", b"660;;a", b""] {
            assert_eq!(from_osc(data, Terminator::Bel), None, "{data:?}");
        }
        let c = from_osc(b"66;s=2;ab", Terminator::St).unwrap();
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

    /// 字の大きさの OSC が型付きの命令になる。番号だけのもの（中身の無いもの）も、この機能の命令になる。
    #[test]
    fn text_sizing_osc_is_typed() {
        let kinds = read_osc(b"\x1b]66;s=2;ab\x1b\\\x1b]66\x07", |d, terminator| {
            from_osc(d, terminator).map(|c| {
                let value = format!("{:?}", c.sized_text());
                (c.data().to_vec(), c.terminator() == Terminator::Bel, value)
            })
        });
        let s = |v: &str| v.to_string();
        assert_eq!(
            kinds,
            [
                Some((
                    b"66;s=2;ab".to_vec(),
                    false,
                    s("Some(SizedText { scale: 2, width: 0, numerator: 0, denominator: 0, vertical: Top, horizontal: Left, text: \"ab\" })")
                )),
                Some((b"66".to_vec(), true, s("None"))),
            ]
        );
    }

    /// 文字サイズの整数倍率と分数倍率を読み戻し、位置合わせと本文が保たれる。
    #[test]
    fn sized_text() {
        let whole = SizedText {
            scale: 2,
            width: 1,
            numerator: 0,
            denominator: 0,
            vertical: VerticalAlignment::Top,
            horizontal: HorizontalAlignment::Left,
            text: "ab",
        };
        let b = bytes(|o| write_sized_text(o, &whole));
        assert_eq!(b, b"\x1b]66;s=2:w=1;ab\x1b\\");
        read_one(&b, |s| {
            let Sequence::Osc { data, terminator } = s else {
                panic!("想定外の命令: {s:?}")
            };
            let t = from_osc(data, terminator).expect("字の大きさの命令");
            assert_eq!(t.sized_text(), Some(whole));
        });

        let fraction = SizedText {
            scale: 1,
            width: 1,
            numerator: 1,
            denominator: 3,
            vertical: VerticalAlignment::Bottom,
            horizontal: HorizontalAlignment::Centre,
            text: "x",
        };
        let b = bytes(|o| write_sized_text(o, &fraction));
        assert_eq!(b, b"\x1b]66;s=1:w=1:n=1:d=3:v=1:h=2;x\x1b\\");
        read_one(&b, |s| {
            let Sequence::Osc { data, terminator } = s else {
                panic!("想定外の命令: {s:?}")
            };
            let t = from_osc(data, terminator).expect("字の大きさの命令");
            assert_eq!(t.sized_text(), Some(fraction));
        });
    }

    // ---- 置き方（`layout`） ----

    /// `data` は `66;` より後ろ（`メタデータ;字`）。読んでから置き方に分ける。
    fn parse(data: &[u8]) -> Option<Rest> {
        let data = [b"66;", data].concat();
        from_osc(&data, Terminator::Bel)
            .and_then(|c| c.sized_text())
            .map(layout)
    }

    fn plain(text: &str) -> Rest {
        Rest::Plain {
            text: text.into(),
            at: 0,
        }
    }

    fn blocks(data: &str) -> Vec<SizedBlock> {
        match parse(data.as_bytes()) {
            Some(Rest::Blocks(b)) => b.into(),
            other => panic!("not blocks: {other:?}"),
        }
    }

    #[test]
    fn plain_when_nothing_to_size() {
        assert_eq!(parse(b";abc"), Some(plain("abc")));
        assert_eq!(parse(b"s=1:v=2;abc"), Some(plain("abc")));
    }

    #[test]
    fn scale_splits_per_character() {
        let b = blocks("s=2;ab");
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].cols, b[0].scale, &*b[0].text), (2, 2, "a"));
        let b = blocks("s=3;あ");
        assert_eq!((b[0].cols, b[0].scale), (6, 3));
    }

    #[test]
    fn explicit_width_keeps_text_in_one_block() {
        let b = blocks("w=2:s=2;abc");
        assert_eq!(b.len(), 1);
        assert_eq!((b[0].cols, b[0].scale, &*b[0].text), (4, 2, "abc"));
    }

    #[test]
    fn fraction_and_alignment() {
        let b = blocks("n=1:d=2:w=1:v=2:h=1;ab");
        assert_eq!((b[0].cols, b[0].scale), (1, 1));
        assert_eq!((b[0].numerator, b[0].denominator), (1, 2));
        assert_eq!(
            (b[0].vertical, b[0].horizontal),
            (Align::Center, Align::End)
        );
    }

    #[test]
    fn combining_marks_join_the_previous_character() {
        let b = blocks("s=2;e\u{301}x");
        assert_eq!(b.len(), 2);
        assert_eq!(&*b[0].text, "e\u{301}");
    }

    #[test]
    fn layout_drops_invalid_input() {
        for bad in [
            "s=0;a",
            "s=8;a",
            "w=8;a",
            "n=16:d=1;a",
            "n=2:d=2;a",
            "n=3:d=2;a",
            "v=3;a",
            "h=3;a",
            "s=x;a",
            "s;a",
            "s=2",
            "s=2;",
            "s=2;a\u{7}b",
            "s=2;a\u{1b}b",
            "s=2;a\u{85}",
        ] {
            assert_eq!(parse(bad.as_bytes()), None, "{bad:?}");
        }
        assert_eq!(parse(b"s=2;\xff"), None);
        let long = format!("s=2;{}", "a".repeat(4096 + 1));
        assert_eq!(parse(long.as_bytes()), None);
    }

    #[test]
    fn layout_ignores_unknown_keys() {
        assert_eq!(blocks("s=2:z=9;a")[0].scale, 2);
        // n だけ（d が 0）は分数の大きさにならない
        assert_eq!(parse(b"n=1;a"), Some(plain("a")));
        // 分子が 0 でも同じ
        assert_eq!(parse(b"n=0:d=2;a"), Some(plain("a")));
    }
}
