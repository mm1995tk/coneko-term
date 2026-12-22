//! 端末の基本動作を、公開 API（[`Terminal::write`] と画面・イベント・モードを読むメソッド）だけで検査する結合テスト。
//!
//! 端末にバイト列を書き、画面の字・カーソルの位置・ペンの属性・イベントが期待どおりになることを、
//! 機能ごとのファイルに分けて確かめる。
//!
//! - `c0`: 制御文字（BEL・BS・HT・LF・VT・FF・CR）
//! - `charsets`: 文字集合の指定と呼び出し（SCS・SO・SI・LS2・LS3）
//! - `cursor`: カーソルの移動・保存と復元・形、タブストップ
//! - `erase`: 画面と行の消去（ED・EL・ECH）
//! - `edit`: 字と行の挿入・削除、スクロールとスクロール範囲、REP、DECALN
//! - `sgr`: 文字装飾（SGR）
//! - `osc`: OSC によるタイトルと、登録した OSC のイベント
//! - `invalid_input`: 未知のシーケンス・壊れた入力・極端な大きさ
//! - `state`: 入力の分割・更新した行・RIS と `reset`・キーパッドのモード
//!
//! 1 つのセルに入る字の数の上限（`MAX_CLUSTER_CHARS`）に結び付く境界の検査は、定数を公開しないため
//! `src/screen/cell.rs` の中のテストで行う。

use coneko_term::screen::{Attrs, Cursor};
use coneko_term::Terminal;

#[path = "terminal/c0.rs"]
mod c0;
#[path = "terminal/charsets.rs"]
mod charsets;
#[path = "terminal/cursor.rs"]
mod cursor;
#[path = "terminal/edit.rs"]
mod edit;
#[path = "terminal/erase.rs"]
mod erase;
#[path = "terminal/invalid_input.rs"]
mod invalid_input;
#[path = "terminal/osc.rs"]
mod osc;
#[path = "terminal/sgr.rs"]
mod sgr;
#[path = "terminal/state.rs"]
mod state;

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
        .map(|c| {
            if c.is_empty() {
                " ".to_string()
            } else {
                c.text()
            }
        })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// 画面のすべての行の字。
fn lines(t: &Terminal) -> Vec<String> {
    (0..t.screen().rows()).map(|y| text(t, y)).collect()
}

/// カーソルの位置（列, 行）。
fn pos(t: &Terminal) -> (usize, usize) {
    let Cursor { x, y, .. } = t.screen().cursor();
    (x, y)
}

/// 次に書く字に付く属性。
fn pen(t: &Terminal) -> Attrs {
    t.screen().pen
}
