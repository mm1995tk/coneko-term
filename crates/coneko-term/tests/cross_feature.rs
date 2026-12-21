//! 複数の機能を経由して初めて保証できる端末の振る舞いを、公開 API だけで検査する結合テスト。
//!
//! 1 つの機能の動きは、その実装に併置した単体テスト（`src/terminal/<機能>/*_tests.rs`）と、機能別の結合テスト
//! （`tests/terminal/`・`tests/clipboard.rs` など）が確かめる。ここに置くのは、命令を受け持つ機能と、結果を
//! 決める別の機能（行の組み直し・画像の配置・出口の順序など）の両方を通らないと検査できないものに限る。
//! 各ファイルの先頭に、どの機能の組み合わせを検査するかを書く。
//!
//! - `osc_routing`: OSC の入口（番号の読み分けと呼ぶ側の登録）と、題名・ポインターの形・字の大きさ・
//!   プログラムの状態の各機能。
//! - `split_input`: 分けて届いた入力の読み方と、複数の OSC の機能の組み立て・返答。
//! - `prompt_resize`: シェルのプロンプトの印（OSC 133）と、幅を変えたときの行の組み直し。
//! - `scrollback_clear`: `CSI 22 J` の消去と、画像の配置。
//! - `output`: 端末の返答と、呼ぶ側が送るバイト列の出口の順序。

use coneko_term::{Event, Terminal};

#[path = "cross_feature/osc_routing.rs"]
mod osc_routing;
#[path = "cross_feature/output.rs"]
mod output;
#[path = "cross_feature/prompt_resize.rs"]
mod prompt_resize;
#[path = "cross_feature/scrollback_clear.rs"]
mod scrollback_clear;
#[path = "cross_feature/split_input.rs"]
mod split_input;

fn term(rows: usize, cols: usize) -> Terminal {
    Terminal::new(rows, cols)
}

fn w(t: &mut Terminal, s: &str) {
    t.write(s.as_bytes());
}

/// 行 `y` の字。空のセルは空白にし、行末の空白は落とす。
fn text(t: &Terminal, y: usize) -> String {
    t.screen()
        .row(y)
        .cells()
        .iter()
        .map(|c| if c.is_empty() { " ".into() } else { c.text() })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// 書いてイベントを取り出す。
fn events(t: &mut Terminal, input: &[u8]) -> Vec<Event> {
    t.write(input);
    t.take_events()
}
