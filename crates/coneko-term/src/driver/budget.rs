//! 予算つきの書き込み（[`Terminal::write_budgeted`]）の検査。テストのときだけ使う。
//!
//! 前半は、検査と子の道具が使う、全機能にまたがる入力（[`Case`]）。仕事の重さが入力の長さに比例しない
//! 入力を、種類ごとに集めてある。
//!
//! 後半は検査。確かめることは 3 つ。
//!
//! - 1 回の書き込みの仕事量が「予算 + 1 歩の最大」を超えない。「1 歩の最大」は、入力の種類ごとの値を
//!   使う（全部の種類でいちばん大きい値を使うと、字を書く歩みが大きすぎても見逃す）。
//! - 数え役に頼らない確かめ: 字をたくさん書く入力を書き切るまでの呼び出しの回数が、書くセルの数から
//!   決まる下限より多い。
//! - どう区切っても、[`Terminal::write`] で 1 回で書いたのと同じ結果になる。
//!
//! 子（ふだんは動かない）: 同じ入力を使う、変更の前後の比較（`before_after`）と、重さの計測（`bench`）。
//! 仕事量の数え方と計器は [`crate::support::work`] にある。

mod before_after;
mod bench;

use crate::driver::{Event, Terminal, MAX_REPLY_BUDGET, REPLY_BUDGET_PER_BYTE};
use crate::semantics::display::graphics::{MAX_IMAGES, MAX_VIRTUALS};
use crate::semantics::external::dnd::{DndEvent, DndLocation};
use crate::support::base64;
use crate::support::blocks::BLOCK;
use crate::terminal::screen::{Screen, MAX_EXTRA_CURSORS, MAX_PLACEMENTS, MAX_RELATIVES};
use crate::vt::parser::MAX_PARAMS;

/// 画面の大きさと、スクロールバックの行数。
#[derive(Clone, Copy, Debug)]
struct Dims {
    rows: usize,
    cols: usize,
    scrollback: usize,
}

impl Dims {
    fn terminal(self) -> Terminal {
        Terminal::with_screen(Screen::with_scrollback(
            self.rows,
            self.cols,
            self.scrollback,
        ))
    }
}

/// 入力 1 つ。`setup` を先に（`write` で）書いてから、`unit` を `count` 回並べたものを測る。
/// テストは、速く終わるように `unit` を少ない回数だけ並べる。
struct Case {
    name: &'static str,
    setup: Vec<u8>,
    unit: Vec<u8>,
    count: usize,
}

impl Case {
    /// `unit` を、多くても `max` 回並べた入力。
    fn input(&self, max: usize) -> Vec<u8> {
        self.unit.repeat(self.count.min(max))
    }
}

/// `unit` を、合わせて `total` バイトほどになる回数だけ並べる入力。
fn case(name: &'static str, setup: &[u8], unit: &[u8], total: usize) -> Case {
    Case {
        name,
        setup: setup.to_vec(),
        unit: unit.to_vec(),
        count: (total / unit.len()).max(1),
    }
}

fn repeat(unit: &[u8], total: usize) -> Vec<u8> {
    let n = (total / unit.len()).max(1);
    unit.repeat(n)
}

/// ふつうの出力（英数字の行）。`total` バイトほど。
fn plain_text(total: usize) -> Vec<u8> {
    repeat(
        b"The quick brown fox jumps over the lazy dog 0123456789 abcdefghijklmnopqrstuvwxyz\r\n",
        total,
    )
}

/// 色の付いた出力。
fn colored_text(total: usize) -> Vec<u8> {
    repeat(
        b"\x1b[1;32mok\x1b[0m \x1b[38;5;208mwarning\x1b[0m: something happened here\r\n",
        total,
    )
}

/// 画面とスクロールバックを字で埋める。
fn fill_scrollback(d: Dims) -> Vec<u8> {
    let mut line = vec![b'x'; d.cols.saturating_sub(1).max(1)];
    line.extend_from_slice(b"\r\n");
    line.repeat(d.rows + d.scrollback + 1)
}

/// 画面を、大きさを変えた字（OSC 66 の `s=2`）で埋める。
fn fill_sized(d: Dims) -> Vec<u8> {
    let mut out = Vec::new();
    for _ in 0..d.rows / 2 {
        out.extend_from_slice(b"\x1b]66;s=2;");
        out.extend(std::iter::repeat_n(b'a', (d.cols / 2).min(4096)));
        out.extend_from_slice(b"\x1b\\\r\n\n");
    }
    out
}

/// 1x1 の RGBA の画像を ID `id` で送る。
fn image(id: u32) -> Vec<u8> {
    format!("\x1b_Ga=t,f=32,s=1,v=1,i={id},q=2;AAAAAA==\x1b\\").into_bytes()
}

/// 画像を `n` 個と、仮の配置を `n` 個。
fn many_images(n: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for id in 1..=n {
        out.extend(image(id));
        out.extend(format!("\x1b_Ga=p,U=1,i={id},c=1,r=1,q=2\x1b\\").into_bytes());
    }
    out
}

/// 画像 1・2・3 と、画像 1 の配置 1（カーソルを動かさない）。その配置を親にする相対の配置を `relatives` 個と、
/// 画像 2 の仮の配置を `virtuals` 個。
fn relatives_and_virtuals(relatives: u32, virtuals: u32) -> Vec<u8> {
    let mut out: Vec<u8> = (1..=3).flat_map(image).collect();
    out.extend_from_slice(b"\x1b_Ga=p,i=1,p=1,C=1,q=2\x1b\\");
    for p in 1..=virtuals {
        out.extend(format!("\x1b_Ga=p,i=2,p={p},U=1,c=1,r=1,q=2\x1b\\").into_bytes());
    }
    for p in 2..relatives + 2 {
        out.extend(format!("\x1b_Ga=p,i=1,p={p},P=1,Q=1,q=2\x1b\\").into_bytes());
    }
    out
}

/// 配置を 1 つ置いて消す。消すたびに、親の無くなった相対の配置を探す。
const PLACE_AND_DELETE: &[u8] = b"\x1b_Ga=p,i=3,p=1,C=1,q=2\x1b\\\x1b_Ga=d,d=i,i=3\x1b\\";

/// OSC 66 の字（`meta` はメタデータ、`n` は字の数）。
fn osc66(meta: &str, n: usize) -> Vec<u8> {
    let mut out = format!("\x1b]66;{meta};").into_bytes();
    out.extend(std::iter::repeat_n(b'a', n));
    out.extend_from_slice(b"\x1b\\");
    out
}

/// 字を書く歩み（残りを書く歩みを含む）と改行だけでできた入力。1 歩の重さが、画面の行数と桁数で
/// 決まる（スクロールバックの行数や、溜めた文字列の長さに比例しない）。
fn text_cases(d: Dims) -> Vec<Case> {
    vec![
        case("plain text", b"", &plain_text(1), 64 << 10),
        case("colored text", b"", &colored_text(1), 64 << 10),
        case("line feeds", b"", b"\n", 64 << 10),
        case("rep", b"a", b"\x1b[65535b", 512),
        case("rep, insert mode", b"\x1b[4ha", b"\x1b[65535b", 64),
        case("rep, wide", "あ".as_bytes(), b"\x1b[65535b", 256),
        case("osc 66 scaled", b"", &osc66("s=7", 4096), 16 << 10),
        case("osc 66 scaled, small", b"", &osc66("s=2", 4096), 16 << 10),
        case("osc 66 plain", b"", &osc66("", 4096), 16 << 10),
        case(
            "osc 66 plain, insert mode",
            b"\x1b[4h",
            &osc66("", 4096),
            16 << 10,
        ),
        case(
            "line feeds over scaled text",
            &fill_sized(d),
            b"\n",
            4 << 10,
        ),
        case("text, insert mode", b"\x1b[4h", b"abcdefgh\r", 16 << 10),
        case(
            "image placement that scrolls",
            &image(1),
            b"\x1b_Ga=p,i=1,c=1,r=10000,q=2\x1b\\",
            1 << 10,
        ),
    ]
}

/// 画面の全体やスクロールバックに触るシーケンスの並び。1 歩の重さが、画面のセルの数と
/// スクロールバックの行数で決まる（捨てるスクロールバックは、画面のセルの数ほどずつ片付ける）。
fn screen_cases(d: Dims) -> Vec<Case> {
    let full = fill_scrollback(d);
    let then = |tail: &[u8]| {
        let mut unit = full.clone();
        unit.extend_from_slice(tail);
        unit
    };
    let reset_after_text = then(b"\x1bc");
    let clear_after_text = then(b"\x1b[3J");
    // 行を送る画像の配置で、スクロールバックに空の行の並びを作ってから消す
    let clear_after_blank_lines = {
        let mut unit = image(1);
        unit.extend_from_slice(&full);
        unit.extend_from_slice(b"\x1b_Ga=p,i=1,c=1,r=10000,q=2\x1b\\\x1b[3J");
        unit
    };
    vec![
        case("erase display", &full, b"\x1b[2J", 4 << 10),
        case("erase below", &full, b"\x1b[H\x1b[J", 4 << 10),
        case("erase to scrollback", &full, b"x\x1b[22J", 4 << 10),
        case("clear scrollback", &full, b"\x1b[3J", 1),
        case("insert lines", &full, b"\x1b[H\x1b[999L", 4 << 10),
        case("delete lines", &full, b"\x1b[H\x1b[999M", 4 << 10),
        case("scroll up", &full, b"\x1b[999S", 4 << 10),
        case("scroll down", &full, b"\x1b[999T", 4 << 10),
        case("unscroll", &full, b"\x1b[999+T", 4 << 10),
        case("reverse index", &full, b"\x1b[H\x1bM", 4 << 10),
        case("screen alignment", &full, b"\x1b#8", 4 << 10),
        case(
            "alternate screen",
            &full,
            b"\x1b[?1049h\x1b[?1049l",
            4 << 10,
        ),
        case("reset", &full, b"\x1bc", 1 << 10),
        case("reset after text", b"", &reset_after_text, 3 * reset_after_text.len()),
        case("clear after text", b"", &clear_after_text, 3 * clear_after_text.len()),
        case(
            "clear after blank lines",
            b"",
            &clear_after_blank_lines,
            3 * clear_after_blank_lines.len(),
        ),
        case("insert cells", &full, b"\x1b[H\x1b[250@", 4 << 10),
        case("delete cells", &full, b"\x1b[H\x1b[250P", 4 << 10),
        case("erase cells", &full, b"\x1b[H\x1b[999X", 4 << 10),
        case("scroll left", &full, b"\x1b[999 @", 4 << 10),
        case("scroll right", &full, b"\x1b[ A", 4 << 10),
        case("insert columns", &full, b"\x1b[H\x1b[250'}", 4 << 10),
        case("delete columns", &fill_sized(d), b"\x1b[H\x1b['~", 4 << 10),
        case(
            "erase between protected characters",
            &b"\x1b[1\"qx\x1b[\"qx".repeat(d.rows * d.cols / 2),
            b"\x1b[?2J",
            4 << 10,
        ),
        case("soft reset", &full, b"\x1b[!p", 4 << 10),
        case("tabs without stops", b"\x1b[3g", b"\r\t", 4 << 10),
        case("tabs forward", b"", b"\r\x1b[999I", 4 << 10),
        case("tabs backward", b"", b"\x1b[999G\x1b[999Z", 4 << 10),
        case(
            "cursor moves",
            b"",
            b"\x1b[A\x1b[3B\x1b[0C\x1b[2D\x1b[E\x1b[F\x1b[5G\x1b[3d\x1b[2;7H\x1b[f\x1b[2e\x1b[3a\x1b[4`\x1b[I\x1b[Z\x1b[2:5A\x1b[1;2C\x1b[?5A\x08\t\r",
            4 << 10,
        ),
        case(
            "attributes in a rectangle",
            &full,
            b"\x1b[;;;;1;3;4;5;7;9;31;42;1;3;4;5;7;9;31;42;1;3;4;5;7;9;31;42$r",
            4 << 10,
        ),
        case(
            "reverse attributes in a rectangle",
            &full,
            b"\x1b[2*x\x1b[;;;;1;3;4;5;7$t",
            4 << 10,
        ),
    ]
}

/// 状態の一覧（追加のカーソル・画像・仮の配置・配置）をなめるシーケンスの並び。1 歩の重さが、
/// 一覧の上限（と画面の大きさ）で決まる。
fn list_cases() -> Vec<Case> {
    let images = many_images(4096);
    let placed = {
        let mut v = many_images(64);
        for i in 0..4096u32 {
            v.extend(format!("\x1b_Ga=p,i={},c=1,r=1,C=1,q=2\x1b\\", i % 64 + 1).into_bytes());
        }
        v
    };
    let new_ids: Vec<u8> = (5000..5256).flat_map(image).collect();
    let relatives = relatives_and_virtuals(MAX_RELATIVES as u32, MAX_VIRTUALS as u32);
    vec![
        case(
            "extra cursors, set and clear",
            b"",
            b"\x1b[>1;4 q\x1b[>0;4 q",
            4 << 10,
        ),
        case(
            "extra cursors, reshape",
            b"\x1b[>1;4 q",
            b"\x1b[>2;4;4;4;4;4;4;4;4;4;4;4;4;4;4 q",
            4 << 10,
        ),
        case(
            "extra cursors, report",
            b"\x1b[>1;4 q",
            b"\x1b[>100 q",
            4 << 10,
        ),
        case("image, same id again", &images, &image(1), 8 << 10),
        case("image, new ids", &images, &new_ids, 1),
        case(
            "image, by number",
            &images,
            b"\x1b_Ga=p,I=7,q=2\x1b\\",
            4 << 10,
        ),
        case(
            "image, virtual placement again",
            &images,
            b"\x1b_Ga=p,U=1,i=1,c=1,r=1,q=2\x1b\\",
            4 << 10,
        ),
        case(
            "image, delete by id",
            &images,
            b"\x1b_Ga=d,d=I,i=999999\x1b\\",
            4 << 10,
        ),
        case(
            "placements, replace",
            &placed,
            b"\x1b_Ga=p,i=1,p=7,c=1,r=1,C=1,q=2\x1b\\",
            4 << 10,
        ),
        case(
            "placements, delete and free",
            &placed,
            b"\x1b_Ga=d,d=A\x1b\\",
            1,
        ),
        case(
            "placements, delete at cell",
            &placed,
            b"\x1b_Ga=d,d=P,x=999,y=999\x1b\\",
            4 << 10,
        ),
        case(
            "relative placements, delete by z",
            &relatives,
            b"\x1b_Ga=d,d=z,z=77\x1b\\",
            4 << 10,
        ),
        case(
            "relative placements, place and delete",
            &relatives,
            PLACE_AND_DELETE,
            4 << 10,
        ),
    ]
}

/// 文字列を終えるバイト 1 つで、溜めた文字列の全部を読み解く入力。文字列 1 つの長さは `len` バイトほど。
/// 1 歩の重さが、文字列 1 つの長さで決まる（分けて送る画像では、塊 1 つの長さ。全部の塊の合計ではない）。
fn string_cases(len: usize) -> Vec<Case> {
    let long = |head: &[u8], len: usize| {
        let mut v = head.to_vec();
        v.extend(std::iter::repeat_n(b'A', len - 64));
        v.extend_from_slice(b"\x1b\\");
        v
    };
    let chunks = {
        let mut v = Vec::new();
        for i in 0..16 {
            let head: &[u8] = if i == 0 {
                b"\x1b_Ga=t,f=100,i=1,q=2,m=1;"
            } else {
                b"\x1b_Gm=1;"
            };
            // 4 文字に満たない端数を持ち越す長さにする
            v.extend(long(head, len - 3));
        }
        v.extend_from_slice(b"\x1b_Gm=0;AAAA\x1b\\");
        v
    };
    // クリップボードの書き込み（OSC 5522）。パケット 1 つの長さが `len` ほどになるように分ける
    let packet = (len - 128) / 4 * 3;
    let data = vec![b'a'; 16 * packet];
    let in_packets = clipboard_write(&[("text/plain", &data)], &[], packet);
    let names = (0..8)
        .map(|i| format!("x/{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let aliased = clipboard_write(&[("text/plain", &data)], &[("text/plain", &names)], packet);
    vec![
        case("long title", b"", &long(b"\x1b]2;", len), 1),
        case(
            "long image",
            b"",
            &long(b"\x1b_Ga=t,f=100,i=1,q=2;", len),
            1,
        ),
        case("image in chunks", b"", &chunks, 1),
        case("clipboard write in packets", b"", &in_packets, 1),
        case("clipboard write with aliases", b"", &aliased, 1),
    ]
}

/// OSC 5522 の書き込み 1 つ。`items` は（MIME の種類、データ）、`aliases` は（もとの MIME の種類、空白で区切った
/// 別名）。データは `packet` バイトずつ（3 の倍数）のパケットに分けて送る。
fn clipboard_write(items: &[(&str, &[u8])], aliases: &[(&str, &str)], packet: usize) -> Vec<u8> {
    let mut v = b"\x1b]5522;type=write\x1b\\".to_vec();
    for (target, names) in aliases {
        let (target, names) = (
            base64::encode(target.as_bytes()),
            base64::encode(names.as_bytes()),
        );
        v.extend(format!("\x1b]5522;type=walias:mime={target};{names}\x1b\\").into_bytes());
    }
    for (mime, data) in items {
        let mime = base64::encode(mime.as_bytes());
        for chunk in data.chunks(packet) {
            let chunk = base64::encode(chunk);
            v.extend(format!("\x1b]5522;type=wdata:mime={mime};{chunk}\x1b\\").into_bytes());
        }
    }
    v.extend_from_slice(b"\x1b]5522;type=wdata\x1b\\");
    v
}

fn all(d: Dims) -> Vec<Case> {
    let mut v = text_cases(d);
    v.extend(screen_cases(d));
    v.extend(list_cases());
    v.extend(string_cases(2 << 20));
    v
}

// ---- 上限の検査

/// テストで使う画面の大きさ。スクロールバックは、速く終わるように既定より短くする。
const DIMS: [Dims; 3] = [
    Dims {
        rows: 24,
        cols: 80,
        scrollback: 300,
    },
    Dims {
        rows: 10,
        cols: 20,
        scrollback: 300,
    },
    Dims {
        rows: 60,
        cols: 200,
        scrollback: 300,
    },
];

/// 入力を予算 `budget` で書き切る。呼び出しの回数と、1 回の仕事量の最大を返す。
/// 1 回に渡すバイト数は、npm のパッケージ（`pump`）と同じに、予算まで（少なくとも 1）。
fn drive(term: &mut Terminal, input: &[u8], budget: u64) -> (usize, u64) {
    let (mut calls, mut max_work) = (0, 0);
    let mut rest = input;
    // 予算が 0 でも、1 回の呼び出しは 1 歩進む。歩みの数は、入力のバイト数と、書く字の数の合計まで。
    let limit = 64 * 1024 * 1024;
    while !rest.is_empty() || term.write_pending() {
        let end = rest.len().min((budget as usize).max(1));
        let n = term.write_budgeted(&rest[..end], budget);
        assert!(n <= end);
        rest = &rest[n..];
        calls += 1;
        max_work = max_work.max(term.work_spent());
        assert!(calls < limit, "the write does not finish");
    }
    (calls, max_work)
}

/// 字を書く歩み（残りを書く歩みを含む）と改行の「1 歩の最大」。字 1 つ（または四角 1 つ）と、行送り
/// 1 回ぶん。画面の行数と桁数だけで決まる（スクロールバックの行数や、溜めた文字列の長さは入らない）。
fn text_step_max(d: Dims) -> u64 {
    (2 * d.rows * d.cols + 1024) as u64
}

/// 画面の全体やスクロールバックに触る操作の「1 歩の最大」。画面のセルの数と、スクロールバックの
/// 行数で決まる（スクロールバックを捨てる操作は、画面のセルの数ほどずつ進むので、スクロールバックの
/// セルの数は入らない）。
fn screen_step_max(d: Dims) -> u64 {
    let cells = d.rows * d.cols;
    let params = MAX_PARAMS / 8;
    text_step_max(d) + (params * cells + 2 * d.rows * d.cols / 8 + d.scrollback) as u64
}

/// 状態の一覧をなめる操作の「1 歩の最大」。一覧の上限で決まる。
fn list_step_max(d: Dims) -> u64 {
    let lists = MAX_IMAGES + MAX_VIRTUALS + MAX_PLACEMENTS + MAX_RELATIVES + MAX_EXTRA_CURSORS;
    screen_step_max(d) + (4 * lists) as u64
}

/// 文字列を終えるバイト 1 つで動く操作の「1 歩の最大」。溜めた文字列 1 つの長さ `len` で決まる。
fn string_step_max(d: Dims, len: usize) -> u64 {
    text_step_max(d) + (len / 8) as u64
}

/// `cases` のどの入力でも、どの予算でも、1 回の書き込みの仕事量が「予算 + `step_max`」を超えない。
fn assert_bounded(d: Dims, cases: Vec<Case>, repeats: usize, budgets: &[u64], step_max: u64) {
    for case in cases {
        let input = case.input(repeats);
        for &budget in budgets {
            let mut term = d.terminal();
            term.write(&case.setup);
            let (_, max_work) = drive(&mut term, &input, budget);
            assert!(
                max_work <= budget + step_max,
                "{} on {d:?} with budget {budget}: one write did {max_work} of work, \
                 over the budget by more than one step ({step_max})",
                case.name
            );
        }
    }
}

#[test]
fn work_of_one_write_is_bounded_for_text() {
    for d in DIMS {
        assert_bounded(d, text_cases(d), 3, &[0, 1, 100, 4096], text_step_max(d));
    }
}

#[test]
fn work_of_one_write_is_bounded_for_screen_wide_operations() {
    for d in DIMS {
        assert_bounded(d, screen_cases(d), 8, &[0, 4096], screen_step_max(d));
    }
}

#[test]
fn work_of_one_write_is_bounded_for_lists() {
    let d = DIMS[0];
    assert_bounded(d, list_cases(), 8, &[0, 4096], list_step_max(d));
}

/// 数え役の漏れの確かめ。親の無くなった相対の配置を探すときは、相対の配置と仮の配置を 1 つずつ見るので、
/// その分（それぞれの数以上）を仕事量に数える。数え忘れると、配置の多い状態で、少ない仕事量のまま長くかかる。
#[test]
fn looking_for_orphaned_relative_placements_is_counted_as_work() {
    let n = MAX_RELATIVES as u32;
    assert_eq!(MAX_VIRTUALS as u32, n);
    let work = |relatives, virtuals| {
        let mut term = DIMS[0].terminal();
        term.write(&relatives_and_virtuals(relatives, virtuals));
        assert_eq!(
            term.write_budgeted(PLACE_AND_DELETE, u64::MAX),
            PLACE_AND_DELETE.len()
        );
        assert!(term.placements().iter().all(|p| p.placement.image_id == 1));
        term.work_spent()
    };
    let none = work(0, 0);
    let relatives = work(n, 0);
    let both = work(n, n);
    assert!(
        relatives >= none + u64::from(n),
        "relative placements: {relatives} against {none} without them"
    );
    assert!(
        both >= relatives + u64::from(n),
        "virtual placements: {both} against {relatives} without them"
    );
}

/// 画像 1・2 と、画像 2 の仮の配置を `virtuals` 個、仮の配置 1 を親にする相対の配置を 1 つ。そのあとに、
/// 画像 2 を引く placeholder の字を `holders` 個（配置の番号を表す下線の色は、どの仮の配置にも当たらない
/// 別々の値）。
fn placeholders_under_a_virtual_parent(virtuals: u32, holders: u32) -> Vec<u8> {
    let mut out: Vec<u8> = (1..=2).flat_map(image).collect();
    for p in 1..=virtuals {
        out.extend(format!("\x1b_Ga=p,i=2,p={p},U=1,c=1,r=1,q=2\x1b\\").into_bytes());
    }
    out.extend_from_slice(b"\x1b_Ga=p,i=1,p=2,P=2,Q=1,q=2\x1b\\");
    for i in 0..holders {
        let n = 100_000 + i;
        let (r, g, b) = (n >> 16, (n >> 8) & 0xff, n & 0xff);
        out.extend(format!("\x1b[38;5;2;58;2;{r};{g};{b}m\u{10EEEE}").into_bytes());
        if i % 80 == 79 {
            out.extend_from_slice(b"\r\n");
        }
    }
    out.extend_from_slice(b"\x1b[m");
    out
}

/// 位置で選ぶ削除で、仮の配置を親にする配置の位置を決めるときは、placeholder の字が引く仮の配置を、仮の配置の
/// 数に比例する手間で引く（字の種類 × 仮の配置の数にならない）。引く表を作る分は仕事量に数える。
#[test]
fn placeholders_are_looked_up_once_per_virtual_placement() {
    let holders = 20_000;
    let delete_at_cursor = b"\x1b_Ga=d,d=c\x1b\\";
    // （仕事量、時間）。時間は、機械の揺れを除くため、5 回のうちいちばん短いもの
    let measure = |virtuals| {
        let mut term = DIMS[0].terminal();
        term.write(&placeholders_under_a_virtual_parent(virtuals, holders));
        let mut least = std::time::Duration::MAX;
        let mut work = 0;
        for _ in 0..5 {
            let start = std::time::Instant::now();
            term.write_budgeted(delete_at_cursor, u64::MAX);
            least = least.min(start.elapsed());
            work = term.work_spent();
        }
        assert_eq!(term.placements().len(), 0);
        (work, least)
    };
    let (few_work, few_time) = measure(1);
    let (many_work, many_time) = measure(MAX_VIRTUALS as u32);
    assert!(
        many_work >= few_work + MAX_VIRTUALS as u64,
        "{many_work} against {few_work} with one virtual placement"
    );
    // 前の作りでは、字の種類（2 万）× 仮の配置の数（4096）回の比較で、数百倍になる
    assert!(
        many_time < few_time * 10,
        "{many_time:?} against {few_time:?} with one virtual placement"
    );
}

/// 相対の配置と仮の配置が上限まであっても、配置の消えない画像の命令は、どちらの数にも比例する手間をかけない。
#[test]
fn a_graphics_command_that_drops_nothing_does_not_look_for_orphans() {
    let n = MAX_RELATIVES as u32;
    let delete_by_z = b"\x1b_Ga=d,d=z,z=77\x1b\\";
    let work = |relatives, virtuals| {
        let mut term = DIMS[0].terminal();
        term.write(&relatives_and_virtuals(relatives, virtuals));
        term.write_budgeted(delete_by_z, u64::MAX);
        term.work_spent()
    };
    let none = work(0, 0);
    let both = work(n, n);
    // 相対の配置を 1 度なめる分（[`crate::support::work::cells`]）と、行と配置を数える分まで
    let scan = u64::from(n) / 8 * 2 + 64;
    assert!(
        both <= none + scan,
        "{both} against {none} without placements"
    );
}

#[test]
fn work_of_one_write_is_bounded_for_long_strings() {
    let d = DIMS[0];
    // 分けて送る画像（塊 16 個）でも、1 歩の重さは塊 1 つの長さまで（全部の塊の合計ではない）
    let len = 64 << 10;
    assert_bounded(d, string_cases(len), 1, &[0, 4096], string_step_max(d, len));
}

/// スクロールバックの深い画面。
const DEEP: Dims = Dims {
    rows: 24,
    cols: 80,
    scrollback: 20_000,
};

/// スクロールバックを捨てる操作（CSI 3 J・RIS）の 1 歩の重さは、スクロールバックの深さにかかわらず、
/// 画面のセルの数とスクロールバックの行数で決まる。
#[test]
fn work_of_one_write_is_bounded_for_a_deep_scrollback() {
    let d = DEEP;
    let full = fill_scrollback(d);
    // 行を送る画像の配置で、スクロールバックに空の行の並びを作る
    let mut blank_lines = image(1);
    blank_lines.extend_from_slice(&full);
    blank_lines.extend_from_slice(b"\x1b_Ga=p,i=1,c=1,r=10000,q=2\x1b\\");
    let cases = vec![
        case("clear scrollback", &full, b"\x1b[3J", 1),
        case("reset", &full, b"\x1bc", 1),
        case("clear after blank lines", &blank_lines, b"\x1b[3J", 1),
        case("reset after blank lines", &blank_lines, b"\x1bc", 1),
    ];
    assert_bounded(d, cases, 1, &[0, 4096], screen_step_max(d));
}

/// 数え役に頼らない確かめ。深いスクロールバックを捨てるには、「スクロールバックのセルの数 ÷ 画面のセルの数」
/// 回より多くの呼び出しが要る。
#[test]
fn dropping_a_deep_scrollback_takes_many_writes() {
    let d = DEEP;
    let least = d.scrollback / d.rows;
    for tail in [b"\x1b[3J".as_slice(), b"\x1bc"] {
        let mut term = d.terminal();
        term.write(&fill_scrollback(d));
        assert_eq!(term.screen().scrollback_len(), d.scrollback);
        let (calls, _) = drive(&mut term, tail, 0);
        assert!(
            calls >= least,
            "{tail:?}: finished in {calls} writes, fewer than {least}"
        );
        assert_eq!(term.screen().scrollback_len(), 0);
    }
}

/// スクロールバックが空のときと、代替画面のときの CSI 3 J は、残りを作らない。
#[test]
fn clearing_no_scrollback_leaves_nothing_to_write() {
    for setup in [b"".as_slice(), b"\x1b[?1049h"] {
        let mut term = DIMS[0].terminal();
        if !setup.is_empty() {
            term.write(&fill_scrollback(DIMS[0]));
        }
        term.write(setup);
        let input = b"\x1b[3J";
        assert_eq!(drive_once(&mut term, input, 0), input.len());
        assert!(!term.write_pending(), "{setup:?}");
    }
}

/// スクロールバックを捨てている途中の大きさの変更と、リセット。
#[test]
fn resize_and_reset_while_dropping_the_scrollback() {
    let d = DIMS[0];
    let full = fill_scrollback(d);
    for tail in [b"\x1b[3J".as_slice(), b"\x1bc"] {
        let mut whole = d.terminal();
        whole.write(&full);
        whole.write(tail);
        whole.resize(10, 40);
        whole.write(b"Z");
        let expected = outcome(&mut whole);

        let mut term = d.terminal();
        term.write(&full);
        assert_eq!(drive_once(&mut term, tail, 0), tail.len());
        assert!(term.write_pending(), "{tail:?}");
        term.resize(10, 40);
        term.write(b"Z");
        assert_eq!(outcome(&mut term), expected, "{tail:?}");

        let mut term = d.terminal();
        term.write(&full);
        drive_once(&mut term, tail, 0);
        term.reset();
        assert!(!term.write_pending());
        assert_eq!(term.screen().scrollback_len(), 0);
    }
}

/// OSC 5522 の書き込みは、どの予算で書いても、1 回で書いたのと同じ書き込みになる。分けて溜めたデータを
/// 1 つにまとめる・別名に写すのは、少しずつ進む（呼び出しの回数が、入力のバイト数と写すデータの量で決まる
/// 下限より多い）。
#[test]
fn clipboard_write_is_finished_little_by_little() {
    let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
    let input = clipboard_write(
        &[("text/plain", &data), ("image/png", b"png")],
        &[
            ("text/plain", "UTF8_STRING text/x"),
            ("x/missing", "y/z"),
            ("image/png", "image/x"),
        ],
        3 << 10,
    );
    let mut whole = Terminal::new(5, 10);
    whole.write(&input);
    let expected = outcome(&mut whole);
    let writes: Vec<_> = expected
        .events
        .iter()
        .filter_map(|e| match e {
            Event::ClipboardWrite(w) => Some(w),
            _ => None,
        })
        .collect();
    let [w] = writes.as_slice() else {
        panic!("expected one write, got {:?}", expected.events);
    };
    let items: Vec<(&str, usize)> = w
        .items
        .iter()
        .map(|i| (i.mime.as_str(), i.data.len()))
        .collect();
    assert_eq!(
        items,
        [
            ("text/plain", data.len()),
            ("image/png", 3),
            ("UTF8_STRING", data.len()),
            ("text/x", data.len()),
            ("image/x", 3),
        ]
    );
    assert!(w.items[..4]
        .iter()
        .all(|i| i.data == data || i.data == b"png"));
    for budget in [0, 5, 4096] {
        let mut term = Terminal::new(5, 10);
        let (calls, max_work) = drive(&mut term, &input, budget);
        assert_eq!(outcome(&mut term), expected, "budget {budget}");
        // 1 歩は、パケット 1 つを読むか、まとめるデータの塊 1 つ
        assert!(max_work <= budget + string_step_max(DIMS[0], BLOCK));
        if budget == 0 {
            // 入力のバイト数 + 別名 2 つに写す 4096 バイトずつの塊
            let least = input.len() + 2 * (data.len() / 4096);
            assert!(
                calls >= least,
                "finished in {calls} writes, fewer than {least}"
            );
        }
    }
}

/// 分けて送る画像の入力。`head` は最初の塊のキー。データは `packet` バイトずつの塊にし、終わりの塊は `tail` を持つ。
fn image_upload(head: &str, data: &[u8], packet: usize, tail: &str) -> Vec<u8> {
    let b64 = base64::encode(data);
    let mut v = format!("\x1b_G{head},m=1;\x1b\\").into_bytes();
    for chunk in b64.as_bytes().chunks(packet) {
        v.extend_from_slice(b"\x1b_Gm=1;");
        v.extend_from_slice(chunk);
        v.extend_from_slice(b"\x1b\\");
    }
    v.extend(format!("\x1b_Gm=0;{tail}\x1b\\").into_bytes());
    v
}

/// 塊 3 つに分かれて溜まる、256x256 の RGB の画素。
fn upload_pixels() -> Vec<u8> {
    (0..256 * 256 * 3u32).map(|i| (i * 7 % 251) as u8).collect()
}

/// ST で終わる `input` を、命令を実行する所まで書き、まだ読まれていないバイトを返す（実行のあとに処理が
/// 残っていれば、ST の残りの 1 バイト）。
fn write_to_st<'a>(term: &mut Terminal, input: &'a [u8]) -> &'a [u8] {
    let (head, st) = input.split_at(input.len() - 2);
    term.write(head);
    &st[drive_once(term, st, 0)..]
}

/// `input` を書き、残っている処理を 1 歩ずつ進めた回数を返す。
fn steps_left(term: &mut Terminal, input: &[u8]) -> usize {
    let rest = write_to_st(term, input);
    let mut steps = 0;
    while term.write_pending() {
        term.write_budgeted(b"", 0);
        steps += 1;
    }
    term.write(rest);
    steps
}

/// 分けて送る画像（送るだけ・送って置く・コマ・問い合わせ）は、どの予算で書いても、1 回で書いたのと同じ結果に
/// なる。溜めたデータをまとめるのは、塊 1 つずつ進む。
#[test]
fn image_upload_is_finished_little_by_little() {
    let d = DIMS[0];
    let data = upload_pixels();
    let blocks = data.len().div_ceil(BLOCK);
    assert!(blocks >= 3);
    // 画像 1（256x256）を先に置き、コマの宛先にする
    let mut base = Vec::new();
    base.extend_from_slice(b"\x1b_Ga=t,f=24,s=256,v=256,i=1,q=2;");
    base.extend_from_slice(base64::encode(&data).as_bytes());
    base.extend_from_slice(b"\x1b\\");
    for head in [
        "a=t,f=24,s=256,v=256,i=2",
        "a=t,f=24,s=256,v=256,I=9",
        "a=T,f=24,s=256,v=256,i=2,c=3,r=40",
        "a=f,f=24,s=256,v=256,i=1",
        "a=q,f=24,s=256,v=256,i=2",
        // まとめたあとの検査の誤り
        "a=t,f=24,s=255,v=256,i=2",
        "a=t,f=100,i=2",
    ] {
        let mut input = image_upload(head, &data, 4096, "");
        // まとめている間は、続きのバイトを読まない
        input.extend_from_slice(b"Z\x1b[6n\x1b_Ga=d,d=I,i=77\x1b\\");
        let mut whole = d.terminal();
        whole.write(&base);
        whole.write(&input);
        let expected = outcome(&mut whole);
        for budget in [0, 5, 4096, 16384] {
            let mut term = d.terminal();
            term.write(&base);
            let (_, max_work) = drive(&mut term, &input, budget);
            assert_eq!(outcome(&mut term), expected, "{head}, budget {budget}");
            for id in [1, 2] {
                assert_eq!(term.image(id), whole.image(id), "{head}, budget {budget}");
            }
            assert_eq!(term.placements(), whole.placements(), "{head}");
            assert!(
                max_work <= budget + string_step_max(d, BLOCK),
                "{head} with budget {budget}: one write did {max_work} of work"
            );
        }
        let mut term = d.terminal();
        term.write(&base);
        let steps = steps_left(&mut term, &image_upload(head, &data, 4096, ""));
        assert!(steps >= blocks, "{head}: finished in {steps} steps");
    }
}

/// 塊 1 つに収まる画像と、届いたデータの誤りは、終わりの塊のところで済む。
#[test]
fn small_or_broken_image_upload_leaves_nothing_to_write() {
    let pixels = upload_pixels();
    let small = &pixels[..128 * 128 * 3];
    for (head, data, tail, reply) in [
        ("a=t,f=24,s=128,v=128,i=2", small, "", "OK"),
        ("a=t,f=24,s=256,v=256,i=2", &pixels, "!", "EINVAL"),
        ("a=t,f=24,s=256,v=256,i=2", &[], "", "ENODATA"),
    ] {
        let mut term = DIMS[0].terminal();
        assert_eq!(
            steps_left(&mut term, &image_upload(head, data, 4096, tail)),
            0,
            "{reply}"
        );
        let output = String::from_utf8(term.take_output()).expect("ASCII");
        assert!(
            output.starts_with(&format!("\x1b_Gi=2;{reply}")),
            "{output:?}"
        );
    }
}

/// 画像のデータをまとめている間に、呼ぶ側が端末を変えたとき。
#[test]
fn host_calls_while_an_image_upload_is_finishing() {
    let d = DIMS[0];
    let data = upload_pixels();
    let input = image_upload("a=T,f=24,s=256,v=256,i=2,c=3,r=2", &data, 4096, "");
    let start = || {
        let mut term = d.terminal();
        assert_eq!(write_to_st(&mut term, &input), b"\\");
        assert!(term.write_pending());
        assert!(term.image(2).is_none());
        term
    };
    // リセットは途中のものを捨てる
    let mut term = start();
    term.reset();
    assert!(!term.write_pending());
    term.write(b"Z");
    assert!(term.image(2).is_none());
    assert!(term.take_output().is_empty());
    // 小さくした割り当て量に入らなければ断る
    let mut term = start();
    term.set_image_quota(1000);
    term.write(b"\\");
    assert!(term.image(2).is_none());
    assert!(term.take_output().starts_with(b"\x1b_Gi=2;EFBIG"));
    // 大きさを変えても、続きができる
    let mut term = start();
    term.resize(10, 40);
    term.write(b"\\");
    assert_eq!(term.image(2).map(|i| i.data.len()), Some(data.len()));
    assert_eq!(term.placements().len(), 1);
    assert_eq!(term.take_output(), b"\x1b_Gi=2;OK\x1b\\");
}

/// drag and drop（OSC 72）の、ドラッグを始める側のパケット 1 つ。
fn dnd_packet(meta: &str, payload: &[u8]) -> Vec<u8> {
    format!("\x1b]72;{meta};{}\x1b\\", base64::encode(payload)).into_bytes()
}

/// ドラッグを始める前に送るもの: 分けて送るデータ、分けて送る字の画像と、それに続く空のパケットの並び、
/// ドラッグを始める求め。
fn drag_before_start() -> Vec<u8> {
    let chunk = vec![b'a'; 3 << 10];
    let mut v = dnd_packet("t=p:x=0:m=1", &chunk);
    for _ in 0..64 {
        v.extend(dnd_packet("m=1", &chunk));
    }
    v.extend(dnd_packet("m=0", &chunk));
    let text = "あ".repeat(1 << 10);
    v.extend(dnd_packet("t=p:x=-1:y=0:X=2:Y=1:m=1", text.as_bytes()));
    for _ in 0..64 {
        v.extend(dnd_packet("m=1", text.as_bytes()));
    }
    v.extend(dnd_packet("m=0", b""));
    for _ in 0..4096 {
        v.extend(dnd_packet("t=p:x=-1", b""));
    }
    v.extend_from_slice(b"\x1b]72;t=P:x=-1\x1b\\");
    v
}

/// ドラッグが始まったあとに送るもの: 分けて送るデータと、終わりの印を送らない `t=k` の項目 64 個。最後に `tail`。
fn drag_after_start(tail: &[u8]) -> Vec<u8> {
    let chunk = vec![b'b'; 3 << 10];
    let mut v = dnd_packet("t=e:y=0:m=1", &chunk);
    for _ in 0..64 {
        v.extend(dnd_packet("m=1", &chunk));
    }
    v.extend(dnd_packet("m=0", &chunk));
    for i in 1..=64 {
        v.extend(dnd_packet(&format!("t=k:x={i}:m=1"), &chunk));
        for _ in 0..3 {
            v.extend(dnd_packet("m=1", &chunk));
        }
        v.extend(dnd_packet("m=0", &chunk));
    }
    v.extend_from_slice(tail);
    v
}

/// 申し出を有効にして、ドラッグの身振りを知らせ、申し出の MIME の種類を受けた端末。
fn dragging_terminal(d: Dims) -> Terminal {
    let mut term = d.terminal();
    term.write(b"\x1b]72;t=o:x=1;1:machine\x1b\\");
    let loc = DndLocation {
        x: 0,
        y: 0,
        pixel_x: 0,
        pixel_y: 0,
    };
    assert!(term.drag_gesture(loc));
    term.write(b"\x1b]72;t=o:o=1;text/plain\x1b\\");
    term
}

/// ドラッグを始める側の分けて送られるパケットは、どの予算で書いても 1 歩の重さがパケット 1 つの長さまでで、
/// 1 回で書いたのと同じ結果になる。
#[test]
fn drag_data_is_bounded_and_gives_the_same_result() {
    let d = DIMS[0];
    let before = drag_before_start();
    // 終わり方と、それで出るイベント（取り消し・RIS で申し出が無効になったこと）
    let tails = [
        (b"\x1b]72;t=E:y=-1\x1b\\".as_slice(), DndEvent::DragCanceled),
        (b"\x1bc", DndEvent::DragDisabled),
    ];
    for (tail, last) in tails {
        let after = drag_after_start(tail);
        let run = |budget: Option<u64>| {
            let mut term = dragging_terminal(d);
            let mut max_work = 0;
            for (i, input) in [&before, &after].into_iter().enumerate() {
                if i == 1 {
                    assert!(term.drag_started(term.current_drag().expect("drag")));
                }
                match budget {
                    None => term.write(input),
                    Some(b) => max_work = max_work.max(drive(&mut term, input, b).1),
                }
            }
            (outcome(&mut term), max_work)
        };
        let (expected, _) = run(None);
        assert!(expected.events.iter().any(|e| matches!(
            e,
            Event::Dnd(d) if matches!(**d, DndEvent::DragStart(_))
        )));
        assert!(expected.events.iter().any(|e| matches!(
            e,
            Event::Dnd(d) if **d == last
        )));
        for budget in [0, 4096] {
            let (got, max_work) = run(Some(budget));
            assert_eq!(got, expected, "{tail:?}, budget {budget}");
            let step_max = string_step_max(d, 8 << 10);
            assert!(
                max_work <= budget + step_max,
                "{tail:?} with budget {budget}: one write did {max_work} of work"
            );
        }
    }
}

/// 数え役に頼らない確かめ。字をたくさん書く入力を、画面の大きさほどの予算で書き切るには、
/// 「書くセルの数 ÷（予算 + 1 歩の最大）」回より多くの呼び出しが要る。字を残りに載せ忘れて 1 歩で全部
/// 書く・数え役が途中で 0 に戻る・数え忘れる、のどれでも、回数が足りなくなる。
#[test]
fn heavy_text_takes_many_writes() {
    let d = DIMS[0];
    let cells_on_screen = (d.rows * d.cols) as u64;
    // 途中に、画面を作り直すシーケンス（RIS・代替画面の出入り）を挟む
    let rep = |n: usize| {
        let mut v = Vec::new();
        for i in 0..n {
            v.extend_from_slice(match i % 3 {
                0 => b"\x1bca".as_slice(),
                1 => b"\x1b[?1049h".as_slice(),
                _ => b"\x1b[?1049l".as_slice(),
            });
            v.extend_from_slice(b"\x1b[65535b");
        }
        v
    };
    let osc66 = |meta: &str, n: usize| {
        let mut v = Vec::new();
        for i in 0..n {
            v.extend_from_slice(match i % 3 {
                0 => b"\x1bc".as_slice(),
                1 => b"\x1b[?1049h".as_slice(),
                _ => b"\x1b[?1049l".as_slice(),
            });
            v.extend(format!("\x1b]66;{meta};{}\x1b\\", "a".repeat(4096)).into_bytes());
        }
        v
    };
    // （入力、書くセルの数）
    let inputs: [(&str, Vec<u8>, u64); 3] = [
        ("rep", rep(48), 48 * 65535),
        ("osc 66 plain", osc66("", 256), 256 * 4096),
        ("osc 66 scaled", osc66("s=2", 96), 96 * 4096 * 4),
    ];
    for budget in [cells_on_screen / 4, cells_on_screen] {
        // 分母は、予算と、画面の行数 × 桁数で決まる値と、スクロールバックの行数まで
        let step = budget + text_step_max(d) + cells_on_screen + d.scrollback as u64;
        for (name, input, cells) in &inputs {
            let mut term = d.terminal();
            let (calls, _) = drive(&mut term, input, budget);
            let least = cells / step;
            assert!(least >= 100, "{name}: the input is too small to tell");
            assert!(
                calls as u64 >= least,
                "{name} with budget {budget}: finished in {calls} writes, fewer than {least}"
            );
        }
    }
}

/// 予算が 0 でも、1 回の呼び出しは 1 歩進むので、歩みの数だけ呼べば終わる。
#[test]
fn zero_budget_still_finishes() {
    let mut term = Terminal::new(5, 10);
    let input = b"ab\x1b[20b\r\n\x1b]66;s=2;xyz\x1b\\\x1b]66;;pq\x1b\\";
    let (calls, max_work) = drive(&mut term, input, 0);
    // 入力のバイト数 + REP の 20 字 + 四角 3 つ + ふつうの字 2 つ
    assert_eq!(calls, input.len() + 20 + 3 + 2);
    assert!(max_work <= text_step_max(DIMS[1]));
    assert!(!term.write_pending());
}

// ---- 同じ結果 ----

/// 画面・カーソル・イベント・返事。
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    serialized: Vec<u8>,
    rows: Vec<String>,
    input_rows: Vec<bool>,
    cursor: (usize, usize, bool),
    events: Vec<Event>,
    output: Vec<u8>,
    pending: bool,
}

fn outcome(term: &mut Terminal) -> Outcome {
    let s = term.screen();
    let rows = (0..s.rows())
        .map(|y| s.row(y).cells().iter().map(|c| c.text()).collect())
        .collect();
    let input_rows = (0..s.rows()).map(|y| s.row(y).is_input()).collect();
    let c = s.cursor();
    Outcome {
        serialized: term.serialize(1000),
        rows,
        input_rows,
        cursor: (c.x, c.y, c.pending_wrap),
        events: term.take_events(),
        output: term.take_output(),
        pending: term.write_pending(),
    }
}

/// 途中で止まる所（REP・OSC 66 のふつうの字・大きさを変えた字）と、そのすぐ後ろに続くバイトを含む入力。
fn mixed_inputs() -> Vec<Vec<u8>> {
    let mut v: Vec<Vec<u8>> = vec![
        // REP の直後に字・別の REP・問い合わせ
        b"ab\x1b[30bc\x1b[7b\x1b[6n\r\nz".to_vec(),
        // 全角の字の REP と、折り返し
        "あ\x1b[25bい\x1b[3b".as_bytes().to_vec(),
        // 挿入モードでの REP と OSC 66 のふつうの字
        b"0123456789\r\x1b[4hx\x1b[5b\x1b]66;;hello\x1b\\!\x1b[2b".to_vec(),
        // シェルが入力を受けている間の OSC 66 のふつうの字（行に印が付く）と、そのあとの REP
        b"\x1b]133;A\x07$ \x1b]66;;abcdefghijklmnopqrstuvwxyz\x1b\\\x1b[4b\x1b]133;C\x07\r\nout\x1b[3b"
            .to_vec(),
        // 大きさを変えた字のあとは、REP が繰り返す字が無い
        b"q\x1b]66;s=2;abcdefgh\x1b\\\x1b[5b|\x1b]66;s=3:w=2;xy\x1b\\\x1b]66;n=1:d=2:w=1;k\x1b\\\x07"
            .to_vec(),
        // 幅の無い字だけの OSC 66（四角が 1 つもできない）のあとの REP
        "w\x1b]66;s=2;\u{301}\x1b\\\x1b[3b".as_bytes().to_vec(),
        // 残りを書いている途中に来る RIS・代替画面・題名・返事
        b"a\x1b[40b\x1bcb\x1b[9b\x1b[?1049hc\x1b[12b\x1b[?1049l\x1b]2;title\x07\x1b[c\x1b[5n".to_vec(),
        // スクロール範囲の中での REP と、大きさを変えた字のスクロール
        b"\x1b[2;4r\x1b[4;1Hm\x1b[35b\x1b]66;s=2;ABCDEFGHIJKL\x1b\\\x1b[r".to_vec(),
    ];
    // 行を送る画像の配置と、そのすぐ後ろの字・返事（範囲の中と、画面全体）
    v.push(
        b"\x1b_Ga=t,f=32,s=1,v=1,i=1,q=2;AAAAAA==\x1b\\x\x1b_Ga=p,i=1,c=2,r=30,q=2\x1b\\y\x1b[6n\r\n\
          \x1b[2;4r\x1b[3;2Hz\x1b_Ga=p,i=1,c=1,r=9,q=2\x1b\\w\x1b[r"
            .to_vec(),
    );
    // スクロールバックを捨てる途中に続く字・問い合わせ・代替画面の出入り・RIS
    let mut lines = b"line\r\n".repeat(40);
    lines.extend_from_slice(b"\x1b[3Jab\x1b[6n\x1b[?1049hq\x1b[?1049lc\r\n");
    lines.extend(b"more\r\n".repeat(40));
    lines.extend_from_slice(b"\x1bcd\x1b[5n\x1b[?1049he\x1b[3J\x1b[?1049l");
    v.push(lines);
    // 呼ぶ側が答える要求（そこで戻る）と、そのすぐ後ろの字・残りを書くシーケンス・返事
    v.push(b"a\x1b[9b\x1b]52;c;?\x07b\x1b[7b\x1b]99;i=1:p=?;\x1b\\\x1b[c\x1b]52;p;?\x07".to_vec());
    // 途中で切れたシーケンス（次の書き込みに続く）で終わる入力
    v.push(b"a\x1b[12b\x1b]66;s=2;xy".to_vec());
    v
}

#[test]
fn any_budget_gives_the_same_result_as_one_write() {
    for (rows, cols) in [(5, 10), (4, 7), (24, 80)] {
        for input in mixed_inputs() {
            let mut whole = Terminal::new(rows, cols);
            whole.write(&input);
            let expected = outcome(&mut whole);
            assert!(!expected.pending);
            for budget in (0..=40).chain([64, 100, 1000, u64::MAX]) {
                let mut term = Terminal::new(rows, cols);
                drive(&mut term, &input, budget);
                assert_eq!(
                    outcome(&mut term),
                    expected,
                    "{rows}x{cols}, budget {budget}, input {:?}",
                    String::from_utf8_lossy(&input)
                );
            }
        }
    }
}

/// 渡すバイト列の切り方を変えても（シーケンスの途中で切っても）、同じ結果になる。
#[test]
fn any_split_of_the_input_gives_the_same_result() {
    for input in mixed_inputs() {
        let mut whole = Terminal::new(5, 10);
        whole.write(&input);
        let expected = outcome(&mut whole);
        for chunk in 1..=7 {
            for budget in [0, 3, 11] {
                let mut term = Terminal::new(5, 10);
                for part in input.chunks(chunk) {
                    let mut rest = part;
                    while !rest.is_empty() || term.write_pending() {
                        let n = term.write_budgeted(rest, budget);
                        rest = &rest[n..];
                    }
                }
                assert_eq!(
                    outcome(&mut term),
                    expected,
                    "chunk {chunk}, budget {budget}"
                );
            }
        }
    }
}

// ---- 書きかけの扱い ----

fn row(term: &Terminal, y: usize) -> String {
    let s = term.screen();
    s.row(y)
        .cells()
        .iter()
        .map(|c| c.text())
        .collect::<String>()
}

#[test]
fn returned_count_includes_the_last_byte_of_a_sequence_that_is_still_writing() {
    let mut term = Terminal::new(3, 10);
    let input = b"a\x1b[6bZ";
    // 予算 5: `a`（バイトと字）と、REP の 4 バイトのうち 3 バイトまで
    let n = term.write_budgeted(input, 5);
    assert!(n < 5);
    assert!(!term.write_pending());
    // REP の最後のバイトを読んだら、字を書く前でも、そのバイトは処理済みに数える
    let n = n + term.write_budgeted(&input[n..5], 0);
    assert_eq!(n, 5);
    assert!(term.write_pending());
    assert_eq!(row(&term, 0).trim_end(), "a");
    // 残りがある間は、新しいバイトを読まない
    assert_eq!(term.write_budgeted(&input[5..], 0), 0);
    assert_eq!(row(&term, 0).trim_end(), "aa");
    // 空のバイト列でも続きを書ける
    while term.write_pending() {
        assert_eq!(term.write_budgeted(&[], 2), 0);
    }
    assert_eq!(row(&term, 0).trim_end(), "aaaaaaa");
    assert_eq!(term.write_budgeted(&input[5..], 100), 1);
    assert_eq!(row(&term, 0).trim_end(), "aaaaaaaZ");
}

#[test]
fn write_finishes_what_a_budgeted_write_left() {
    let mut term = Terminal::new(3, 10);
    assert_eq!(term.write_budgeted(b"a\x1b[6b", 0), 1);
    let n = 1 + term.write_budgeted(b"\x1b[6b", 4);
    assert_eq!(n, 5);
    assert!(term.write_pending());
    term.write(b"Z");
    assert!(!term.write_pending());
    assert_eq!(row(&term, 0).trim_end(), "aaaaaaaZ");
}

/// 仕事量の足し算は、あふれずに上限で止まる。`write` は、仕事量がどれだけ大きくても 1 回で書き切る。
#[test]
fn write_finishes_in_one_call_even_when_the_work_counter_is_full() {
    let mut term = Terminal::new(3, 10);
    term.state.work.add(u64::MAX - 1);
    term.state.charge(10);
    assert_eq!(term.work_spent(), u64::MAX);
    term.write(b"a\x1b[2000b\r\nZ");
    assert!(!term.write_pending());
    assert_eq!(row(&term, 2).trim_end(), "Z");
}

#[test]
fn reset_drops_what_is_left_to_write() {
    for input in [
        b"a\x1b[500b".as_slice(),
        b"\x1b]66;;abcdefgh\x07",
        b"\x1b]66;s=2;abcdefgh\x07",
    ] {
        let mut term = Terminal::new(3, 10);
        assert_eq!(drive_once(&mut term, input, 0), input.len());
        assert!(term.write_pending(), "{input:?}");
        term.reset();
        assert!(!term.write_pending());
        term.write(b"Z");
        assert_eq!(row(&term, 0).trim_end(), "Z");
    }
}

/// RIS（`ESC c`）のあとに書く字は、書きかけの字の続きのあとに書く（書きかけの間は次のバイトを読まない）。
/// RIS が置く古い行の片付けも、書き切るまでに済む。
#[test]
fn ris_after_a_repeat_finishes_everything() {
    let mut term = Terminal::new(3, 10);
    drive(&mut term, b"a\x1b[500b\x1bcZ", 3);
    assert!(!term.write_pending());
    assert_eq!(row(&term, 0).trim_end(), "Z");
}

/// 画面を作り直す操作（RIS・代替画面の出入り）は、まだ回収していない仕事量を減らさない。
/// 使っていない方のバッファに残った量も回収する。
#[test]
fn rebuilding_the_screen_keeps_the_work_not_yet_collected() {
    let mut screen = Screen::new(5, 10);
    let s = &mut screen;
    for c in "abcdefghijklmnopqrstuvwxyz".chars() {
        s.print(c);
    }
    let mut before = s.pending_work();
    assert!(before > 0);
    s.enter_alt_screen();
    for step in ["enter", "print", "leave", "enter again", "reset"] {
        match step {
            "print" => s.print('x'),
            "leave" => s.leave_alt_screen(),
            "enter again" => s.enter_alt_screen(),
            "reset" => s.reset(),
            _ => {}
        }
        let now = s.pending_work();
        assert!(now > before || step == "enter", "{step}: {before} -> {now}");
        assert!(now >= before);
        before = now;
    }
    // 主画面と代替画面の両方の分を取り出す
    assert_eq!(s.take_work(), before);
    assert_eq!(s.pending_work(), 0);
}

#[test]
fn resize_keeps_what_is_left_to_write() {
    let mut term = Terminal::new(3, 10);
    let input = b"a\x1b[14b";
    assert_eq!(drive_once(&mut term, input, 8), input.len());
    assert!(term.write_pending());
    term.resize(3, 20);
    term.write(b"");
    // 続きは新しい大きさの画面に書く
    assert_eq!(row(&term, 0).trim_end(), "aaaaaaaaaaaaaaa");
}

/// 入力を全部読むまで予算 `budget` で書く（書きかけの字は残す）。読んだバイト数を返す。
fn drive_once(term: &mut Terminal, input: &[u8], budget: u64) -> usize {
    let mut read = 0;
    while read < input.len() && !term.write_pending() {
        read += term.write_budgeted(&input[read..], budget);
    }
    read
}

#[test]
fn serialize_does_not_include_what_is_left_to_write() {
    let mut term = Terminal::new(3, 10);
    let input = b"a\x1b[6b";
    assert_eq!(drive_once(&mut term, input, 0), input.len());
    assert!(term.write_pending());
    let saved = term.serialize(1000);
    let mut restored = Terminal::new(3, 10);
    restored.write(&saved);
    assert!(!restored.write_pending());
    assert_eq!(row(&restored, 0), row(&term, 0));
}

/// 返事は、捨てるときも仕事量に数える（組み立ての手間はかかっているため）。
#[test]
fn replies_are_counted_as_work() {
    // 同じ長さで、答えを出さないシーケンス（DSR の知らない番号）との差が、答えの長さ
    let mut term = Terminal::new(3, 10);
    assert_eq!(term.write_budgeted(b"\x1b[9n", u64::MAX), 4);
    assert!(term.take_output().is_empty());
    let silent = term.work_spent();
    assert_eq!(term.write_budgeted(b"\x1b[5n", u64::MAX), 4);
    let reply = term.take_output();
    assert_eq!(reply, b"\x1b[0n");
    assert_eq!(term.work_spent(), silent + reply.len() as u64);
}

#[test]
fn replies_written_whole_are_counted_as_work() {
    // `replies_are_counted_as_work` は CSI への返答（DSR）で確かめる。こちらは OSC への返答（マウスポインターの
    // 形の問い合わせ）。同じ長さで答えを出さない、形を積む命令との差が、答えの長さ
    let mut term = Terminal::new(3, 10);
    assert_eq!(term.write_budgeted(b"\x1b]22;>text\x07", u64::MAX), 11);
    assert!(term.take_output().is_empty());
    let silent = term.work_spent();
    assert_eq!(term.write_budgeted(b"\x1b]22;?text\x07", u64::MAX), 11);
    let reply = term.take_output();
    assert!(reply.starts_with(b"\x1b]22;"), "{reply:?}");
    assert_eq!(term.work_spent(), silent + reply.len() as u64);
}

/// OSC の形の色の積み上げは、ほかの OSC と同じく、中身（番号だけ）の長さで仕事量を数える。
/// 仕事量は公開しないため、ここで確かめる。色の OSC のほかの動きは `tests/terminal/color.rs` にある。
#[test]
fn colour_stack_osc_work_counts_its_number_like_other_oscs() {
    let spent = |input: &[u8]| {
        let mut t = Terminal::new(3, 10);
        assert_eq!(t.write_budgeted(input, u64::MAX), input.len());
        t.work_spent()
    };
    // 39999 は型の無い OSC（何もしない）。中身の長さは同じ 5
    assert_eq!(spent(b"\x1b]30001\x07"), spent(b"\x1b]39999\x07"));
    assert_eq!(spent(b"\x1b]30101\x1b\\"), spent(b"\x1b]39999\x1b\\"));
    // 先頭の 0 も中身の長さに入る
    let zeros = "0".repeat(100_000);
    assert_eq!(
        spent(format!("\x1b]{zeros}30001\x07").as_bytes()),
        spent(format!("\x1b]{zeros}39999\x07").as_bytes())
    );
}

#[test]
fn list_replies_follow_the_reply_budget() {
    // 追加のカーソルの一覧の返事（[`crate::semantics::display::multi_cursor`]）が、返答の残り枠に収まる。枠の大きさは
    // 公開しないため、ここで確かめる
    let mut t = Terminal::new(50, 200);
    let fill = "\x1b[>1;4 q";
    t.write(fill.as_bytes());
    let query = "\x1b[>100 q".repeat(4096);
    t.write(query.as_bytes());
    let o = t.take_output();
    let input = fill.len() + query.len();
    assert!(
        o.len() <= REPLY_BUDGET_PER_BYTE * input + MAX_REPLY_BUDGET,
        "{}",
        o.len()
    );
    // 返事は丸ごと入るか、入らないか
    assert!(o.ends_with(b" q"));
    // 短い返事は、それでも入る
    t.write(b"\x1b[>101 q");
    assert_eq!(t.take_output(), b"\x1b[>101;30:0;40:0 q");
}
