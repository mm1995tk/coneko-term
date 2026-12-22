//! OSC 72 のペイロードに含まれる MIME 型、エラー、Base64 データを扱う。

use crate::codec::support::base64;
use terminal_control_functions::kitty::dnd::{
    ERROR_SEPARATOR, ERROR_UNKNOWN, MIME_SEPARATOR, URI_LIST_MIME,
};

/// ペイロードの MIME の種類の並び（空白で区切る）。UTF-8 でなければ `None`。
///
/// 仕様の区切りは空白 1 字（[`MIME_SEPARATOR`]）だが、変更の前の挙動を保つため、ほかの ASCII の空白
/// （タブ・改行など）も区切りとして受け、続いた区切りは 1 つとして読む。
pub fn mime_types(payload: &[u8]) -> Option<std::str::SplitAsciiWhitespace<'_>> {
    std::str::from_utf8(payload)
        .ok()
        .map(str::split_ascii_whitespace)
}

/// MIME の種類を、区切り（[`MIME_SEPARATOR`]）でつないだテキストにする。
pub fn join_mime_types<'m>(mimes: impl IntoIterator<Item = &'m str>) -> String {
    let mut text = String::new();
    for (i, m) in mimes.into_iter().enumerate() {
        if i > 0 {
            text.push(MIME_SEPARATOR as char);
        }
        text.push_str(m);
    }
    text
}

/// `text/uri-list`（[`URI_LIST_MIME`]）か。
pub fn is_uri_list(mime: &str) -> bool {
    mime == URI_LIST_MIME
}

/// 誤りのペイロード（`名前[:説明]`）を読む。名前は英大文字・数字・`_` だけを 32 字まで残し、空なら
/// [`ERROR_UNKNOWN`]。説明はそのまま返す（字の制限は呼ぶ側がする）。
pub fn error_payload(payload: &[u8]) -> (String, String) {
    let text = String::from_utf8_lossy(payload);
    let (name, description) = text
        .split_once(ERROR_SEPARATOR as char)
        .unwrap_or((&text, ""));
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
        .take(32)
        .collect();
    let name = if name.is_empty() {
        ERROR_UNKNOWN.to_string()
    } else {
        name
    };
    (name, description.to_string())
}

/// ペイロードの base64（詰め物は省いてよい）を戻す。読めなければ `None`。
pub fn decode(payload: &[u8]) -> Option<Vec<u8>> {
    base64::decode_trailing_padding(payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mime_type_lists() {
        let mimes: Vec<&str> = mime_types(b" text/plain\timage/png  ").unwrap().collect();
        assert_eq!(mimes, ["text/plain", "image/png"]);
        assert!(mime_types(b"\xff").is_none());
        assert_eq!(join_mime_types(["a/b", "c/d"]), "a/b c/d");
        assert_eq!(join_mime_types([]), "");
        assert!(is_uri_list("text/uri-list"));
        assert!(!is_uri_list("text/plain"));
    }

    #[test]
    fn error_name_and_description() {
        assert_eq!(
            error_payload(b"ENOENT:no such file"),
            ("ENOENT".to_string(), "no such file".to_string())
        );
        assert_eq!(
            error_payload(b"e-x:a:b"),
            ("EUNKNOWN".to_string(), "a:b".to_string())
        );
        assert_eq!(error_payload(b""), ("EUNKNOWN".to_string(), String::new()));
        assert_eq!(error_payload(&[b'A'; 40]).0.len(), 32);
    }

    // OSC 72 は末尾の余分な詰め物を許す。厳密な復号を選ぶとこの入力を拒否してしまう。
    #[test]
    fn accepts_extra_base64_padding() {
        assert_eq!(decode(b"YWJj=").unwrap(), b"abc");
    }
}
