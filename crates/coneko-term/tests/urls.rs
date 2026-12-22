//! URL の検出（`coneko_term::screen::urls`）を、公開 API の [`Terminal::write`] から確かめる結合テスト。
//!
//! 入力と期待値は、ブラウザー側のテスト `test/urls.test.ts` の `getVisibleUrls` と同じにしてある。
//! ネイティブのアプリとブラウザーで、同じ入力に同じ URL と区間が出ることを照合する。

use coneko_term::screen::selection::total_rows;
use coneko_term::screen::urls::{url_at, urls_in_rows, FoundUrl, UrlSegment};
use coneko_term::screen::Screen;
use coneko_term::Terminal;

const PROMPT: &str = "\x1b]133;A\x07$ \x1b]133;B\x07";
const OUTPUT: &str = "\x1b]133;C\x07";

fn term(rows: usize, cols: usize, input: &str) -> Terminal {
    let mut t = Terminal::new(rows, cols);
    t.write(input.as_bytes());
    t
}

/// 見えている画面（スクロールバックの下）の URL。行は画面の相対位置に直す。
fn visible(s: &Screen) -> Vec<FoundUrl> {
    let base = s.scrollback_len();
    urls_in_rows(s, base..base + s.rows())
        .into_iter()
        .map(|mut u| {
            for seg in &mut u.segments {
                seg.row -= base;
            }
            u
        })
        .collect()
}

fn urls(t: &Terminal) -> Vec<String> {
    visible(t.screen()).into_iter().map(|u| u.url).collect()
}

fn seg(row: usize, start_col: usize, end_col: usize) -> UrlSegment {
    UrlSegment {
        row,
        start_col,
        end_col,
    }
}

#[test]
fn finds_http_and_https_and_trims_trailing_punctuation() {
    let t = term(
        5,
        60,
        "see https://example.com/a?b=1, and (http://x.org/p).\r\nftp://no.example\r\n",
    );
    let found = visible(t.screen());
    assert_eq!(urls(&t), ["https://example.com/a?b=1", "http://x.org/p"]);
    assert_eq!(found[0].segments, [seg(0, 4, 29)]);
}

#[test]
fn stops_at_non_ascii_text() {
    let t = term(3, 60, "https://example.com/pathを見て");
    assert_eq!(urls(&t), ["https://example.com/path"]);
}

#[test]
fn a_wrapped_url_is_one_url_with_a_segment_per_row() {
    let t = term(5, 10, "https://example.com/abc");
    let found = visible(t.screen());
    assert_eq!(found.len(), 1);
    assert_eq!(
        found[0].segments,
        [seg(0, 0, 10), seg(1, 0, 10), seg(2, 0, 3)]
    );
    // どの行のセルから引いても、URL 全体
    assert_eq!(url_at(t.screen(), 1, 4).unwrap().segments.len(), 3);
}

#[test]
fn a_hard_newline_ends_the_url() {
    let t = term(5, 10, "https://a.b\r\nc.d");
    assert_eq!(urls(&t), ["https://a.b"]);
}

#[test]
fn a_url_deep_in_a_logical_line_longer_than_64_rows_is_found() {
    let t = term(80, 10, &format!("{} https://a.b/c", "x".repeat(700)));
    assert_eq!(urls(&t), ["https://a.b/c"]);
    assert!(url_at(t.screen(), 70, 2).is_some());
}

#[test]
fn a_short_wrapped_url_across_row_63_is_not_cut() {
    let t = term(
        80,
        10,
        &format!("{}https://example.com/abc", "\r\n".repeat(63)),
    );
    let found = visible(t.screen());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].url, "https://example.com/abc");
    assert_eq!(found[0].segments.len(), 3);
}

#[test]
fn prompt_lines_are_left_out_and_output_lines_are_not() {
    let mut t = term(
        6,
        60,
        &format!("{PROMPT}echo https://typed.example\r\n{OUTPUT}"),
    );
    t.write(format!("https://out.example\r\n\x1b]133;D;0\x07{PROMPT}").as_bytes());
    t.write(b"curl https://typing.example");
    assert_eq!(urls(&t), ["https://out.example"]);
    assert_eq!(url_at(t.screen(), 0, 10), None);
    assert_eq!(url_at(t.screen(), 2, 12), None);
    assert_eq!(url_at(t.screen(), 1, 3).unwrap().segments, [seg(1, 0, 19)]);
}

#[test]
fn a_multi_line_command_and_a_wrapped_prompt_line_are_left_out() {
    let mut t = term(
        6,
        10,
        &format!("{PROMPT}https://example.com/abc\r\n> https://b.example"),
    );
    assert!(urls(&t).is_empty());
    t.write(format!("\r\n{OUTPUT}https://example.com/x").as_bytes());
    assert_eq!(urls(&t).len(), 1);
}

#[test]
fn the_prompt_mark_is_kept_when_the_screen_is_resized() {
    let mut t = term(
        4,
        40,
        &format!("{PROMPT}https://a.example/long/path\r\n{OUTPUT}"),
    );
    t.resize(4, 10);
    assert!(urls(&t).is_empty());
}

#[test]
fn without_osc_133_every_line_has_urls() {
    let t = term(3, 40, "$ echo https://example.com");
    assert!(url_at(t.screen(), 0, 10).is_some());
}

#[test]
fn drops_an_incomplete_percent_encoding_at_the_end() {
    let t = term(
        10,
        60,
        "https://example.com/%\r\nhttps://example.com/%2\r\nhttps://example.com/a%20b\r\nhttps://example.com/%.\r\nhttps://example.com/(a%)\r\nhttps://example.com/a%20%\r\n",
    );
    assert_eq!(
        urls(&t),
        [
            "https://example.com/",
            "https://example.com/",
            "https://example.com/a%20b",
            "https://example.com/",
            "https://example.com/(a%)",
            "https://example.com/a%20",
        ]
    );
}

#[test]
fn unmatched_closing_brackets_are_trimmed_and_matched_ones_are_kept() {
    let t = term(
        10,
        80,
        "https://example.com/a(b)c))\r\nhttps://example.com/[x]]).\r\n(https://example.com/w_(1))\r\n",
    );
    assert_eq!(
        urls(&t),
        [
            "https://example.com/a(b)c",
            "https://example.com/[x]",
            "https://example.com/w_(1)",
        ]
    );
}

#[test]
fn a_long_tail_of_brackets_and_punctuation_is_trimmed() {
    let t = term(
        40,
        1000,
        &format!("https://example.com/{}", ").".repeat(15000)),
    );
    assert_eq!(urls(&t), ["https://example.com/"]);
}

/// マウスを画面の下のほうの URL に置いたまま行数を減らすと、ホストは古い行の番号で引くことがある。
#[test]
fn rows_past_the_end_after_a_shrink_have_no_urls() {
    let mut t = term(10, 40, &format!("{}https://example.com", "\r\n".repeat(9)));
    assert!(url_at(t.screen(), 9, 3).is_some());
    t.resize(3, 40);
    let total = total_rows(t.screen());
    assert!(url_at(t.screen(), total + 5, 3).is_none());
    assert_eq!(
        urls_in_rows(t.screen(), 0..total + 20),
        urls_in_rows(t.screen(), 0..total)
    );
}
