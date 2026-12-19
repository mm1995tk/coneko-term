//! 同じ形の値の型を作るマクロ。crate の中だけで使う。
//!
//! 手で書き写すと variant と `from_*` の `match` が食い違いうるので、1 つの一覧から両方を作る。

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

/// 語（ASCII の字の並び）で表すキーまたは値の型を作る。`name()` と `from_name()` を持たせる。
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

            #[doc = concat!("語に当たる", $what, "。ここで定義していない語なら `None`。")]
            pub const fn from_name(name: &[u8]) -> Option<Self> {
                $(
                    if $crate::macros::bytes_eq(name, $word.as_bytes()) {
                        return Some(Self::$variant);
                    }
                )*
                None
            }
        }
    };
}

/// 2 つのバイト列が等しいか（`const fn` で比べるため）。
pub(crate) const fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}
