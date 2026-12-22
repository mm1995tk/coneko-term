//! 貼り付け（ctlseqs の「Bracketed Paste Mode」、DECSET 2004）。貼り付ける文字列 1 つを PTY へ送るバイト列にして、
//! PTY への出口に入れる。
//!
//! 値の定義は `terminal-control-functions` の `xterm::PasteMarker`・`xterm::TILDE_KEY_FINAL` を使う。
//! 囲むかどうかは [`Modes`](crate::terminal::Modes) の `bracketed_paste` が決める。
//!
//! 囲むときは、中身にある囲みの印（`ESC [ 200 ~`・`ESC [ 201 ~` と、8 ビットの CSI U+009B で始まる形）を
//! 除く。中身に終わりの印が残ると、受け取るプログラムは貼り付けをそこで終わったと読み、残りを打鍵として
//! 実行してしまうため（kitty・VTE と同じ）。

use terminal_control_functions::ecma48::{CsiKey, C0, C1};
use terminal_control_functions::xterm::{PasteMarker, TILDE_KEY_FINAL};

use crate::support::vt::sequence::write_csi;
use crate::terminal::Terminal;

impl Terminal {
    /// 貼り付ける。改行（LF と CR LF）は CR にそろえ、bracketed paste（`CSI ? 2004 h`）が有効なら
    /// `ESC [ 200 ~` と `ESC [ 201 ~` で囲む。囲むときは、中身にある囲みの印（7 ビットの `ESC [` と
    /// 8 ビットの U+009B で始まる形）を除く。バイト列は [`Terminal::take_output`] の出口に入れる。
    ///
    /// 出口に何か入れたら `true`。空の文字列を囲まずに貼り付けたときだけ `false`。
    /// キー入力などのバイト列には、この変換をしない（[`Terminal::queue_output`] を使う）。
    pub fn paste(&mut self, text: &str) -> bool {
        let bracketed = self.state.modes.bracketed_paste;
        if text.is_empty() && !bracketed {
            return false;
        }
        self.state
            .outbox
            .send_with(|out| write(out, text, bracketed));
        true
    }
}

/// 印 `CSI n ~` の、CSI の後ろ（n の 3 桁と終端）。
const fn marker_tail(marker: PasteMarker) -> [u8; 4] {
    let n = marker as u32;
    [
        b'0' + (n / 100) as u8,
        b'0' + (n / 10 % 10) as u8,
        b'0' + (n % 10) as u8,
        TILDE_KEY_FINAL,
    ]
}

const START_TAIL: [u8; 4] = marker_tail(PasteMarker::Start);
const END_TAIL: [u8; 4] = marker_tail(PasteMarker::End);
/// 7 ビットの CSI（`ESC [`）。
const CSI_7BIT: [u8; 2] = [C0::Esc as u8, C1::Csi.esc_final()];
/// 8 ビットの CSI（U+009B）の UTF-8。
const CSI_8BIT_UTF8: [u8; 2] = [0xC2, C1::Csi as u8];

/// 貼り付ける `text` を `out` の末尾に書く。
///
/// 改行（LF と CR LF）は CR にそろえる（xterm.js と同じ。単独の CR はそのまま）。`bracketed` なら
/// `ESC [ 200 ~` と `ESC [ 201 ~` で囲み、中身からは囲みの印を除く。印を除いたことで新しくできた印も
/// 除く。前から順に写し、`~` を写すたびに末尾が印になっていれば取り除くので、1 回の走査で終わる。
/// `bracketed` でなければ印は残す。
fn write(out: &mut Vec<u8>, text: &str, bracketed: bool) {
    out.reserve(text.len() + if bracketed { 12 } else { 0 });
    if bracketed {
        write_marker(out, PasteMarker::Start);
    }
    // 中身の始まり。印を探すのはここから後ろだけ。
    let body = out.len();
    // 変える字（LF と、囲むときは印の終端）の間は、まとめて写す。
    let mut rest = text.as_bytes();
    while let Some(i) = rest
        .iter()
        .position(|&b| b == b'\n' || (bracketed && b == TILDE_KEY_FINAL))
    {
        out.extend_from_slice(&rest[..i]);
        if rest[i] == b'\n' {
            // CR LF の LF は捨てる。区切りの直前の字は LF か `~` なので、CR は同じ区切りの中にしか無い。
            if i == 0 || rest[i - 1] != b'\r' {
                out.push(b'\r');
            }
        } else {
            out.push(TILDE_KEY_FINAL);
            remove_trailing_marker(out, body);
        }
        rest = &rest[i + 1..];
    }
    out.extend_from_slice(rest);
    if bracketed {
        write_marker(out, PasteMarker::End);
    }
}

/// 囲みの印 `ESC [ n ~` を書く。
fn write_marker(out: &mut Vec<u8>, marker: PasteMarker) {
    write_csi(
        out,
        CsiKey::new(None, None, TILDE_KEY_FINAL),
        [u64::from(u32::from(marker))],
    );
}

/// `out[body..]` の末尾が囲みの印なら、それを取り除く。
fn remove_trailing_marker(out: &mut Vec<u8>, body: usize) {
    let content = &out[body..];
    let Some(head) = content.len().checked_sub(START_TAIL.len() + 2) else {
        return;
    };
    let tail = &content[head + 2..];
    if tail != START_TAIL && tail != END_TAIL {
        return;
    }
    let csi = &content[head..head + 2];
    if csi == CSI_8BIT_UTF8 || csi == CSI_7BIT {
        out.truncate(body + head);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paste(text: &str, bracketed: bool) -> String {
        let mut out = Vec::new();
        write(&mut out, text, bracketed);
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

    fn w(t: &mut Terminal, s: &str) {
        t.write(s.as_bytes());
    }

    #[test]
    fn paste_follows_mode_2004() {
        let mut t = Terminal::new(3, 10);
        assert!(t.paste("a\nb"));
        assert_eq!(t.take_output(), b"a\rb");
        w(&mut t, "\x1b[?2004h");
        assert!(t.paste("one\r\ntwo\nthree\x1b[201~"));
        assert_eq!(t.take_output(), b"\x1b[200~one\rtwo\rthree\x1b[201~");
        assert!(t.paste(""));
        assert_eq!(t.take_output(), b"\x1b[200~\x1b[201~");
        w(&mut t, "\x1b[?2004l");
        assert!(!t.paste(""));
        assert!(t.take_output().is_empty());
        assert!(t.paste("x\x1b[201~\ny"));
        assert_eq!(t.take_output(), b"x\x1b[201~\ry");
    }

    #[test]
    fn queue_output_is_not_pasted() {
        let mut t = Terminal::new(3, 10);
        w(&mut t, "\x1b[?2004h");
        t.queue_output(b"a\n\x1b[201~");
        assert_eq!(t.take_output(), b"a\n\x1b[201~");
    }
}
