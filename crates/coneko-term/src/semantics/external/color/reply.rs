//! xterm と kitty の色の問い合わせに対する返答。

use std::borrow::Cow;

use super::{Rgb, Terminator};
use terminal_specs::spec::kitty::colour::{write_query_reply, Answer};
use terminal_specs::spec::xterm::{ChangeColour, RgbSpecification};
use terminal_specs::WriteSequence;

/// 色の問い合わせへの返答 1 つ。色の OSC の実行（[`super::apply`]）が出す順に返し、入出力の係が
/// [`Reply::write`] で PTY へ書く。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reply<'a> {
    /// xterm の問い合わせ（OSC 4・10〜12）1 つへの返答。
    Xterm(ChangeColour),

    /// OSC 21 の問い合わせ全部への返答。
    Control {
        /// キーごとの答え（問い合わせと同じ順）。
        answers: Vec<ControlAnswer<'a>>,

        /// 問い合わせと同じ終わり。
        terminator: Terminator,
    },
}

/// OSC 21 の問い合わせのキー 1 つへの答え。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ControlAnswer<'a> {
    /// 知っているキー。
    Colour {
        /// 書かれたままのキー。
        key: &'a [u8],

        /// 今の色。動的な色なら `None`。
        colour: Option<Rgb>,
    },

    /// 知らないキー。
    Unknown(Cow<'a, str>),
}

impl<'a> ControlAnswer<'a> {
    /// 知らないキーへの答え。キーの壊れた UTF-8 は、置き換えの字（U+FFFD）にする。
    pub(super) fn unknown(key: &'a [u8]) -> Self {
        Self::Unknown(String::from_utf8_lossy(key))
    }
}

impl WriteSequence for Reply<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        match self {
            Reply::Xterm(colour) => colour.write(out),
            Reply::Control {
                answers,
                terminator,
            } => {
                let answers = answers.iter().map(|answer| match answer {
                    ControlAnswer::Colour { key, colour } => Answer::Colour {
                        key,
                        colour: colour.map(RgbSpecification::Bits8),
                    },
                    ControlAnswer::Unknown(key) => Answer::Unknown(key.as_bytes()),
                });
                write_query_reply(out, answers, *terminator);
            }
        }
    }
}
