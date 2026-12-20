//! ITU-T T.416（ISO/IEC 8613-6）で決まる、色の指定の値。
//!
//! ECMA-48 は SGR 38・48 を、この規格の形で色を指定するために予約している（ECMA-48 8.3.117）。

/// SGR 38・48・58 に続く、色の指定の種類。T.416 は 0〜5 を決めている。ここでは端末が使う 2 と 5 だけを置く。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u32)]
#[non_exhaustive]
pub enum ColourSpecification {
    /// 2。RGB の直接の指定（`38:2:色空間:r:g:b`）。
    Direct = 2,
    /// 5。番号での指定（`38:5:n`）。
    Indexed = 5,
}

impl ColourSpecification {
    /// パラメーターの値。
    pub const fn number(self) -> u32 {
        self as u32
    }

    /// 値に当たる種類。ここで定義していない値なら `None`。
    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            2 => Some(Self::Direct),
            5 => Some(Self::Indexed),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;

    #[test]
    fn parameter_values() {
        check_numbers(|n| ColourSpecification::from_number(n).is_some(), &[2, 5]);
        assert_eq!(
            ColourSpecification::from_number(2),
            Some(ColourSpecification::Direct)
        );
    }

    #[test]
    fn parameter_round_trip() {
        for x in [ColourSpecification::Direct, ColourSpecification::Indexed] {
            assert_eq!(ColourSpecification::from_number(x.number()), Some(x));
        }
    }
}
