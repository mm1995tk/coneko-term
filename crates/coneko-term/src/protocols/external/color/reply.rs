//! xterm と kitty の色の問い合わせに対する返信を書き出す。

use super::{Rgb, Terminator, XtermTarget};
use crate::vt::sequence::write_decimal;
use std::io::Write as _;
use terminal_specs::spec::kitty::colour::{KEY_SEPARATOR, KEY_VALUE_SEPARATOR, UNKNOWN_KEY};
use terminal_specs::spec::kitty::OperatingSystemCommand as KittyOsc;
use terminal_specs::spec::xterm::OperatingSystemCommand as XtermOsc;
use terminal_specs::WriteSequence;

/// xterm の問い合わせ（OSC 4・10〜12）への返答 1 つを `out` の後ろに書く。
///
/// 形は `ESC ] 4 ; 番号 ; rgb:rrrr/gggg/bbbb` か `ESC ] 10 ; rgb:…`（11・12 も同じ）で、終わりは `terminator`。
/// 色は 16 ビットずつ書く（xterm.js と同じ書き方）。
pub fn write_query_reply(
    out: &mut impl Extend<u8>,
    target: XtermTarget,
    colour: Rgb,
    terminator: Terminator,
) {
    write_osc_start(out);
    match target {
        XtermTarget::Palette(i) => {
            write_decimal(out, u32::from(XtermOsc::ChangeColourNumber).into());
            out.extend(*b";");
            write_decimal(out, i.into());
        }
        XtermTarget::Dynamic(d) => write_decimal(out, d.number().into()),
    }
    out.extend(*b";");
    let [r, g, b] = colour.map(|c| u16::from(c) * 0x101);
    out.extend(format!("rgb:{r:04x}/{g:04x}/{b:04x}").into_bytes());
    out.extend(terminator.bytes().iter().copied());
}

fn write_osc_start(out: &mut impl Extend<u8>) {
    crate::vt::osc::write_start(out);
}

/// 色の問い合わせへの返答 1 つ。色の OSC の実行（[`super::apply`]）が出す順に返し、入出力の係が
/// [`Reply::write`] で PTY へ書く。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reply {
    /// xterm の問い合わせ（OSC 4・10〜12）1 つへの返答（[`write_query_reply`]）。
    Xterm {
        /// 問い合わせた色。
        target: XtermTarget,
        /// 答える色。
        colour: Rgb,
        /// 頼みの終わり（返答も同じ終わりで書く）。
        terminator: Terminator,
    },
    /// OSC 21 の問い合わせ全部への返答。1 つの OSC 21 にまとめて書いたもの（[`ControlReply`]）。
    Control(Vec<u8>),
}

impl WriteSequence for Reply {
    fn write(&self, out: &mut impl Extend<u8>) {
        match self {
            Reply::Xterm {
                target,
                colour,
                terminator,
            } => write_query_reply(out, *target, *colour, *terminator),
            Reply::Control(bytes) => out.extend(bytes.iter().copied()),
        }
    }
}

/// OSC 21 の返答を 1 つにまとめて書く。
///
/// 形は `ESC ] 21 ; キー=色 ; unknown=… ST`。項目が 1 つも無ければ何も書かない。
#[derive(Debug, Default)]
pub struct ControlReply {
    out: Vec<u8>,
    items: usize,
}

impl ControlReply {
    fn item(&mut self) {
        if self.items == 0 {
            write_osc_start(&mut self.out);
            let _ = write!(self.out, "{};", u32::from(KittyOsc::ColourControl));
        } else {
            self.out.push(KEY_SEPARATOR);
        }
        self.items += 1;
    }

    /// 問い合わせへの返答。`key=rgb:rr/gg/bb`、動的な色（`None`）なら `key=`。
    pub fn colour(&mut self, key: &[u8], colour: Option<Rgb>) {
        self.item();
        self.out.extend_from_slice(key);
        self.out.push(KEY_VALUE_SEPARATOR);
        if let Some([r, g, b]) = colour {
            let _ = write!(self.out, "rgb:{r:02x}/{g:02x}/{b:02x}");
        }
    }

    /// 知らないキーへの返答。`unknown=` の後ろに、キーを詰め物なしの base64 にしたものを書く。
    ///
    /// キーの壊れた UTF-8 は、置き換えの字（U+FFFD）にしてから base64 にする。
    pub fn unknown(&mut self, key: &[u8]) {
        self.item();
        self.out.extend_from_slice(UNKNOWN_KEY.as_bytes());
        self.out.push(KEY_VALUE_SEPARATOR);
        let mut b64 = Base64::new(&mut self.out);
        for chunk in key.utf8_chunks() {
            b64.extend(chunk.valid().as_bytes());
            if !chunk.invalid().is_empty() {
                b64.extend(
                    char::REPLACEMENT_CHARACTER
                        .encode_utf8(&mut [0; 4])
                        .as_bytes(),
                );
            }
        }
        b64.finish();
    }

    /// 返答を終える。項目が 1 つでもあれば終わりを書いた返答を返し、無ければ `None`。
    pub fn finish(mut self, terminator: Terminator) -> Option<Vec<u8>> {
        if self.items == 0 {
            return None;
        }
        self.out.extend_from_slice(terminator.bytes());
        Some(self.out)
    }
}

/// 詰め物なしの base64 を、確保せずに書く。
struct Base64<'o> {
    out: &'o mut Vec<u8>,
    buf: [u8; 3],
    len: usize,
}

impl<'o> Base64<'o> {
    const TABLE: &'static [u8; 64] =
        b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    fn new(out: &'o mut Vec<u8>) -> Self {
        Base64 {
            out,
            buf: [0; 3],
            len: 0,
        }
    }

    fn extend(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.buf[self.len] = b;
            self.len += 1;
            if self.len == 3 {
                self.flush();
            }
        }
    }

    fn flush(&mut self) {
        let n = self.buf[..self.len]
            .iter()
            .enumerate()
            .fold(0u32, |a, (i, &b)| a | u32::from(b) << (16 - 8 * i));
        for i in 0..=self.len {
            self.out
                .push(Self::TABLE[(n >> (18 - 6 * i) & 63) as usize]);
        }
        self.len = 0;
    }

    fn finish(mut self) {
        if self.len > 0 {
            self.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocols::external::color::Dynamic;

    #[test]
    fn xterm_replies() {
        let mut out = Vec::new();
        write_query_reply(
            &mut out,
            XtermTarget::Palette(1),
            [0xcd, 0, 0],
            Terminator::Bel,
        );
        assert_eq!(out, b"\x1b]4;1;rgb:cdcd/0000/0000\x07");
        out.clear();
        write_query_reply(
            &mut out,
            XtermTarget::Dynamic(Dynamic::Foreground),
            [0xff, 0x01, 0x80],
            Terminator::St,
        );
        assert_eq!(out, b"\x1b]10;rgb:ffff/0101/8080\x1b\\");
        out.clear();
        write_query_reply(
            &mut out,
            XtermTarget::Dynamic(Dynamic::Background),
            [0; 3],
            Terminator::Bel,
        );
        write_query_reply(
            &mut out,
            XtermTarget::Dynamic(Dynamic::Cursor),
            [255; 3],
            Terminator::Bel,
        );
        assert_eq!(
            out,
            b"\x1b]11;rgb:0000/0000/0000\x07\x1b]12;rgb:ffff/ffff/ffff\x07"
        );
    }

    #[test]
    fn control_replies() {
        let mut reply = ControlReply::default();
        reply.colour(b"foreground", Some([0xff, 0, 0x0a]));
        reply.colour(b"cursor_text", None);
        reply.unknown(b"nonsense");
        reply.colour(b"007", Some([1, 2, 3]));
        assert_eq!(
            reply.finish(Terminator::St).as_deref(),
            Some(&b"\x1b]21;foreground=rgb:ff/00/0a;cursor_text=;unknown=bm9uc2Vuc2U;007=rgb:01/02/03\x1b\\"[..])
        );

        assert_eq!(ControlReply::default().finish(Terminator::Bel), None);
    }

    #[test]
    fn unknown_keys_are_base64_without_padding() {
        for (key, encoded) in [
            (&b""[..], &b""[..]),
            (b"f", b"Zg"),
            (b"fo", b"Zm8"),
            (b"foo", b"Zm9v"),
            (b"256", b"MjU2"),
            (b"-1", b"LTE"),
            // 壊れた UTF-8 は U+FFFD（EF BF BD）にしてから
            (b"a\xffb", b"Ye+/vWI"),
            (b"x\xe3", b"eO+/vQ"),
            (b"\xe3\x81", b"77+9"),
        ] {
            let mut reply = ControlReply::default();
            reply.unknown(key);
            let out = reply.finish(Terminator::Bel).expect("返答");
            let mut expected = b"\x1b]21;unknown=".to_vec();
            expected.extend_from_slice(encoded);
            expected.push(0x07);
            assert_eq!(out, expected, "{key:?}");
        }
    }
}
