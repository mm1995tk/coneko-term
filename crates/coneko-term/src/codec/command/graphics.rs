//! kitty graphics protocol（APC `G`）の命令の読み取りと、返事や画像の書き出し。
//!
//! キーと値の定義は `terminal-control-functions` の `kitty::graphics` を使う。ここが受け持つのは構文と
//! 値の型まで:
//!
//! - APC の本体を、制御データ（`;` の前）とペイロード（`;` の後、base64 のまま）に分ける（[`from_apc`]）。
//! - 動作（`a=`）ごとに、その動作が使うキーの区分の読み口（[`Keys`]）を渡す（[`Command::request`]）。
//!   区分は型で分かれているので、例えば `a=a` の `s`（再生の状態）を送信の `s`（幅）として読めない。
//! - 値を数・符号つきの数・規格の値の型に読む。同じキーが何度あっても最後のものを使い、`key=value` の形で
//!   ない欄は飛ばす。
//! - 返事のバイト列を書く（[`Response`]）。
//! - 画面の復元用に画像（[`write_image`]）と配置（[`write_placement`]）を書き出す。
//!   どちらも返事を抑え（`q=2`）、配置ではカーソルを動かさない（`C=1`）。
//!
//! 省略時の値、規格に無い数や対応しない値の扱い、誤りの符号と文言とその順番、分割送信の続きの状態、
//! 画像の保持と配置は端末本体が持つ（規格の crate の説明のとおり、誤りの符号は端末が選ぶ）。
//!
//! 端末本体は [`Command::payload`] の各塊を [`crate::vt::base64::Base64Decoder`] に渡して復号する。
//! 命令の読み取りはどれも制御データのバイト列を後ろから走査するだけで、確保しない。

mod encode;
mod keys;
mod response;

pub use encode::{write_image, write_placement, Image, Placement, IMAGE_CHUNK};
pub use keys::{InvalidValue, Key, Keys, Numbered};
pub use response::{Response, Target};
pub use terminal_control_functions::kitty::graphics::{
    diacritic_number, Action, AnimationKey, AnimationState, CompositionKey, CompositionMode,
    Compression, CursorMovement, Delete, DeleteKey, DeleteTarget, DisplayKey, Format, FrameKey,
    ImageKey, Medium, PlacementKind, Quiet, TransmissionKey, PLACEHOLDER,
};

use keys::{last, lenient};
use terminal_control_functions::kitty::graphics::{
    GeneralKey, More, APC_IDENTIFIER, CONTROL_DATA_END,
};

/// APC `G` の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    control: &'a [u8],
    payload: Option<&'a [u8]>,
}

/// APC の本体（`ESC _` の後から ST の前まで）を、kitty graphics の命令として読む。`G` で始まらなければ `None`。
pub fn from_apc(data: &[u8]) -> Option<Command<'_>> {
    let body = data.strip_prefix(&[APC_IDENTIFIER])?;
    let (control, payload) = match body.iter().position(|&b| b == CONTROL_DATA_END) {
        Some(p) => (&body[..p], Some(&body[p + 1..])),
        None => (body, None),
    };
    Some(Command { control, payload })
}

impl<'a> Command<'a> {
    /// 制御データ（`G` の後から `;` の前まで）。
    pub fn control(self) -> &'a [u8] {
        self.control
    }

    /// ペイロード（`;` の後。base64 のまま）。`;` が無ければ `None`。
    pub fn payload(self) -> Option<&'a [u8]> {
        self.payload
    }

    /// APC の本体（`G` から ST の前まで）のバイト数。
    pub fn body_len(self) -> usize {
        1 + self.control.len() + self.payload.map_or(0, |p| 1 + p.len())
    }

    /// 続きの塊があるか（`m=1`）。数として読めない値は 0（続きなし）とみなす。
    pub fn more(self) -> bool {
        lenient(self.control, u8::from(TransmissionKey::More)) == u32::from(More::Remaining)
    }

    /// 送り手が付けた返事の宛先（`i`・`I`・`p`・`q`）。読めない値は 0。
    pub fn target(self) -> Target {
        Target {
            id: lenient(self.control, u8::from(ImageKey::ImageId)),
            number: lenient(self.control, u8::from(ImageKey::ImageNumber)),
            placement: lenient(self.control, u8::from(ImageKey::PlacementId)),
            quiet: lenient(self.control, u8::from(GeneralKey::Quiet)),
        }
    }

    /// 画像と配置を指すキー（`i`・`I`・`p`）を厳しく読む口。
    pub fn image(self) -> Keys<'a, ImageKey> {
        Keys::new(self.control)
    }

    /// 動作（`a=`）で振り分けた、その動作が使う区分の読み口。
    pub fn request(self) -> Request<'a> {
        let control = self.control;
        let action = match last(control, u8::from(GeneralKey::Action)) {
            None => Some(Action::Transmit),
            Some(&[byte]) => Action::try_from(byte).ok(),
            Some(_) => None,
        };
        let Some(action) = action else {
            return Request::Unknown;
        };
        match action {
            Action::Transmit => Request::Transmit {
                transmission: Keys::new(control),
            },
            Action::TransmitAndDisplay => Request::TransmitAndDisplay {
                transmission: Keys::new(control),
                display: Keys::new(control),
            },
            Action::Query => Request::Query {
                transmission: Keys::new(control),
            },
            Action::Frame => Request::Frame {
                transmission: Keys::new(control),
                frame: Keys::new(control),
            },
            Action::Put => Request::Put {
                display: Keys::new(control),
            },
            Action::Delete => Request::Delete(Keys::new(control)),
            Action::Animate => Request::Animate(Keys::new(control)),
            Action::Compose => Request::Compose(Keys::new(control)),
        }
    }
}

/// 動作ごとの、その動作が使う区分の読み口（規格の crate の「動作ごとに使う区分」の表のとおり）。
/// 全体の区分（`a`・`q`）と [`ImageKey`] は、[`Command::target`] と [`Command::image`] で読む。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    /// `a=t`（`a` が無いときも）。データを送るだけ。
    Transmit {
        /// 送信の区分。
        transmission: Keys<'a, TransmissionKey>,
    },
    /// `a=T`。データを送って表示する。
    TransmitAndDisplay {
        /// 送信の区分。
        transmission: Keys<'a, TransmissionKey>,
        /// 表示の区分。
        display: Keys<'a, DisplayKey>,
    },
    /// `a=q`。読み込めるかの問い合わせ。
    Query {
        /// 送信の区分。
        transmission: Keys<'a, TransmissionKey>,
    },
    /// `a=f`。アニメーションのコマのデータを送る。
    Frame {
        /// 送信の区分。
        transmission: Keys<'a, TransmissionKey>,
        /// コマの読み込みの区分。
        frame: Keys<'a, FrameKey>,
    },
    /// `a=p`。送ってある画像を表示する。
    Put {
        /// 表示の区分。
        display: Keys<'a, DisplayKey>,
    },
    /// `a=d`。消す。
    Delete(Keys<'a, DeleteKey>),
    /// `a=a`。アニメーションを操作する。
    Animate(Keys<'a, AnimationKey>),
    /// `a=c`。アニメーションのコマを合成する。
    Compose(Keys<'a, CompositionKey>),
    /// 規格に無い `a=` の値。
    Unknown,
}

#[cfg(test)]
fn cmd(data: &[u8]) -> Command<'_> {
    from_apc(data).expect("G で始まる")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::decode::testing::{decode_all_splits, Ev};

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

    /// G で始まる APC が画像命令になる。
    /// 本文中のセミコロンを含め、制御部と画像データの境界を保つ。
    #[test]
    fn kitty_graphics_is_typed() {
        assert_eq!(
            decode_all_splits(b"\x1b_Ga=q\x1b\\\x1b_Ga=T,f=100;iVBO;Rw==\x1b\\\x1b_G\x1b\\"),
            vec![
                Ev::Graphics(b"a=q".to_vec(), None),
                Ev::Graphics(b"a=T,f=100".to_vec(), Some(b"iVBO;Rw==".to_vec())),
                Ev::Graphics(vec![], None),
            ]
        );
    }
}
