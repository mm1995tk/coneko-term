//! 貼り付け（bracketed paste、DECSET 2004）を PTY への出口に入れる。
//!
//! 囲むかどうかは [`Modes`](crate::terminal::Modes) の `bracketed_paste` が決め、バイト列（改行の変換、
//! 囲みの印、中身からの印の除去）はコーデックの `coneko_term_codec::command::input::paste` が作る。

use crate::terminal::Terminal;
use coneko_term_codec::command::input::paste;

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
            .send_with(|out| paste::write(out, text, bracketed));
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::terminal::Terminal;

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
