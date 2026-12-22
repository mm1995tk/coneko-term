//! 書き込み 1 回（[`super::Terminal::write_budgeted`] か [`super::Terminal::write`]）で使った仕事量の計器。
//!
//! 数え方の規則（何をいくつと数えるか）は [`crate::work`] と、画面・画像の側にある。計器は、足すことと
//! 予算に届いたかを見ることだけをする。自動応答に使えるバイト数（返答の残り枠）は別の量で、出口
//! （[`super::outbox::Outbox`]）が持つ。

/// 今の書き込みで使った仕事量。書き込みの初めに 0 にする。画面を作り直しても消えない。
#[derive(Debug, Default)]
pub(super) struct WorkMeter {
    spent: u64,
}

impl WorkMeter {
    /// 書き込みの初めに 0 にする。
    pub(super) fn start(&mut self) {
        self.spent = 0;
    }

    /// `n` を足す。あふれず、上限で止まる。
    pub(super) fn charge(&mut self, n: usize) {
        self.add(n as u64);
    }

    /// 回収した量 `n` を足す。あふれず、上限で止まる。
    pub(super) fn add(&mut self, n: u64) {
        self.spent = self.spent.saturating_add(n);
    }

    /// 予算に届いたか。`budget` が `None`（予算なし）なら、いつも偽。
    pub(super) fn reached(&self, budget: Option<u64>) -> bool {
        budget.is_some_and(|budget| self.spent >= budget)
    }

    /// 今の（直前の）書き込みで使った仕事量。
    #[cfg(test)]
    pub(super) fn spent(&self) -> u64 {
        self.spent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_budget_is_reached_from_the_start() {
        let mut m = WorkMeter::default();
        m.start();
        assert!(m.reached(Some(0)));
        assert!(!m.reached(Some(1)));
        m.charge(1);
        assert!(m.reached(Some(1)));
    }

    #[test]
    fn no_budget_is_never_reached() {
        let mut m = WorkMeter::default();
        m.add(u64::MAX);
        m.charge(1);
        assert_eq!(m.spent(), u64::MAX);
        assert!(!m.reached(None));
        assert!(m.reached(Some(u64::MAX)));
    }

    #[test]
    fn start_clears_what_was_spent() {
        let mut m = WorkMeter::default();
        m.charge(5);
        m.start();
        assert_eq!(m.spent(), 0);
    }
}

#[cfg(test)]
mod budget_tests {
    //! 予算つきの書き込み（[`Terminal::write_budgeted`]）のテスト。
    //!
    //! 確かめることは 3 つ。
    //!
    //! - 1 回の書き込みの仕事量が「予算 + 1 歩の最大」を超えない。「1 歩の最大」は、入力の種類ごとの値を
    //!   使う（全部の種類でいちばん大きい値を使うと、字を書く歩みが大きすぎても見逃す）。
    //! - 数え役に頼らない確かめ: 字をたくさん書く入力を書き切るまでの呼び出しの回数が、書くセルの数から
    //!   決まる下限より多い。
    //! - どう区切っても、[`Terminal::write`] で 1 回で書いたのと同じ結果になる。

    use super::super::budget_inputs::{self as inputs, Case, Dims};
    use super::super::{Event, Terminal};
    use crate::graphics::{MAX_IMAGES, MAX_VIRTUALS};
    use crate::screen::{MAX_EXTRA_CURSORS, MAX_PLACEMENTS};
    use coneko_term_codec::support::parser::MAX_PARAMS;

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
    /// セルの数で決まる。
    fn screen_step_max(d: Dims) -> u64 {
        let cells = d.rows * d.cols;
        let params = MAX_PARAMS / 8;
        text_step_max(d)
            + (params * cells + (2 * d.rows + d.scrollback) * d.cols / 8 + d.scrollback) as u64
    }

    /// 状態の一覧をなめる操作の「1 歩の最大」。一覧の上限で決まる。
    fn list_step_max(d: Dims) -> u64 {
        let lists = MAX_IMAGES + MAX_VIRTUALS + MAX_PLACEMENTS + MAX_EXTRA_CURSORS;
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
            assert_bounded(
                d,
                inputs::text_cases(d),
                3,
                &[0, 1, 100, 4096],
                text_step_max(d),
            );
        }
    }

    #[test]
    fn work_of_one_write_is_bounded_for_screen_wide_operations() {
        for d in DIMS {
            assert_bounded(
                d,
                inputs::screen_cases(d),
                8,
                &[0, 4096],
                screen_step_max(d),
            );
        }
    }

    #[test]
    fn work_of_one_write_is_bounded_for_lists() {
        let d = DIMS[0];
        assert_bounded(d, inputs::list_cases(), 8, &[0, 4096], list_step_max(d));
    }

    #[test]
    fn work_of_one_write_is_bounded_for_long_strings() {
        let d = DIMS[0];
        // 分けて送る画像（塊 16 個）でも、1 歩の重さは塊 1 つの長さまで（全部の塊の合計ではない）
        let len = 64 << 10;
        assert_bounded(
            d,
            inputs::string_cases(len),
            1,
            &[0, 4096],
            string_step_max(d, len),
        );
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

    /// RIS（`ESC c`）も、書きかけの字を捨てる。書きかけの間は次のバイトを読まないので、RIS が捨てるのは、
    /// 同じ書き込みで RIS より後ろに出来た残りだけ（ここでは、残りが無いことだけを確かめる）。
    #[test]
    fn ris_leaves_nothing_to_write() {
        let mut term = Terminal::new(3, 10);
        drive(&mut term, b"a\x1b[500b\x1bcZ", 3);
        assert!(!term.write_pending());
        assert_eq!(row(&term, 0).trim_end(), "Z");
    }

    /// 画面を作り直す操作（RIS・代替画面の出入り）は、まだ回収していない仕事量を減らさない。
    /// 使っていない方のバッファに残った量も回収する。
    #[test]
    fn rebuilding_the_screen_keeps_the_work_not_yet_collected() {
        let mut term = Terminal::new(5, 10);
        let s = &mut term.state.screen;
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
        // `replies_are_counted_as_work` の DSR は `State::reply_with` を通る。こちらは `State::reply_bytes` を
        // 通る返答（色の問い合わせ）。同じ長さで答えを出さない、読めない色の指定との差が、答えの長さ
        let mut term = Terminal::new(3, 10);
        assert_eq!(term.write_budgeted(b"\x1b]10;!\x07", u64::MAX), 7);
        assert!(term.take_output().is_empty());
        let silent = term.work_spent();
        assert_eq!(term.write_budgeted(b"\x1b]10;?\x07", u64::MAX), 7);
        let reply = term.take_output();
        assert!(reply.starts_with(b"\x1b]10;rgb:"), "{reply:?}");
        assert_eq!(term.work_spent(), silent + reply.len() as u64);
    }
}
