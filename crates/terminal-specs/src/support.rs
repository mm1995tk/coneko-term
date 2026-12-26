//! 規格ごとのモジュールが共有する道具。規格が決めたものではない。
//!
//! 同じ形の値の型は、マクロ（crate の中だけで使う）で作る。手で書き写すと variant と変換の処理が食い違いうるので、
//! 1 つの一覧から両方を作る。

/// 端末とやり取りするバイト列として書き出せる値。
pub trait WriteSequence {
    /// バイト列を `out` の後ろに書く。
    fn write(&self, out: &mut impl Extend<u8>);
}

macro_rules! integer_enum {
    (
        $int:ident,
        $(#[$meta:meta])*
        pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident = $value:literal,)* }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr($int)]
        pub enum $name {
            $($(#[$vmeta])* $variant = $value,)*
        }

        impl From<$name> for $int {
            #[inline]
            fn from(value: $name) -> Self {
                value as $int
            }
        }

        impl TryFrom<$int> for $name {
            type Error = $int;

            #[inline]
            fn try_from(value: $int) -> Result<Self, Self::Error> {
                match value {
                    $($value => Ok(Self::$variant),)*
                    _ => Err(value),
                }
            }
        }
    };
}

/// 1 字で表すキーや値と u8 との双方向の変換を作る。
macro_rules! byte_enum {
    ($($definition:tt)*) => {
        integer_enum! { u8, $($definition)* }
    };
}

/// 数で表す値と u32 との双方向の変換を作る。
macro_rules! number_enum {
    ($($definition:tt)*) => {
        integer_enum! { u32, $($definition)* }
    };
}

/// 語（ASCII の字の並び）で表すキーまたは値の型を作る。`name()` と `TryFrom<&[u8]>` を持たせる。
/// 大文字と小文字は区別する。
macro_rules! name_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident = $word:literal,)* }
        $what:literal
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name {
            $($(#[$vmeta])* $variant,)*
        }

        impl $name {
            #[doc = concat!($what, "の語。")]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $word,)*
                }
            }
        }

        impl<'a> TryFrom<&'a [u8]> for $name {
            type Error = &'a [u8];

            #[doc = concat!("語に当たる", $what, "。定義にない語なら元のバイト列を返す。")]
            fn try_from(name: &'a [u8]) -> Result<Self, &'a [u8]> {
                $(
                    if name == $word.as_bytes() {
                        return Ok(Self::$variant);
                    }
                )*
                Err(name)
            }
        }
    };
}
