//! 画面（[`Screen`]）の公開メソッドを直接呼んで、画面のモデルの振る舞いを確かめる結合テスト。
//!
//! 端末にバイト列を書いて確かめる検査は `tests/terminal.rs` に置く。ここでは画面のメソッドを呼び、
//! 字・カーソル・スクロールバック・更新した行が期待どおりになることを、関心ごとのファイルに分けて確かめる。
//!
//! - `print`: 字の書き込み。カーソルの進み、ペンの属性、全角の字、結合文字と絵文字のつなげ方を見る。
//! - `wrap`: 行末での折り返し。自動折り返しの有無と、行に収まらない全角の字を見る。
//! - `scroll`: スクロールとスクロールバック。行数の上限、スクロール範囲の中と外、`index_n` が `index` の繰り返しと同じになることを見る。
//! - `alt_screen`: 代替画面。スクロールバックを持たないこと、主画面に戻したときに元の字とスクロールバックが残ることを見る。
//! - `cursor`: カーソル。タブストップ、保存と復元、見た目の形を見る。
//! - `erase`: 消去。ペンの背景色で消すこと、全角の字の片方を消したときにもう片方も消すことを見る。
//! - `dirty_rows`: 更新した行。書き込み・スクロール・代替画面の出入りで、更新した行が返ることを見る。
//! - `resize`: 大きさの変更。代替画面で列を減らすと切ること、行を減らすとスクロールバックへ送ることを見る。
//! - `reflow`: 列の数が変わったときの組み直し
//!
//! 1 つのセルに入る字の数の上限（`MAX_CLUSTER_CHARS`）に結び付く境界の検査は、定数を公開しないため
//! `src/terminal/screen/cell.rs` の中のテストで行う。

use coneko_term::screen::{
    AttrFlags, Attrs, Color, Content, CursorShape, Screen, Underline, UnderlineStyle,
};

#[path = "screen/alt_screen.rs"]
mod alt_screen;
#[path = "screen/cursor.rs"]
mod cursor;
#[path = "screen/dirty_rows.rs"]
mod dirty_rows;
#[path = "screen/erase.rs"]
mod erase;
#[path = "screen/print.rs"]
mod print;
#[path = "screen/reflow.rs"]
mod reflow;
#[path = "screen/resize.rs"]
mod resize;
#[path = "screen/scroll.rs"]
mod scroll;
#[path = "screen/wrap.rs"]
mod wrap;

fn row_text(s: &Screen, y: usize) -> String {
    s.row(y)
        .cells()
        .iter()
        .map(|c| match &c.content {
            Content::Empty => " ".to_string(),
            _ => c.text(),
        })
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn scrollback_text(s: &Screen, i: usize) -> String {
    s.scrollback_row(i)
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
