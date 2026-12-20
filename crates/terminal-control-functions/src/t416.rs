//! ITU-T T.416（ISO/IEC 8613-6）で決まる、色の指定の値。
//!
//! ECMA-48 は SGR 38・48 を、この規格の形で色を指定するために予約している（ECMA-48 8.3.117）。

number_enum! {
    /// SGR 38・48・58 に続く、色の指定の種類。T.416 は 0〜5 を決めている。ここでは端末が使う 2 と 5 だけを置く。
    #[non_exhaustive]
    pub enum ColourSpecification {
        /// 2。RGB の直接の指定（`38:2:色空間:r:g:b`）。
        Direct = 2,
        /// 5。番号での指定（`38:5:n`）。
        Indexed = 5,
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
    fn parameter_round_trip() {
        for x in [ColourSpecification::Direct, ColourSpecification::Indexed] {
            assert_eq!(ColourSpecification::try_from(u32::from(x)), Ok(x));
        }
    }
}
