//! 予算つきの書き込みの重さを測る道具。ふだんは動かない（`#[ignore]`）。
//!
//! ```sh
//! cargo test --release -p coneko-term budget_bench -- --ignored --nocapture
//! ```
//!
//! 入力の種類ごとに、予算 [`BUDGET`] で書き切るまでの「呼び出しの回数・1 回の最大の時間・仕事量 1
//! あたりの時間」を出す。仕事量の数え方（[`crate::support::work`]）を変えたときに、どの入力でも 1 回の時間が
//! 揃っているかを見るために使う。

use super::inputs::{self as inputs, Dims};
use crate::terminal::Terminal;
use std::time::{Duration, Instant};

/// 測るときのスクロールバックの行数（既定と同じ）。
const SCROLLBACK: usize = crate::screen::DEFAULT_SCROLLBACK;

/// 測るときの予算。npm のパッケージ（`src/terminal.ts` の `WORK_BUDGET`）と同じ値にする。
const BUDGET: u64 = 16 * 1024;

struct Measured {
    calls: usize,
    max: Duration,
    total: Duration,
    work: u64,
    max_work: u64,
}

fn measure(term: &mut Terminal, bytes: &[u8]) -> Measured {
    let mut m = Measured {
        calls: 0,
        max: Duration::ZERO,
        total: Duration::ZERO,
        work: 0,
        max_work: 0,
    };
    let mut rest = bytes;
    while !rest.is_empty() || term.write_pending() {
        let end = rest.len().min(BUDGET as usize);
        let start = Instant::now();
        let n = term.write_budgeted(&rest[..end], BUDGET);
        let took = start.elapsed();
        rest = &rest[n..];
        m.calls += 1;
        m.max = m.max.max(took);
        m.total += took;
        m.work += term.work_spent();
        m.max_work = m.max_work.max(term.work_spent());
        term.take_events();
        term.take_output();
    }
    m
}

#[test]
#[ignore = "measures time; run by hand"]
fn budget_bench() {
    println!(
        "{:<44} {:>9} {:>7} {:>10} {:>10} {:>9} {:>8}",
        "input", "size", "calls", "max ms", "total ms", "max work", "ns/work"
    );
    for (rows, cols) in [(24, 80), (200, 500)] {
        let dims = Dims {
            rows,
            cols,
            scrollback: SCROLLBACK,
        };
        for case in inputs::all(dims) {
            let input = case.input(usize::MAX);
            // 機械の揺れを除くため、3 回測って、1 回の最大の時間がいちばん小さかった回を使う
            let m = (0..3)
                .map(|_| {
                    let mut term = dims.terminal();
                    term.write(&case.setup);
                    term.take_events();
                    term.take_output();
                    measure(&mut term, &input)
                })
                .min_by_key(|m| m.max)
                .expect("three runs");
            println!(
                "{:<44} {:>9} {:>7} {:>10.3} {:>10.2} {:>9} {:>8.1}",
                format!("{rows}x{cols} {}", case.name),
                input.len(),
                m.calls,
                m.max.as_secs_f64() * 1e3,
                m.total.as_secs_f64() * 1e3,
                m.max_work,
                m.total.as_nanos() as f64 / m.work.max(1) as f64,
            );
        }
    }
    // ふつうの出力の速さ: `write`（1 回で全部）と、予算つきの書き込みの繰り返し
    let text = inputs::plain_text(4 << 20);
    for (rows, cols) in [(24, 80), (200, 500)] {
        let dims = Dims {
            rows,
            cols,
            scrollback: SCROLLBACK,
        };
        let mut term = dims.terminal();
        let start = Instant::now();
        term.write(&text);
        let whole = start.elapsed();
        let mut term = dims.terminal();
        let m = measure(&mut term, &text);
        println!(
            "{rows}x{cols} plain text 4 MiB: write {:.1} ms, budgeted {:.1} ms",
            whole.as_secs_f64() * 1e3,
            m.total.as_secs_f64() * 1e3
        );
    }
}
