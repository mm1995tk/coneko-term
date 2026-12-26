//! 10 進の整数を字から読む。
//!
//! [`unsigned`]・[`signed`] は、前に付けてよいのが `-` だけで、`+` は受けない（`str::parse` は受ける）。
//! [`lenient`] は `+` と前後の空白も受ける。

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

/// 前後の空白を取り除いて読む、数字だけか、数字の前に `+` か `-` を 1 つ付けて書いた整数。
pub(crate) fn lenient(text: &str) -> Option<i64> {
    let text = text.trim();
    match text.strip_prefix('+') {
        Some(digits) if is_digits(digits) => digits.parse().ok(),
        Some(_) => None,
        None => signed(text),
    }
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

    #[test]
    fn lenient_allows_a_plus_sign_and_spaces_around() {
        for (text, number) in [("12", 12), ("+12", 12), (" -3\t", -3), (" +007 ", 7)] {
            assert_eq!(lenient(text), Some(number), "{text:?}");
        }
        for text in ["", " ", "+", "+-1", "-+1", "++1", "+ 1", "1 2", "1_0"] {
            assert_eq!(lenient(text), None, "{text:?}");
        }
    }
}
