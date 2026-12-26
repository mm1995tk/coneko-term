//! 配置と画像の削除（`a=d`）の検査。
//!
//! 削除の対象の指定（`d=` の各値）の解釈と、画面の配置・保持した画像の両方への適用がつながって、
//! 残る配置と画像が期待どおりになるかを確かめる。

use super::*;

/// 3 つの配置: 画像 1（z=0, 0 列目 1 行目）、画像 2（z=1, 5 列目 3 行目）、画像 3（z=1, 5 列目 6 行目）。
fn three(t: &mut Terminal) {
    for (id, pos, z) in [(1, "1;1", 0), (2, "3;6", 1), (3, "6;6", 1)] {
        send_big(t, &format!("a=t,i={id}"));
        t.write(format!("\x1b[{pos}H").as_bytes());
        apc(t, &format!("a=p,i={id},z={z},C=1"));
    }
    reply(t);
}

fn ids(t: &Terminal) -> Vec<u32> {
    t.placements()
        .iter()
        .map(|p| p.placement.image_id)
        .collect()
}

#[test]
fn delete_all_visible() {
    let mut t = Terminal::new(8, 20);
    three(&mut t);
    apc(&mut t, "a=d,d=a");
    assert!(t.placements().is_empty());
    assert_eq!(t.images().count(), 3);
    // d の既定は a
    three(&mut t);
    apc(&mut t, "a=d");
    assert!(t.placements().is_empty());
    // 大文字は画像のデータも捨てる
    three(&mut t);
    apc(&mut t, "a=d,d=A");
    assert_eq!(t.images().count(), 0);
}

#[test]
fn delete_by_id_and_number() {
    let mut t = Terminal::new(8, 20);
    three(&mut t);
    apc(&mut t, "a=d,d=i,i=2");
    assert_eq!(ids(&t), [1, 3]);
    assert!(t.image(2).is_some());
    apc(&mut t, "a=d,d=I,i=3");
    assert_eq!(ids(&t), [1]);
    assert!(t.image(3).is_none());
    // p を指定すると、その配置だけ
    t.write(b"\x1b[1;1H");
    apc(&mut t, "a=p,i=1,p=4,C=1");
    apc(&mut t, "a=d,d=i,i=1,p=4");
    assert_eq!(spots(&t), [(0, 0, 1, 0)]);
    // 配置の残る画像は、大文字でもデータを捨てない
    apc(&mut t, "a=p,i=1,p=5,C=1");
    apc(&mut t, "a=d,d=I,i=1,p=5");
    assert!(t.image(1).is_some());
    // 番号
    send_big(&mut t, "a=t,I=8,i=0");
    reply(&mut t);
    apc(&mut t, "a=p,I=8,C=1");
    reply(&mut t);
    assert_eq!(t.placements().len(), 2);
    apc(&mut t, "a=d,d=n,I=8");
    assert_eq!(t.placements().len(), 1);
    assert_eq!(t.images().count(), 3);
    apc(&mut t, "a=d,d=N,I=8");
    assert_eq!(t.images().count(), 2);
}

#[test]
fn delete_at_cursor_and_cell() {
    let mut t = Terminal::new(8, 20);
    three(&mut t);
    // 画像 1 は 0..2 列 × 0..2 行。カーソルをその中へ
    t.write(b"\x1b[2;2H");
    apc(&mut t, "a=d,d=c");
    assert_eq!(ids(&t), [2, 3]);
    // 画像 2 は 5..7 列 × 2..4 行。x・y は 1 始まり
    apc(&mut t, "a=d,d=p,x=6,y=3");
    assert_eq!(ids(&t), [3]);
    // 外れたセルでは消えない
    apc(&mut t, "a=d,d=p,x=8,y=6");
    apc(&mut t, "a=d,d=p,x=6,y=8");
    assert_eq!(ids(&t), [3]);
    apc(&mut t, "a=d,d=P,x=7,y=7");
    assert!(t.placements().is_empty());
    assert_eq!(t.images().count(), 2);
}

#[test]
fn delete_by_cell_and_z() {
    let mut t = Terminal::new(8, 20);
    three(&mut t);
    apc(&mut t, "a=d,d=q,x=6,y=3,z=0");
    assert_eq!(ids(&t), [1, 2, 3]);
    apc(&mut t, "a=d,d=q,x=6,y=3,z=1");
    assert_eq!(ids(&t), [1, 3]);
    apc(&mut t, "a=d,d=z,z=1");
    assert_eq!(ids(&t), [1]);
    apc(&mut t, "a=d,d=Z,z=0");
    assert!(t.placements().is_empty());
    assert!(t.image(1).is_none());
    assert!(t.image(2).is_some());
}

#[test]
fn delete_by_column_and_row() {
    let mut t = Terminal::new(8, 20);
    three(&mut t);
    apc(&mut t, "a=d,d=x,x=7");
    assert_eq!(ids(&t), [1]);
    three(&mut t);
    apc(&mut t, "a=d,d=y,y=4");
    assert_eq!(ids(&t), [1, 3]);
    apc(&mut t, "a=d,d=Y,y=1");
    assert_eq!(ids(&t), [3]);
}

#[test]
fn delete_only_touches_visible_placements() {
    let mut t = Terminal::new(3, 20);
    send_big(&mut t, "a=T,i=1,C=1");
    t.write(b"\x1b[3;1H\n\n\n");
    assert_eq!(spots(&t), [(-3, 0, 1, 0)]);
    apc(&mut t, "a=d,d=a");
    assert_eq!(t.placements().len(), 1);
    // 画像の ID で消すときは、スクロールバックの中のものも消える
    apc(&mut t, "a=d,d=i,i=1");
    assert!(t.placements().is_empty());
}

#[test]
fn unknown_deletes_and_frame_deletes_without_an_image_do_nothing() {
    let mut t = Terminal::new(8, 20);
    three(&mut t);
    apc(&mut t, "a=d,d=f");
    apc(&mut t, "a=d,d=F");
    apc(&mut t, "a=d,d=!");
    apc(&mut t, "a=d,d=ab");
    apc(&mut t, "a=d,d=n,I=99");
    assert_eq!(t.placements().len(), 3);
    assert_eq!(reply(&mut t), "");
}

/// 指すものが読めない削除は、何も消さずに断る。
#[test]
fn deletes_with_unreadable_keys_are_refused() {
    let mut t = Terminal::new(8, 20);
    three(&mut t);
    let invalid = "\x1b_Gi=1;EINVAL:invalid delete key\x1b\\";
    for (keys, expected) in [
        ("d=i,i=1,p=abc", invalid),
        ("d=x,i=1,x=abc", invalid),
        ("d=y,i=1,y=-1", invalid),
        ("d=z,i=1,z=abc", invalid),
        // 返事の宛先が無い
        ("d=z,z=abc", ""),
        (
            "d=i,i=1,I=2",
            "\x1b_Gi=1,I=2;EINVAL:cannot specify both i and I\x1b\\",
        ),
        (
            "d=a,i=abc,I=2",
            "\x1b_GI=2;EINVAL:invalid image id or number\x1b\\",
        ),
    ] {
        apc(&mut t, &format!("a=d,{keys}"));
        assert_eq!(reply(&mut t), expected, "{keys}");
        assert_eq!(t.placements().len(), 3, "{keys}");
    }
}

#[test]
fn a_delete_drops_a_chunked_transmission_and_still_deletes() {
    let mut t = Terminal::new(8, 20);
    three(&mut t);
    apc(&mut t, "a=t,f=24,s=1,v=2,i=9,m=1;AAAA");
    apc(&mut t, "a=d,d=I,i=1");
    assert_eq!(ids(&t), [2, 3]);
    assert!(t.image(1).is_none());
    // 途中だった画像は残らず、次の画像は新しい送信として読む。
    apc(&mut t, "a=t,f=24,s=1,v=2,i=10;AAAAAAAA");
    assert_eq!(reply(&mut t), ok("i=10"));
    assert!(t.image(9).is_none());
}

#[test]
fn an_image_with_a_virtual_placement_is_kept() {
    let mut t = Terminal::new(8, 20);
    send_big(&mut t, "a=t,i=1");
    apc(&mut t, "a=p,U=1,i=1,p=7,c=1,r=1");
    apc(&mut t, "a=p,i=1,p=8,C=1");
    // 見えている配置だけが消え、仮の配置が使う画像は残る。
    apc(&mut t, "a=d,d=A");
    assert!(t.placements().is_empty());
    assert!(t.image(1).is_some());
    // 仮の配置が残っている間は、別の配置を ID で消しても残る。
    apc(&mut t, "a=p,i=1,p=8,C=1");
    apc(&mut t, "a=d,d=I,i=1,p=8");
    assert!(t.image(1).is_some());
    // 仮の配置を消せば、画像も捨てる。
    apc(&mut t, "a=d,d=I,i=1,p=7");
    assert!(t.image(1).is_none());
}

#[test]
fn a_delete_of_a_placement_that_does_not_exist_keeps_the_image() {
    let mut t = Terminal::new(8, 20);
    send_big(&mut t, "a=t,i=1");
    apc(&mut t, "a=d,d=I,i=1,p=5");
    assert!(t.image(1).is_some());
    // 配置の番号が無ければ、配置の無い画像も捨てる。
    apc(&mut t, "a=d,d=I,i=1");
    assert!(t.image(1).is_none());
}

/// 親が消えれば、その下に連なる配置も消え、配置の無くなった画像も捨てる。
#[test]
fn relative_placements_are_deleted_with_their_parent() {
    let mut t = Terminal::new(8, 20);
    for id in 1..=3 {
        send_big(&mut t, &format!("a=t,i={id},q=2"));
    }
    apc(&mut t, "a=p,i=1,p=1,C=1,q=2");
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=1,q=2");
    apc(&mut t, "a=p,i=3,p=1,P=2,Q=1,q=2");
    apc(&mut t, "a=p,i=3,p=2,C=1,q=2");
    apc(&mut t, "a=d,d=i,i=1");
    assert_eq!(spots(&t), [(0, 0, 3, 2)]);
    assert!(t.image(1).is_some());
    assert!(t.image(2).is_none());
    assert!(t.image(3).is_some());
}

/// 位置で選ぶ削除は、親から決めた位置で当てる。親は残る。
#[test]
fn relative_placements_are_deleted_by_their_own_position() {
    let mut t = Terminal::new(8, 20);
    send_big(&mut t, "a=t,i=1,q=2");
    apc(&mut t, "a=p,i=1,p=1,C=1,q=2");
    apc(&mut t, "a=p,i=1,p=2,P=1,Q=1,H=5,V=3,q=2");
    apc(&mut t, "a=d,d=p,x=1,y=4");
    assert_eq!(t.placements().len(), 2);
    apc(&mut t, "a=d,d=p,x=6,y=4");
    assert_eq!(spots(&t), [(0, 0, 1, 1)]);
}

/// 親がスクロールバックの上限を超えて捨てられたら、同じ名前の配置を作り直しても、前の子は戻らない。
#[test]
fn a_new_parent_does_not_revive_old_children() {
    let mut t = Terminal::with_screen(coneko_term::screen::Screen::with_scrollback(3, 20, 0));
    send_big(&mut t, "a=t,i=1,q=2");
    send_big(&mut t, "a=t,i=2,q=2");
    apc(&mut t, "a=p,i=1,p=1,C=1,q=2");
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=1,V=1,q=2");
    t.write(b"\x1b[3;1H\n\n\n\n");
    assert!(t.placements().is_empty());
    apc(&mut t, "a=p,i=1,p=1,C=1,q=2");
    assert_eq!(t.placements().len(), 1);
    assert!(t.image(2).is_none());
}

/// 画面の配置が上限を超えて古いものから捨てられたら、捨てられた親の下の配置も消える。
#[test]
fn relative_placements_are_deleted_when_the_parent_is_pushed_out_by_the_limit() {
    let mut t = Terminal::new(8, 20);
    send_big(&mut t, "a=t,i=1,q=2");
    send_big(&mut t, "a=t,i=2,q=2");
    apc(&mut t, "a=p,i=1,p=1,C=1,q=2");
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=1,q=2");
    // 画面の配置の上限（4096）を超えるまで、画像 1 の配置を足す
    for p in 2..=4200 {
        apc(&mut t, &format!("a=p,i=1,p={p},C=1,q=2"));
    }
    let placements = t.placements();
    assert!(placements.iter().all(|p| p.placement.image_id == 1));
    assert!(t.image(2).is_none());
}

/// 仮の配置が上限を超えて古いものから捨てられ、数が変わらなくても、捨てられた親の下の配置は消える。
#[test]
fn relative_placements_are_deleted_when_the_virtual_parent_is_pushed_out_by_the_limit() {
    let mut t = Terminal::new(8, 20);
    send_big(&mut t, "a=t,i=1,q=2");
    send_big(&mut t, "a=t,i=2,q=2");
    apc(&mut t, "a=p,U=1,i=1,p=1,c=1,r=1,q=2");
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=1,q=2");
    // 仮の配置の上限（4096）まで足して、親を押し出す
    for p in 2..=4096 {
        apc(&mut t, &format!("a=p,U=1,i=1,p={p},c=1,r=1,q=2"));
    }
    assert!(t.image(2).is_some());
    apc(&mut t, "a=p,U=1,i=1,p=4097,c=1,r=1,q=2");
    assert!(t.image(2).is_none());
}

/// 画面の消去は、親がスクロールバックにあっても、見えている相対の配置を消す。
#[test]
fn erasing_the_screen_deletes_visible_relative_placements() {
    let mut t = Terminal::new(3, 20);
    send_big(&mut t, "a=t,i=1,q=2");
    apc(&mut t, "a=p,i=1,p=1,C=1,q=2");
    apc(&mut t, "a=p,i=1,p=2,P=1,Q=1,V=4,q=2");
    t.write(b"\x1b[3;1H\n\n\n");
    assert_eq!(t.placements().len(), 2);
    t.write(b"\x1b[2J");
    assert_eq!(spots(&t), [(-3, 0, 1, 1)]);
}

/// `d=r` は、ID が `x` 以上 `y` 以下の画像の配置（仮の配置も）を消す。大文字なら、配置の無い画像も捨てる。
#[test]
fn delete_by_id_range() {
    let sent = || {
        let mut t = Terminal::new(8, 20);
        for id in 1..=5 {
            send_big(&mut t, &format!("a=t,i={id},q=2"));
        }
        for id in [1, 2, 4, 5] {
            apc(&mut t, &format!("a=p,i={id},C=1,q=2"));
        }
        apc(&mut t, "a=p,U=1,i=3,c=1,r=1,q=2");
        t
    };
    let images = |t: &Terminal| t.images().map(|i| i.id).collect::<Vec<_>>();

    let mut t = sent();
    apc(&mut t, "a=d,d=r,x=2,y=4");
    assert_eq!(ids(&t), [1, 5]);
    assert_eq!(images(&t), [1, 2, 3, 4, 5]);
    // 仮の配置も消えているので、それを引く字があっても出ない
    t.write("\x1b[38;5;3m\u{10EEEE}".as_bytes());
    assert_eq!(ids(&t), [1, 5]);

    let mut t = sent();
    apc(&mut t, "a=d,d=R,x=2,y=4");
    assert_eq!(ids(&t), [1, 5]);
    assert_eq!(images(&t), [1, 5]);

    // 逆さの範囲と、書いていない範囲には、画像が無い
    let mut t = sent();
    apc(&mut t, "a=d,d=R,x=4,y=2");
    apc(&mut t, "a=d,d=R");
    assert_eq!(images(&t), [1, 2, 3, 4, 5]);
    assert_eq!(ids(&t), [1, 2, 4, 5]);
}
