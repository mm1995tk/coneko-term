//! Contour の文書が決めた拡張の識別子と値（「VT extensions」）。

number_enum! {
    /// DEC の私用のモード（`CSI ? Pm h` など）のうち、Contour の文書が決めたもの。
    #[non_exhaustive]
    pub enum PrivateMode {
        /// 2026。出力を同期する（「Synchronized Output」）。立っている間、描画を止める。
        SynchronizedOutput = 2026,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;

    #[test]
    fn parameter_values() {
        check_numbers::<PrivateMode>(&[2026]);
    }

    #[test]
    fn parameter_round_trip() {
        let x = PrivateMode::SynchronizedOutput;
        assert_eq!(PrivateMode::try_from(u32::from(x)), Ok(x));
    }
}
