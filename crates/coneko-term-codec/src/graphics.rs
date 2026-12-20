//! kitty graphics protocol（APC `G`）の命令の読み取りと、返事の書き出し。
//!
//! キーと値の定義は `terminal-control-functions` の `kitty::graphics` を使う。ここが受け持つのは構文と
//! 値の型まで:
//!
//! - APC の本体を、制御データ（`;` の前）とペイロード（`;` の後、base64 のまま）に分ける（[`from_apc`]）。
//! - 動作（`a=`）ごとに、その動作が使うキーの区分の読み口（[`Keys`]）を渡す（[`Command::request`]）。
//!   区分は型で分かれているので、例えば `a=a` の `s`（再生の状態）を送信の `s`（幅）として読めない。
//! - 値を数・符号つきの数・規格の値の型に読む。同じキーが何度あっても最後のものを使い、`key=value` の形で
//!   ない欄は飛ばす。
//! - ペイロードの base64 を、届いた塊ごとに戻す（[`Base64Decoder`]）。
//! - 返事のバイト列を書く（[`Response`]）。
//!
//! 省略時の値、規格に無い数や対応しない値の扱い、誤りの符号と文言とその順番、分割送信の続きの状態、
//! 画像の保持と配置は端末本体が持つ（規格の crate の説明のとおり、誤りの符号は端末が選ぶ）。
//!
//! 読み取りはどれも制御データのバイト列を後ろから走査するだけで、確保しない。

use std::marker::PhantomData;

pub use terminal_control_functions::kitty::graphics::{
    diacritic_number, Action, AnimationKey, AnimationState, CompositionKey, CompositionMode,
    Compression, CursorMovement, Delete, DeleteKey, DeleteTarget, DisplayKey, Format, FrameKey,
    ImageKey, Medium, PlacementKind, Quiet, TransmissionKey, PLACEHOLDER,
};

use crate::sequence::write_decimal;
use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::graphics::{
    GeneralKey, More, APC_IDENTIFIER, CONTROL_DATA_END, ERROR_SEPARATOR, KEY_SEPARATOR,
    KEY_VALUE_SEPARATOR, OK,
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
        lenient(self.control, TransmissionKey::More.byte()) == More::Remaining.number()
    }

    /// 送り手が付けた返事の宛先（`i`・`I`・`p`・`q`）。読めない値は 0。
    pub fn target(self) -> Target {
        Target {
            id: lenient(self.control, ImageKey::ImageId.byte()),
            number: lenient(self.control, ImageKey::ImageNumber.byte()),
            placement: lenient(self.control, ImageKey::PlacementId.byte()),
            quiet: lenient(self.control, GeneralKey::Quiet.byte()),
        }
    }

    /// 画像と配置を指すキー（`i`・`I`・`p`）を厳しく読む口。
    pub fn image(self) -> Keys<'a, ImageKey> {
        Keys::new(self.control)
    }

    /// 動作（`a=`）で振り分けた、その動作が使う区分の読み口。
    pub fn request(self) -> Request<'a> {
        let control = self.control;
        let action = match last(control, GeneralKey::Action.byte()) {
            None => Some(Action::Transmit),
            Some(&[byte]) => Action::from_byte(byte),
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
            _ => Request::Unknown,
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

/// キーの区分の型（[`TransmissionKey`] など）。この crate の外では実装できない。
pub trait Key: Copy + sealed::Sealed {
    /// キーの字。
    fn byte(self) -> u8;
}

mod sealed {
    pub trait Sealed {}
}

macro_rules! key_category {
    ($($ty:ty),*) => {$(
        impl sealed::Sealed for $ty {}
        impl Key for $ty {
            fn byte(self) -> u8 {
                <$ty>::byte(self)
            }
        }
    )*};
}

key_category!(
    ImageKey,
    TransmissionKey,
    DisplayKey,
    FrameKey,
    CompositionKey,
    AnimationKey,
    DeleteKey
);

/// 値が読めない。数の値のキーでは数として読めないこと（規格に無い数は誤りにせず [`Numbered::Other`]）、
/// 字の値のキー（`t`・`o`）では規格に定義の無い値であることを表す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidValue;

/// 数の値。規格にある数か、規格に無い数か。規格に無い数をどう扱うかは端末本体が決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Numbered<T> {
    /// 規格にある数。
    Known(T),
    /// 規格に無い数。
    Other(u32),
}

/// 制御データを、区分 `K` のキーで読む口。中身は制御データのバイト列 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys<'a, K> {
    control: &'a [u8],
    key: PhantomData<K>,
}

impl<'a, K: Key> Keys<'a, K> {
    fn new(control: &'a [u8]) -> Self {
        Keys {
            control,
            key: PhantomData,
        }
    }

    /// 書かれたままの値。無ければ `None`。
    pub fn raw(self, key: K) -> Option<&'a [u8]> {
        last(self.control, key.byte())
    }

    /// 0 以上の数（10 進で 10 桁まで、u32 に収まるもの）。無ければ `Ok(None)`。
    pub fn number(self, key: K) -> Result<Option<u32>, InvalidValue> {
        self.raw(key)
            .map(|v| number(v).ok_or(InvalidValue))
            .transpose()
    }

    /// 符号つきの数（`-` を付けてよい）。無ければ `Ok(None)`。`-` を除いた部分は [`Keys::number`] と同じく
    /// 読み、i32 の上限を超える正の数は読めない。i32 の下限より小さい負の数は下限に収める。
    pub fn signed(self, key: K) -> Result<Option<i32>, InvalidValue> {
        self.raw(key)
            .map(|v| signed(v).ok_or(InvalidValue))
            .transpose()
    }

    fn numbered<T>(
        self,
        key: K,
        from: fn(u32) -> Option<T>,
    ) -> Result<Option<Numbered<T>>, InvalidValue> {
        Ok(self
            .number(key)?
            .map(|n| from(n).map_or(Numbered::Other(n), Numbered::Known)))
    }

    fn letter<T>(self, key: K, from: fn(u8) -> Option<T>) -> Result<Option<T>, InvalidValue> {
        match self.raw(key) {
            None => Ok(None),
            Some(&[byte]) => from(byte).map(Some).ok_or(InvalidValue),
            Some(_) => Err(InvalidValue),
        }
    }
}

impl Keys<'_, TransmissionKey> {
    /// `t`。送り方。
    pub fn medium(self) -> Result<Option<Medium>, InvalidValue> {
        self.letter(TransmissionKey::Medium, Medium::from_byte)
    }

    /// `o`。データの圧縮。
    pub fn compression(self) -> Result<Option<Compression>, InvalidValue> {
        self.letter(TransmissionKey::Compression, Compression::from_byte)
    }

    /// `f`。データの形式。
    pub fn format(self) -> Result<Option<Numbered<Format>>, InvalidValue> {
        self.numbered(TransmissionKey::Format, Format::from_number)
    }
}

impl Keys<'_, DisplayKey> {
    /// `C`。カーソルの動かし方。
    pub fn cursor_movement(self) -> Result<Option<Numbered<CursorMovement>>, InvalidValue> {
        self.numbered(DisplayKey::CursorMovement, CursorMovement::from_number)
    }

    /// `U`。配置の種類。
    pub fn placement_kind(self) -> Result<Option<Numbered<PlacementKind>>, InvalidValue> {
        self.numbered(DisplayKey::PlacementKind, PlacementKind::from_number)
    }
}

impl Keys<'_, FrameKey> {
    /// `X`。画素の合わせ方。
    pub fn composition_mode(self) -> Result<Option<Numbered<CompositionMode>>, InvalidValue> {
        self.numbered(FrameKey::CompositionMode, CompositionMode::from_number)
    }
}

impl Keys<'_, CompositionKey> {
    /// `C`。画素の合わせ方。
    pub fn composition_mode(self) -> Result<Option<Numbered<CompositionMode>>, InvalidValue> {
        self.numbered(
            CompositionKey::CompositionMode,
            CompositionMode::from_number,
        )
    }
}

impl Keys<'_, AnimationKey> {
    /// `s`。再生の状態。
    pub fn state(self) -> Result<Option<Numbered<AnimationState>>, InvalidValue> {
        self.numbered(AnimationKey::State, AnimationState::from_number)
    }
}

impl Keys<'_, DeleteKey> {
    /// `d`。消すもの。無ければ `d=a`。1 字でないか、規格に無い字なら `None`。
    pub fn delete(self) -> Option<Delete> {
        match self.raw(DeleteKey::Target) {
            None => Some(Delete {
                target: DeleteTarget::All,
                free: false,
            }),
            Some(&[byte]) => Delete::from_byte(byte),
            Some(_) => None,
        }
    }
}

/// 送り手が付けた返事の宛先。読めない値は 0。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Target {
    /// `i`。画像の ID。
    pub id: u32,
    /// `I`。画像の番号。
    pub number: u32,
    /// `p`。配置の ID。0 は返事に書かない。
    pub placement: u32,
    /// `q`。返事の抑え方（[`Quiet`]。1 は成功の返事を、2 以上は失敗の返事も抑える）。
    pub quiet: u32,
}

/// 返事 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Response<'a> {
    /// 送り手が付けた宛先。返事をするかは、`id` と `number` が両方 0 でないことと `quiet` で決める。
    pub target: Target,
    /// 書き出す `i=` に使う ID（端末が決めた ID や、番号で引いた画像の ID）。`target.id` が 0 でなければ
    /// `target.id` を書く。
    pub assigned_id: u32,
    /// 成功か、失敗の誤りの符号と説明。
    pub body: Result<(), (&'a str, &'a str)>,
}

impl Response<'_> {
    /// 返事のバイト列を `out` に足す。送り手が `i` も `I` も付けていないか、`q` で抑えたときは何も足さない。
    pub fn write(&self, out: &mut Vec<u8>) {
        let t = self.target;
        if t.id == 0 && t.number == 0 {
            return;
        }
        let quiet = match self.body {
            Ok(()) => t.quiet >= Quiet::ReportFailures.number(),
            Err(_) => t.quiet >= Quiet::ReportNothing.number(),
        };
        if quiet {
            return;
        }
        let id = if t.id != 0 { t.id } else { self.assigned_id };
        out.extend_from_slice(&[C0::Esc.byte(), C1::Apc.esc_final(), APC_IDENTIFIER]);
        let mut first = true;
        for (key, value) in [
            (ImageKey::ImageId, id),
            (ImageKey::ImageNumber, t.number),
            (ImageKey::PlacementId, t.placement),
        ] {
            if value == 0 {
                continue;
            }
            if !first {
                out.push(KEY_SEPARATOR);
            }
            first = false;
            out.extend_from_slice(&[key.byte(), KEY_VALUE_SEPARATOR]);
            write_decimal(out, value.into());
        }
        out.push(CONTROL_DATA_END);
        match self.body {
            Ok(()) => out.extend_from_slice(OK),
            Err((code, message)) => {
                out.extend_from_slice(code.as_bytes());
                out.push(ERROR_SEPARATOR);
                out.extend_from_slice(message.as_bytes());
            }
        }
        out.extend_from_slice(&[C0::Esc.byte(), C1::St.esc_final()]);
    }
}

/// base64 を、届いた順に少しずつ戻す。塊を分けて渡しても、全部をつなげて 1 度に戻したのと同じ結果に
/// なる（4 文字に満たない端数は、次の塊に持ち越す）。終わりの `=` は無視する。途中の `=` と、base64 に
/// 無い字と、`=` を除いた長さを 4 で割って 1 余るものは誤り。
#[derive(Debug, Default)]
pub struct Base64Decoder {
    out: Vec<u8>,
    acc: u32,
    bits: u32,
    /// 渡された base64 の長さ（`=` を含む）。
    len: usize,
    /// `=` を除いた字の数。
    symbols: usize,
    /// `=` が来た（このあと別の字が来たら誤り）。
    padded: bool,
    invalid: bool,
}

/// 4 文字をまとめて検査する。1 文字でも表に無いときは上位ビットが立つ。
const BASE64_VALUES: [u8; 256] = {
    let mut values = [u8::MAX; 256];
    let mut i = 0;
    while i < crate::base64::ALPHABET.len() {
        values[crate::base64::ALPHABET[i] as usize] = i as u8;
        i += 1;
    }
    values
};

impl Base64Decoder {
    /// 塊を足す。
    pub fn push(&mut self, src: &[u8]) {
        self.len += src.len();
        if self.invalid {
            return;
        }
        self.out.reserve(src.len() / 4 * 3 + 3);

        // 前の塊の端数を先に処理し、4 文字の境界まで進める。
        let prefix = ((4 - self.symbols % 4) % 4).min(src.len());
        let (head, mut rest) = src.split_at(prefix);
        self.push_partial(head);
        if self.invalid {
            return;
        }

        if !self.padded {
            while let [a, b, c, d, tail @ ..] = rest {
                let a = BASE64_VALUES[*a as usize];
                let b = BASE64_VALUES[*b as usize];
                let c = BASE64_VALUES[*c as usize];
                let d = BASE64_VALUES[*d as usize];
                if (a | b | c | d) >= 64 {
                    break;
                }
                self.out.extend_from_slice(&[
                    (a << 2) | (b >> 4),
                    (b << 4) | (c >> 2),
                    (c << 6) | d,
                ]);
                rest = tail;
            }
        }
        self.symbols += src.len() - prefix - rest.len();
        self.push_partial(rest);
    }

    /// 端数と、詰め物か不正な字を含む残りの部分を 1 文字ずつ処理する。
    fn push_partial(&mut self, src: &[u8]) {
        for &c in src {
            if c == b'=' {
                self.padded = true;
                continue;
            }
            let v = BASE64_VALUES[c as usize];
            if self.padded || v >= 64 {
                return self.fail();
            }
            self.symbols += 1;
            self.acc = (self.acc << 6) | u32::from(v);
            self.bits += 6;
            if self.bits >= 8 {
                self.bits -= 8;
                self.out.push((self.acc >> self.bits) as u8);
                self.acc &= (1 << self.bits) - 1;
            }
        }
    }

    /// これまでに渡された base64 の長さ（`=` を含む）。
    pub fn len(&self) -> usize {
        self.len
    }

    /// まだ何も渡されていないか（長さ 0 の塊だけのときも真）。
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// 誤りと決まったら、戻した分はもう要らない。
    fn fail(&mut self) {
        self.invalid = true;
        self.out = Vec::new();
    }

    /// 戻したバイト列。誤りがあれば `None`。
    pub fn finish(self) -> Option<Vec<u8>> {
        (!self.invalid && self.symbols % 4 != 1).then_some(self.out)
    }
}

/// キー `key` の最後の値。`key=value` の形でない欄は飛ばす。
fn last(control: &[u8], key: u8) -> Option<&[u8]> {
    control.rsplit(|&b| b == KEY_SEPARATOR).find_map(|kv| {
        let (k, v) = kv.split_at_checked(1)?;
        let v = v.strip_prefix(&[KEY_VALUE_SEPARATOR])?;
        (k[0] == key).then_some(v)
    })
}

/// キー `key` の数。無いか読めなければ 0（返事の宛先を決めるために、ゆるく読む）。
fn lenient(control: &[u8], key: u8) -> u32 {
    last(control, key).and_then(number).unwrap_or(0)
}

fn number(v: &[u8]) -> Option<u32> {
    if v.is_empty() || v.len() > 10 || !v.iter().all(u8::is_ascii_digit) {
        return None;
    }
    v.iter().try_fold(0u32, |n, &d| {
        n.checked_mul(10)?.checked_add(u32::from(d - b'0'))
    })
}

fn signed(v: &[u8]) -> Option<i32> {
    let (neg, digits) = match v.strip_prefix(b"-") {
        Some(rest) => (true, rest),
        None => (false, v),
    };
    let n = i64::from(number(digits)?.min(i32::MAX as u32 + 1));
    i32::try_from(if neg { -n } else { n }).ok()
}

#[cfg(test)]
mod tests;
