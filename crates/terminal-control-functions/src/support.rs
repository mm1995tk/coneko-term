//! 同じ形の値の型を作るマクロ。crate の中だけで使う。
//!
//! 手で書き写すと variant と変換の処理 が食い違いうるので、1 つの一覧から両方を作る。

/// 1 字で表すキーまたは値の型を作る。`byte()` と `from_byte()` を持たせる。
macro_rules! byte_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident = $byte:literal,)* }
        $what:literal
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $name {
            $($(#[$vmeta])* $variant = $byte,)*
        }

        impl $name {
            #[doc = concat!($what, "の字。")]
            pub const fn byte(self) -> u8 {
                self as u8
            }

            #[doc = concat!("字に当たる", $what, "。ここで定義していない字なら `None`。")]
            pub const fn from_byte(byte: u8) -> Option<Self> {
                match byte {
                    $($byte => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

/// 数で表す値の型を作る。`number()` と `from_number()` を持たせる。
macro_rules! number_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident { $($(#[$vmeta:meta])* $variant:ident = $number:literal,)* }
        $what:literal
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u32)]
        pub enum $name {
            $($(#[$vmeta])* $variant = $number,)*
        }

        impl $name {
            #[doc = concat!($what, "の値。")]
            pub const fn number(self) -> u32 {
                self as u32
            }

            #[doc = concat!("値に当たる", $what, "。ここで定義していない値なら `None`。")]
            pub const fn from_number(number: u32) -> Option<Self> {
                match number {
                    $($number => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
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
