//! ITU-T T.416（ISO/IEC 8613-6）で決まる、色の指定の値。
//!
//! ECMA-48 は SGR 38・48 を、この規格の形で色を指定するために予約している（ECMA-48 8.3.117）。

number_enum! {
    /// SGR 38・48・58 に続く、色の指定の種類。T.416 は 0〜5 を決めている。ここでは端末が使う 2 と 5 だけを置く。
    pub enum ColourSpecification {
        /// 2。RGB の直接の指定（`38:2:色空間:r:g:b`）。
        Direct = 2,
        /// 5。番号での指定（`38:5:n`）。
        Indexed = 5,
    }
}

/// 指定された色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecifiedColour {
    /// RGB の直接の指定。
    Direct {
        /// 赤。
        red: u8,

        /// 緑。
        green: u8,

        /// 青。
        blue: u8,
    },

    /// 色の表の番号。
    Indexed(u8),
}

impl SpecifiedColour {
    /// SGR 38・48・58 に続くサブパラメーター（色の指定の種類から後ろ）を受け取り、色を返す。色空間は無視する。
    ///
    /// 種類が [`ColourSpecification`] に無い、値が足りない、値が 255 を超えるときは `None`。
    pub fn from_subparameters(subparameters: &[u32]) -> Option<Self> {
        let (&specification, values) = subparameters.split_first()?;
        match ColourSpecification::try_from(specification).ok()? {
            ColourSpecification::Direct => {
                let &[_colour_space, red, green, blue, ..] = values else {
                    return None;
                };
                Self::direct(red, green, blue)
            }
            ColourSpecification::Indexed => Self::indexed(*values.first()?),
        }
    }

    pub(crate) fn direct(red: u32, green: u32, blue: u32) -> Option<Self> {
        Some(Self::Direct {
            red: u8::try_from(red).ok()?,
            green: u8::try_from(green).ok()?,
            blue: u8::try_from(blue).ok()?,
        })
    }

    pub(crate) fn indexed(index: u32) -> Option<Self> {
        u8::try_from(index).ok().map(Self::Indexed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;

    #[test]
    fn parameter_values() {
        check_numbers::<ColourSpecification>(&[2, 5]);
        assert_eq!(
            ColourSpecification::try_from(2),
            Ok(ColourSpecification::Direct)
        );
    }

    #[test]
    fn colour_is_read_from_subparameters() {
        let direct = |red, green, blue| Some(SpecifiedColour::Direct { red, green, blue });
        for (subparameters, expected) in [
            (&[2, 0, 1, 2, 255][..], direct(1, 2, 255)),
            // 青の後ろ（許容差など）と、番号の後ろは使わない
            (&[2, 9, 1, 2, 3, 0, 4], direct(1, 2, 3)),
            (&[5, 255], Some(SpecifiedColour::Indexed(255))),
            (&[5, 7, 1], Some(SpecifiedColour::Indexed(7))),
            (&[2, 0, 1, 2], None),
            (&[2, 0, 1, 2, 256], None),
            (&[5], None),
            (&[5, 256], None),
            (&[3, 0, 1, 2, 3], None),
            (&[], None),
        ] {
            assert_eq!(
                SpecifiedColour::from_subparameters(subparameters),
                expected,
                "{subparameters:?}"
            );
        }
    }

    #[test]
    fn parameter_round_trip() {
        for x in [ColourSpecification::Direct, ColourSpecification::Indexed] {
            assert_eq!(ColourSpecification::try_from(u32::from(x)), Ok(x));
        }
    }
}
