//! 画像の配置（`a=p`・`a=T`）の検査。
//!
//! 配置のキーの解釈・セルの大きさからの寸法の計算・画面への登録・カーソルの移動がつながって、
//! [`Terminal::placements`] とカーソルの位置が期待どおりになるかを確かめる。
//!
//! 後半は Unicode placeholder（仮の配置 `U=1` と、画面に書いた placeholder の字）の検査。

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
fn one_of_c_and_r_keeps_the_aspect_ratio() {
    let mut t = Terminal::new(10, 40);
    t.set_cell_size(9, 16);
    let data = "A".repeat(90 * 30 * 4);
    apc(&mut t, &format!("a=t,f=24,s=90,v=30,i=1;{data}"));
    let dest = |t: &mut Terminal, keys: &str| {
        apc(t, "a=d");
        apc(t, &format!("a=p,i=1,C=1,{keys}"));
        t.placements()[0].placement.dest_size
    };
    // 10 列 = 90 画素。高さは 2 行（32 画素）いっぱいに伸ばさず、30 画素のまま。
    assert_eq!(dest(&mut t, "c=10"), Some((90, 30)));
    // 1 行 = 16 画素。幅は 48 画素。
    assert_eq!(dest(&mut t, "r=1"), Some((48, 16)));
    // ずらした分だけ、書いた側を縮める。
    assert_eq!(dest(&mut t, "c=10,X=6"), Some((84, 28)));
    // 元の画像の一部。
    assert_eq!(dest(&mut t, "c=2,w=30,h=30"), Some((18, 18)));
    // 両方か、どちらも無いときは、画素の大きさを決めない。
    assert_eq!(dest(&mut t, "c=10,r=4"), None);
    assert_eq!(dest(&mut t, "z=1"), None);
    // セルの大きさが変わったら、決め直す。
    dest(&mut t, "c=10");
    t.set_cell_size(18, 32);
    assert_eq!(t.placements()[0].placement.dest_size, Some((180, 60)));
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
fn a_placement_id_needs_an_image_id_or_number() {
    let mut t = Terminal::new(5, 20);
    send_big(&mut t, "a=T,p=7,C=1");
    assert_eq!(t.placements()[0].placement.placement_id, 0);
    send_big(&mut t, "a=T,i=1,p=7,C=1");
    assert!(t.placements().iter().any(|p| p.placement.placement_id == 7));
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

// ---- Unicode placeholder: 仕様の「Unicode placeholders」の例に沿う。セルの大きさは既定の 10 x 20 画素 ----

const P: char = '\u{10EEEE}';
// 仕様の例が使う結合文字: 0 は U+0305、1 は U+030D、2 は U+030E。
const D0: char = '\u{0305}';
const D1: char = '\u{030D}';
const D2: char = '\u{030E}';

/// 幅 `w`、高さ `h` 画素の RGB 画像（全部 0）を `id` で送る。
fn send(t: &mut Terminal, id: u32, w: usize, h: usize) {
    let data = "A".repeat(w * h * 4);
    apc(t, &format!("a=t,f=24,s={w},v={h},i={id},q=2;{data}"));
}

/// `(行, 列, src_x, src_y, src_w, src_h, offset_x, offset_y, 描く幅, 描く高さ)`
type Summary = (i64, usize, u32, u32, u32, u32, u32, u32, u32, u32);

fn summary(t: &Terminal) -> Vec<Summary> {
    t.placements()
        .iter()
        .map(|p| {
            let q = &p.placement;
            let (dw, dh) = q.dest_size.unwrap();
            (
                p.row, q.col, q.src_x, q.src_y, q.src_w, q.src_h, q.offset_x, q.offset_y, dw, dh,
            )
        })
        .collect()
}

#[test]
fn spec_example_2x2() {
    let mut t = Terminal::new(5, 20);
    // 2 列 x 2 行 = 20 x 40 画素。同じ縦横比の画像なら、枠いっぱいに伸ばす。
    send(&mut t, 42, 20, 40);
    apc(&mut t, "a=p,U=1,i=42,c=2,r=2,q=2");
    t.write(format!("\x1b[38;5;42m{P}{D0}{D0}{P}{D0}{D1}\r\n{P}{D1}{D0}{P}{D1}{D1}").as_bytes());
    assert_eq!(
        summary(&t),
        [
            (0, 0, 0, 0, 20, 20, 0, 0, 20, 20),
            (1, 0, 0, 20, 20, 20, 0, 0, 20, 20),
        ]
    );
    let first = &t.placements()[0].placement;
    assert_eq!((first.cols, first.rows, first.image_id), (2, 1, 42));
    // 画面には置かない仮の配置なので、カーソルは文字の分だけ動く（画像の大きさでは動かない）。
    assert_eq!(cursor(&t), (2, 1));
}

#[test]
fn virtual_placement_alone_draws_nothing_and_keeps_cursor() {
    let mut t = Terminal::new(5, 20);
    send(&mut t, 42, 20, 40);
    apc(&mut t, "a=p,U=1,i=42,c=2,r=2,q=2");
    assert!(t.placements().is_empty());
    assert_eq!(cursor(&t), (0, 0));
    // 仮の配置はあるが、placeholder の字が無ければ何も無い。
    t.write(b"hello");
    assert!(t.placements().is_empty());
}

#[test]
fn transmit_and_place_in_one_command() {
    let mut t = Terminal::new(5, 20);
    let data = "A".repeat(20 * 40 * 4);
    apc(
        &mut t,
        &format!("a=T,U=1,f=24,s=20,v=40,i=42,c=2,r=2,q=2;{data}"),
    );
    t.write(format!("\x1b[38;5;42m{P}{D0}{D0}{P}{D0}{D1}").as_bytes());
    assert_eq!(summary(&t), [(0, 0, 0, 0, 20, 20, 0, 0, 20, 20)]);
    assert_eq!(cursor(&t), (2, 0));
}

#[test]
fn omitted_diacritics_follow_the_left_cell() {
    let mut t = Terminal::new(5, 20);
    // 3 列 x 2 行 = 30 x 40 画素。
    send(&mut t, 42, 30, 40);
    apc(&mut t, "a=p,U=1,i=42,c=3,r=2,q=2");
    // 仕様の例: 1 行目は先頭だけ行と列、2 行目は先頭だけ行（列は 0）で、残りは省く。
    t.write(format!("\x1b[38;5;42m{P}{D0}{D0}{P}{P}\r\n{P}{D1}{P}{P}").as_bytes());
    assert_eq!(
        summary(&t),
        [
            (0, 0, 0, 0, 30, 20, 0, 0, 30, 20),
            (1, 0, 0, 20, 30, 20, 0, 0, 30, 20),
        ]
    );
}

#[test]
fn row_only_with_a_different_row_restarts_at_column_0() {
    let mut t = Terminal::new(5, 20);
    send(&mut t, 42, 30, 40);
    apc(&mut t, "a=p,U=1,i=42,c=3,r=2,q=2");
    // 左のセルと行が違う（行だけ）ときは、列は 0 から。
    t.write(format!("\x1b[38;5;42m{P}{D0}{D1}{P}{D1}").as_bytes());
    assert_eq!(
        summary(&t),
        [
            (0, 0, 10, 0, 10, 20, 0, 0, 10, 20),
            (0, 1, 0, 20, 10, 20, 0, 0, 10, 20),
        ]
    );
}

#[test]
fn first_cell_without_diacritics_is_row_0_column_0() {
    let mut t = Terminal::new(5, 20);
    send(&mut t, 42, 30, 40);
    apc(&mut t, "a=p,U=1,i=42,c=3,r=2,q=2");
    t.write(format!("\x1b[38;5;42m{P}{P}").as_bytes());
    assert_eq!(summary(&t), [(0, 0, 0, 0, 20, 20, 0, 0, 20, 20)]);
}

#[test]
fn colors_must_match_to_follow_the_left_cell() {
    let mut t = Terminal::new(5, 20);
    send(&mut t, 42, 30, 40);
    apc(&mut t, "a=p,U=1,i=42,c=3,r=2,q=2");
    // 2 つ目は前景色が違う: 左の続きではないので、色が表す画像（41）の行 0 列 0。画像が無いので何も描かない。
    t.write(format!("\x1b[38;5;42m{P}{D0}{D0}\x1b[38;5;41m{P}").as_bytes());
    assert_eq!(summary(&t), [(0, 0, 0, 0, 10, 20, 0, 0, 10, 20)]);
}

#[test]
fn image_id_high_byte_from_the_third_diacritic() {
    let mut t = Terminal::new(5, 20);
    let id = 42 + (2 << 24);
    send(&mut t, id, 20, 40);
    apc(&mut t, &format!("a=p,U=1,i={id},c=2,r=2,q=2"));
    // 24 ビット色の前景で下位 24 ビット、3 つ目の結合文字で上位 8 ビット（仕様の 33554474）。
    // 2 つ目のセルは省いた上位 8 ビットを左から引き継ぐ。
    t.write(format!("\x1b[38;2;0;0;42m{P}{D0}{D0}{D2}{P}{D0}{D1}").as_bytes());
    let got = t.placements();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].placement.image_id, id);
    assert_eq!(got[0].placement.cols, 2);
}

#[test]
fn underline_color_picks_the_placement() {
    let mut t = Terminal::new(5, 20);
    send(&mut t, 1, 20, 20);
    apc(&mut t, "a=p,U=1,i=1,p=7,c=1,r=1,q=2");
    apc(&mut t, "a=p,U=1,i=1,p=8,c=2,r=1,q=2");
    t.write(format!("\x1b[38;5;1m\x1b[58;5;8m{P}{D0}{D0}{P}{D0}{D1}").as_bytes());
    let got = t.placements();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].placement.placement_id, 8);
    assert_eq!(got[0].placement.cols, 2);
    // 番号が 0（下線の色が無い）なら、その画像のどの仮の配置でもよい（新しいもの）。
    let mut t = Terminal::new(5, 20);
    send(&mut t, 1, 20, 20);
    apc(&mut t, "a=p,U=1,i=1,p=7,c=1,r=1,q=2");
    t.write(format!("\x1b[38;5;1m{P}{D0}{D0}").as_bytes());
    assert_eq!(t.placements().len(), 1);
    // 番号が合わなければ描かない。
    let mut t = Terminal::new(5, 20);
    send(&mut t, 1, 20, 20);
    apc(&mut t, "a=p,U=1,i=1,p=7,c=1,r=1,q=2");
    t.write(format!("\x1b[38;5;1m\x1b[58;5;9m{P}{D0}{D0}").as_bytes());
    assert!(t.placements().is_empty());
}

#[test]
fn image_is_fitted_and_centered_in_the_grid() {
    let mut t = Terminal::new(5, 20);
    // 2 x 2 セル = 20 x 40 画素の枠に正方形の画像: 20 x 20 で、上下に 10 画素ずつの余白。
    send(&mut t, 1, 4, 4);
    apc(&mut t, "a=p,U=1,i=1,c=2,r=2,q=2");
    t.write(format!("\x1b[38;5;1m{P}{D0}{D0}{P}{D0}{D1}\r\n{P}{D1}{D0}{P}{D1}{D1}").as_bytes());
    // 1 行目は下の半分 10 画素（画像の上半分 = 2 画素ぶん）、2 行目は上から 10 画素の高さ。
    assert_eq!(
        summary(&t),
        [
            (0, 0, 0, 0, 4, 2, 0, 10, 20, 10),
            (1, 0, 0, 2, 4, 2, 0, 0, 20, 10),
        ]
    );
}

#[test]
fn rows_outside_the_grid_and_missing_images_are_dropped() {
    let mut t = Terminal::new(5, 20);
    send(&mut t, 1, 10, 20);
    apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
    // 行 1 と列 1 は枠の外。画像 2 は無い。
    t.write(format!("\x1b[38;5;1m{P}{D1}{D0}{P}{D0}{D1}\x1b[38;5;2m{P}{D0}{D0}").as_bytes());
    assert!(t.placements().is_empty());
}

#[test]
fn deleting_by_id_removes_the_virtual_placement_but_a_deletes_do_not() {
    let mut t = Terminal::new(5, 20);
    send(&mut t, 1, 10, 20);
    apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
    t.write(format!("\x1b[38;5;1m{P}{D0}{D0}").as_bytes());
    assert_eq!(t.placements().len(), 1);
    apc(&mut t, "a=d,d=a");
    apc(&mut t, "a=d,d=z");
    assert_eq!(t.placements().len(), 1);
    apc(&mut t, "a=d,d=i,i=1");
    assert!(t.placements().is_empty());
}

#[test]
fn replacing_the_image_drops_its_virtual_placements() {
    let mut t = Terminal::new(5, 20);
    send(&mut t, 1, 10, 20);
    apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
    t.write(format!("\x1b[38;5;1m{P}{D0}{D0}").as_bytes());
    send(&mut t, 1, 10, 20);
    assert!(t.placements().is_empty());
}

#[test]
fn placeholders_move_with_the_text() {
    let mut t = Terminal::new(3, 20);
    send(&mut t, 1, 10, 20);
    apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
    t.write(format!("\x1b[38;5;1m{P}{D0}{D0}").as_bytes());
    t.write(b"\x1b[0m\r\n\r\n\r\n\r\n");
    // 1 行ぶんスクロールバックに入る: 行は -2。
    assert_eq!(summary(&t)[0].0, -2);
}

/// 表示の範囲の配置は、全部の配置のうち、その範囲の行にかかるもの。
#[test]
fn visible_placements_are_the_ones_in_the_view() {
    let mut t = Terminal::new(3, 20);
    send(&mut t, 1, 10, 20);
    apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
    send(&mut t, 2, 10, 20);
    for i in 0..8 {
        t.write(format!("\x1b[38;5;1m{P}{D0}{D0}\x1b[m").as_bytes());
        if i % 3 == 0 {
            apc(&mut t, "a=p,i=2,c=1,r=2,C=1,q=2");
        }
        t.write(b"\r\n");
    }
    let sb = t.screen().scrollback_len();
    for offset in 0..=sb + 2 {
        let top = -(offset.min(sb) as i64);
        let want: Vec<_> = t
            .placements()
            .into_iter()
            .filter(|p| p.row < top + 3 && p.row + i64::from(p.placement.rows) > top)
            .collect();
        assert!(!want.is_empty());
        assert_eq!(t.visible_placements(offset), want, "offset {offset}");
    }
}

#[test]
fn unknown_combining_marks_are_ignored_and_the_cell_stays_text() {
    let mut t = Terminal::new(5, 20);
    send(&mut t, 1, 10, 20);
    apc(&mut t, "a=p,U=1,i=1,c=1,r=1,q=2");
    t.write(format!("\x1b[38;5;1m{P}\u{0301}{D0}{D0}").as_bytes());
    assert_eq!(summary(&t).len(), 1);
    // 字として持つ。
    assert!(t.screen().row(0).cells()[0].text().starts_with(P));
}

// ---- ほかの配置を基準に置く（`P=`・`Q=`） ----

/// 画面の配置の、行・列・画像の ID・配置の番号。
fn positions(t: &Terminal) -> Vec<(i64, i64, u32, u32)> {
    t.placements()
        .iter()
        .map(|p| (p.row, p.col, p.placement.image_id, p.placement.placement_id))
        .collect()
}

/// 画像 1 の配置 1 を 3 行目の 5 列目に置き、画像 2 を送っておく。
fn with_parent() -> Terminal {
    let mut t = Terminal::new(8, 20);
    send(&mut t, 1, 10, 20);
    send(&mut t, 2, 10, 20);
    t.write(b"\x1b[3;5H");
    apc(&mut t, "a=p,i=1,p=1,C=1,q=2");
    t
}

/// 親の左上のセルから `H` 列・`V` 行ずらした所に置く。負なら左と上で、画面の外にもなる。カーソルは動かない。
#[test]
fn relative_placement_is_offset_from_its_parent() {
    let mut t = with_parent();
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=1,H=3,V=2");
    assert_eq!(reply(&mut t), ok("i=2,p=1"));
    assert_eq!(cursor(&t), (4, 2));
    assert_eq!(positions(&t), [(2, 4, 1, 1), (4, 7, 2, 1)]);
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=1,H=-6,V=-1,q=2");
    assert_eq!(positions(&t), [(2, 4, 1, 1), (1, -2, 2, 1)]);
    // `a=T` でも同じ
    send_big(&mut t, "a=T,i=3,P=1,Q=1,H=1");
    assert_eq!(reply(&mut t), ok("i=3"));
    assert_eq!(cursor(&t), (4, 2));
    assert_eq!(positions(&t)[2], (2, 5, 3, 0));
}

/// 親が動けば、親の親からたどって、一緒に動く。
#[test]
fn relative_placements_follow_the_parent() {
    let mut t = with_parent();
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=1,H=1,q=2");
    apc(&mut t, "a=p,i=2,p=2,P=2,Q=1,V=1,q=2");
    t.write(b"\x1b[8;1H\n");
    assert_eq!(positions(&t), [(1, 4, 1, 1), (1, 5, 2, 1), (2, 5, 2, 2)]);
    t.write(b"\x1b[1;1H");
    apc(&mut t, "a=p,i=1,p=1,C=1,q=2");
    assert_eq!(positions(&t), [(0, 0, 1, 1), (0, 1, 2, 1), (1, 1, 2, 2)]);
}

/// 仮の配置が親なら、それを引く字のうち、いちばん左の列といちばん上の行が基準になる。
#[test]
fn relative_to_a_virtual_placement() {
    let mut t = Terminal::new(8, 20);
    send(&mut t, 1, 20, 40);
    send(&mut t, 2, 10, 20);
    apc(&mut t, "a=p,U=1,i=1,p=7,c=2,r=2,q=2");
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=7,H=1,V=1");
    assert_eq!(reply(&mut t), ok("i=2,p=1"));
    // 字が無い間は出ない
    assert_eq!(positions(&t), []);
    t.write(
        format!("\x1b[2;6H\x1b[38;5;1m\x1b[58;5;7m{P}{D0}{D1}\x1b[3;4H{P}{D1}{D0}\x1b[m")
            .as_bytes(),
    );
    assert!(positions(&t).contains(&(2, 4, 2, 1)));
    // 表示の範囲だけを読むときも、同じ位置になる
    assert_eq!(t.visible_placements(0), t.placements());
}

/// `Q` が無ければ、`P` の画像のいちばん古い配置を親にする。`Q` だけなら、ふつうの配置になる。
#[test]
fn parent_without_a_placement_number() {
    let mut t = with_parent();
    apc(&mut t, "a=p,i=2,p=1,P=1,H=2,V=1");
    assert_eq!(reply(&mut t), ok("i=2,p=1"));
    assert_eq!(positions(&t), [(2, 4, 1, 1), (3, 6, 2, 1)]);

    // いちばん古い配置を選ぶ。同じ番号で置き直しても、古さは変わらない
    t.write(b"\x1b[6;2H");
    apc(&mut t, "a=p,i=1,C=1,q=2");
    t.write(b"\x1b[3;5H");
    apc(&mut t, "a=p,i=1,p=1,C=1,q=2");
    apc(&mut t, "a=p,i=2,p=1,P=1,H=2,V=1,q=2");
    assert_eq!(positions(&t), [(2, 4, 1, 1), (5, 1, 1, 0), (3, 6, 2, 1)]);

    // 番号の無い配置がいくつかあるとき。親と一緒に消えた画像は、データも捨てるので送り直す
    apc(&mut t, "a=d,d=i,i=1,p=1");
    assert_eq!(positions(&t), [(5, 1, 1, 0)]);
    send(&mut t, 2, 10, 20);
    t.write(b"\x1b[2;1H");
    apc(&mut t, "a=p,i=1,C=1,q=2");
    apc(&mut t, "a=p,i=2,p=1,P=1,H=2,V=1,q=2");
    assert_eq!(positions(&t), [(1, 0, 1, 0), (5, 1, 1, 0), (6, 3, 2, 1)]);
    // 親と一緒に消える
    apc(&mut t, "a=d,d=q,x=2,y=6,z=0");
    assert_eq!(positions(&t), [(1, 0, 1, 0)]);

    // 番号の無い仮の配置
    send(&mut t, 2, 10, 20);
    apc(&mut t, "a=p,U=1,i=2,c=1,r=1,q=2");
    apc(&mut t, "a=p,i=1,p=3,P=2,H=1,q=2");
    t.write(format!("\x1b[1;1H\x1b[38;5;2m{P}{D0}{D0}\x1b[m").as_bytes());
    assert!(positions(&t).contains(&(0, 1, 1, 3)));

    // `P` が無い
    let mut t = with_parent();
    apc(&mut t, "a=p,i=2,p=1,Q=1,H=2,V=1");
    assert_eq!(reply(&mut t), ok("i=2,p=1"));
    assert_eq!(positions(&t), [(2, 4, 1, 1), (2, 4, 2, 1)]);
}

/// 置けない親には、仕様の誤りの符号を返す。
#[test]
fn relative_placement_errors() {
    let mut t = with_parent();
    let mut code = |keys: &str| {
        apc(&mut t, &format!("a=p,{keys}"));
        let r = reply(&mut t);
        r[r.find(';').expect("返事") + 1..r.find(':').expect("誤り")].to_string()
    };
    assert_eq!(code("i=2,P=9,Q=1"), "ENOPARENT");
    assert_eq!(code("i=2,P=1,Q=9"), "ENOPARENT");
    assert_eq!(code("i=2,P=9"), "ENOPARENT");
    // 自分のほかに配置が無い
    assert_eq!(code("i=1,p=1,P=1"), "ECYCLE");
    assert_eq!(code("i=2,U=1,P=1,Q=1"), "EINVAL");
    assert_eq!(code("i=2,P=1,Q=1,H=x"), "EINVAL");
    assert_eq!(code("i=1,p=1,P=1,Q=1"), "ECYCLE");
    assert_eq!(positions(&t), [(2, 4, 1, 1)]);
    // 子と孫を作り、いちばん上を孫の下に置こうとする
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=1,q=2");
    apc(&mut t, "a=p,i=2,p=2,P=2,Q=1,q=2");
    apc(&mut t, "a=p,i=1,p=1,P=2,Q=2");
    assert!(reply(&mut t).contains("ECYCLE:"));
    assert_eq!(positions(&t).len(), 3);
}

/// 相対の配置は 8 段まで連なる。すでに下に連なっているものも数える。
#[test]
fn relative_chain_has_a_maximum_depth() {
    let mut t = with_parent();
    apc(&mut t, "a=p,i=2,p=1,P=1,Q=1,q=2");
    for p in 2..=8 {
        apc(&mut t, &format!("a=p,i=2,p={p},P=2,Q={},H=1", p - 1));
        assert_eq!(reply(&mut t), ok(&format!("i=2,p={p}")));
    }
    assert_eq!(positions(&t)[8], (2, 11, 2, 8));
    apc(&mut t, "a=p,i=2,p=9,P=2,Q=8");
    assert!(reply(&mut t).contains("ETOODEEP:"));
    // 8 段の上に、もう 1 段はさむ
    apc(&mut t, "a=p,i=1,p=2,C=1,q=2");
    apc(&mut t, "a=p,i=1,p=1,P=1,Q=2");
    assert!(reply(&mut t).contains("ETOODEEP:"));
}
