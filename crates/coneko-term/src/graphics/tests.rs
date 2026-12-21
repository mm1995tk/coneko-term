//! 内部の [`Graphics`] を直接使う検査。
//!
//! 端末の公開 API から検査できる転送・配置・アニメーション・容量の上限は、crate 直下の
//! `tests/graphics.rs` に置く。ここには、公開していない [`Graphics`] と [`MAX_VIRTUALS`] に依存する
//! 仮の配置の数の上限だけを残す。

use super::*;

#[test]
fn the_number_of_virtual_placements_is_limited_and_the_oldest_go_first() {
    let mut g = Graphics::default();
    let virt = |placement_id: u32| Placement {
        image_id: 1,
        placement_id,
        col: 0,
        src_x: 0,
        src_y: 0,
        src_w: 0,
        src_h: 0,
        offset_x: 0,
        offset_y: 0,
        cols: 1,
        rows: 1,
        z: 0,
        native_size: false,
        dest_size: None,
    };
    let n = MAX_VIRTUALS as u32 + 5;
    for p in 1..=n {
        g.add_virtual(virt(p));
    }
    assert_eq!(g.virtuals().len(), MAX_VIRTUALS);
    assert!(g.virtual_placement(1, 5).is_none());
    assert!(g.virtual_placement(1, 6).is_some());
    assert!(g.virtual_placement(1, n).is_some());
    // 同じ番号を足し直すと置き換えで、数は増えない
    g.add_virtual(virt(n));
    assert_eq!(g.virtuals().len(), MAX_VIRTUALS);
}
