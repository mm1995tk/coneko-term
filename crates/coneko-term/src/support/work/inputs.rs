//! 予算つきの書き込みのテストと、重さを測る道具（`bench`）が使う入力。
//!
//! 仕事の重さが入力の長さに比例しない入力を、種類ごとに集めてある。

use crate::screen::Screen;
use crate::terminal::Terminal;

/// 画面の大きさと、スクロールバックの行数。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Dims {
    pub rows: usize,
    pub cols: usize,
    pub scrollback: usize,
}

impl Dims {
    pub(crate) fn terminal(self) -> Terminal {
        Terminal::with_screen(Screen::with_scrollback(
            self.rows,
            self.cols,
            self.scrollback,
        ))
    }
}

/// 入力 1 つ。`setup` を先に（`write` で）書いてから、`unit` を `count` 回並べたものを測る。
/// テストは、速く終わるように `unit` を少ない回数だけ並べる。
pub(crate) struct Case {
    pub name: &'static str,
    pub setup: Vec<u8>,
    pub unit: Vec<u8>,
    pub count: usize,
}

impl Case {
    /// `unit` を、多くても `max` 回並べた入力。
    pub(crate) fn input(&self, max: usize) -> Vec<u8> {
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
pub(crate) fn plain_text(total: usize) -> Vec<u8> {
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

/// OSC 66 の字（`meta` はメタデータ、`n` は字の数）。
fn osc66(meta: &str, n: usize) -> Vec<u8> {
    let mut out = format!("\x1b]66;{meta};").into_bytes();
    out.extend(std::iter::repeat_n(b'a', n));
    out.extend_from_slice(b"\x1b\\");
    out
}

/// 字を書く歩み（残りを書く歩みを含む）と改行だけでできた入力。1 歩の重さが、画面の行数と桁数で
/// 決まる（スクロールバックの行数や、溜めた文字列の長さに比例しない）。
pub(crate) fn text_cases(d: Dims) -> Vec<Case> {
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
/// スクロールバックのセルの数で決まる。
pub(crate) fn screen_cases(d: Dims) -> Vec<Case> {
    let full = fill_scrollback(d);
    let reset_after_text = {
        let mut unit = full.clone();
        unit.extend_from_slice(b"\x1bc");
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
        case("reset after text", b"", &reset_after_text, 1),
        case("insert cells", &full, b"\x1b[H\x1b[250@", 4 << 10),
        case("delete cells", &full, b"\x1b[H\x1b[250P", 4 << 10),
        case("erase cells", &full, b"\x1b[H\x1b[999X", 4 << 10),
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
pub(crate) fn list_cases() -> Vec<Case> {
    let images = many_images(4096);
    let placed = {
        let mut v = many_images(64);
        for i in 0..4096u32 {
            v.extend(format!("\x1b_Ga=p,i={},c=1,r=1,C=1,q=2\x1b\\", i % 64 + 1).into_bytes());
        }
        v
    };
    let new_ids: Vec<u8> = (5000..5256).flat_map(image).collect();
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
    ]
}

/// 文字列を終えるバイト 1 つで、溜めた文字列の全部を読み解く入力。文字列 1 つの長さは `len` バイトほど。
/// 1 歩の重さが、文字列 1 つの長さで決まる（分けて送る画像では、塊 1 つの長さ。全部の塊の合計ではない）。
pub(crate) fn string_cases(len: usize) -> Vec<Case> {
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
    vec![
        case("long title", b"", &long(b"\x1b]2;", len), 1),
        case(
            "long image",
            b"",
            &long(b"\x1b_Ga=t,f=100,i=1,q=2;", len),
            1,
        ),
        case("image in chunks", b"", &chunks, 1),
    ]
}

pub(crate) fn all(d: Dims) -> Vec<Case> {
    let mut v = text_cases(d);
    v.extend(screen_cases(d));
    v.extend(list_cases());
    v.extend(string_cases(2 << 20));
    v
}
