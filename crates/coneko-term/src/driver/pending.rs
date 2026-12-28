//! 次の書き込みに持ち越す処理。分けて届いた入力を読む構文解析の状態は命令の読み取り（`Decoder`）が持ち、
//! ここは命令を実行したあとに残った仕事だけを持つ。残りの型と、1 歩進める関数は、その命令のプロトコルが持つ。

use super::dispatch::clipboard_output;
use super::outbox::sink;
use super::State;
use crate::semantics::display::text::{print, text_sizing};
use crate::semantics::display::{editing, graphics};
use crate::semantics::external::clipboard;
use crate::terminal::screen::{Feed, Released};

/// 1 つのシーケンスがする仕事のうち、まだしていない分。字をたくさん書くシーケンス（REP・OSC 66）と、
/// 行をたくさん送る画像の配置と、画面から行を外すシーケンス（ED 3・RIS）と、分けて届いたデータを 1 つにまとめる
/// シーケンス（OSC 5522・画像の分割送信）は、その場ではせずに残りを返す。それをここへ置き、
/// 書き込みの繰り返しが 1 歩ずつ進める。
/// 残りがある間は、新しいバイトを読まない（だから、どこで区切っても最後の画面は同じになる）。
#[derive(Debug)]
pub(super) enum Pending {
    /// REP の字。
    Repeat(print::Repeat),
    /// OSC 66 の字。
    SizedText(text_sizing::Rest),
    /// 画像の配置のあとの行送り。
    Feed(Feed),
    /// スクロールバックを消す（ED 3）・RIS で画面から外した行の解放。
    Release(Released),
    /// OSC 5522 の終わりのパケットのあとの、書き込みの組み立ての残り。
    Clipboard(Box<clipboard::Finishing>),
    /// 画像の分割送信の終わりの塊のあとの、画像にする処理の残り。
    Image(Box<graphics::Finishing>),
}

impl State {
    /// 持ち越しがあれば 1 歩ぶん進めて真を返す（REP とふつうの字は 1 字、大きさを変えた字は四角 1 つ、
    /// 行送りはカーソルを下げるか範囲の高さまで送る、外した行は画面のセルの数ほど解放する、クリップボードの組み立ては
    /// 塊 1 つか名前 1 つ、画像のデータは塊 1 つ）。無ければ偽。
    #[inline]
    pub(super) fn resume_step(&mut self) -> bool {
        let Some(pending) = &mut self.pending else {
            return false;
        };
        let t = &mut self.terminal;
        let more = match pending {
            Pending::Repeat(rest) => print::repeat_step(&mut t.screen, rest),
            Pending::SizedText(rest) => {
                text_sizing::step(&mut t.last_char, &t.shell_input, &mut t.screen, rest)
            }
            Pending::Feed(rest) => graphics::feed_step(&mut t.screen, rest),
            Pending::Release(rest) => editing::release_step(&mut t.screen, rest),
            Pending::Clipboard(rest) => {
                let (work, result) = rest.step();
                self.work.charge(work);
                if let Some(result) = result {
                    let Some(Pending::Clipboard(rest)) = self.pending.take() else {
                        unreachable!("the clipboard write is left");
                    };
                    let output = clipboard::finish(&mut self.clipboard, *rest, result);
                    // 組み立ての残りから、また残りが出ることは無い
                    let _ = clipboard_output(sink!(self), output);
                }
                return true;
            }
            Pending::Image(rest) => {
                let (work, done) = rest.step();
                self.work.charge(work);
                if done {
                    let Some(Pending::Image(rest)) = self.pending.take() else {
                        unreachable!("the image upload is left");
                    };
                    let output = graphics::finish_upload(
                        &mut t.images,
                        &mut self.graphics_upload,
                        &mut t.screen,
                        *rest,
                    );
                    self.graphics_output(output);
                }
                return true;
            }
        };
        if !more {
            self.pending = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    //! カーソルを下げる画像の配置（kitty graphics の `a=p`・`a=T`）の行送り。

    use super::Pending;
    use crate::driver::Terminal;
    use crate::terminal::screen::Screen;

    const IMAGE: &[u8] = b"\x1b_Ga=t,f=32,s=1,v=1,i=1,q=2;AAAAAA==\x1b\\";

    fn place(cols: usize, rows: usize) -> Vec<u8> {
        format!("\x1b_Ga=p,i=1,c={cols},r={rows},q=2\x1b\\").into_bytes()
    }

    /// 同じ配置を、カーソルを動かさずに置いてから、IND を `rows - 1` 回して、カーソルを `cols` 右へ。
    fn place_then_index(cols: usize, rows: usize) -> Vec<u8> {
        let mut v = format!("\x1b_Ga=p,i=1,c={cols},r={rows},C=1,q=2\x1b\\").into_bytes();
        v.extend(b"\x1bD".repeat(rows - 1));
        v.extend(format!("\x1b[{cols}C").into_bytes());
        v
    }

    fn term(rows: usize, cols: usize, scrollback: usize) -> Terminal {
        let mut t = Terminal::with_screen(Screen::with_scrollback(rows, cols, scrollback));
        t.write(IMAGE);
        for i in 0..rows + 3 {
            t.write(format!("line {i}\r\n").as_bytes());
        }
        t.write("\x1b]66;s=2;W\x07あ".as_bytes());
        t
    }

    /// 画面とスクロールバック（配置を含む）・捨てた行の数・カーソル。
    fn outcome(t: &Terminal) -> (Vec<u8>, u64, (usize, usize, bool), bool) {
        let s = t.screen();
        let c = s.cursor();
        (
            t.serialize(usize::MAX),
            s.scrollback_trimmed(),
            (c.x, c.y, c.pending_wrap),
            t.write_pending(),
        )
    }

    /// 配置を読み終えた所（ST の ESC）で止める（行送りは残す）。ST の残りの 1 バイトは、
    /// [`step`] と [`finish`] が渡す。
    fn start_placing(t: &mut Terminal, input: &[u8]) {
        assert!(input.ends_with(b"\x1b\\"));
        let (head, last) = input.split_at(input.len() - 2);
        t.write(head);
        assert_eq!(t.write_budgeted(last, 0), 1);
        assert!(t.write_pending());
    }

    /// 残りを 1 歩進める（ST の残りは、残りが無くなるまで読まれない）。
    fn step(t: &mut Terminal) {
        if !t.write_pending() {
            return;
        }
        assert_eq!(t.write_budgeted(b"\\", 0), 0);
    }

    fn finish(t: &mut Terminal) {
        t.write(b"\\");
        assert!(!t.write_pending());
    }

    fn write_all(t: &mut Terminal, input: &[u8], budget: u64) {
        let mut rest = input;
        while !rest.is_empty() || t.write_pending() {
            let n = t.write_budgeted(rest, budget);
            rest = &rest[n..];
        }
    }

    #[test]
    fn placement_feeds_lines_like_index() {
        for (rows, cols, scrollback) in [(6, 10, 0), (6, 10, 3), (6, 10, 40), (12, 20, 1000)] {
            for region in [
                "",
                "\x1b[2;5r\x1b[4;3H",
                "\x1b[1;4r\x1b[2;3H",
                "\x1b[2;4r\x1b[6;2H",
            ] {
                for r in [1, 2, rows - 1, rows, rows + 1, rows + scrollback + 2, 3000] {
                    let mut expected = term(rows, cols, scrollback);
                    expected.write(region.as_bytes());
                    expected.write(&place_then_index(2, r));
                    for budget in [0, 50, u64::MAX] {
                        let mut t = term(rows, cols, scrollback);
                        t.write(region.as_bytes());
                        write_all(&mut t, &place(2, r), budget);
                        assert_eq!(
                            outcome(&t),
                            outcome(&expected),
                            "{rows}x{cols}, scrollback {scrollback}, region {region:?}, r {r}, budget {budget}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn each_step_of_a_placement_feed_is_bounded_by_the_screen() {
        for scrollback in [0, 5, 1000, 100_000] {
            let mut t = term(6, 10, scrollback);
            t.write(b"\x1b[6;1H");
            start_placing(&mut t, &place(1, 10_000));
            let mut steps = 0;
            while t.write_pending() {
                step(&mut t);
                assert!(t.work_spent() <= 2 * 6 * 10 + 1024, "{}", t.work_spent());
                steps += 1;
            }
            assert!(steps <= 10, "scrollback {scrollback}: {steps} steps");
            finish(&mut t);
        }
    }

    /// 途中で大きさを変えたら、残りは、新しい大きさの画面で IND を残りの回数したのと同じ。
    #[test]
    fn resize_in_the_middle_feeds_the_rest_on_the_new_screen() {
        let mut checked = 0;
        let full = "x\r\n".repeat(150);
        for (region, scrollback) in [
            ("", 5),
            ("", 1000),
            (full.as_str(), 100),
            ("\x1b[1;4r\x1b[4;1H", 5),
            ("\x1b[2;5r\x1b[5;1H", 0),
        ] {
            for (rows, cols) in [(4, 10), (9, 10), (6, 7), (10, 14)] {
                for stop in [1, 2, 4, 10] {
                    let start = |t: &mut Terminal| {
                        t.write(region.as_bytes());
                        start_placing(t, &place(3, 200));
                        for _ in 0..stop {
                            step(t);
                        }
                    };
                    let mut a = term(8, 12, scrollback);
                    start(&mut a);
                    let mut b = term(8, 12, scrollback);
                    start(&mut b);
                    let Some(Pending::Feed(feed)) = b.state.pending.take() else {
                        // 打ち切りまで送り終えた
                        assert!(!a.write_pending());
                        continue;
                    };
                    checked += 1;
                    a.resize(rows, cols);
                    finish(&mut a);
                    b.resize(rows, cols);
                    finish(&mut b);
                    b.write(&b"\x1bD".repeat(feed.left));
                    assert_eq!(
                        outcome(&a),
                        outcome(&b),
                        "region {region:?}, scrollback {scrollback}, {rows}x{cols}, after {stop} steps"
                    );
                }
            }
        }
        assert!(checked >= 28, "{checked}");
    }

    #[test]
    fn reset_drops_the_lines_left_to_feed() {
        let mut t = term(6, 10, 100);
        start_placing(&mut t, &place(1, 500));
        t.reset();
        assert!(!t.write_pending());
    }

    /// 配置 1 つの仕事量の合計は、画面とスクロールバックの大きさで決まり、配置の行数では増えない。
    #[test]
    fn work_of_one_placement_does_not_grow_with_its_rows() {
        let total = |r: usize| {
            let mut t = term(24, 80, 100);
            t.write(&place(1, r));
            t.work_spent()
        };
        let (half, full) = (total(5000), total(10_000));
        assert!(full <= half + 64, "{half} -> {full}");
        // 送る行（画面とスクロールバック）ぶん
        assert!(full < (24 + 100) as u64 * 80, "{full}");
    }

    /// 行の字と折り返しの印。
    type Lines = Vec<(String, bool)>;

    /// 画面とスクロールバックの全部の行の字・折り返し・配置の行。
    fn lines_and_placements(t: &Terminal) -> (Lines, Vec<(i64, u32)>) {
        let s = t.screen();
        let text = |l: &crate::terminal::screen::Line| {
            let s: String = l.cells().iter().map(|c| c.text()).collect();
            (s, l.is_wrapped())
        };
        let mut lines: Vec<_> = (0..s.scrollback_len())
            .map(|i| text(s.scrollback_row(i)))
            .collect();
        lines.extend((0..s.rows()).map(|y| text(s.row(y))));
        let placed = t
            .placements()
            .iter()
            .map(|p| (p.row, p.placement.image_id))
            .collect();
        (lines, placed)
    }

    /// 配置の行送りのあと、続けて何をしても、IND を同じ回数したのと同じ結果になる。
    #[test]
    fn operations_after_a_placement_feed_match_index() {
        let full = "x\r\n".repeat(60);
        // 範囲の下端の行が折り返している
        let wrapped_bottom = "\x1b[2J\x1b[1;1Hwrapping text that goes on\x1b[1;2r\x1b[2;1H";
        let setups = ["", full.as_str(), wrapped_bottom];
        let follow_ups: [&[u8]; 13] = [
            b"",
            b"more\r\nlines\r\n",
            b"\x1b[3+T",
            b"\x1b[22J",
            b"\x1b[3J",
            b"\x1b_Ga=p,i=1,c=2,r=30,q=2\x1b\\after",
            b"\x1b[r\x1b[8;1H\x1b_Ga=p,i=1,c=2,r=30,q=2\x1b\\",
            b"\x1bc",
            b"\x1b[?1049h\x1b[?1049l",
            b"\x1b[5S\x1b[5T",
            b"\x1b]66;s=2;Z\x07\r\n\r\n",
            b"\x1b#8",
            // 画面の一番上の行にプロンプトを描く（組み直しで、プロンプトから下を描き直しに残す）
            b"\x1b]133;C\x07\x1b[1;1H\x1b]133;A\x07$ \x1b]133;B\x07",
        ];
        let sizes = [(8, 12), (8, 30), (8, 5), (14, 12), (3, 12), (3, 6)];
        let mut gaps_seen = 0;
        for scrollback in [3, 40, 1000] {
            for setup in setups {
                for r in [9, 30, 200] {
                    let make = |feed: bool| {
                        let mut t = term(8, 12, scrollback);
                        t.write(setup.as_bytes());
                        t.write(b"\x1b_Ga=t,f=32,s=1,v=1,i=1,q=2;AAAAAA==\x1b\\");
                        if feed {
                            write_all(&mut t, &place(2, r), 64);
                        } else {
                            t.write(&place_then_index(2, r));
                        }
                        t
                    };
                    gaps_seen += make(true).state.terminal.screen.buffers().main.gap_count();
                    for follow in follow_ups {
                        for &(rows, cols) in &sizes {
                            let mut a = make(true);
                            let mut b = make(false);
                            for t in [&mut a, &mut b] {
                                t.write(follow);
                                t.resize(rows, cols);
                            }
                            let what = format!(
                                "scrollback {scrollback}, setup {setup:?}, r {r}, then {:?}, {rows}x{cols}",
                                String::from_utf8_lossy(follow)
                            );
                            assert_eq!(outcome(&a), outcome(&b), "{what}");
                            assert_eq!(
                                lines_and_placements(&a),
                                lines_and_placements(&b),
                                "{what}"
                            );
                            assert_eq!(a.screen().dirty_rows(), b.screen().dirty_rows(), "{what}");
                        }
                    }
                }
            }
        }
        assert!(gaps_seen > 0);
    }

    /// 配置 1 つの仕事量の合計は、スクロールバックの上限でも増えない。
    #[test]
    fn work_of_one_placement_does_not_grow_with_the_scrollback() {
        let total = |scrollback: usize, before: &[u8]| {
            let mut t = term(24, 80, scrollback);
            t.write(before);
            t.write(&place(1, 10_000));
            t.work_spent()
        };
        let screen = (24 * 80) as u64;
        for before in [&b""[..], &place(1, 10_000)] {
            let small = total(1000, before);
            let large = total(100_000, before);
            assert!(large <= small + 64, "{small} -> {large}");
            assert!(large < screen, "{large}");
        }
    }
}
