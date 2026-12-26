//! キー入力 1 つを表す型。ブラウザー（DOM）にもネイティブの GUI にも依らない。
//!
//! 入力元（ブラウザーなら DOM のイベントを受ける TypeScript、ネイティブならアプリ）が [`KeyEvent`] を組み立て、
//! 端末がそれを PTY へ送るバイト列にする。この型は「どのキーが、どの修飾キーと一緒に、どう動いたか」と
//! 「そのキーで確定した字」だけを持ち、バイト列の形（従来の形式か kitty の形式か）は持たない。
//!
//! # 入力元が受け持つこと
//!
//! 次の処理は OS や GUI に固有なので、[`KeyEvent`] を作る前に入力元が済ませる。
//!
//! - **キーの決定**: DOM の `keyCode`・`code`・`key` や OS のキーコードから、[`Key`] と [`AlternateKeys`] を決める。
//!   Shift をかけた字しか届かないときに、Shift なしの字へ戻すことも含む。
//! - **IME**: 変換中のキーは渡さない。IME で確定した文字列は、キー入力として渡さず、字のまま PTY へ送る
//!   （kitty の形式を使うモードでも字のまま送るため）。[`KeyEvent::text_input`] は、どのキーか分からない字だけの
//!   入力（絵文字のパネルなど）に使う。
//! - **Option と AltGr**: macOS の Option や Windows の AltGr が字を作るのに使われたときは、
//!   その修飾キーを [`KeyEvent::modifiers`] から外し、できた字を [`KeyEvent::text`] に入れる。
//! - **ショートカット**: アプリが自分で処理するキー（コピー、画面のスクロールなど）は渡さない。
//!
//! # 型が保証しないこと
//!
//! - [`KeyEvent::text`] が [`KeyEvent::key`] から出る字であることは確かめない。入力元が対応を保つ。
//! - [`AlternateKeys`] は [`Key::Char`] のときだけ意味を持つ。ほかのキーに付けた値は読まれない。
//!
//! # 例
//!
//! ```
//! use coneko_term::keyboard::{
//!     AlternateKeys, Key, KeyEvent, KeyEventKind, Modifiers,
//! };
//!
//! // Ctrl+Shift+A。Shift をかけた字を代替キーとして添える。
//! const CTRL_SHIFT_A: KeyEvent<'static> = KeyEvent::press(Key::Char('a'))
//!     .with_modifiers(Modifiers::CTRL.union(Modifiers::SHIFT))
//!     .with_alternates(AlternateKeys::NONE.with_shifted('A'));
//! assert!(CTRL_SHIFT_A.modifiers.contains(Modifiers::CTRL | Modifiers::SHIFT));
//!
//! // 上矢印を離した。
//! let released = KeyEvent::press(Key::Up).with_kind(KeyEventKind::Release);
//! assert_eq!(released.key, Key::Up);
//!
//! // どのキーか分からない、字だけの入力。
//! let committed = KeyEvent::text_input("日本語");
//! assert_eq!(committed.key, Key::Unidentified);
//! ```

use core::ops::{BitAnd, BitOr, BitOrAssign};

use terminal_specs::spec::kitty::keyboard::{
    MODIFIER_ALT, MODIFIER_CAPS_LOCK, MODIFIER_CTRL, MODIFIER_HYPER, MODIFIER_META,
    MODIFIER_NUM_LOCK, MODIFIER_SHIFT, MODIFIER_SUPER,
};

/// キー入力 1 つ。借用だけを持つ `Copy` の値で、ヒープを確保しない。
///
/// [`KeyEvent::press`] か [`KeyEvent::text_input`] で作り、`with_*` で欄を埋める。どれも `const fn` なので定数にできる。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyEvent<'a> {
    /// どのキーか。
    pub key: Key,
    /// 押した・繰り返した・離した。
    pub kind: KeyEventKind,
    /// 押している修飾キーとロックの状態。
    pub modifiers: Modifiers,
    /// 配列による字の差。[`Key::Char`] のときだけ意味を持つ。
    pub alternates: AlternateKeys,
    /// このキーで確定した字。無ければ空。
    ///
    /// 字を打つキーでは、修飾キーを反映した後の字（Shift+a なら `"A"`）を入れる。
    /// 1 回のキーで 2 文字以上が確定する配列の字もそのまま入れられる。
    /// 矢印などの字を出さないキーと、離したときは空にする。
    pub text: &'a str,
}

impl<'a> KeyEvent<'a> {
    /// `key` を押した入力を作る。修飾キー・代替キー・字は無い。
    pub const fn press(key: Key) -> Self {
        Self {
            key,
            kind: KeyEventKind::Press,
            modifiers: Modifiers::NONE,
            alternates: AlternateKeys::NONE,
            text: "",
        }
    }

    /// キーに結び付かない、字だけの入力を作る（絵文字のパネルなど）。キーは [`Key::Unidentified`] になる。
    pub const fn text_input(text: &'a str) -> Self {
        Self::press(Key::Unidentified).with_text(text)
    }

    /// 動き（押した・繰り返した・離した）を替える。
    pub const fn with_kind(mut self, kind: KeyEventKind) -> Self {
        self.kind = kind;
        self
    }

    /// 修飾キーを替える。
    pub const fn with_modifiers(mut self, modifiers: Modifiers) -> Self {
        self.modifiers = modifiers;
        self
    }

    /// 代替キーを替える。
    pub const fn with_alternates(mut self, alternates: AlternateKeys) -> Self {
        self.alternates = alternates;
        self
    }

    /// 確定した字を替える。借用の寿命は `text` のものになる。
    pub const fn with_text<'b>(self, text: &'b str) -> KeyEvent<'b> {
        KeyEvent {
            key: self.key,
            kind: self.kind,
            modifiers: self.modifiers,
            alternates: self.alternates,
            text,
        }
    }
}

/// キーの動き。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum KeyEventKind {
    /// 押した。
    #[default]
    Press,
    /// 押したままで繰り返した。
    Repeat,
    /// 離した。
    Release,
}

/// どのキーか（論理キー）。キーの物理的な位置ではなく、いまの配列でそのキーが表すもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Key {
    /// 字を打つキー。いまの配列で、修飾キーなしで出る字（Shift+a でも `'a'`）。スペースは `' '`。
    Char(char),
    /// Esc。
    Escape,
    /// Enter（テンキーのものは [`KeypadKey::Enter`]）。
    Enter,
    /// Tab。
    Tab,
    /// Backspace。
    Backspace,
    /// Insert。
    Insert,
    /// Delete。
    Delete,
    /// 左矢印。
    Left,
    /// 右矢印。
    Right,
    /// 上矢印。
    Up,
    /// 下矢印。
    Down,
    /// Page Up。
    PageUp,
    /// Page Down。
    PageDown,
    /// Home。
    Home,
    /// End。
    End,
    /// Caps Lock。
    CapsLock,
    /// Scroll Lock。
    ScrollLock,
    /// Num Lock。
    NumLock,
    /// Print Screen。
    PrintScreen,
    /// Pause。
    Pause,
    /// メニューキー（コンテキストメニュー）。
    Menu,
    /// ファンクションキー。
    Function(FunctionKey),
    /// テンキー。
    Keypad(KeypadKey),
    /// メディアキー（再生・音量など）。
    Media(MediaKey),
    /// 修飾キーだけを押した・離した。
    Modifier(ModifierKey),
    /// どのキーか分からない入力。字だけが届いたときに使う。
    Unidentified,
}

/// ファンクションキー（F1〜F35）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // 名前がそのままキーを表す。
pub enum FunctionKey {
    F1 = 1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
    F25,
    F26,
    F27,
    F28,
    F29,
    F30,
    F31,
    F32,
    F33,
    F34,
    F35,
}

impl FunctionKey {
    /// F1〜F35 のすべて。番号の順。
    pub const ALL: [Self; 35] = [
        Self::F1,
        Self::F2,
        Self::F3,
        Self::F4,
        Self::F5,
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
        Self::F13,
        Self::F14,
        Self::F15,
        Self::F16,
        Self::F17,
        Self::F18,
        Self::F19,
        Self::F20,
        Self::F21,
        Self::F22,
        Self::F23,
        Self::F24,
        Self::F25,
        Self::F26,
        Self::F27,
        Self::F28,
        Self::F29,
        Self::F30,
        Self::F31,
        Self::F32,
        Self::F33,
        Self::F34,
        Self::F35,
    ];

    /// 番号（F1 なら 1、F35 なら 35）。
    pub const fn number(self) -> u8 {
        self as u8
    }

    /// 番号からキーを引く。1〜35 の外は `None`。
    pub const fn from_number(number: u8) -> Option<Self> {
        if number >= 1 && number <= 35 {
            Some(Self::ALL[number as usize - 1])
        } else {
            None
        }
    }
}

/// テンキー。
///
/// 数字と記号のほかに、Num Lock が切れているときの移動のキー（[`KeypadKey::Left`] など）を分けて持つ。
/// 本体側の同じ名前のキー（[`Key::Left`] など）と区別して報告する形式があるため。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeypadKey {
    /// 0。
    Digit0,
    /// 1。
    Digit1,
    /// 2。
    Digit2,
    /// 3。
    Digit3,
    /// 4。
    Digit4,
    /// 5。
    Digit5,
    /// 6。
    Digit6,
    /// 7。
    Digit7,
    /// 8。
    Digit8,
    /// 9。
    Digit9,
    /// 小数点。
    Decimal,
    /// `/`。
    Divide,
    /// `*`。
    Multiply,
    /// `-`。
    Subtract,
    /// `+`。
    Add,
    /// Enter。
    Enter,
    /// `=`。
    Equal,
    /// 区切り（`,`）。
    Separator,
    /// 左矢印（Num Lock が切れているときの 4）。
    Left,
    /// 右矢印（同 6）。
    Right,
    /// 上矢印（同 8）。
    Up,
    /// 下矢印（同 2）。
    Down,
    /// Page Up（同 9）。
    PageUp,
    /// Page Down（同 3）。
    PageDown,
    /// Home（同 7）。
    Home,
    /// End（同 1）。
    End,
    /// Insert（同 0）。
    Insert,
    /// Delete（同 小数点）。
    Delete,
    /// 真ん中のキー（同 5）。
    Begin,
}

impl KeypadKey {
    /// 数字からキーを引く。0〜9 の外は `None`。
    pub const fn from_digit(digit: u8) -> Option<Self> {
        Some(match digit {
            0 => Self::Digit0,
            1 => Self::Digit1,
            2 => Self::Digit2,
            3 => Self::Digit3,
            4 => Self::Digit4,
            5 => Self::Digit5,
            6 => Self::Digit6,
            7 => Self::Digit7,
            8 => Self::Digit8,
            9 => Self::Digit9,
            _ => return None,
        })
    }
}

/// メディアキー。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKey {
    /// 再生。
    Play,

    /// 一時停止。
    Pause,

    /// 再生と一時停止の切り替え。
    PlayPause,

    /// 逆再生。
    Reverse,

    /// 停止。
    Stop,

    /// 早送り。
    FastForward,

    /// 巻き戻し。
    Rewind,

    /// 次の曲。
    TrackNext,

    /// 前の曲。
    TrackPrevious,

    /// 録音。
    Record,

    /// 音量を下げる。
    LowerVolume,

    /// 音量を上げる。
    RaiseVolume,

    /// 消音。
    MuteVolume,
}

/// 修飾キーそのもの（[`Key::Modifier`] で、修飾キーだけを押した・離したことを表す）。
///
/// 押している修飾キーの集合は [`Modifiers`] で表す。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModifierKey {
    /// 左の Shift。
    LeftShift,
    /// 左の Control。
    LeftControl,
    /// 左の Alt（macOS の Option）。
    LeftAlt,
    /// 左の Super（Windows キー、macOS の Command）。
    LeftSuper,
    /// 左の Hyper。
    LeftHyper,
    /// 左の Meta。
    LeftMeta,
    /// 右の Shift。
    RightShift,
    /// 右の Control。
    RightControl,
    /// 右の Alt。
    RightAlt,
    /// 右の Super。
    RightSuper,
    /// 右の Hyper。
    RightHyper,
    /// 右の Meta。
    RightMeta,
    /// ISO Level 3 Shift（AltGr）。
    IsoLevel3Shift,
    /// ISO Level 5 Shift。
    IsoLevel5Shift,
}

/// 押している修飾キーと、ロックの状態の集合。
///
/// ビットの値は kitty keyboard protocol の修飾キーのビットと同じ（[`Modifiers::bits`]）。
/// [`Modifiers::CAPS_LOCK`] と [`Modifiers::NUM_LOCK`] はロックの状態で、従来の形式（xterm の修飾キーの値）には無い。
/// 従来の形式で書くときは、エンコードする側がこの 2 つを落とす。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers(u8);

impl Modifiers {
    /// 何も押していない。
    pub const NONE: Self = Self(0);
    /// Shift。
    pub const SHIFT: Self = Self(MODIFIER_SHIFT as u8);
    /// Alt（macOS の Option）。
    pub const ALT: Self = Self(MODIFIER_ALT as u8);
    /// Control。
    pub const CTRL: Self = Self(MODIFIER_CTRL as u8);
    /// Super（Windows キー、macOS の Command。DOM の `metaKey`）。
    pub const SUPER: Self = Self(MODIFIER_SUPER as u8);
    /// Hyper。
    pub const HYPER: Self = Self(MODIFIER_HYPER as u8);
    /// Meta。
    pub const META: Self = Self(MODIFIER_META as u8);
    /// Caps Lock が入っている。
    pub const CAPS_LOCK: Self = Self(MODIFIER_CAPS_LOCK as u8);
    /// Num Lock が入っている。
    pub const NUM_LOCK: Self = Self(MODIFIER_NUM_LOCK as u8);

    /// ビットの値から作る。8 つのビットすべてに意味があるので、どの値も受け取れる。
    ///
    /// 言語の境界（WASM など）を 1 つの数で渡すときに使う。
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits)
    }

    /// ビットの値。kitty keyboard protocol の修飾キーのビットと同じ（報告に書く値は、これに 1 を足したもの）。
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// 何も入っていないか。
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// `other` のビットをすべて含むか。
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// 2 つを合わせた集合。`|` と同じで、`const` の文脈でも使える。
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// `other` のビットを除いた集合。
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

impl BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        self.union(rhs)
    }
}

impl BitOrAssign for Modifiers {
    fn bitor_assign(&mut self, rhs: Self) {
        *self = self.union(rhs);
    }
}

impl BitAnd for Modifiers {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}

/// 配列による字の差（kitty keyboard protocol の alternate keys）。[`Key::Char`] のときだけ意味を持つ。
///
/// 分からない欄は `None` にする。[`Key::Char`] の字と同じ字を入れてもよい（エンコードする側が、同じなら省く）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AlternateKeys {
    /// いまの配列で、このキーに Shift をかけた字（`a` のキーなら `'A'`）。
    pub shifted: Option<char>,
    /// 標準の配列（PC-101 の US 配列）で、同じ位置にあるキーが修飾キーなしで出す字。
    ///
    /// いまの配列が US 配列でないとき（キリル文字の配列で `с` のキーなら `'c'`）に、
    /// ショートカットを位置で照合するのに使われる。
    pub base_layout: Option<char>,
}

impl AlternateKeys {
    /// 代替キーが無い。
    pub const NONE: Self = Self {
        shifted: None,
        base_layout: None,
    };

    /// Shift をかけた字を入れる。
    pub const fn with_shifted(mut self, shifted: char) -> Self {
        self.shifted = Some(shifted);
        self
    }

    /// 標準の配列での字を入れる。
    pub const fn with_base_layout(mut self, base_layout: char) -> Self {
        self.base_layout = Some(base_layout);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_has_no_modifiers_alternates_or_text() {
        let event = KeyEvent::press(Key::Up);
        assert_eq!(event.key, Key::Up);
        assert_eq!(event.kind, KeyEventKind::Press);
        assert!(event.modifiers.is_empty());
        assert_eq!(event.alternates, AlternateKeys::NONE);
        assert_eq!(event.text, "");
    }

    /// Issue #276 の完了条件にある入力の種類を、それぞれ値として組み立てられる。
    #[test]
    fn every_kind_of_key_can_be_built() {
        // 矢印。
        for key in [Key::Left, Key::Right, Key::Up, Key::Down] {
            assert_eq!(KeyEvent::press(key).key, key);
        }
        // ファンクションキー。
        for key in FunctionKey::ALL {
            assert_eq!(KeyEvent::press(Key::Function(key)).key, Key::Function(key));
        }
        // テンキー（Num Lock が入っているときの数字と、切れているときの移動）。
        let keypad_1 = KeyEvent::press(Key::Keypad(KeypadKey::Digit1))
            .with_modifiers(Modifiers::NUM_LOCK)
            .with_text("1");
        assert_eq!(keypad_1.text, "1");
        assert_ne!(Key::Keypad(KeypadKey::End), Key::End);
        assert_ne!(Key::Keypad(KeypadKey::Enter), Key::Enter);
        // 印字キー。
        let a = KeyEvent::press(Key::Char('a')).with_text("a");
        assert_eq!((a.key, a.text), (Key::Char('a'), "a"));
        // 修飾キー単独（押して、離す）。
        let shift_down =
            KeyEvent::press(Key::Modifier(ModifierKey::LeftShift)).with_modifiers(Modifiers::SHIFT);
        let shift_up =
            KeyEvent::press(Key::Modifier(ModifierKey::LeftShift)).with_kind(KeyEventKind::Release);
        assert_eq!(shift_down.key, shift_up.key);
        assert_ne!(shift_down.kind, shift_up.kind);
        // 代替キー（Shift をかけた字と、別の配列での字）。
        let cyrillic = KeyEvent::press(Key::Char('с'))
            .with_modifiers(Modifiers::CTRL | Modifiers::SHIFT)
            .with_alternates(AlternateKeys::NONE.with_shifted('С').with_base_layout('c'));
        assert_eq!(cyrillic.alternates.shifted, Some('С'));
        assert_eq!(cyrillic.alternates.base_layout, Some('c'));
        // 複数文字の入力（キーに結び付かない確定文字列と、1 回のキーで 2 文字が出る配列）。
        let committed = KeyEvent::text_input("日本語");
        assert_eq!(
            (committed.key, committed.text),
            (Key::Unidentified, "日本語")
        );
        let two_chars = KeyEvent::press(Key::Char('´')).with_text("´´");
        assert_eq!(two_chars.text.chars().count(), 2);
    }

    #[test]
    fn events_can_be_constants() {
        const CTRL_ALT_F5: KeyEvent<'static> = KeyEvent::press(Key::Function(FunctionKey::F5))
            .with_modifiers(Modifiers::CTRL.union(Modifiers::ALT))
            .with_kind(KeyEventKind::Repeat);
        assert_eq!(CTRL_ALT_F5.modifiers, Modifiers::CTRL | Modifiers::ALT);
        assert_eq!(CTRL_ALT_F5.kind, KeyEventKind::Repeat);
    }

    /// 借りた文字列を、その寿命のまま持てる（確定文字列をコピーしない）。
    #[test]
    fn text_borrows_from_the_caller() {
        let owned = String::from("né");
        let event = KeyEvent::press(Key::Char('e')).with_text(&owned);
        assert_eq!(event.text.as_ptr(), owned.as_ptr());
    }

    #[test]
    fn modifier_bits_match_kitty() {
        let pairs = [
            (Modifiers::SHIFT, MODIFIER_SHIFT),
            (Modifiers::ALT, MODIFIER_ALT),
            (Modifiers::CTRL, MODIFIER_CTRL),
            (Modifiers::SUPER, MODIFIER_SUPER),
            (Modifiers::HYPER, MODIFIER_HYPER),
            (Modifiers::META, MODIFIER_META),
            (Modifiers::CAPS_LOCK, MODIFIER_CAPS_LOCK),
            (Modifiers::NUM_LOCK, MODIFIER_NUM_LOCK),
        ];
        let mut all = Modifiers::NONE;
        for (modifier, bit) in pairs {
            assert_eq!(u32::from(modifier.bits()), bit);
            all |= modifier;
        }
        // 8 つで u8 を使い切るので、どの値も from_bits で往復する。
        assert_eq!(all.bits(), u8::MAX);
        for bits in 0..=u8::MAX {
            assert_eq!(Modifiers::from_bits(bits).bits(), bits);
        }
    }

    #[test]
    fn modifiers_set_operations() {
        let ctrl_shift = Modifiers::CTRL | Modifiers::SHIFT;
        assert!(ctrl_shift.contains(Modifiers::CTRL));
        assert!(ctrl_shift.contains(ctrl_shift));
        assert!(!ctrl_shift.contains(Modifiers::ALT));
        assert!(!Modifiers::CTRL.contains(ctrl_shift));
        assert!(ctrl_shift.contains(Modifiers::NONE));
        assert_eq!(ctrl_shift.difference(Modifiers::SHIFT), Modifiers::CTRL);
        assert_eq!(ctrl_shift & Modifiers::SHIFT, Modifiers::SHIFT);
        assert_eq!(Modifiers::default(), Modifiers::NONE);
        assert!(Modifiers::NONE.is_empty());
    }

    #[test]
    fn function_key_numbers_round_trip() {
        for (index, key) in FunctionKey::ALL.into_iter().enumerate() {
            assert_eq!(usize::from(key.number()), index + 1);
            assert_eq!(FunctionKey::from_number(key.number()), Some(key));
        }
        assert_eq!(FunctionKey::from_number(0), None);
        assert_eq!(FunctionKey::from_number(36), None);
    }

    #[test]
    fn keypad_digits() {
        assert_eq!(KeypadKey::from_digit(0), Some(KeypadKey::Digit0));
        assert_eq!(KeypadKey::from_digit(9), Some(KeypadKey::Digit9));
        assert_eq!(KeypadKey::from_digit(10), None);
    }

    /// キーごとにヒープを確保しない小さな値であること（借用と数だけを持つ）。
    #[test]
    fn key_event_is_small_and_copy() {
        fn assert_copy<T: Copy>() {}
        assert_copy::<KeyEvent<'_>>();
        assert!(size_of::<Key>() <= 8, "{}", size_of::<Key>());
        assert!(
            size_of::<KeyEvent<'_>>() <= 40,
            "{}",
            size_of::<KeyEvent<'_>>()
        );
    }
}
