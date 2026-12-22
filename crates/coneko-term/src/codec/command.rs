//! 端末が受け取る命令の読み取りと、端末から送る返答・報告や画面の復元に使う命令の書き出し。
//!
//! [`Command`] は受信した命令を表す。送信時は呼び出し側が各機能の書き出し関数に値を渡す。
//! 例えばマウスの操作をアプリに報告するときは、端末本体が [`input::mouse::Report`] を組み立てて
//! [`input::mouse::write_report`] を呼ぶ。送信専用のマウス報告は [`Command`] に含めない。
//!
//! - 画面操作は [`screen`]、文字は [`text`]、色は [`colour`]、画像は [`graphics`] で扱う。
//! - キーボードとマウスは [`input`]、データの転送は [`transfer`]、シェル連携は [`shell`]、窓の操作と通知は [`window`] で扱う。
//! - モードの切り替えや保存は [`mode`]、端末への問い合わせと返答は [`report`]、ベルやリセットは [`terminal`] で扱う。
//!
//! 画面の復元では、端末本体の `Terminal::serialize` が選んだ命令を 1 つずつバイト列にする。
//! 例えば [`screen::cursor::write_motion`] は、指定された移動だけを出力バッファーの末尾に書き足す。
//!
//! # 受信した命令の渡し方
//!
//! [`Decoder`] がバイト列を [`crate::codec::support::parser::Parser`] で分け、分けたものを 1 つずつ [`Command`] にして、
//! その場で [`Handler::command`] に渡す。命令をためる所は無い。[`Command`] はパーサーの持つ領域
//! （パラメーター・中間バイト・文字列）を借りるだけで、命令ごとの確保はしない。
//!
//! # 命令に型を割り当てる（機能を移す）とき
//!
//! まだ型を割り当てていないシーケンスは、構文のまま [`Command::Raw`] で渡す。機能を 1 つ移すときは、
//! どれも次の同じ形で足す。
//!
//! 1. 該当する機能のグループにモジュールを作り、「構文 → `Option<型>`」の関数と型を置く
//!    （例: `text::charset::from_esc(intermediates, final_byte) -> Option<text::charset::Command>`）。
//!    定義に無い入力は `None` を返す。
//!    命令は、元の構文に戻せる形（元の終端バイト・中身・パラメーター）を持つ（テストで、パーサーの結果と 1 対 1 で比べるため）。
//! 2. [`Command`] に、その機能の variant を 1 つ足す（例: `Charset(text::charset::Command)`）。
//! 3. このモジュールの型を割り当てる関数（`control`・`esc`・`csi`・`osc`・`dcs`・`apc`）の先頭に、
//!    「`Some` ならその variant を返す」行を 1 つ足す。`None` なら下へ進み、最後は [`Command::Control`] か
//!    [`Command::Raw`] になる。
//! 4. 端末本体の [`Handler`] の `match` に腕を 1 つ足し、その命令を `Raw` の腕から外す。
//!
//! [`Command`] には `#[non_exhaustive]` を付けない。variant を足したとき、端末本体の `match` の
//! 扱い忘れをコンパイラーが見つけられるようにするため（この crate の版は、本体から `=X.Y.Z` で固定されている）。

pub mod colour;
pub mod graphics;
pub mod input;
pub mod mode;
pub mod report;
pub mod screen;
pub mod shell;
pub mod terminal;
pub mod text;
pub mod transfer;
pub mod window;

use crate::codec::support::parser::{Params, Parser, Perform};
use input::keyboard;
use screen::{cursor, edit, erase, index, multi_cursor, repeat, scroll, tab};
use shell::{program_status, prompt};
use text::{charset, rect, rendition, text_sizing};
use transfer::{clipboard, dnd, file_transfer};
use window::{notification, pointer_shape, title};

/// パーサーが分けた命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    /// 表示する字。文字集合による置き換えの前の字（置き換えは端末が持つ状態で決まる）。
    Print(char),
    /// C0 の制御（0x00〜0x1F）。ESC と、型を割り当てたもの（SI・SO は [`Command::Charset`]、BS・HT・CR は
    /// [`Command::Cursor`]、LF・VT・FF は [`Command::Index`]、BEL は [`Command::Terminal`]）を除く。
    Control(u8),
    /// 文字集合の指定と使用枠の選択。
    Charset(charset::Command),
    /// カーソルの命令（保存と復元、移動と位置指定、形）。
    Cursor(cursor::Command<'a>),
    /// 行送り（IND・NEL・RI と LF・VT・FF）。
    Index(index::Command),
    /// タブ位置（HTS・TBC）。
    Tab(tab::Command<'a>),
    /// 文字と行の挿入・削除（ICH・DCH・IL・DL）。
    Edit(edit::Command<'a>),
    /// 直前の字の繰り返し（REP）。
    Repeat(repeat::Command<'a>),
    /// 端末そのもの（BEL・RIS・DECALN）。
    Terminal(terminal::Command),
    /// シェル連携のプロンプトの印（OSC 133）。
    Prompt(prompt::Command<'a>),
    /// 色の設定・問い合わせ・既定に戻す命令（OSC 4・10〜12・104・110〜112・21）。
    Colour(colour::Command<'a>),
    /// 行・画面・文字の消去（ED・EL・ECH）。
    Erase(erase::Command<'a>),
    /// 端末への問い合わせ（DA・DSR・DECRQM）。
    Report(report::Command<'a>),
    /// 色の積み上げ（XTPUSHCOLORS・XTPOPCOLORS・XTREPORTCOLORS・OSC 30001・OSC 30101）。
    ColourStack(colour::stack::Command<'a>),
    /// SGR（字の属性）。
    Rendition(rendition::Command<'a>),
    /// 矩形の範囲の属性（DECCARA・DECRARA・DECSACE）。
    Rect(rect::Command<'a>),
    /// モードの切り替えと保存・復元（SM・RM・DECSET・DECRST・XTSAVE・XTRESTORE・DECKPAM・DECKPNM）。
    Mode(mode::Command<'a>),
    /// kitty の追加のカーソル（`CSI > Ps ; … SP q`）。
    MultiCursor(multi_cursor::Command<'a>),
    /// 画面のスクロール（SU・SD・DECSTBM と kitty の unscroll）。
    Scroll(scroll::Command<'a>),
    /// kitty のキーボードのフラグ（`CSI > u`・`CSI < u`・`CSI = u`・`CSI ? u`）。
    Keyboard(keyboard::Command<'a>),
    /// クリップボード（xterm の OSC 52・kitty の OSC 5522）。
    Clipboard(clipboard::Command<'a>),
    /// kitty の通知（OSC 99）。
    Notification(notification::Command<'a>),
    /// 窓の題名とアイコンの名前（OSC 0・1・2）。
    Title(title::Command<'a>),
    /// kitty のポインターの形（OSC 22）。
    PointerShape(pointer_shape::Command<'a>),
    /// kitty の字の大きさ（OSC 66）。
    TextSizing(text_sizing::Command<'a>),
    /// プログラムの状態の報告（OSC 7501）。
    ProgramStatus(program_status::Command<'a>),
    /// kitty のドラッグとドロップ（OSC 72）。
    DragAndDrop(dnd::Command<'a>),
    /// kitty のファイルの転送（OSC 5113）。
    FileTransfer(file_transfer::Command<'a>),
    /// kitty graphics の命令（APC `G`）。
    Graphics(graphics::Command<'a>),
    /// まだ型を割り当てていない（未移行・未知の）シーケンスを、構文のまま。
    Raw(Raw<'a>),
}

/// 型を割り当てていないシーケンス。中身はパーサーが分けたまま（[`crate::codec::support::parser::Perform`] の各メソッドの引数と同じ）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raw<'a> {
    /// ESC シーケンス。`ESC [ intermediates ] final_byte`。
    Esc {
        /// 中間バイト（0x20〜0x2F）。
        intermediates: &'a [u8],
        /// 終端バイト。
        final_byte: u8,
    },
    /// CSI。
    Csi {
        /// パラメーター。
        params: &'a Params,
        /// 中間バイト（0x20〜0x2F）。
        intermediates: &'a [u8],
        /// 先頭に付いた `?` `>` `<` `=` のどれか。
        marker: Option<u8>,
        /// 終端バイト。
        action: u8,
    },
    /// OSC。
    Osc {
        /// ESC ] の後から終端の前まで。
        data: &'a [u8],
        /// BEL で終わったとき真。
        bell_terminated: bool,
    },
    /// DCS。
    Dcs {
        /// パラメーター。
        params: &'a Params,
        /// 中間バイト（0x20〜0x2F）。
        intermediates: &'a [u8],
        /// 先頭に付いた `?` `>` `<` `=` のどれか。
        marker: Option<u8>,
        /// 終端バイト。
        action: u8,
        /// 終端バイトの後から ST の前まで。
        data: &'a [u8],
    },
    /// APC。
    Apc {
        /// ESC _ の後から ST の前まで（`G` で始まるもの、kitty graphics は [`Command::Graphics`] になる）。
        data: &'a [u8],
    },
}

impl<'a> Raw<'a> {
    /// [`Raw::Osc`] の番号（最初の `;` の前）と、その後ろ（`;` が無ければ空）。ほかの variant と、番号が
    /// 読めないもの（空・数字以外を含む・`u32` に収まらない）は `None`。
    ///
    /// 端末が、型の無い OSC を呼ぶ側の登録した番号へ渡すとき（coneko-term の `Terminal::register_osc`）の
    /// 読み方。型を割り当てる OSC の読み方とは違い、先頭の `0` を許す（`07` は 7）。
    pub fn osc_ident(self) -> Option<(u32, &'a [u8])> {
        let Raw::Osc { data, .. } = self else {
            return None;
        };
        let end = data.iter().position(|&b| b == b';').unwrap_or(data.len());
        let ps = &data[..end];
        if ps.is_empty() || !ps.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let mut n: u32 = 0;
        for &b in ps {
            n = n.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
        }
        Some((n, data.get(end + 1..).unwrap_or(&[])))
    }
}

/// [`Decoder`] が分けた命令を受け取る。
pub trait Handler {
    /// 命令 1 つ。入力の順に、1 つずつ呼ばれる。
    fn command(&mut self, command: Command<'_>);
}

/// バイト列を型付きの命令に分けて、1 つずつ [`Handler`] に渡す。
///
/// 途中で切れた字やシーケンスは、次の呼び出しに続く（どこで区切っても、渡す命令の並びは同じ）。
#[derive(Debug, Default)]
pub struct Decoder {
    parser: Parser,
}

impl Decoder {
    /// OSC・DCS・APC の中身の長さの上限を既定（[`crate::codec::support::parser::DEFAULT_MAX_STRING_LEN`]）にして作る。
    pub fn new() -> Self {
        Decoder {
            parser: Parser::new(),
        }
    }

    /// OSC・DCS・APC の中身の長さの上限を決めて作る。
    pub fn with_max_string_len(max_string_len: usize) -> Self {
        Decoder {
            parser: Parser::with_max_string_len(max_string_len),
        }
    }

    /// バイト列を読み、分けた命令を `handler` に渡す。
    pub fn advance<H: Handler>(&mut self, handler: &mut H, bytes: &[u8]) {
        self.parser.advance(Bridge::from_mut(handler), bytes);
    }

    /// 1 バイトを読み、分けた命令を `handler` に渡す（[`Decoder::advance`] の 1 バイトぶん）。
    /// 呼ぶ側が 1 バイトごとに仕事量を数えて止められるようにするため。
    #[inline]
    pub fn advance_byte<H: Handler>(&mut self, handler: &mut H, byte: u8) {
        self.parser.advance_byte(Bridge::from_mut(handler), byte);
    }
}

/// パーサーの結果（[`Perform`]）を [`Command`] にして、[`Handler`] に渡す。
///
/// `Handler` への参照（`&mut H`）を持つ形にすると、パーサーには「参照への参照」を渡すことになり、
/// 通常の字 1 つごとに参照を 1 段多くたどる（インライン化されない `Parser::ground` の中で）。それで
/// 通常の字の書き込みが数 % 遅くなったので、`H` と同じ並びの型にして、`&mut H` をそのまま
/// `&mut Bridge<H>` として渡す（[`Bridge::from_mut`]）。
#[repr(transparent)]
struct Bridge<H>(H);

impl<H> Bridge<H> {
    #[inline]
    fn from_mut(handler: &mut H) -> &mut Bridge<H> {
        // SAFETY: `Bridge<H>` は `#[repr(transparent)]` で、`H` だけを持つ。メモリー上の並びと
        // アラインメントは `H` と同じなので、`&mut H` を `&mut Bridge<H>` として読み替えてよい。
        // 返す参照の寿命は `handler` と同じで、その間 `handler` は借りられたまま（別名は作らない）。
        unsafe { &mut *(handler as *mut H).cast::<Bridge<H>>() }
    }
}

impl<H: Handler> Perform for Bridge<H> {
    #[inline]
    fn print(&mut self, c: char) {
        self.0.command(Command::Print(c));
    }

    #[inline]
    fn execute(&mut self, byte: u8) {
        self.0.command(control(byte));
    }

    #[inline]
    fn esc_dispatch(&mut self, intermediates: &[u8], byte: u8) {
        self.0.command(esc(intermediates, byte));
    }

    #[inline]
    fn csi_dispatch(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        marker: Option<u8>,
        action: u8,
    ) {
        self.0.command(csi(params, intermediates, marker, action));
    }

    #[inline]
    fn osc_dispatch(&mut self, data: &[u8], bell_terminated: bool) {
        self.0.command(osc(data, bell_terminated));
    }

    #[inline]
    fn dcs_dispatch(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        marker: Option<u8>,
        action: u8,
        data: &[u8],
    ) {
        self.0
            .command(dcs(params, intermediates, marker, action, data));
    }

    #[inline]
    fn apc_dispatch(&mut self, data: &[u8]) {
        self.0.command(apc(data));
    }
}

// 型を割り当てる所。機能を移すときは、各関数の先頭に「その機能の関数が `Some` を返したら、その variant を返す」
// 行を足す（モジュールの説明を参照）。どの機能の関数も `None` を返したものは、`Control` か `Raw` になる。

#[inline]
fn control(byte: u8) -> Command<'static> {
    if let Some(c) = charset::from_control(byte) {
        return Command::Charset(c);
    }
    if let Some(c) = cursor::from_control(byte) {
        return Command::Cursor(c);
    }
    if let Some(c) = index::from_control(byte) {
        return Command::Index(c);
    }
    if let Some(c) = terminal::from_control(byte) {
        return Command::Terminal(c);
    }
    Command::Control(byte)
}

#[inline]
fn esc(intermediates: &[u8], final_byte: u8) -> Command<'_> {
    if let Some(c) = charset::from_esc(intermediates, final_byte) {
        return Command::Charset(c);
    }
    if let Some(c) = cursor::from_esc(intermediates, final_byte) {
        return Command::Cursor(c);
    }
    if let Some(c) = mode::from_esc(intermediates, final_byte) {
        return Command::Mode(c);
    }
    if let Some(c) = index::from_esc(intermediates, final_byte) {
        return Command::Index(c);
    }
    if let Some(c) = tab::from_esc(intermediates, final_byte) {
        return Command::Tab(c);
    }
    if let Some(c) = terminal::from_esc(intermediates, final_byte) {
        return Command::Terminal(c);
    }
    Command::Raw(Raw::Esc {
        intermediates,
        final_byte,
    })
}

#[inline]
fn csi<'a>(
    params: &'a Params,
    intermediates: &'a [u8],
    marker: Option<u8>,
    action: u8,
) -> Command<'a> {
    // SGR は多いので先に見る（どの機能の関数も、受けるキーは重ならない）
    if let Some(c) = rendition::from_csi(params, intermediates, marker, action) {
        return Command::Rendition(c);
    }
    if let Some(c) = erase::from_csi(params, intermediates, marker, action) {
        return Command::Erase(c);
    }
    if let Some(c) = report::from_csi(params, intermediates, marker, action) {
        return Command::Report(c);
    }
    if let Some(c) = colour::stack::from_csi(params, intermediates, marker, action) {
        return Command::ColourStack(c);
    }
    if let Some(c) = cursor::from_csi(params, intermediates, marker, action) {
        return Command::Cursor(c);
    }
    if let Some(c) = mode::from_csi(params, intermediates, marker, action) {
        return Command::Mode(c);
    }
    if let Some(c) = rect::from_csi(params, intermediates, marker, action) {
        return Command::Rect(c);
    }
    if let Some(c) = multi_cursor::from_csi(params, intermediates, marker, action) {
        return Command::MultiCursor(c);
    }
    if let Some(c) = scroll::from_csi(params, intermediates, marker, action) {
        return Command::Scroll(c);
    }
    if let Some(c) = edit::from_csi(params, intermediates, marker, action) {
        return Command::Edit(c);
    }
    if let Some(c) = tab::from_csi(params, intermediates, marker, action) {
        return Command::Tab(c);
    }
    if let Some(c) = repeat::from_csi(params, intermediates, marker, action) {
        return Command::Repeat(c);
    }
    if let Some(c) = keyboard::from_csi(params, intermediates, marker, action) {
        return Command::Keyboard(c);
    }
    Command::Raw(Raw::Csi {
        params,
        intermediates,
        marker,
        action,
    })
}

#[inline]
fn osc(data: &[u8], bell_terminated: bool) -> Command<'_> {
    if let Some(c) = prompt::from_osc(data, bell_terminated) {
        return Command::Prompt(c);
    }
    if let Some(c) = colour::from_osc(data, bell_terminated) {
        return Command::Colour(c);
    }
    if let Some(c) = colour::stack::from_osc(data, bell_terminated) {
        return Command::ColourStack(c);
    }
    if let Some(c) = clipboard::from_osc(data, bell_terminated) {
        return Command::Clipboard(c);
    }
    if let Some(c) = notification::from_osc(data, bell_terminated) {
        return Command::Notification(c);
    }
    if let Some(c) = title::from_osc(data, bell_terminated) {
        return Command::Title(c);
    }
    if let Some(c) = pointer_shape::from_osc(data, bell_terminated) {
        return Command::PointerShape(c);
    }
    if let Some(c) = text_sizing::from_osc(data, bell_terminated) {
        return Command::TextSizing(c);
    }
    if let Some(c) = program_status::from_osc(data, bell_terminated) {
        return Command::ProgramStatus(c);
    }
    if let Some(c) = dnd::from_osc(data, bell_terminated) {
        return Command::DragAndDrop(c);
    }
    if let Some(c) = file_transfer::from_osc(data, bell_terminated) {
        return Command::FileTransfer(c);
    }
    Command::Raw(Raw::Osc {
        data,
        bell_terminated,
    })
}

#[inline]
fn dcs<'a>(
    params: &'a Params,
    intermediates: &'a [u8],
    marker: Option<u8>,
    action: u8,
    data: &'a [u8],
) -> Command<'a> {
    Command::Raw(Raw::Dcs {
        params,
        intermediates,
        marker,
        action,
        data,
    })
}

#[inline]
fn apc(data: &[u8]) -> Command<'_> {
    if let Some(c) = graphics::from_apc(data) {
        return Command::Graphics(c);
    }
    Command::Raw(Raw::Apc { data })
}

#[cfg(test)]
mod tests {
    use super::Raw;

    #[test]
    fn raw_osc_ident_reads_the_number_like_register_osc() {
        let osc = |data: &'static [u8]| Raw::Osc {
            data,
            bell_terminated: true,
        };
        assert_eq!(osc(b"777;a;b").osc_ident(), Some((777, &b"a;b"[..])));
        assert_eq!(osc(b"777").osc_ident(), Some((777, &b""[..])));
        assert_eq!(osc(b"777;").osc_ident(), Some((777, &b""[..])));
        // 型を割り当てる OSC と違い、先頭の 0 を許す
        assert_eq!(osc(b"07;x").osc_ident(), Some((7, &b"x"[..])));
        assert_eq!(
            osc(b"4294967295;x").osc_ident(),
            Some((u32::MAX, &b"x"[..]))
        );
        assert_eq!(osc(b"4294967296;x").osc_ident(), None);
        assert_eq!(osc(b";x").osc_ident(), None);
        assert_eq!(osc(b"").osc_ident(), None);
        assert_eq!(osc(b"+7;x").osc_ident(), None);
        assert_eq!(osc(b"7a;x").osc_ident(), None);
        assert_eq!(Raw::Apc { data: b"7;x" }.osc_ident(), None);
    }
}
