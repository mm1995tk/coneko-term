//! kitty の追加のカーソル（kitty の文書「Multiple cursors protocol」、
//! <https://sw.kovidgoyal.net/kitty/multiple-cursors-protocol/>）の値。
//!
//! 列は `CSI > Ps ; 種類 : 座標… ; … SP q`（[`super::ControlSequence::MultipleCursors`]）。Ps は [`Command`]。
//! 形を置くとき（Ps が 0〜3・29）は、続く欄が `種類 : 座標…`（種類は [`CoordinateType`]）。色を決めるとき
//! （30・40）は、続く欄が `色の種類 : 値…`（[`ColourSpace`]）。座標は 1 始まり。
//!
//! Ps の無い `CSI > SP q` は対応の問い合わせで、返答は対応する Ps を並べた `CSI > Ps ; … SP q`。並べる値は
//! 端末が選ぶので持たない。置けるカーソルの数は仕様が決めていないので持たない。

/// 欄どうしの区切り。
pub const FIELD_SEPARATOR: u8 = b';';

/// 欄の中の値（種類と座標、色の種類と値）どうしの区切り。
pub const SUBFIELD_SEPARATOR: u8 = b':';

number_enum! {
    /// 最初のパラメーター。形の指定・色の指定・問い合わせが同じ位置に入る。
    #[non_exhaustive]
    pub enum Command {
        /// 0。続く座標のカーソルを消す。
        Remove = 0,
        /// 1。ブロックのカーソルを置く。
        Block = 1,
        /// 2。縦棒（beam）のカーソルを置く。
        Beam = 2,
        /// 3。下線のカーソルを置く。
        Underline = 3,
        /// 29。主のカーソルと同じ形のカーソルを置く。
        FollowMain = 29,
        /// 30。追加のカーソルの下の字の色を決める。
        TextColour = 30,
        /// 40。追加のカーソルの色を決める。
        CursorColour = 40,
        /// 100。置いたカーソルを問い合わせる。返答は `CSI > 100 ; 形:2:y:x ; … SP q`。
        QueryCursors = 100,
        /// 101。色を問い合わせる。返答は `CSI > 101 ; 30:色 ; 40:色 SP q`。
        QueryColours = 101,
    }
}

number_enum! {
    /// 座標の種類。
    #[non_exhaustive]
    pub enum CoordinateType {
        /// 0。主のカーソルの位置。座標は続かない。
        MainCursor = 0,
        /// 2。`y:x` の組（いくつでも）。
        Points = 2,
        /// 4。`上:左:下:右` の四角（端を含む。いくつでも）。数が無ければ画面全体。
        Rectangles = 4,
    }
}

number_enum! {
    /// 色の種類。SGR の色の指定（[`crate::t416::ColourSpecification`]）とは 0・1 の意味が違う。
    #[non_exhaustive]
    pub enum ColourSpace {
        /// 0。主のカーソルと同じ。値は続かない。
        Unset = 0,
        /// 1。反転のような特別の見せ方。値は続かない。
        Special = 1,
        /// 2。sRGB。`r:g:b`（各 0〜255）が続く。
        Rgb = 2,
        /// 5。色の表の番号（0〜255）が続く。
        Indexed = 5,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<Command>(&[0, 1, 2, 3, 29, 30, 40, 100, 101]);
        check_numbers::<CoordinateType>(&[0, 2, 4]);
        check_numbers::<ColourSpace>(&[0, 1, 2, 5]);
    }

    #[test]
    fn spec_constants() {
        assert_eq!(FIELD_SEPARATOR, b';');
        assert_eq!(SUBFIELD_SEPARATOR, b':');
    }
}
