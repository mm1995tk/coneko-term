//! kitty の色の設定と問い合わせ（kitty の文書「Setting and querying colors」の節、
//! <https://sw.kovidgoyal.net/kitty/color-stack/>）の値。
//!
//! 列は `OSC 21 ; キー=値 ; キー=値 … ST`（[`super::OperatingSystemCommand::ColourControl`]）。値が [`QUERY`] なら
//! 問い合わせ、空なら動的な色にする、`=` の無いキーだけなら既定に戻す。問い合わせの返答は同じキーに色を
//! 書いたもの。知らないキーには、キーを詰め物なしの base64 にした値で `unknown=…` と答える。
//!
//! 色の値の書き方（`rgb:`・`#`・`rgbi:`・名前と、`@` の不透明度）は xterm の色の書き方と一緒にコーデックが
//! 扱うので、ここでは持たない。色を積む・戻す OSC 30001・30101 は [`super::OperatingSystemCommand`] にある。

/// `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b';';

/// キーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// 値の代わりに書くと問い合わせになる字。
pub const QUERY: u8 = b'?';

/// 知らないキーへの返答のキー。
pub const UNKNOWN_KEY: &str = "unknown";

name_enum! {
    /// 名前で書く色のキー。
    #[non_exhaustive]
    pub enum NamedColourKey {
        /// `foreground`。文字の前景の色。
        Foreground = "foreground",
        /// `background`。文字の背景の色。
        Background = "background",
        /// `selection_background`。選んだ範囲の背景の色。
        SelectionBackground = "selection_background",
        /// `selection_foreground`。選んだ範囲の前景の色。
        SelectionForeground = "selection_foreground",
        /// `cursor`。カーソルの色。
        Cursor = "cursor",
        /// `cursor_text`。カーソルの下の字の色。
        CursorText = "cursor_text",
        /// `visual_bell`。目で見るベルの色。
        VisualBell = "visual_bell",
    }
    "キー"
}

/// 色の表の番号の最大。キーは 10 進の番号（0〜255）でも書ける。
pub const MAX_PALETTE_INDEX: u8 = 255;

/// 透明にする背景の色のキーの接頭辞。後ろに 1〜[`TRANSPARENT_BACKGROUND_COUNT`] の番号を付ける。
pub const TRANSPARENT_BACKGROUND_PREFIX: &str = "transparent_background_color";

/// 透明にする背景の色の数。
pub const TRANSPARENT_BACKGROUND_COUNT: u8 = 7;

/// OSC 21 のキー。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ColourKey {
    /// 名前で書くキー。
    Named(NamedColourKey),
    /// 色の表の番号（0〜[`MAX_PALETTE_INDEX`]）。仕様で、動的な色（空の値）にはできない。
    Palette(u8),
    /// 透明にする背景の色（`transparent_background_color1`〜`7`）。値は 1〜[`TRANSPARENT_BACKGROUND_COUNT`]。
    TransparentBackground(u8),
}

impl<'a> TryFrom<&'a [u8]> for ColourKey {
    type Error = &'a [u8];

    /// OSC 21 のキーを読む。定義にないキーなら元のバイト列を返す。
    ///
    /// 番号は 10 進の数字だけの並びで、0 を前に付けたもの（`007`・`transparent_background_color01` など）も、
    /// 値が範囲の中なら受ける。符号（`+`）は受けない。
    fn try_from(key: &'a [u8]) -> Result<Self, Self::Error> {
        if let Ok(named) = NamedColourKey::try_from(key) {
            return Ok(Self::Named(named));
        }
        if let Some(index) = decimal_u8(key) {
            return Ok(Self::Palette(index));
        }
        key.strip_prefix(TRANSPARENT_BACKGROUND_PREFIX.as_bytes())
            .and_then(decimal_u8)
            .filter(|n| (1..=TRANSPARENT_BACKGROUND_COUNT).contains(n))
            .map(Self::TransparentBackground)
            .ok_or(key)
    }
}

/// 10 進の数字だけの並びを読む。空、数字以外を含む、255 を超えるなら `None`。
fn decimal_u8(digits: &[u8]) -> Option<u8> {
    if digits.is_empty() {
        return None;
    }
    let mut value = 0u8;
    for &digit in digits {
        if !digit.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add(digit - b'0')?;
    }
    Some(value)
}
