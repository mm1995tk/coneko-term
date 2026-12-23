//! 画面の中の URL の検出。`http://` と `https://` で始まる URL を、画面の字から探す。
//!
//! 行の番号は [`super::selection`] と同じく、スクロールバックの一番古い行を 0 とした通し番号
//! （代替画面ではスクロールバックが無いので、画面の 0 行目が 0）。行の総数
//! （[`super::selection::total_rows`]）以上の行を渡されたら、URL は無いとして空を返す。
//!
//! 状態は持たず、`&Screen` を読むだけ。URL を開くかどうか、クリック、修飾キー、マウスを乗せた
//! URL の表示は呼ぶ側が決める。
//!
//! 検出の規則:
//!
//! - `http://`・`https://`（大文字小文字を区別しない）で始まり、直前が ASCII の英数字か `_` でない。
//!   続く字は ASCII の `0x21`〜`0x7e` から `<>"'` `` ` `` `\^{}|` を除いたもの。空白・ASCII 以外の字の
//!   手前で終わるので、日本語の文の中の URL も後ろの字を巻き込まない。
//! - 末尾の `.,;:!?*`、不完全なパーセント表記（`%` と、`%` + 16 進 1 桁）、対応する開きの無い
//!   `)`・`]` は外す。
//! - 折り返しでつながった行（論理行）は 1 つの並びとして探すので、折り返した URL は行ごとの区間に
//!   分かれた 1 つの URL になる。長い論理行は 64 行ずつの窓に分けて探す。
//! - シェルが入力を受けている行（OSC 133 で記録した行。[`Line::is_input`]）の区間は外す。区間が
//!   残らない URL は返さない。
//! - 複数のセルにまたがる字（OSC 66）は URL とは見なさず、1 セルにつき空白 1 つとして並べる。

use std::collections::HashSet;
use std::ops::Range;

use super::selection::total_rows;
use super::{Content, Line, Screen};

/// 1 つの窓（論理行を区切った行の並び）に使う行数の上限。
const MAX_LOGICAL_ROWS: usize = 64;

/// 論理行の先頭を探して戻る行数の上限。
const SEARCH_BACK: usize = 256;

/// URL が載っている 1 行ぶんの区間。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UrlSegment {
    /// 行（通し番号）。
    pub row: usize,
    /// 開始の列。
    pub start_col: usize,
    /// 終わりの列（含まない）。
    pub end_col: usize,
}

/// 見つけた URL。折り返した URL は、複数の行に区間が分かれる。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundUrl {
    /// URL の字。
    pub url: String,
    /// 行ごとの区間。行の順。
    pub segments: Vec<UrlSegment>,
}

fn line(screen: &Screen, row: usize) -> &Line {
    let sb = screen.scrollback_len();
    if row < sb {
        screen.scrollback_row(row)
    } else {
        screen.row(row - sb)
    }
}

/// `row` 行目を含む窓 `[最初の行, 最後の行の次)`。`row` が行の総数以上なら `None`。
///
/// 論理行の先頭が 256 行以内に見つかれば、その先頭から 64 行ずつ区切る。見つからないときだけ、
/// 通し番号の 64 の倍数で区切る。どの行から見ても同じ論理行の同じ区切りなら同じ窓になる。
fn window(screen: &Screen, row: usize) -> Option<Range<usize>> {
    let total = total_rows(screen);
    if row >= total {
        return None;
    }
    let wrapped = |r: usize| line(screen, r).is_wrapped();
    let mut start = row;
    while start > 0 && row - start < SEARCH_BACK && wrapped(start - 1) {
        start -= 1;
    }
    let base = if start == 0 || !wrapped(start - 1) {
        start
    } else {
        0
    };
    let chunk = base + (row - base) / MAX_LOGICAL_ROWS * MAX_LOGICAL_ROWS;
    let mut first = row;
    while first > chunk && wrapped(first - 1) {
        first -= 1;
    }
    let limit = total.min(chunk + MAX_LOGICAL_ROWS);
    let mut end = first;
    while end < limit {
        end += 1;
        if !wrapped(end - 1) {
            break;
        }
    }
    Some(first..end)
}

/// 字 1 つの位置 `(行, 開始の列, 終わりの列)`。
type CharPos = (usize, usize, usize);

/// 窓の行の字を左から並べる。
fn collect(screen: &Screen, rows: Range<usize>) -> (Vec<char>, Vec<CharPos>) {
    let mut text = Vec::new();
    let mut pos = Vec::new();
    for r in rows {
        for (x, cell) in line(screen, r).cells().iter().enumerate() {
            let width = usize::from(cell.width);
            match &cell.content {
                // OSC 66 の字は URL とは見なさない。四角の中のどのセルも空白 1 つ
                Content::Sized { .. } => {
                    text.push(' ');
                    pos.push((r, x, x + 1));
                }
                _ if width == 0 => {}
                Content::Char(c) => {
                    text.push(*c);
                    pos.push((r, x, x + width));
                }
                Content::Cluster(s) => {
                    for c in s.chars() {
                        text.push(c);
                        pos.push((r, x, x + width));
                    }
                }
                Content::Empty | Content::WideTail => {
                    text.push(' ');
                    pos.push((r, x, x + width));
                }
            }
        }
    }
    (text, pos)
}

fn is_url_char(c: char) -> bool {
    matches!(c, '!'..='~') && !"<>\"'`\\^{}|".contains(c)
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `text[i..]` が URL の始まりなら、`(https?:// の長さ, 一致の終わり)` を返す。
fn match_at(text: &[char], i: usize) -> Option<(usize, usize)> {
    if i > 0 && is_word_char(text[i - 1]) {
        return None;
    }
    let at = |k: usize| text.get(i + k).map(|c| c.to_ascii_lowercase());
    if (0..4).any(|k| at(k) != Some("http".as_bytes()[k] as char)) {
        return None;
    }
    let scheme = if at(4) == Some('s') { 5 } else { 4 };
    if (0..3).any(|k| at(scheme + k) != Some("://".as_bytes()[k] as char)) {
        return None;
    }
    let prefix = scheme + 3;
    let mut end = i + prefix;
    while end < text.len() && is_url_char(text[end]) {
        end += 1;
    }
    (end > i + prefix).then_some((prefix, end))
}

/// URL の末尾から外す字の数を除いた長さ。括弧の数は最初に 1 度だけ数える（URL の長さに比例する時間）。
fn trimmed_len(s: &[char]) -> usize {
    let count = |c: char| s.iter().filter(|&&x| x == c).count();
    let (open_paren, mut close_paren) = (count('('), count(')'));
    let (open_bracket, mut close_bracket) = (count('['), count(']'));
    let mut end = s.len();
    while end > 0 {
        let last = s[end - 1];
        if ".,;:!?*".contains(last) || last == '%' {
            // `%` は不完全なパーセント表記。zsh が改行で終わらない出力のあとに付ける行末の印も外れる
            end -= 1;
        } else if end >= 2 && s[end - 2] == '%' && last.is_ascii_hexdigit() {
            end -= 2;
        } else if last == ')' && close_paren > open_paren {
            close_paren -= 1;
            end -= 1;
        } else if last == ']' && close_bracket > open_bracket {
            close_bracket -= 1;
            end -= 1;
        } else {
            break;
        }
    }
    end
}

/// 窓の中の URL。入力行の区間は外す。
fn scan(screen: &Screen, rows: Range<usize>) -> Vec<FoundUrl> {
    let (text, pos) = collect(screen, rows);
    let mut found = Vec::new();
    let mut i = 0;
    while i < text.len() {
        let Some((prefix, end)) = match_at(&text, i) else {
            i += 1;
            continue;
        };
        // 次を探すのは、外す前の一致の終わりから
        let start = i;
        i = end;
        let len = trimmed_len(&text[start..end]);
        if len <= prefix {
            continue;
        }
        let mut segments: Vec<UrlSegment> = Vec::new();
        for &(row, col, end_col) in &pos[start..start + len] {
            match segments.last_mut() {
                Some(last) if last.row == row => last.end_col = end_col,
                _ => segments.push(UrlSegment {
                    row,
                    start_col: col,
                    end_col,
                }),
            }
        }
        segments.retain(|s| !line(screen, s.row).is_input());
        if !segments.is_empty() {
            found.push(FoundUrl {
                url: text[start..start + len].iter().collect(),
                segments,
            });
        }
    }
    found
}

/// `row` 行目を含む窓（論理行。長ければその 64 行の区切り）の URL。
pub fn urls_around(screen: &Screen, row: usize) -> Vec<FoundUrl> {
    window(screen, row)
        .map(|w| scan(screen, w))
        .unwrap_or_default()
}

/// `(row, col)` のセルにかかる URL。区間は URL 全体（折り返した先の行も含む）。
pub fn url_at(screen: &Screen, row: usize, col: usize) -> Option<FoundUrl> {
    urls_around(screen, row).into_iter().find(|u| {
        u.segments
            .iter()
            .any(|s| s.row == row && (s.start_col..s.end_col).contains(&col))
    })
}

/// 行の範囲 `rows`（見えている画面など）にかかる URL。区間は範囲の中の行だけに絞る。
///
/// 範囲は行の総数で切る。同じ URL は、入力行を除いた後の最初の区間の `(行, 開始の列)` で 1 つにする。
pub fn urls_in_rows(screen: &Screen, rows: Range<usize>) -> Vec<FoundUrl> {
    let total = total_rows(screen);
    let rows = rows.start.min(total)..rows.end.min(total);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut last: Option<Range<usize>> = None;
    for row in rows.clone() {
        let Some(w) = window(screen, row) else { break };
        // 同じ窓は同じ結果になるので、走査を飛ばす
        if last.as_ref() == Some(&w) {
            continue;
        }
        last = Some(w.clone());
        for u in scan(screen, w) {
            let key = (u.segments[0].row, u.segments[0].start_col);
            let segments: Vec<UrlSegment> = u
                .segments
                .into_iter()
                .filter(|s| rows.contains(&s.row))
                .collect();
            if segments.is_empty() || !seen.insert(key) {
                continue;
            }
            out.push(FoundUrl {
                url: u.url,
                segments,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::{Align, SizedBlock};

    /// 画面に字を書く。`\r\n` で区切った行を、改行（CR と LF）でつないで書く。スクロールバックは 1000 行。
    fn screen(rows: usize, cols: usize, input: &str) -> Screen {
        let mut s = Screen::with_scrollback(rows, cols, 1000);
        write(&mut s, input);
        s
    }

    /// `\r\n` で区切った行を、改行（CR と LF）でつないで、カーソルの位置から書く。
    fn write(s: &mut Screen, input: &str) {
        for (i, line) in input.split("\r\n").enumerate() {
            if i > 0 {
                s.carriage_return();
                s.index();
            }
            s.print_str(line);
        }
    }

    /// シェルが入力を受けている間に書く字。端末と同じく、字を 1 つ書くたびにその行に入力の印を付ける。
    fn write_input(s: &mut Screen, input: &str) {
        for c in input.chars() {
            s.print(c);
            s.mark_input();
        }
    }

    /// 大きさ `scale`、幅 `scale` セルの字（OSC 66 の `s=scale`）を書く。
    fn print_sized(s: &mut Screen, text: &str, scale: u8) {
        s.print_sized(SizedBlock {
            text: text.into(),
            cols: scale,
            scale,
            numerator: 0,
            denominator: 0,
            vertical: Align::default(),
            horizontal: Align::default(),
        });
    }

    fn seg(row: usize, start_col: usize, end_col: usize) -> UrlSegment {
        UrlSegment {
            row,
            start_col,
            end_col,
        }
    }

    /// 全部の行の URL の字。
    fn all(s: &Screen) -> Vec<String> {
        urls_in_rows(s, 0..total_rows(s))
            .into_iter()
            .map(|u| u.url)
            .collect()
    }

    #[test]
    fn finds_http_and_https_and_trims_punctuation() {
        let s = screen(
            5,
            60,
            "see https://example.com/a?b=1, and (http://x.org/p).\r\nftp://no.example xhttps://no HTTPS://UP.CASE",
        );
        let found = urls_in_rows(&s, 0..5);
        assert_eq!(
            found.iter().map(|u| u.url.as_str()).collect::<Vec<_>>(),
            [
                "https://example.com/a?b=1",
                "http://x.org/p",
                "HTTPS://UP.CASE"
            ]
        );
        assert_eq!(found[0].segments, [seg(0, 4, 29)]);
    }

    #[test]
    fn trims_unmatched_brackets_and_incomplete_percent_encoding() {
        let s = screen(
            10,
            80,
            "https://e.com/a(b)c))\r\nhttps://e.com/[x]]).\r\n(https://e.com/w_(1))\r\nhttps://e.com/%\r\nhttps://e.com/%2\r\nhttps://e.com/a%20%\r\nhttps://e.com/(a%)\r\nhttps://.\r\n",
        );
        assert_eq!(
            all(&s),
            [
                "https://e.com/a(b)c",
                "https://e.com/[x]",
                "https://e.com/w_(1)",
                "https://e.com/",
                "https://e.com/",
                "https://e.com/a%20",
                "https://e.com/(a%)",
            ]
        );
    }

    #[test]
    fn stops_at_non_ascii_and_counts_wide_cells() {
        let s = screen(3, 40, "日本https://a.b/pathを見て");
        let found = urls_in_rows(&s, 0..3);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].url, "https://a.b/path");
        // 全角の字は 2 列ずつ
        assert_eq!(found[0].segments, [seg(0, 4, 20)]);
    }

    #[test]
    fn a_combining_mark_ends_the_url_after_its_cell() {
        let s = screen(3, 40, "https://a.be\u{301}x");
        let found = urls_in_rows(&s, 0..3);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].url, "https://a.be");
        assert_eq!(found[0].segments, [seg(0, 0, 12)]);
    }

    #[test]
    fn a_wrapped_url_has_a_segment_per_row() {
        let s = screen(5, 10, "https://example.com/abc");
        let expected = vec![FoundUrl {
            url: "https://example.com/abc".into(),
            segments: vec![seg(0, 0, 10), seg(1, 0, 10), seg(2, 0, 3)],
        }];
        assert_eq!(urls_around(&s, 1), expected);
        assert_eq!(url_at(&s, 2, 1), expected.into_iter().next());
        assert_eq!(url_at(&s, 2, 3), None);
        // 範囲で絞ると、範囲の中の行の区間だけ
        assert_eq!(urls_in_rows(&s, 1..2)[0].segments, [seg(1, 0, 10)]);
    }

    #[test]
    fn finds_urls_in_the_scrollback() {
        let s = screen(3, 30, "https://sb.example/1\r\nx\r\ny\r\nz\r\nw");
        assert_eq!(s.scrollback_len(), 2);
        assert_eq!(url_at(&s, 0, 3).unwrap().url, "https://sb.example/1");
        assert_eq!(all(&s), ["https://sb.example/1"]);
    }

    #[test]
    fn input_rows_are_left_out() {
        // プロンプト（OSC 133 の A・B のあと）で打った行、出力（C のあと）の行、次のプロンプトで打った行
        let mut s = Screen::with_scrollback(12, 10, 1000);
        write_input(&mut s, "$ https://example.com/abc");
        write(&mut s, "\r\nhttps://example.com/x\r\n");
        s.mark_prompt_start();
        write_input(&mut s, "$ curl https://t.example");
        assert!(s.row(0).is_input());
        assert_eq!(all(&s), ["https://example.com/x"]);
        assert_eq!(url_at(&s, 0, 4), None);
    }

    #[test]
    fn a_long_tail_of_brackets_is_trimmed_quickly() {
        let s = screen(
            40,
            1000,
            &format!("https://example.com/{}", ").".repeat(15000)),
        );
        assert_eq!(all(&s), ["https://example.com/"]);
    }

    #[test]
    fn a_sized_character_is_not_part_of_a_url() {
        let mut s = screen(3, 30, "https://ab");
        print_sized(&mut s, "X", 2);
        write(&mut s, "cd");
        assert!(s.row(0).cells()[10].is_sized());
        assert_eq!(all(&s), ["https://ab"]);
        // 高さ 2 の字の 2 段目の行: 四角の下半分の左右の字はつながらない
        let mut s = screen(4, 20, "0123456789");
        print_sized(&mut s, "X", 2);
        s.set_cursor(0, 1);
        write(&mut s, "https://ab");
        s.set_cursor(12, 1);
        write(&mut s, "cd");
        assert!(s.row(1).cells()[10].is_sized());
        let found = urls_in_rows(&s, 0..4);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].url, "https://ab");
        assert_eq!(found[0].segments, [seg(1, 0, 10)]);
    }

    #[test]
    fn a_long_logical_line_is_split_from_its_head() {
        // 10 行目から始まる 100 行の論理行。窓は 10〜73 行目と 74〜109 行目なので、
        // 64 行目をまたぐ URL は切れない
        let s = screen(
            120,
            10,
            &format!(
                "{}{} https://example.com/abcdefghij {}",
                "l\r\n".repeat(10),
                "a".repeat(535),
                "a".repeat(433)
            ),
        );
        let segments = vec![
            seg(63, 6, 10),
            seg(64, 0, 10),
            seg(65, 0, 10),
            seg(66, 0, 6),
        ];
        for row in [63, 64, 66] {
            let u = url_at(&s, row, 0).or_else(|| url_at(&s, row, 7)).unwrap();
            assert_eq!(u.url, "https://example.com/abcdefghij");
            assert_eq!(u.segments, segments);
        }
        assert_eq!(window(&s, 73), Some(10..74));
        assert_eq!(window(&s, 74), Some(74..110));
    }

    #[test]
    fn a_logical_line_whose_head_is_too_far_is_split_at_multiples_of_64() {
        // 5 行目から始まる 300 行の論理行
        let s = screen(
            40,
            10,
            &format!("{}{}", "l\r\n".repeat(5), "a".repeat(3000)),
        );
        // 256 行以内に先頭がある行は、先頭から 64 行ずつ
        assert_eq!(window(&s, 260), Some(197..261));
        assert_eq!(window(&s, 261), Some(261..305));
        // 見つからない行は、通し番号の 64 の倍数で区切る
        assert_eq!(window(&s, 262), Some(256..305));
        assert_eq!(window(&s, 300), Some(256..305));
    }

    #[test]
    fn urls_in_rows_neither_misses_nor_repeats_overlapping_windows() {
        let tokens: String = (0..220).map(|i| format!(" https://u{i}/")).collect();
        let s = screen(40, 10, &format!("{}{tokens}\r\nend", "l\r\n".repeat(5)));
        let found = urls_in_rows(&s, 190..310);
        let mut keys: Vec<_> = found
            .iter()
            .map(|u| (u.segments[0].row, u.segments[0].start_col))
            .collect();
        let n = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), n);
        // 256〜260 行目は 2 つの窓に入るが、1 度だけ
        for i in 0..220 {
            let url = format!("https://u{i}/");
            assert!(found.iter().filter(|u| u.url == url).count() <= 1, "{url}");
        }
        for i in [183, 184, 200, 219] {
            let url = format!("https://u{i}/");
            assert_eq!(found.iter().filter(|u| u.url == url).count(), 1, "{url}");
        }
    }

    #[test]
    fn rows_past_the_end_have_no_urls() {
        let s = screen(3, 20, "https://a.example");
        let total = total_rows(&s);
        assert!(urls_around(&s, total).is_empty());
        assert!(urls_around(&s, total + 100).is_empty());
        assert_eq!(url_at(&s, total, 0), None);
        assert_eq!(url_at(&s, usize::MAX, 0), None);
        assert_eq!(urls_in_rows(&s, 0..total + 100), urls_in_rows(&s, 0..total));
        assert!(urls_in_rows(&s, total + 1..total + 5).is_empty());
    }
}
