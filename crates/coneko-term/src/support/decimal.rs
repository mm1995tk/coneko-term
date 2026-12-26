//! 10 進の整数を字から読む。前に付けてよいのは `-` だけで、`+` は受けない（`str::parse` は受ける）。

/// 数字だけで書いた整数。
pub(crate) fn unsigned(text: &str) -> Option<u32> {
    is_digits(text).then(|| text.parse().ok()).flatten()
}

/// 数字だけか、数字の前に `-` を 1 つ付けて書いた整数。
pub(crate) fn signed(text: &str) -> Option<i64> {
    is_digits(text.strip_prefix('-').unwrap_or(text))
        .then(|| text.parse().ok())
        .flatten()
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_minus_sign_is_allowed() {
        assert_eq!(unsigned("007"), Some(7));
        assert_eq!(signed("12"), Some(12));
        assert_eq!(signed("-12"), Some(-12));
        for text in [
            "",
            "+1",
            "-",
            "--1",
            "-+1",
            " 1",
            "1a",
            "99999999999999999999",
        ] {
            assert_eq!(unsigned(text), None, "{text:?}");
            assert_eq!(signed(text), None, "{text:?}");
        }
        assert_eq!(unsigned("-1"), None);
        assert_eq!(unsigned("4294967296"), None);
    }
}
