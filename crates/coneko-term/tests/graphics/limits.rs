//! 容量と数の上限の検査。
//!
//! 画像・コマ・合成のデータが容量の上限（[`Terminal::set_image_quota`]）に数えられ、超えたときに
//! 古いものから捨てるか `EFBIG`・`ENOSPC` を返すか、画像と配置の数の上限で古いものから捨てるかを確かめる。
//!
//! 仮の配置（`U=1`）の数の上限は、公開していない `Graphics` を直接使うため
//! `src/protocols/display/graphics.rs` の中のテストで検査する。

use super::*;
use coneko_term::graphics::{MAX_FRAMES, MAX_IMAGES};
use coneko_term::screen::MAX_PLACEMENTS;

#[test]
fn quota_evicts_oldest() {
    let mut t = Terminal::new(5, 20);
    t.set_image_quota(7); // 3 バイトの画像が 2 つ入る。
    for id in 1..=3 {
        apc(&mut t, &format!("f=24,s=1,v=1,i={id};AAAA"));
    }
    t.take_output();
    assert!(t.image(1).is_none());
    assert!(t.image(2).is_some());
    assert!(t.image(3).is_some());
    assert_eq!(t.image_bytes(), 6);
    // 上限を下げると古いものから捨てる。
    t.set_image_quota(3);
    assert!(t.image(2).is_none());
    assert!(t.image(3).is_some());
}

#[test]
fn image_larger_than_quota_is_efbig() {
    let mut t = Terminal::new(5, 20);
    t.set_image_quota(2);
    apc(&mut t, "f=24,s=1,v=1,i=1;AAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=1;EFBIG:"));
    assert_eq!(t.images().count(), 0);
    // 分割送信で上限を超えたら、続きは読み捨てる。
    apc(&mut t, "f=24,s=1,v=1,i=2,m=1;AAAAAAAA");
    assert!(reply(&mut t).starts_with("\x1b_Gi=2;EFBIG:"));
    apc(&mut t, "m=0;AAAA");
    assert_eq!(reply(&mut t), "");
}

#[test]
fn frame_data_counts_toward_the_quota() {
    let mut t = Terminal::new(5, 20);
    anim_root(&mut t, 1);
    let root = t.image_bytes();
    assert_eq!(root, 16);
    frame(&mut t, "i=1", [0; 4]);
    assert!(t.image_bytes() > root + 4);
    assert_eq!(t.image_bytes(), t.image(1).unwrap().stored_bytes());
    // 画像を捨てればコマのぶんも戻る。
    apc(&mut t, "a=d,d=I,i=1");
    assert_eq!(t.image_bytes(), 0);

    // 古い画像から捨てて、コマの場所を作る。
    t.set_image_quota(200);
    anim_root(&mut t, 2);
    anim_root(&mut t, 3);
    for _ in 0..2 {
        assert_eq!(frame(&mut t, "i=3", [0; 4]), ok("i=3"));
    }
    assert!(t.image_bytes() <= 200);
    // 自分以外が全部捨てられても入らなければ、EFBIG。
    t.set_image_quota(160);
    assert!(frame(&mut t, "i=3", [0; 4]).contains("EFBIG"));
    assert!(t.image(3).is_some());
}

#[test]
fn compose_counts_toward_the_quota() {
    let mut t = Terminal::new(5, 20);
    three_frames(&mut t);
    let before = t.image_bytes();
    apc(&mut t, "a=c,i=1,r=2,c=3,w=1,h=1");
    reply(&mut t);
    assert!(t.image_bytes() > before);
    assert_eq!(t.image_bytes(), t.image(1).unwrap().stored_bytes());
}

#[test]
fn frames_are_limited() {
    let mut t = Terminal::new(5, 20);
    anim_root(&mut t, 1);
    for _ in 1..MAX_FRAMES {
        assert_eq!(frame(&mut t, "i=1", [0; 4]), ok("i=1"));
    }
    assert!(frame(&mut t, "i=1", [0; 4]).contains("ENOSPC"));
    assert_eq!(t.image(1).unwrap().animation.frame_count(), MAX_FRAMES);
}

#[test]
fn the_number_of_images_is_limited_and_the_oldest_go_first() {
    let mut t = Terminal::new(5, 20);
    let n = MAX_IMAGES as u32 + 10;
    for id in 1..=n {
        apc(&mut t, &format!("a=t,f=24,s=1,v=2,i={id},q=2;{RGB_1X2}"));
    }
    assert_eq!(t.images().count(), MAX_IMAGES);
    assert!(t.image(1).is_none());
    assert!(t.image(10).is_none());
    assert!(t.image(11).is_some());
    assert!(t.image(n).is_some());
    // 古い順のまま
    let ids: Vec<u32> = t.images().map(|i| i.id).take(2).collect();
    assert_eq!(ids, vec![11, 12]);
}

#[test]
fn the_number_of_placements_is_limited_and_the_oldest_go_first() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, &format!("a=t,f=24,s=1,v=2,i=1,q=2;{RGB_1X2}"));
    for p in 1..=MAX_PLACEMENTS as u32 + 1 {
        apc(&mut t, &format!("a=p,i=1,p={p},C=1,q=2"));
    }
    let placed = t.placements();
    // 上限を超えたので、上限の 3/4 まで古いものから捨てた
    assert_eq!(placed.len(), MAX_PLACEMENTS * 3 / 4);
    let last = MAX_PLACEMENTS as u32 + 1;
    assert!(placed.iter().any(|p| p.placement.placement_id == last));
    assert!(!placed.iter().any(|p| p.placement.placement_id == 1));
    // 足し続けても上限を超えない
    for p in 0..MAX_PLACEMENTS as u32 {
        apc(&mut t, &format!("a=p,i=1,C=1,q=2,p={}", last + 1 + p));
    }
    assert!(t.placements().len() <= MAX_PLACEMENTS);
}

#[test]
fn the_placement_just_added_is_kept_when_placements_are_dropped() {
    let mut t = Terminal::new(5, 20);
    apc(&mut t, &format!("a=t,f=24,s=1,v=2,i=1,q=2;{RGB_1X2}"));
    // 下の行に上限まで置いてから、上の行に 1 つ置く
    t.write(b"\x1b[5;1H");
    for p in 1..=MAX_PLACEMENTS as u32 {
        apc(&mut t, &format!("a=p,i=1,p={p},C=1,q=2"));
    }
    t.write(b"\x1b[H");
    let last = MAX_PLACEMENTS as u32 + 1;
    apc(&mut t, &format!("a=p,i=1,p={last},C=1,q=2"));
    let placed = t.placements();
    assert!(placed.len() <= MAX_PLACEMENTS);
    assert!(placed.iter().any(|p| p.placement.placement_id == last));
}
