//! 画像の配置（`a=p`・`a=T`）の検査。
//!
//! 配置のキーの解釈・セルの大きさからの寸法の計算・画面への登録・カーソルの移動がつながって、
//! [`Terminal::placements`] とカーソルの位置が期待どおりになるかを確かめる。

use super::*;

#[test]
fn transmit_and_place_moves_cursor() {
    let mut t = Terminal::new(5, 20);
    t.write(b"\x1b[2;3H");
    send_big(&mut t, "a=T,i=1");
    assert_eq!(reply(&mut t), ok("i=1"));
    let ps = t.placements();
    assert_eq!(ps.len(), 1);
    let p = &ps[0].placement;
    assert_eq!((ps[0].row, p.col, p.image_id), (1, 2, 1));
    assert_eq!((p.cols, p.rows, p.z, p.placement_id), (2, 2, 0, 0));
    assert_eq!((p.src_x, p.src_y, p.src_w, p.src_h), (0, 0, 20, 40));
    // 右へ c 列、下へ r - 1 行
    assert_eq!(cursor(&t), (4, 2));
    assert!(t.image(1).is_some());
}

#[test]
fn cursor_stays_with_c1() {
    let mut t = Terminal::new(5, 20);
    send_big(&mut t, "a=T,i=1,C=1");
    assert_eq!(cursor(&t), (0, 0));
    assert_eq!(t.placements().len(), 1);
}

#[test]
fn cursor_moving_scrolls_at_the_bottom() {
    let mut t = Terminal::new(3, 20);
    t.write(b"\x1b[3;1H");
    send_big(&mut t, "a=T,i=1");
    // 置いた行は 1 行上へ押し上がる
    assert_eq!(spots(&t), [(1, 0, 1, 0)]);
    assert_eq!(cursor(&t), (2, 2));
}

#[test]
fn place_existing_image_with_keys() {
    let mut t = Terminal::new(10, 40);
    send_big(&mut t, "a=t,i=7");
    assert!(t.placements().is_empty());
    t.write(b"\x1b[4;5H");
    reply(&mut t);
    apc(
        &mut t,
        "a=p,i=7,p=3,x=2,y=4,w=100,h=10,X=3,Y=50,c=6,r=2,z=-5,C=1",
    );
    assert_eq!(reply(&mut t), ok("i=7,p=3"));
    let p = &t.placements()[0].placement;
    assert_eq!((t.placements()[0].row, p.col), (3, 4));
    // 画像の外にはみ出す分は切る。X・Y はセルの大きさより小さくする
    assert_eq!((p.src_x, p.src_y, p.src_w, p.src_h), (2, 4, 18, 10));
    assert_eq!((p.offset_x, p.offset_y), (3, 19));
    assert_eq!((p.cols, p.rows, p.z, p.placement_id), (6, 2, -5, 3));
    assert_eq!(cursor(&t), (4, 3));
}

#[test]
fn size_follows_the_cell_size_and_aspect_ratio() {
    let mut t = Terminal::new(10, 40);
    t.set_cell_size(8, 16);
    send_big(&mut t, "a=t,i=1");
    apc(&mut t, "a=p,i=1,C=1");
    apc(&mut t, "a=p,i=1,C=1,X=5,Y=2");
    // c だけ: 幅 4 セル = 32 画素なので高さは 64 画素 = 4 行
    apc(&mut t, "a=p,i=1,C=1,c=4");
    // r だけ: 高さ 3 行 = 48 画素なので幅は 24 画素 = 3 列
    apc(&mut t, "a=p,i=1,C=1,r=3");
    let sizes: Vec<_> = t
        .placements()
        .iter()
        .map(|p| (p.placement.cols, p.placement.rows))
        .collect();
    assert_eq!(sizes, [(3, 3), (4, 3), (4, 4), (3, 3)]);
}

#[test]
fn native_size_is_only_without_c_and_r() {
    let mut t = Terminal::new(10, 40);
    send_big(&mut t, "a=t,i=1");
    apc(&mut t, "a=p,i=1,C=1");
    apc(&mut t, "a=p,i=1,C=1,c=2");
    apc(&mut t, "a=p,i=1,C=1,r=2");
    apc(&mut t, "a=p,i=1,C=1,c=2,r=2");
    let native: Vec<_> = t
        .placements()
        .iter()
        .map(|p| p.placement.native_size)
        .collect();
    assert_eq!(native, [true, false, false, false]);
}

#[test]
fn place_by_number_and_errors() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, "a=p,i=9,q=0");
    assert_eq!(reply(&mut t), "\x1b_Gi=9;ENOENT:image not found\x1b\\");
    send_big(&mut t, "a=t,I=5,i=0");
    reply(&mut t);
    apc(&mut t, "a=p,I=5");
    let out = reply(&mut t);
    assert!(out.contains("I=5") && out.ends_with(";OK\x1b\\"), "{out:?}");
    assert_eq!(t.placements().len(), 1);
    // x が画像の外
    apc(&mut t, "a=p,I=5,x=20");
    assert!(reply(&mut t).contains("EINVAL"));
    assert_eq!(t.placements().len(), 1);
}

#[test]
fn same_placement_id_replaces() {
    let mut t = Terminal::new(5, 20);
    send_big(&mut t, "a=t,i=1");
    apc(&mut t, "a=p,i=1,p=2,C=1");
    t.write(b"\x1b[3;3H");
    apc(&mut t, "a=p,i=1,p=2,C=1");
    apc(&mut t, "a=p,i=1,C=1");
    apc(&mut t, "a=p,i=1,C=1");
    assert_eq!(spots(&t), [(2, 2, 1, 2), (2, 2, 1, 0), (2, 2, 1, 0)]);
}

#[test]
fn resending_an_image_drops_its_placements() {
    let mut t = Terminal::new(5, 20);
    send_big(&mut t, "a=T,i=1,C=1");
    send_big(&mut t, "a=T,i=2,C=1");
    send_big(&mut t, "a=t,i=1");
    assert_eq!(spots(&t), [(0, 0, 2, 0)]);
    // 上限を超えて捨てた画像の配置も消える
    t.set_image_quota(2400);
    assert_eq!(t.placements().len(), 0);
}

#[test]
fn transmit_and_place_without_id_keeps_earlier_images() {
    let mut t = Terminal::new(10, 20);
    send_big(&mut t, "a=T,C=1");
    send_big(&mut t, "a=T,C=1");
    // i も I も無いので返事は無い
    assert_eq!(reply(&mut t), "");
    assert_eq!(t.images().count(), 2);
    assert_eq!(t.placements().len(), 2);
}

#[test]
fn transmit_and_place_with_only_number_keeps_earlier_images() {
    let mut t = Terminal::new(10, 20);
    send_big(&mut t, "a=T,I=5,C=1");
    let first = reply(&mut t);
    send_big(&mut t, "a=T,I=5,C=1");
    let second = reply(&mut t);
    assert_eq!(t.images().count(), 2);
    assert_eq!(t.placements().len(), 2);
    // 返事は自動の番号と I= を返す。2 枚目は 1 枚目と別の番号になる
    let assigned = |r: &str| -> u32 {
        let body = r.strip_prefix("\x1b_Gi=").unwrap();
        let (id, rest) = body.split_once(',').unwrap();
        assert_eq!(rest, "I=5;OK\x1b\\");
        id.parse().unwrap()
    };
    let (id1, id2) = (assigned(&first), assigned(&second));
    assert_ne!(id1, id2);
    // あとの a=p,I=5 は最後に送った 2 枚目の画像に当たる
    apc(&mut t, "a=p,I=5,C=1");
    assert_eq!(t.placements().len(), 3);
    assert!(t.placements().iter().any(|p| p.placement.image_id == id2));
    assert_eq!(
        t.placements()
            .iter()
            .filter(|p| p.placement.image_id == id1)
            .count(),
        1
    );
}
