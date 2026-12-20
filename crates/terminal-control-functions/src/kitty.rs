//! kitty が決めた拡張の識別子と値（kitty の文書「Terminal protocol extensions」）。
//!
//! 機能ごとの値は下位モジュールに置く。どれも kitty 0.51 系の公開文書（<https://sw.kovidgoyal.net/kitty/>）で
//! 確かめた。
//!
//! | モジュール | 機能（kitty の文書） |
//! |---|---|
//! | [`graphics`] | 画像（「Terminal graphics protocol」、APC `G`） |
//! | [`keyboard`] | キーボード（「Comprehensive keyboard handling in terminals」） |
//! | [`multi_cursor`] | 追加のカーソル（「Multiple cursors protocol」） |
//! | [`text_sizing`] | 字の大きさ（「The text sizing protocol」、OSC 66） |
//! | [`colour`] | 色の設定と問い合わせ（「Setting and querying colors」、OSC 21） |
//! | [`pointer_shape`] | マウスのポインターの形（「Mouse pointer shapes」、OSC 22） |
//! | [`notification`] | デスクトップの通知（「Desktop notifications」、OSC 99） |
//! | [`clipboard`] | クリップボード（「Copying all data types to the clipboard」、OSC 5522） |
//! | [`file_transfer`] | ファイルの転送（「File transfer over the TTY」、OSC 5113） |
//! | [`dnd`] | ドラッグとドロップ（「Drag and drop protocol」、OSC 72） |
//!
//! プログラムの状態の報告（OSC 7501）は kitty の文書が Rex の文書を参照しているだけなので、[`crate::rex`] に置く。
//!
//! 各ページが決めた大きさの数のうち、上限は `MAX_*`、端末が受けなければならない下限は `MIN_*` にする。
//! 仕様が数を決めず端末に任せているもの（キーボードのフラグの積み重ねの深さ、追加のカーソルの数、
//! unscroll で戻せる行の最大）は値を持たない。

use crate::ecma48::CsiKey;

pub mod clipboard;
pub mod colour;
pub mod dnd;
pub mod file_transfer;
pub mod graphics;
pub mod keyboard;
pub mod multi_cursor;
pub mod notification;
pub mod pointer_shape;
pub mod text_sizing;

/// kitty の制御シーケンス。
///
/// 1 つのキーを 1 つの variant にし、端末が受けるか送るかは型に持たせない。`CSI > q` は xterm の
/// XTVERSION で、kitty のものではない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ControlSequence {
    /// `CSI > Ps ; … SP q`。追加のカーソルを置く・消す・色を決める・問い合わせる（[`multi_cursor`]）。
    /// 返答も同じキー。
    MultipleCursors,
    /// `CSI Pn + T`。Pn 行だけ下へスクロールし、空いた上の行にスクロールバックの行を戻す（kitty の文書
    /// 「Unscrolling the screen」）。SD（`CSI Pn T`）に中間バイト `+` を付けた形。戻せる行の最大は端末が
    /// 決める（1 画面以上）。
    Unscroll,
    /// `CSI > flags u`。キーボードのフラグ（[`keyboard`]）を積む。flags の省略は 0。
    PushKeyboardFlags,
    /// `CSI < n u`。積んだフラグを n 個降ろす。n の省略は 1。
    PopKeyboardFlags,
    /// `CSI = flags ; mode u`。一番上のフラグを変える。mode は [`keyboard::SetMode`]。
    SetKeyboardFlags,
    /// `CSI ? u`。いまのフラグを問い合わせる。返答の `CSI ? flags u` も同じキー。
    QueryKeyboardFlags,
}

impl ControlSequence {
    /// この機能のキー。
    pub const fn key(self) -> CsiKey {
        let (marker, intermediate, final_byte) = match self {
            Self::MultipleCursors => (Some(b'>'), Some(b' '), b'q'),
            Self::Unscroll => (None, Some(b'+'), b'T'),
            Self::PushKeyboardFlags => (Some(b'>'), None, b'u'),
            Self::PopKeyboardFlags => (Some(b'<'), None, b'u'),
            Self::SetKeyboardFlags => (Some(b'='), None, b'u'),
            Self::QueryKeyboardFlags => (Some(b'?'), None, b'u'),
        };
        CsiKey::new(marker, intermediate, final_byte)
    }

    /// キーに当たる機能。ここで定義していないキーなら `None`。
    pub const fn from_key(key: CsiKey) -> Option<Self> {
        match (key.private_marker, key.intermediate, key.final_byte) {
            (Some(b'>'), Some(b' '), b'q') => Some(Self::MultipleCursors),
            (None, Some(b'+'), b'T') => Some(Self::Unscroll),
            (Some(b'>'), None, b'u') => Some(Self::PushKeyboardFlags),
            (Some(b'<'), None, b'u') => Some(Self::PopKeyboardFlags),
            (Some(b'='), None, b'u') => Some(Self::SetKeyboardFlags),
            (Some(b'?'), None, b'u') => Some(Self::QueryKeyboardFlags),
            _ => None,
        }
    }
}

/// 端末が送る、端末の外の入力の報告のうち、kitty が決めたもの。
///
/// 受け取る制御機能とキーが重なる（キーの報告の `CSI u` は SCORC）ので、`from_key` は持たない。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Report {
    /// `CSI key:alternates ; modifiers:event ; text u`。キーの報告（[`keyboard`]）。
    ///
    /// 機能キーの一部は `u` の代わりに xterm の従来の終端バイト（`~`・`A`〜`D`・`H`・`F`・`P`・`Q`・`S`）と
    /// kitty の `E`（テンキーの 5）で報告する。それらは従来のキーの形を拡げたものなので、ここには入れない。
    Key,
}

impl Report {
    /// この報告のキー。
    pub const fn key(self) -> CsiKey {
        match self {
            Self::Key => CsiKey::new(None, None, b'u'),
        }
    }
}

/// kitty が決めた OSC の番号。
///
/// 終わりは ST のほか、xterm の慣習で BEL も使う。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum OperatingSystemCommand {
    /// 21。色を決める・問い合わせる（[`colour`]）。
    ColourControl = 21,
    /// 22。マウスのポインターの形を決める・問い合わせる（[`pointer_shape`]）。
    PointerShape = 22,
    /// 66。大きさを変えた字を書く（[`text_sizing`]）。
    TextSizing = 66,
    /// 72。ドラッグとドロップ（[`dnd`]）。
    DragAndDrop = 72,
    /// 99。デスクトップの通知（[`notification`]）。
    Notification = 99,
    /// 5113。ファイルの転送（[`file_transfer`]）。
    FileTransfer = 5113,
    /// 5522。クリップボード（[`clipboard`]）。
    Clipboard = 5522,
    /// 30001。色を積む（kitty の文書「Saving and restoring colors」）。本文は持たない。xterm の
    /// XTPUSHCOLORS（[`crate::xterm::ControlSequence::Xtpushcolors`]）と同じ働き。
    PushColours = 30001,
    /// 30101。積んだ色を戻す（同上）。本文は持たない。xterm の XTPOPCOLORS と同じ働き。
    PopColours = 30101,
}

impl OperatingSystemCommand {
    /// Ps の番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるコマンド。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            21 => Some(Self::ColourControl),
            22 => Some(Self::PointerShape),
            66 => Some(Self::TextSizing),
            72 => Some(Self::DragAndDrop),
            99 => Some(Self::Notification),
            5113 => Some(Self::FileTransfer),
            5522 => Some(Self::Clipboard),
            30001 => Some(Self::PushColours),
            30101 => Some(Self::PopColours),
            _ => None,
        }
    }
}

/// マウスが窓から出たことの報告で、SGR のマウスの報告（`CSI < Pb ; Px ; Py M`）の Pb に足すビット
/// （kitty の文書「Miscellaneous protocol extensions」）。
///
/// ピクセル単位の SGR（`CSI ? 1016 h`）ですべての動きを報告する（`CSI ? 1003 h`）ときに使い、動きの
/// ビット（32）も立てる。このビットが立っていれば、ほかのビットと位置は無視する。128 は xterm のボタン
/// 8〜11 のビットと同じ値。
pub const MOUSE_LEAVE: u32 = 128;

/// DEC の私用のモード（`CSI ? Pm h` など）のうち、kitty が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum PrivateMode {
    /// 5522。クリップボードの貼り付けをイベントとして受ける（kitty の文書「Copying all data types to the clipboard」）。
    ClipboardPasteEvents = 5522,
}

impl PrivateMode {
    /// モードの番号。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 番号に当たるモード。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            5522 => Some(Self::ClipboardPasteEvents),
            _ => None,
        }
    }
}

/// SGR のパラメーターのうち、kitty が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum Sgr {
    /// 58。下線の色を決める（kitty の文書「Colored and styled underlines」）。続く値は
    /// [`crate::t416::ColourSpecification`]。
    UnderlineColour = 58,
    /// 59。下線の色を既定に戻す（同上）。
    DefaultUnderlineColour = 59,
    /// 221。太字だけをやめる（kitty の文書「Miscellaneous protocol extensions」）。
    NotBold = 221,
    /// 222。薄くするのだけをやめる（同上）。
    NotFaint = 222,
}

impl Sgr {
    /// パラメーターの値。
    pub const fn param(self) -> u32 {
        self as u32
    }

    /// パラメーターの値に当たる属性。ここで定義していない値なら `None`。
    pub const fn from_param(param: u32) -> Option<Self> {
        match param {
            58 => Some(Self::UnderlineColour),
            59 => Some(Self::DefaultUnderlineColour),
            221 => Some(Self::NotBold),
            222 => Some(Self::NotFaint),
            _ => None,
        }
    }
}

/// SGR 4 のサブパラメーター（`CSI 4:Ps m`）。下線の形（kitty の文書「Colored and styled underlines」）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum UnderlineStyle {
    /// 0。下線なし。
    None = 0,
    /// 1。1 本線。
    Straight = 1,
    /// 2。二重線。
    Double = 2,
    /// 3。波線。
    Curly = 3,
    /// 4。点線。
    Dotted = 4,
    /// 5。破線。
    Dashed = 5,
}

impl UnderlineStyle {
    /// サブパラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる形。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            0 => Some(Self::None),
            1 => Some(Self::Straight),
            2 => Some(Self::Double),
            3 => Some(Self::Curly),
            4 => Some(Self::Dotted),
            5 => Some(Self::Dashed),
            _ => None,
        }
    }
}

/// ED のパラメーターのうち、kitty が決めたもの。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum EraseInPage {
    /// 22。画面の内容をスクロールバックへ移してから、画面全体を消す（kitty の文書「Miscellaneous protocol extensions」）。
    ScrollbackThenAll = 22,
}

impl EraseInPage {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる範囲。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            22 => Some(Self::ScrollbackThenAll),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;

    #[test]
    fn control_sequence_keys() {
        let cases = [
            (
                ControlSequence::MultipleCursors,
                CsiKey::new(Some(b'>'), Some(b' '), b'q'),
            ),
            (
                ControlSequence::Unscroll,
                CsiKey::new(None, Some(b'+'), b'T'),
            ),
            (
                ControlSequence::PushKeyboardFlags,
                CsiKey::new(Some(b'>'), None, b'u'),
            ),
            (
                ControlSequence::PopKeyboardFlags,
                CsiKey::new(Some(b'<'), None, b'u'),
            ),
            (
                ControlSequence::SetKeyboardFlags,
                CsiKey::new(Some(b'='), None, b'u'),
            ),
            (
                ControlSequence::QueryKeyboardFlags,
                CsiKey::new(Some(b'?'), None, b'u'),
            ),
        ];
        for (sequence, key) in cases {
            assert_eq!(sequence.key(), key);
            assert_eq!(ControlSequence::from_key(key), Some(sequence));
        }
        crate::test_support::check_csi_keys(
            |key| ControlSequence::from_key(key).is_some(),
            &cases.map(|(_, key)| key),
        );
    }

    #[test]
    fn parameter_values() {
        check_numbers(|n| PrivateMode::from_number(n).is_some(), &[5522]);
        check_numbers(|n| Sgr::from_param(n).is_some(), &[58, 59, 221, 222]);
        check_numbers(
            |n| UnderlineStyle::from_number(n).is_some(),
            &[0, 1, 2, 3, 4, 5],
        );
        check_numbers(|n| EraseInPage::from_number(n).is_some(), &[22]);
        assert_eq!(
            EraseInPage::from_number(22),
            Some(EraseInPage::ScrollbackThenAll)
        );
    }

    #[test]
    fn parameter_round_trip() {
        let x = PrivateMode::ClipboardPasteEvents;
        assert_eq!(PrivateMode::from_number(x.number()), Some(x));

        for x in [
            Sgr::UnderlineColour,
            Sgr::DefaultUnderlineColour,
            Sgr::NotBold,
            Sgr::NotFaint,
        ] {
            assert_eq!(Sgr::from_param(x.param()), Some(x));
        }
        for x in [
            UnderlineStyle::None,
            UnderlineStyle::Straight,
            UnderlineStyle::Double,
            UnderlineStyle::Curly,
            UnderlineStyle::Dotted,
            UnderlineStyle::Dashed,
        ] {
            assert_eq!(UnderlineStyle::from_number(x.number()), Some(x));
        }
        let x = EraseInPage::ScrollbackThenAll;
        assert_eq!(EraseInPage::from_number(x.number()), Some(x));
    }

    #[test]
    fn osc_numbers() {
        let numbers = [21, 22, 66, 72, 99, 5113, 5522, 30001, 30101];
        check_numbers(
            |n| OperatingSystemCommand::from_number(n).is_some(),
            &numbers,
        );
        for n in numbers {
            assert_eq!(OperatingSystemCommand::from_number(n).unwrap().number(), n);
        }
    }
}
