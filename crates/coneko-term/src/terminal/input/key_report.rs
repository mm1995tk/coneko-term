//! キー入力を、端末の状態に応じた形のバイト列にして PTY への出口に入れる。
//!
//! 形（送らない・従来の形式・kitty の形式）は [`crate::keyboard::encode`] が選ぶ。ここは、いまの DECCKM
//! （[`Modes`](crate::terminal::Modes) の `application_cursor_keys`）と、いまの画面のフラグの積み重ねを読んで渡す。

use crate::keyboard::{self, KeyEncoding, KeyEvent, KeyModes};
use crate::terminal::Terminal;

impl Terminal {
    /// キー入力を、いまの DECCKM と、いまの画面（主画面・代替画面）の kitty のフラグに応じた形で `out` の後ろに書く。
    /// 出口には入れない。何も書かなければ `out` を変えず、[`KeyEncoding::None`] を返す。
    ///
    /// 送る前にバイト列を見て決めたい入力元（ブラウザーは、字を keydown と keypress のどちらで送るかを結果から
    /// 決める）が使う。送るときは [`Terminal::queue_output`] に渡す。そうでなければ [`Terminal::report_key`] を使う。
    pub fn encode_key(&self, out: &mut Vec<u8>, event: &KeyEvent<'_>) -> KeyEncoding {
        keyboard::encode(out, event, self.key_modes())
    }

    /// キー入力を報告する。[`Terminal::encode_key`] と同じ形で書いたバイト列を、[`Terminal::take_output`] の出口に
    /// 入れる。何も送らなければ [`KeyEncoding::None`]。
    ///
    /// IME で確定した文字列は、キー入力ではないので、ここに渡さず [`Terminal::queue_output`] で字のまま送る。
    pub fn report_key(&mut self, event: &KeyEvent<'_>) -> KeyEncoding {
        let modes = self.key_modes();
        self.state
            .outbox
            .send_with(|out| keyboard::encode(out, event, modes))
    }

    fn key_modes(&self) -> KeyModes {
        KeyModes {
            application_cursor_keys: self.state.modes.application_cursor_keys,
            kitty_flags: self.keyboard_flags(),
        }
    }
}
