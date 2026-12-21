//! `CSI 22 J`（画面の内容をスクロールバックへ移してから消す）と、画像の配置を通して検査する。
//!
//! 消去は画面の操作、配置の行の位置は画像の機能が持つ。画面の行をスクロールバックへ移すときに、配置も
//! 一緒に画面の外（スクロールバックの側）へ移ることは、どちらか一方の型だけでは確かめられない。
//! 行の移し方そのものは単体テスト（`src/terminal/screen_ops/erase_tests.rs`）が確かめる。

use super::*;

#[test]
fn csi_22_j_moves_images_too() {
    let mut t = term(4, 10);
    w(&mut t, "\x1b_Ga=T,f=24,s=1,v=1,i=1,c=2,r=2;AAAA\x1b\\");
    t.take_output();
    assert_eq!(t.placements().len(), 1);
    w(&mut t, "\x1b[22J");
    let ps = t.placements();
    assert_eq!(ps.len(), 1, "画像はスクロールバックの側に残る");
    assert!(
        ps[0].row + 2 <= 0,
        "画像は画面の外へ出ている: {}",
        ps[0].row
    );
}
