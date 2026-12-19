//! [`Decoder`] が、命令を渡すたびにヒープを確保しないことを確かめる。
//!
//! このテストのバイナリーの中だけで、確保の回数を数える `#[global_allocator]` を置く。テストの実行役の
//! ほかのスレッドの確保が混ざらないよう、数えるのは、スレッドごとの印を立てている間の、そのスレッドの
//! 確保だけにする。

use coneko_term_codec::command::{Command, Decoder, Handler};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    /// 印が立っている間に、このスレッドで確保（と伸ばし）をした回数。`None` なら数えない。
    static COUNT: Cell<Option<usize>> = const { Cell::new(None) };
}

fn bump() {
    // スレッドの終わりで thread_local が片付いた後に呼ばれても panic しないよう、try_with を使う
    let _ = COUNT.try_with(|c| {
        if let Some(n) = c.get() {
            c.set(Some(n + 1));
        }
    });
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        bump();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        bump();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        bump();
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// `f` の間に、このスレッドで確保した回数。
fn allocations(f: impl FnOnce()) -> usize {
    COUNT.with(|c| c.set(Some(0)));
    f();
    COUNT.with(|c| c.replace(None)).expect("counting")
}

/// 受け取った命令を数えるだけ（確保しない）。
#[derive(Clone, Copy, Default)]
struct Tally {
    prints: usize,
    controls: usize,
    sequences: usize,
    /// 色の命令から読んだ要求の数。
    requests: usize,
}

impl Handler for Tally {
    fn command(&mut self, command: Command<'_>) {
        match command {
            Command::Print(_) => self.prints += 1,
            Command::Control(_) => self.controls += 1,
            // 色の命令は、要求を最後まで読む（読むときにも確保しないことを確かめる）
            Command::Colour(c) => {
                self.sequences += 1;
                self.requests += c.requests().count();
            }
            Command::Charset(_)
            | Command::Cursor(_)
            | Command::Prompt(_)
            | Command::Erase(_)
            | Command::Report(_)
            | Command::ColourStack(_)
            | Command::Raw(_) => self.sequences += 1,
        }
    }
}

#[test]
fn decoding_does_not_allocate_after_warm_up() {
    let mut input = Vec::new();
    for _ in 0..64 {
        input.extend_from_slice("plain text, 日本語, 😀\r\n\x07\x08\t".as_bytes());
        input.extend_from_slice(b"\x1b[1;38:2::255:0:0m\x1b[?25h\x1b[2 q\x1b7\x1b(0q\x1b(B");
        input.extend_from_slice(b"\x1b]0;title\x07\x1b]8;;https://example.com\x1b\\");
        input.extend_from_slice(b"\x1b]133;A\x07\x1b]133;D;0\x1b\\");
        input.extend_from_slice(b"\x1b]4;1;?;2;rgb:ff/00/00\x07\x1b]10;?;#123;RED@0.5\x1b\\");
        input.extend_from_slice(
            b"\x1b]104\x07\x1b]21;foreground=?;cursor;a\xffb=1;visual_bell=\x07",
        );
        input.extend_from_slice(b"\x1b[2J\x1b[K\x1b[2;5:1J");
        input.extend_from_slice(b"\x1b[c\x1b[6n\x1b[?25$p\x1b[#P\x1b[#R\x1b]30001\x07");
        input.extend_from_slice(b"\x1b[A\x1b[3;7H\x1b[2:5d\x1b[;9f\x1b[4I\x1b[Z\r\t\x08");
    }
    let mut decoder = Decoder::new();
    let mut tally = Tally::default();
    // 1 回目で、パラメーター・中間バイト・文字列の領域が伸びきる
    decoder.advance(&mut tally, &input);
    let first = tally;

    let n = allocations(|| decoder.advance(&mut tally, &input));
    assert_eq!(n, 0, "通常の字・C0・CSI・ESC・短い OSC で確保した");
    // 2 回目も同じだけの命令を渡している（数える所が空振りしていない）
    assert_eq!(tally.prints, 2 * first.prints);
    assert_eq!(tally.controls, 2 * first.controls);
    assert_eq!(tally.sequences, 2 * first.sequences);
    assert_eq!(tally.requests, 2 * first.requests);
    assert!(first.prints > 0 && first.controls > 0 && first.sequences > 0 && first.requests > 0);

    // 1 バイトずつ渡しても同じ
    let n = allocations(|| {
        for &b in &input {
            decoder.advance_byte(&mut tally, b);
        }
    });
    assert_eq!(n, 0, "1 バイトずつ渡して確保した");
}

/// 数える仕組みが、確保を本当に数えていること（数え方の誤りでテストが空振りしないように）。
#[test]
fn counter_sees_allocations() {
    let n = allocations(|| {
        let v: Vec<u8> = Vec::with_capacity(16);
        std::hint::black_box(&v);
    });
    assert_eq!(n, 1);
}
