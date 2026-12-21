//! [`Decoder`] が、命令を渡すたびにヒープを確保しないことを確かめる。
//!
//! このテストのバイナリーの中だけで、確保の回数を数える `#[global_allocator]` を置く。テストの実行役の
//! ほかのスレッドの確保が混ざらないよう、数えるのは、スレッドごとの印を立てている間の、そのスレッドの
//! 確保だけにする。

use coneko_term_codec::command::{graphics, text::rect};
use coneko_term_codec::command::{Command, Decoder, Handler};
use coneko_term_codec::{mode, pointer_shape};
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
    /// SGR・矩形・モード・追加のカーソルの命令から読んだ属性・モード・座標の数。
    items: usize,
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
            // 属性・モード・座標の並びも最後まで読む
            Command::Rendition(c) => {
                self.sequences += 1;
                self.items += c.attributes().into_iter().count();
            }
            Command::Rect(c) => {
                self.sequences += 1;
                if let rect::Function::Change { attributes, .. }
                | rect::Function::Reverse { attributes, .. } = c.function
                {
                    self.items += attributes.into_iter().count();
                }
            }
            Command::Mode(c) => {
                self.sequences += 1;
                self.items += match c {
                    mode::Command::Set(m)
                    | mode::Command::Reset(m)
                    | mode::Command::Save(mode::Selection::Listed(m))
                    | mode::Command::Restore(mode::Selection::Listed(m)) => m.into_iter().count(),
                    _ => 0,
                };
            }
            Command::MultiCursor(c) => {
                self.sequences += 1;
                self.items += c.targets().count();
            }
            // クリップボードと通知の命令も、中身を最後まで読む
            Command::Clipboard(c) => {
                self.sequences += 1;
                self.items += usize::from(c.request().is_some());
            }
            Command::Notification(c) => {
                self.sequences += 1;
                if let Some(chunk) = c.chunk() {
                    self.items += 1 + chunk.types().count() + chunk.icon_names().count();
                }
            }
            // 題名・ポインターの形・字の大きさ・プログラムの状態も、中身を最後まで読む
            // （プログラムの状態は、`title`・`msg` の無い報告なら確保しない）
            Command::Title(c) => {
                self.sequences += 1;
                self.items += c.title().map_or(0, <[u8]>::len);
            }
            Command::PointerShape(c) => {
                self.sequences += 1;
                self.items += match c.request() {
                    Some(pointer_shape::Request::Set(n) | pointer_shape::Request::Push(n)) => {
                        1 + n.into_iter().count()
                    }
                    Some(pointer_shape::Request::Query(q)) => 1 + q.into_iter().count(),
                    Some(pointer_shape::Request::Pop) => 1,
                    None => 0,
                };
            }
            Command::TextSizing(c) => {
                self.sequences += 1;
                self.items += c.sized_text().map_or(0, |t| usize::from(t.scale));
            }
            Command::ProgramStatus(c) => {
                self.sequences += 1;
                self.items += usize::from(c.report().is_some());
            }
            // ドラッグとドロップ・ファイルの転送も、中身を最後まで読む
            Command::DragAndDrop(c) => {
                self.sequences += 1;
                if let Some(p) = c.packet() {
                    self.items += 1 + p.meta.id as usize;
                }
            }
            Command::FileTransfer(c) => {
                self.sequences += 1;
                self.items += usize::from(c.request().is_some());
            }
            // kitty graphics は、動作で振り分けて値を読む（読むときにも確保しないことを確かめる）
            Command::Graphics(c) => {
                self.sequences += 1;
                let t = c.target();
                self.items += (t.id + u32::from(c.more())) as usize;
                if let graphics::Request::TransmitAndDisplay {
                    transmission,
                    display,
                } = c.request()
                {
                    self.items += usize::from(transmission.format().is_ok());
                    self.items += usize::from(display.signed(graphics::DisplayKey::ZIndex).is_ok());
                }
            }
            Command::Charset(_)
            | Command::Scroll(_)
            | Command::Keyboard(_)
            | Command::Cursor(_)
            | Command::Index(_)
            | Command::Tab(_)
            | Command::Edit(_)
            | Command::Repeat(_)
            | Command::Terminal(_)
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
        input.extend_from_slice(b"\x1b[2J\x1b[K\x1b[2;5:1J\x1b[3X");
        input.extend_from_slice(
            b"\x1bD\x1bE\x1bM\x1bH\x1b[3g\x1b[@\x1b[2P\x1b[3L\x1b[M\x1b[2S\x1b[T",
        );
        input.extend_from_slice(b"\x1b[2;9r\x1b[3b\x1b[s\x1b[u\n\x0b\x0c\x07\x00\x1b#8\x1bc");
        input.extend_from_slice(b"\x1b[c\x1b[6n\x1b[?25$p\x1b[#P\x1b[#R\x1b]30001\x07");
        input.extend_from_slice(b"\x1b[A\x1b[3;7H\x1b[2:5d\x1b[;9f\x1b[4I\x1b[Z\r\t\x08");
        input.extend_from_slice(
            b"\x1b[38;5;1;48;2;1;2;3;4:3m\x1b[m\x1b[1;1;2;2;1;38;9;1\x24r\x1b[1;1;2;2\x24t\x1b[2*x",
        );
        input
            .extend_from_slice(b"\x1b[?1;25;1049h\x1b[4l\x1b[?s\x1b[?1000;1006r\x1b=\x1b>\x1b[2+T");
        input.extend_from_slice(b"\x1b[>1;2:1:1:2:2;4:1:1:2:2;4;0 q\x1b[>30;2:1:2:3 q\x1b[>100 q");
        input.extend_from_slice(b"\x1b[>1u\x1b[<u\x1b[=5;2u\x1b[?u");
        input.extend_from_slice(
            b"\x1b]52;c;?\x07\x1b]52;p;aGk=\x1b\\\x1b]5522;type=wdata:mime=YQ==:id=x;aGk=\x07",
        );
        input.extend_from_slice(
            b"\x1b]99;i=1:d=0:t=YQ==:n=Yg==:a=report;hi\x07\x1b]99;p=bogus;x\x07",
        );
        input.extend_from_slice(
            b"\x1b]2;t\x07\x1b]22;>wait,help\x07\x1b]22;?__current__,text\x1b\\\x1b]66;s=2:n=1:d=2;ab\x07",
        );
        input.extend_from_slice(
            b"\x1b]7501;?\x07\x1b]7501;id=a/b:state=blocked:kind=auth:progress=5:app=x\x07\x1b]7501;id=a:state=clear\x07",
        );
        input.extend_from_slice(
            b"\x1b]72;t=m:o=1:x=+5:m=1:i=2;text/plain\x07\x1b]72\x1b\\\x1b]5113;ac=file;id=s;fid=f;n=YQ==;sz=3;q=01\x07",
        );
        input.extend_from_slice(
            b"\x1b_Ga=T,i=1,f=100,z=-1,m=1;iVBORw0KGgo=\x1b\\\x1b_Gm=0;AAAA\x1b\\",
        );
    }
    let mut decoder = Decoder::new();
    let mut tally = Tally::default();
    // 1 回目で、パラメーター・中間バイト・文字列の領域が伸びきる
    decoder.advance(&mut tally, &input);
    let first = tally;

    let n = allocations(|| decoder.advance(&mut tally, &input));
    assert_eq!(n, 0, "通常の字・C0・CSI・ESC・短い OSC・APC で確保した");
    // 2 回目も同じだけの命令を渡している（数える所が空振りしていない）
    assert_eq!(tally.prints, 2 * first.prints);
    assert_eq!(tally.controls, 2 * first.controls);
    assert_eq!(tally.sequences, 2 * first.sequences);
    assert_eq!(tally.requests, 2 * first.requests);
    assert_eq!(tally.items, 2 * first.items);
    assert!(first.prints > 0 && first.controls > 0 && first.sequences > 0 && first.requests > 0);
    assert!(first.items > 0);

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
