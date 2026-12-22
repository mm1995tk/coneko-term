//! kitty graphics protocol の画像の転送・配置・削除・アニメーション・容量の上限を、
//! 公開 API（[`Terminal::write`] と画像・配置・返信を読むメソッド）だけで検査する結合テスト。
//!
//! 端末に APC（`ESC _ G ... ESC \`）を書き、保持した画像・画面の配置・返信・カーソルが
//! 期待どおりになることを、目的ごとのファイルに分けて確かめる。
//!
//! - `transmit`: 転送・分割転送・形式・エラー応答
//! - `place`: 配置のキー・寸法・カーソルの移動
//! - `screen`: スクロール・行の挿入と削除・消去・代替画面・組み直しと配置
//! - `delete`: 配置と画像の削除
//! - `animation`: コマの転送・再生の制御・合成
//! - `limits`: 容量と、画像・コマ・配置の数の上限
//! - `values`: 規格に無い数・数でない値の扱い
//!
//! 内部の `Graphics` と `MAX_VIRTUALS` に依存する仮の配置の数の上限は、`src/protocols/graphics.rs` の中のテストで行う。
//! Unicode placeholder の検査は `src/protocols/graphics/placeholder.rs` に、画像の配置による行送りを
//! 処理量の上限ごとに区切る検査は `src/terminal/pending.rs` の中のテストに置く。

use coneko_term::Terminal;

#[path = "graphics/animation.rs"]
mod animation;
#[path = "graphics/delete.rs"]
mod delete;
#[path = "graphics/limits.rs"]
mod limits;
#[path = "graphics/place.rs"]
mod place;
#[path = "graphics/screen.rs"]
mod screen;
#[path = "graphics/transmit.rs"]
mod transmit;
#[path = "graphics/values.rs"]
mod values;

fn apc(t: &mut Terminal, body: &str) {
    t.write(format!("\x1b_G{body}\x1b\\").as_bytes());
}

fn reply(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

fn ok(id: &str) -> String {
    format!("\x1b_G{id};OK\x1b\\")
}

// 仕様の例: 1x2 の RGB（"AAAA..." は 0 が 6 バイト）。
const RGB_1X2: &str = "AAAAAAAA";

fn b64(data: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// 20x40 の RGB（セルが 10x20 画素なら 2 列 2 行）。
fn send_big(t: &mut Terminal, extra: &str) {
    apc(t, &format!("f=24,s=20,v=40,{extra};{}", "A".repeat(3200)));
}

fn spots(t: &Terminal) -> Vec<(i64, usize, u32, u32)> {
    t.placements()
        .iter()
        .map(|p| {
            (
                p.row,
                p.placement.col,
                p.placement.image_id,
                p.placement.placement_id,
            )
        })
        .collect()
}

fn cursor(t: &Terminal) -> (usize, usize) {
    let c = t.screen().cursor();
    (c.x, c.y)
}

/// 2x2 の RGBA の画像 `id`（根）を送る。
fn anim_root(t: &mut Terminal, id: u32) {
    apc(t, &format!("a=t,f=32,s=2,v=2,i={id};{}", b64(&[0u8; 16])));
    assert_eq!(reply(t), ok(&format!("i={id}")));
}

/// 画素 1 つ（RGBA）のコマを送る。
fn frame(t: &mut Terminal, keys: &str, px: [u8; 4]) -> String {
    apc(t, &format!("a=f,f=32,s=1,v=1,{keys};{}", b64(&px)));
    reply(t)
}

fn three_frames(t: &mut Terminal) {
    anim_root(t, 1);
    frame(t, "i=1,z=10", [0; 4]);
    frame(t, "i=1,z=20", [0; 4]);
    assert_eq!(t.image(1).unwrap().animation.frame_count(), 3);
}
