//! 貼り付け（ctlseqs の「Bracketed Paste Mode」、DECSET 2004）。貼り付ける文字列 1 つを、PTY へ送るバイト列にする。
//!
//! 印で囲む形は `terminal-specs` の `xterm::write_bracketed_paste` が書く。ここでは中身を決める。
//! 囲むかどうかは、モード（[`crate::Modes`] の `bracketed_paste`）を入出力の係が読んで渡す。状態は持たない。
//!
//! 改行（LF と CR LF）は CR にそろえる（xterm.js と同じ。単独の CR はそのまま）。囲むときは、中身にある囲みの印
//! （`ESC [ 200 ~`・`ESC [ 201 ~` と、8 ビットの CSI U+009B で始まる形）を除く。中身に終わりの印が残ると、受け取る
//! プログラムは貼り付けをそこで終わったと読み、残りを打鍵として実行してしまうため（kitty・VTE と同じ）。
//!
//! キー入力などのバイト列には、この変換をしない（[`crate::Terminal::queue_output`]）。

use std::borrow::Cow;

use terminal_specs::spec::xterm::write_bracketed_paste;
use terminal_specs::WriteSequence;

/// PTY へ送る貼り付け 1 つ。書き方を持つ値で、入出力の係が [`Paste::write`] で出口に書く。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Paste<'a> {
    text: &'a str,
    bracketed: bool,
}

impl WriteSequence for Paste<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        if self.bracketed {
            write_bracketed_paste(out, |out| write_text(out, &without_markers(self.text)));
        } else {
            write_text(out, self.text);
        }
    }
}

/// `text` を貼り付ける。`bracketed` は bracketed paste（`CSI ? 2004 h`）が有効か。空の文字列を囲まずに貼り付ける
/// ときだけ、何も送らない（`None`）。
pub(crate) fn apply(bracketed: bool, text: &str) -> Option<Paste<'_>> {
    if text.is_empty() && !bracketed {
        return None;
    }
    Some(Paste { text, bracketed })
}

/// `text` を、改行（LF と CR LF）を CR にそろえて書く。単独の CR はそのまま書く。
fn write_text(out: &mut impl Extend<u8>, text: &str) {
    for line in text.split_inclusive('\n') {
        match line.strip_suffix('\n') {
            Some(line) => {
                out.extend(line.strip_suffix('\r').unwrap_or(line).bytes());
                out.extend(*b"\r");
            }
            None => out.extend(line.bytes()),
        }
    }
}

/// `text` から囲みの印を除く。印を除いたことで新しくできた印も除く。印が無ければ `text` をそのまま返す。
fn without_markers(text: &str) -> Cow<'_, str> {
    // 印は `~` で終わり、途中に `~` は無いので、`~` ごとに末尾だけを見れば足りる
    let pieces = || text.split_inclusive('~');
    if !pieces().any(|piece| strip_trailing_marker(piece).is_some()) {
        return Cow::Borrowed(text);
    }
    let mut kept = String::with_capacity(text.len());
    for piece in pieces() {
        kept.push_str(piece);
        if let Some(len) = strip_trailing_marker(&kept).map(str::len) {
            kept.truncate(len);
        }
    }
    Cow::Owned(kept)
}

/// `text` の末尾が囲みの印なら、印の前までを返す。CSI は 7 ビット（`ESC [`）と 8 ビット（U+009B）の両方を見る。
fn strip_trailing_marker(text: &str) -> Option<&str> {
    let head = text
        .strip_suffix("200~")
        .or_else(|| text.strip_suffix("201~"))?;
    head.strip_suffix("\x1b[")
        .or_else(|| head.strip_suffix('\u{9b}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paste(text: &str, bracketed: bool) -> String {
        let mut out = Vec::new();
        Paste { text, bracketed }.write(&mut out);
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn newlines_become_cr() {
        assert_eq!(paste("a\nb\r\nc\rd", false), "a\rb\rc\rd");
        assert_eq!(paste("\r\r\n\n\r", false), "\r\r\r\r");
        assert_eq!(paste("a\nb", true), "\x1b[200~a\rb\x1b[201~");
    }

    #[test]
    fn empty_text() {
        assert_eq!(paste("", false), "");
        assert_eq!(paste("", true), "\x1b[200~\x1b[201~");
    }

    #[test]
    fn wraps_and_keeps_text() {
        assert_eq!(paste("x", true), "\x1b[200~x\x1b[201~");
        assert_eq!(
            paste("日本語\nテキスト", true),
            "\x1b[200~日本語\rテキスト\x1b[201~"
        );
    }

    #[test]
    fn removes_markers_only_when_bracketed() {
        assert_eq!(
            paste("a\x1b[201~b\x1b[200~c", true),
            "\x1b[200~abc\x1b[201~"
        );
        assert_eq!(
            paste("a\u{9b}201~b\u{9b}200~c", true),
            "\x1b[200~abc\x1b[201~"
        );
        assert_eq!(paste("a\x1b[201~b", false), "a\x1b[201~b");
        assert_eq!(paste("a\u{9b}201~b", false), "a\u{9b}201~b");
        // 印に似ていても、印でなければ残す
        assert_eq!(
            paste("\x1b[202~\x1b[2001~\x1b[20~\u{9b}20~", true),
            "\x1b[200~\x1b[202~\x1b[2001~\x1b[20~\u{9b}20~\x1b[201~"
        );
        // 改行で分かれた印は印にならない
        assert_eq!(paste("\x1b[20\n1~", true), "\x1b[200~\x1b[20\r1~\x1b[201~");
    }

    #[test]
    fn removes_markers_made_by_removal() {
        assert_eq!(paste("a\x1b[20\x1b[201~1~b", true), "\x1b[200~ab\x1b[201~");
        assert_eq!(paste("\x1b\x1b[200~[201~", true), "\x1b[200~\x1b[201~");
        assert_eq!(paste("\u{9b}2\u{9b}200~01~", true), "\x1b[200~\x1b[201~");
    }

    #[test]
    fn newline_joined_by_removal_becomes_one_cr() {
        assert_eq!(paste("a\r\x1b[201~\nb", true), "\x1b[200~a\rb\x1b[201~");
    }

    #[test]
    fn nested_markers_take_linear_time() {
        let n = 200_000;
        let nested = "\x1b[20".repeat(n) + &"1~".repeat(n);
        let started = std::time::Instant::now();
        assert_eq!(paste(&nested, true), "\x1b[200~\x1b[201~");
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }

    #[test]
    fn large_text() {
        let line = "0123456789abcdef日本語\r\n";
        let text = line.repeat(100_000);
        let want = format!(
            "\x1b[200~{}\x1b[201~",
            "0123456789abcdef日本語\r".repeat(100_000)
        );
        assert_eq!(paste(&text, true), want);
    }
}
