//! バイト列を型付きの命令に分ける所。[`Decoder`] がパーサー（[`crate::vt::parser`]）の結果を
//! 各機能の読み取りの関数（`from_*`）に渡して [`Command`] を組み立て、[`Handler`] に渡す。
//! 振り分けて実行するのは `super::dispatch`。
//!
//! # 受信した命令の渡し方
//!
//! [`Decoder`] がバイト列を [`crate::vt::parser::Parser`] で分け、分けたものを 1 つずつ [`Command`] にして、
//! その場で [`Handler::command`] に渡す。命令をためる所は無い。[`Command`] はパーサーの持つ領域
//! （パラメーター・中間バイト・文字列）を借りるだけで、命令ごとの確保はしない。
//!
//! # 命令に型を割り当てる（機能を移す）とき
//!
//! まだ型を割り当てていないシーケンスは、構文のまま [`Command::Raw`] で渡す。機能を 1 つ移すときは、
//! どれも次の同じ形で足す。
//!
//! 1. 該当する機能のグループにモジュールを作り、「構文 → `Option<型>`」の関数と型を置く
//!    （例: `text::charsets::from_esc(intermediates, final_byte) -> Option<text::charsets::Command>`）。
//!    定義に無い入力は `None` を返す。
//!    命令は、元の構文に戻せる形（元の終端バイト・中身・パラメーター）を持つ（テストで、パーサーの結果と 1 対 1 で比べるため）。
//! 2. [`Command`] に、その機能の variant を 1 つ足す（例: `Charset(text::charsets::Command)`）。
//! 3. このモジュールの型を割り当てる関数（`control`・`esc`・`csi`・`osc`・`dcs`・`apc`）の先頭に、
//!    「`Some` ならその variant を返す」行を 1 つ足す。`None` なら下へ進み、最後は [`Command::Control`] か
//!    [`Command::Raw`] になる。
//! 4. 端末本体の [`Handler`] の `match` に腕を 1 つ足し、その命令を `Raw` の腕から外す。
//!
//! [`Command`] には `#[non_exhaustive]` を付けない。variant を足したとき、端末本体の `match` の
//! 扱い忘れをコンパイラーが見つけられるようにするため。

use super::screen_ops::{cursor, erase, lines, tab};
use super::state;
use crate::protocols::color;
use crate::protocols::graphics::protocol as graphics;
use crate::protocols::keyboard;
use crate::protocols::multi_cursor;
use crate::protocols::notification;
use crate::protocols::shell::{program_status, prompt};
use crate::protocols::text::{charsets, print, rect, sgr, text_sizing};
use crate::protocols::window::{pointer_shape, title};
use crate::protocols::{modes, report};
use crate::vt::parser::{Params, Parser, Perform};
use crate::{clipboard, dnd, file_transfer};

/// パーサーが分けた命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command<'a> {
    /// 表示する字。文字集合による置き換えの前の字（置き換えは端末が持つ状態で決まる）。
    Print(char),
    /// C0 の制御（0x00〜0x1F）。ESC と、型を割り当てたもの（SI・SO は [`Command::Charset`]、BS・HT・CR は
    /// [`Command::Cursor`]、LF・VT・FF は [`Command::Index`]、BEL は [`Command::Terminal`]）を除く。
    Control(u8),
    /// 文字集合の指定と使用枠の選択。
    Charset(charsets::Command),
    /// カーソルの命令（保存と復元、移動と位置指定、形）。
    Cursor(cursor::Command<'a>),
    /// 行送り（IND・NEL・RI と LF・VT・FF）。
    Index(lines::IndexCommand),
    /// タブ位置（HTS・TBC）。
    Tab(tab::Command<'a>),
    /// 文字と行の挿入・削除（ICH・DCH・IL・DL）。
    Edit(lines::EditCommand<'a>),
    /// 直前の字の繰り返し（REP）。
    Repeat(print::Command<'a>),
    /// 端末そのもの（BEL・RIS・DECALN）。
    Terminal(state::Command),
    /// シェル連携のプロンプトの印（OSC 133）。
    Prompt(prompt::Command<'a>),
    /// 色の設定・問い合わせ・既定に戻す命令（OSC 4・10〜12・104・110〜112・21）。
    Colour(color::Command<'a>),
    /// 行・画面・文字の消去（ED・EL・ECH）。
    Erase(erase::Command<'a>),
    /// 端末への問い合わせ（DA・DSR・DECRQM）。
    Report(report::Command<'a>),
    /// 色の積み上げ（XTPUSHCOLORS・XTPOPCOLORS・XTREPORTCOLORS・OSC 30001・OSC 30101）。
    ColourStack(color::stack::Command<'a>),
    /// SGR（字の属性）。
    Rendition(sgr::Command<'a>),
    /// 矩形の範囲の属性（DECCARA・DECRARA・DECSACE）。
    Rect(rect::Command<'a>),
    /// モードの切り替えと保存・復元（SM・RM・DECSET・DECRST・XTSAVE・XTRESTORE・DECKPAM・DECKPNM）。
    Mode(modes::Command<'a>),
    /// kitty の追加のカーソル（`CSI > Ps ; … SP q`）。
    MultiCursor(multi_cursor::Command<'a>),
    /// 画面のスクロール（SU・SD・DECSTBM と kitty の unscroll）。
    Scroll(lines::ScrollCommand<'a>),
    /// kitty のキーボードのフラグ（`CSI > u`・`CSI < u`・`CSI = u`・`CSI ? u`）。
    Keyboard(keyboard::flags::Command<'a>),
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

/// 型を割り当てていないシーケンス。中身はパーサーが分けたまま（[`crate::vt::parser::Perform`] の各メソッドの引数と同じ）。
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
    /// OSC・DCS・APC の中身の長さの上限を既定（[`crate::vt::parser::DEFAULT_MAX_STRING_LEN`]）にして作る。
    pub fn new() -> Self {
        Decoder {
            parser: Parser::new(),
        }
    }

    /// OSC・DCS・APC の中身の長さの上限を決めて作る。
    #[cfg(test)]
    pub fn with_max_string_len(max_string_len: usize) -> Self {
        Decoder {
            parser: Parser::with_max_string_len(max_string_len),
        }
    }

    /// バイト列を読み、分けた命令を `handler` に渡す。
    #[cfg(test)]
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
    if let Some(c) = charsets::from_control(byte) {
        return Command::Charset(c);
    }
    if let Some(c) = cursor::from_control(byte) {
        return Command::Cursor(c);
    }
    if let Some(c) = lines::index_from_control(byte) {
        return Command::Index(c);
    }
    if let Some(c) = state::from_control(byte) {
        return Command::Terminal(c);
    }
    Command::Control(byte)
}

#[inline]
fn esc(intermediates: &[u8], final_byte: u8) -> Command<'_> {
    if let Some(c) = charsets::from_esc(intermediates, final_byte) {
        return Command::Charset(c);
    }
    if let Some(c) = cursor::from_esc(intermediates, final_byte) {
        return Command::Cursor(c);
    }
    if let Some(c) = modes::from_esc(intermediates, final_byte) {
        return Command::Mode(c);
    }
    if let Some(c) = lines::index_from_esc(intermediates, final_byte) {
        return Command::Index(c);
    }
    if let Some(c) = tab::from_esc(intermediates, final_byte) {
        return Command::Tab(c);
    }
    if let Some(c) = state::from_esc(intermediates, final_byte) {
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
    if let Some(c) = sgr::from_csi(params, intermediates, marker, action) {
        return Command::Rendition(c);
    }
    if let Some(c) = erase::from_csi(params, intermediates, marker, action) {
        return Command::Erase(c);
    }
    if let Some(c) = report::from_csi(params, intermediates, marker, action) {
        return Command::Report(c);
    }
    if let Some(c) = color::stack::from_csi(params, intermediates, marker, action) {
        return Command::ColourStack(c);
    }
    if let Some(c) = cursor::from_csi(params, intermediates, marker, action) {
        return Command::Cursor(c);
    }
    if let Some(c) = modes::from_csi(params, intermediates, marker, action) {
        return Command::Mode(c);
    }
    if let Some(c) = rect::from_csi(params, intermediates, marker, action) {
        return Command::Rect(c);
    }
    if let Some(c) = multi_cursor::from_csi(params, intermediates, marker, action) {
        return Command::MultiCursor(c);
    }
    if let Some(c) = lines::scroll_from_csi(params, intermediates, marker, action) {
        return Command::Scroll(c);
    }
    if let Some(c) = lines::edit_from_csi(params, intermediates, marker, action) {
        return Command::Edit(c);
    }
    if let Some(c) = tab::from_csi(params, intermediates, marker, action) {
        return Command::Tab(c);
    }
    if let Some(c) = print::from_csi(params, intermediates, marker, action) {
        return Command::Repeat(c);
    }
    if let Some(c) = keyboard::flags::from_csi(params, intermediates, marker, action) {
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
    if let Some(c) = color::from_osc(data, bell_terminated) {
        return Command::Colour(c);
    }
    if let Some(c) = color::stack::from_osc(data, bell_terminated) {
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

/// テストで共有する、命令の記録役と入力。各機能のファイルの単体テストと、このモジュールのテストで使う。
///
/// アプリが送ったバイト列を [`Decoder`] に渡し、[`Handler`] に届く命令の種類・順序・引数を、比べられる形（[`testing::Ev`]）で残す。
/// たとえば `CSI 2 J` が画面消去に振り分けられるところまでを扱う。画面の更新は端末本体のテストで扱う。
#[cfg(test)]
pub(crate) mod testing {
    use super::{Command, Decoder, Handler, Raw};
    use crate::protocols::color;
    use crate::protocols::color::stack::Function as StackFunction;
    use crate::protocols::keyboard;
    use crate::protocols::modes::{self, Keypad, Kind, Mode};
    use crate::protocols::multi_cursor;
    use crate::protocols::report::Query;
    use crate::protocols::shell::prompt::PromptMark;
    use crate::protocols::text::charsets;
    use crate::protocols::text::rect;
    use crate::protocols::text::sgr::Attribute;
    use crate::screen::Extent;
    use crate::terminal::screen_ops::cursor::{self, Appearance, Motion};
    use crate::terminal::screen_ops::{erase, lines, tab};
    use crate::terminal::state;
    use crate::vt::osc::Terminator;
    use crate::vt::parser::Params;
    use terminal_control_functions::ecma48::ControlSequence;

    /// 端末の中の命令（カーソル・スクロール範囲・端末そのもの）の型。機能（`crate::protocols`）のテストが、
    /// 自分の命令と並べて読んだ結果の期待値に書く。
    pub(crate) use crate::terminal::screen_ops::cursor::Command as CursorCommand;
    pub(crate) use crate::terminal::screen_ops::lines::{Region, ScrollFunction};
    pub(crate) use crate::terminal::state::Command as TerminalCommand;

    /// 命令が借用している引数や本文をコピーし、次の入力を処理した後でも命令列を比較できるようにする。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum Ev {
        Print(char),
        Control(u8),
        Charset(charsets::Command),
        /// 移動と位置指定を除くカーソルの命令（保存・復元・BS・HT・CR）。
        Cursor(cursor::Command<'static>),
        CursorMove {
            motion: Motion,
            function: ControlSequence,
            params: Vec<Vec<u32>>,
        },
        CursorStyle {
            appearance: Option<Appearance>,
            params: Vec<Vec<u32>>,
        },
        Index(lines::IndexCommand),
        Tab {
            op: TabOp,
            params: Vec<Vec<u32>>,
        },
        Edit {
            function: lines::EditFunction,
            params: Vec<Vec<u32>>,
        },
        Repeat {
            count: u32,
            params: Vec<Vec<u32>>,
        },
        Terminal(state::Command),
        Prompt {
            mark: Option<PromptMark>,
            data: Vec<u8>,
            bell: bool,
        },
        /// クリップボードの命令。中身は `Debug` の書き方で比べる。
        Clipboard {
            data: Vec<u8>,
            bell: bool,
            request: String,
        },
        /// 題名・ポインターの形・字の大きさ・プログラムの状態の命令。`kind` は命令の種類、`value` は読んだ値の `Debug` の書き方。
        TypedOsc {
            kind: &'static str,
            data: Vec<u8>,
            bell: bool,
            value: String,
        },
        /// 通知の命令。中身は `Debug` の書き方で比べる。
        Notification {
            data: Vec<u8>,
            bell: bool,
            chunk: String,
        },
        /// 色の命令。要求の並びは `Debug` の書き方で比べる（借りた領域を持ち出さないため）。
        Colour {
            function: color::Function,
            data: Vec<u8>,
            bell: bool,
            requests: String,
        },
        Erase {
            function: erase::Function,
            params: Vec<Vec<u32>>,
        },
        Report {
            query: Query,
            params: Vec<Vec<u32>>,
        },
        ColourStackCsi {
            function: StackFunction,
            params: Vec<Vec<u32>>,
        },
        ColourStackOsc {
            function: StackFunction,
            bell: bool,
        },
        Rendition {
            attributes: Vec<Attribute>,
            params: Vec<Vec<u32>>,
        },
        Rect {
            op: RectOp,
            params: Vec<Vec<u32>>,
        },
        Mode {
            op: ModeOp,
            params: Vec<Vec<u32>>,
        },
        MultiCursor {
            function: multi_cursor::Function,
            targets: Vec<multi_cursor::Target>,
            params: Vec<Vec<u32>>,
        },
        Scroll {
            function: lines::ScrollFunction,
            params: Vec<Vec<u32>>,
        },
        Keyboard {
            function: keyboard::flags::Function,
            params: Vec<Vec<u32>>,
        },
        /// kitty graphics の命令（制御データと、`;` の後のペイロード）。
        Graphics(Vec<u8>, Option<Vec<u8>>),
        Esc(Vec<u8>, u8),
        Csi {
            params: Vec<Vec<u32>>,
            inter: Vec<u8>,
            marker: Option<u8>,
            action: u8,
        },
        Osc(Vec<u8>, bool),
        Dcs {
            params: Vec<Vec<u32>>,
            inter: Vec<u8>,
            marker: Option<u8>,
            action: u8,
            data: Vec<u8>,
        },
        Apc(Vec<u8>),
    }

    /// タブ位置の命令。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum TabOp {
        Set,
        Clear(tab::Scope),
    }

    /// 矩形の範囲の属性の命令（属性の並びは読んだもの）。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum RectOp {
        Change(rect::Area, Vec<Attribute>),
        Reverse(rect::Area, Vec<Attribute>),
        Extent(Extent),
    }

    /// モードの命令（モードの並びは読んだもの。`None` は番号の無い XTSAVE・XTRESTORE）。
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) enum ModeOp {
        Set(Kind, Vec<Mode>),
        Reset(Kind, Vec<Mode>),
        Save(Option<Vec<Mode>>),
        Restore(Option<Vec<Mode>>),
        Keypad(Keypad),
    }

    fn selection(s: modes::Selection<'_>) -> (Option<Vec<Mode>>, Vec<Vec<u32>>) {
        match s {
            modes::Selection::All => (None, vec![]),
            modes::Selection::Listed(m) => (Some(m.into_iter().collect()), groups(m.params())),
        }
    }

    #[derive(Default)]
    pub(crate) struct Rec(pub(crate) Vec<Ev>);

    pub(crate) fn groups(p: &Params) -> Vec<Vec<u32>> {
        p.iter().map(|g| g.to_vec()).collect()
    }

    impl Handler for Rec {
        fn command(&mut self, command: Command<'_>) {
            let ev = match command {
                Command::Print(c) => Ev::Print(c),
                Command::Control(byte) => Ev::Control(byte),
                Command::Charset(c) => Ev::Charset(c),
                Command::Index(c) => Ev::Index(c),
                Command::Tab(c) => match c {
                    tab::Command::Set => Ev::Tab {
                        op: TabOp::Set,
                        params: vec![],
                    },
                    tab::Command::Clear(c) => Ev::Tab {
                        op: TabOp::Clear(c.scope),
                        params: groups(c.params),
                    },
                },
                Command::Edit(c) => Ev::Edit {
                    function: c.function,
                    params: groups(c.params),
                },
                Command::Repeat(c) => Ev::Repeat {
                    count: c.count,
                    params: groups(c.params),
                },
                Command::Terminal(c) => Ev::Terminal(c),
                Command::Cursor(c) => match c {
                    cursor::Command::Move(m) => Ev::CursorMove {
                        motion: m.motion,
                        function: m.function,
                        params: groups(m.params),
                    },
                    cursor::Command::Save => Ev::Cursor(cursor::Command::Save),
                    cursor::Command::Restore => Ev::Cursor(cursor::Command::Restore),
                    cursor::Command::SaveSco => Ev::Cursor(cursor::Command::SaveSco),
                    cursor::Command::RestoreSco => Ev::Cursor(cursor::Command::RestoreSco),
                    cursor::Command::Style(s) => Ev::CursorStyle {
                        appearance: s.appearance,
                        params: groups(s.params),
                    },
                    cursor::Command::Backspace => Ev::Cursor(cursor::Command::Backspace),
                    cursor::Command::Tab => Ev::Cursor(cursor::Command::Tab),
                    cursor::Command::CarriageReturn => Ev::Cursor(cursor::Command::CarriageReturn),
                },
                Command::Prompt(c) => Ev::Prompt {
                    mark: c.mark,
                    data: c.data.to_vec(),
                    bell: c.bell_terminated,
                },
                Command::Clipboard(c) => Ev::Clipboard {
                    data: c.data().to_vec(),
                    bell: c.terminator() == Terminator::Bel,
                    request: format!("{:?}", c.request()),
                },
                Command::DragAndDrop(c) => Ev::TypedOsc {
                    kind: "dnd",
                    data: c.data().to_vec(),
                    bell: c.terminator() == Terminator::Bel,
                    value: format!("{:?}", c.packet()),
                },
                Command::FileTransfer(c) => Ev::TypedOsc {
                    kind: "file transfer",
                    data: c.data().to_vec(),
                    bell: c.terminator() == Terminator::Bel,
                    value: format!("{:?}", c.request()),
                },
                Command::Notification(c) => Ev::Notification {
                    data: c.data().to_vec(),
                    bell: c.terminator() == Terminator::Bel,
                    chunk: format!("{:?}", c.chunk()),
                },
                Command::Title(c) => Ev::TypedOsc {
                    kind: "title",
                    data: c.data().to_vec(),
                    bell: c.terminator() == Terminator::Bel,
                    value: format!("{:?} {:?}", c.function(), c.title()),
                },
                Command::PointerShape(c) => Ev::TypedOsc {
                    kind: "pointer",
                    data: c.data().to_vec(),
                    bell: c.terminator() == Terminator::Bel,
                    value: format!("{:?}", c.request()),
                },
                Command::TextSizing(c) => Ev::TypedOsc {
                    kind: "text sizing",
                    data: c.data().to_vec(),
                    bell: c.terminator() == Terminator::Bel,
                    value: format!("{:?}", c.sized_text()),
                },
                Command::ProgramStatus(c) => Ev::TypedOsc {
                    kind: "status",
                    data: c.data().to_vec(),
                    bell: c.terminator() == Terminator::Bel,
                    value: format!("{:?}", c.report()),
                },
                Command::Colour(c) => Ev::Colour {
                    function: c.function(),
                    data: c.data().to_vec(),
                    bell: c.terminator() == Terminator::Bel,
                    requests: format!("{:?}", c.requests().collect::<Vec<_>>()),
                },
                Command::Erase(c) => Ev::Erase {
                    function: c.function,
                    params: groups(c.params),
                },
                Command::Report(c) => Ev::Report {
                    query: c.query,
                    params: groups(c.params),
                },
                Command::ColourStack(c) => match c.syntax {
                    color::stack::Syntax::Csi(params) => Ev::ColourStackCsi {
                        function: c.function,
                        params: groups(params),
                    },
                    color::stack::Syntax::Osc { bell_terminated } => Ev::ColourStackOsc {
                        function: c.function,
                        bell: bell_terminated,
                    },
                },
                Command::Rendition(c) => Ev::Rendition {
                    attributes: c.attributes().into_iter().collect(),
                    params: groups(c.params),
                },
                Command::Rect(c) => Ev::Rect {
                    op: match c.function {
                        rect::Function::Change { area, attributes } => {
                            RectOp::Change(area, attributes.into_iter().collect())
                        }
                        rect::Function::Reverse { area, attributes } => {
                            RectOp::Reverse(area, attributes.into_iter().collect())
                        }
                        rect::Function::SelectExtent(e) => RectOp::Extent(e),
                    },
                    params: groups(c.params),
                },
                Command::Mode(c) => {
                    let (op, params) = match c {
                        modes::Command::Set(m) => (
                            ModeOp::Set(m.kind(), m.into_iter().collect()),
                            groups(m.params()),
                        ),
                        modes::Command::Reset(m) => (
                            ModeOp::Reset(m.kind(), m.into_iter().collect()),
                            groups(m.params()),
                        ),
                        modes::Command::Save(s) => {
                            let (modes, params) = selection(s);
                            (ModeOp::Save(modes), params)
                        }
                        modes::Command::Restore(s) => {
                            let (modes, params) = selection(s);
                            (ModeOp::Restore(modes), params)
                        }
                        modes::Command::Keypad(k) => (ModeOp::Keypad(k), vec![]),
                    };
                    Ev::Mode { op, params }
                }
                Command::MultiCursor(c) => Ev::MultiCursor {
                    function: c.function,
                    targets: c.targets().collect(),
                    params: groups(c.params),
                },
                Command::Scroll(c) => Ev::Scroll {
                    function: c.function,
                    params: groups(c.params),
                },
                Command::Keyboard(c) => Ev::Keyboard {
                    function: c.function,
                    params: groups(c.params),
                },
                Command::Graphics(c) => {
                    Ev::Graphics(c.control().to_vec(), c.payload().map(<[u8]>::to_vec))
                }
                Command::Raw(raw) => match raw {
                    Raw::Esc {
                        intermediates,
                        final_byte,
                    } => Ev::Esc(intermediates.to_vec(), final_byte),
                    Raw::Csi {
                        params,
                        intermediates,
                        marker,
                        action,
                    } => Ev::Csi {
                        params: groups(params),
                        inter: intermediates.to_vec(),
                        marker,
                        action,
                    },
                    Raw::Osc {
                        data,
                        bell_terminated,
                    } => Ev::Osc(data.to_vec(), bell_terminated),
                    Raw::Dcs {
                        params,
                        intermediates,
                        marker,
                        action,
                        data,
                    } => Ev::Dcs {
                        params: groups(params),
                        inter: intermediates.to_vec(),
                        marker,
                        action,
                        data: data.to_vec(),
                    },
                    Raw::Apc { data } => Ev::Apc(data.to_vec()),
                },
            };
            self.0.push(ev);
        }
    }

    pub(crate) fn decode(input: &[u8]) -> Vec<Ev> {
        let mut decoder = Decoder::new();
        let mut rec = Rec::default();
        decoder.advance(&mut rec, input);
        rec.0
    }

    /// 全部を 1 回で渡す。1 バイトずつ渡す。どの位置で 2 つに割っても同じ結果になる。
    pub(crate) fn decode_all_splits(input: &[u8]) -> Vec<Ev> {
        let whole = decode(input);
        let mut decoder = Decoder::new();
        let mut rec = Rec::default();
        for &byte in input {
            decoder.advance(&mut rec, &[byte]);
        }
        assert_eq!(rec.0, whole, "1 バイトずつ: {input:?}");

        let mut decoder = Decoder::new();
        let mut rec = Rec::default();
        for &byte in input {
            decoder.advance_byte(&mut rec, byte);
        }
        assert_eq!(rec.0, whole, "advance_byte で 1 バイトずつ: {input:?}");

        for at in 0..=input.len() {
            let mut decoder = Decoder::new();
            let mut rec = Rec::default();
            decoder.advance(&mut rec, &input[..at]);
            decoder.advance(&mut rec, &input[at..]);
            assert_eq!(rec.0, whole, "{at} で分割: {input:?}");
        }
        whole
    }

    pub(crate) fn ps(params: &[&[u32]]) -> Vec<Vec<u32>> {
        params.iter().map(|p| p.to_vec()).collect()
    }

    pub(crate) fn raw_csi(params: &[&[u32]], inter: &[u8], marker: Option<u8>, action: u8) -> Ev {
        Ev::Csi {
            params: ps(params),
            inter: inter.to_vec(),
            marker,
            action,
        }
    }

    /// 題名・ポインターの形・字の大きさ・プログラムの状態の命令（[`Ev::TypedOsc`]）と、型の無い OSC を、
    /// 種類・中身・BEL で終わったか・読んだ値の組にする。種類は、型の無い OSC なら `"raw"`（読んだ値は空）。
    /// ほかの命令が混ざっていたら panic する。
    pub(crate) fn typed_osc(events: &[Ev]) -> Vec<(&'static str, Vec<u8>, bool, String)> {
        events
            .iter()
            .map(|e| match e {
                Ev::TypedOsc {
                    kind,
                    data,
                    bell,
                    value,
                } => (*kind, data.clone(), *bell, value.clone()),
                Ev::Osc(data, bell) => ("raw", data.clone(), *bell, String::new()),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    /// 命令を 1 つずつ、持っている関数に渡す。
    pub(crate) struct Check<F>(pub(crate) F);

    impl<F: FnMut(Command<'_>)> Handler for Check<F> {
        fn command(&mut self, command: Command<'_>) {
            (self.0)(command);
        }
    }

    /// `bytes` を読み、届いた命令がちょうど 1 つで、それを `check` に渡す。
    ///
    /// 復元用に書き出した命令（各機能の `write_*`）を読み戻すテストで使う。読み手と書き手が同時に変わっても
    /// 規格とのずれを検出できるよう、そのテストでは出力のバイト列もリテラルと直接比べる。
    pub(crate) fn check_one(bytes: &[u8], check: impl FnOnce(Command<'_>)) {
        let mut pending = Some(check);
        Decoder::new().advance(
            &mut Check(|cmd: Command<'_>| {
                pending.take().expect("余分な命令が届いた")(cmd);
            }),
            bytes,
        );
        assert!(pending.is_none(), "命令が届かなかった");
    }

    /// `f` が書き出したバイト列。
    pub(crate) fn bytes(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut out = Vec::new();
        f(&mut out);
        out
    }

    /// 書き込みの区切り方で結果が変わらないことを確かめるテストで共有する入力。
    pub(crate) mod inputs {
        /// 固定のバイト列。字・壊れた UTF-8・C0・ESC・CSI・OSC・DCS・APC・SOS と PM・CAN と SUB での取り消し・それらを混ぜた列。
        pub(crate) fn fixed() -> Vec<&'static [u8]> {
            vec![
        // 個別の命令の値は各モジュールで検証する。ここでは境界値を含む入力を途中で切る。
        b"abc",
        b"\x1b]133;E\x07",
        b"\x1b]133;a\x07",
        b"\x1b]133;\x07",
        b"\x1b]133\x07",
        b"\x1b[J\x1b[0J\x1b[1J\x1b[2J\x1b[3J\x1b[22J\x1b[4J",
        b"\x1b[K\x1b[0K\x1b[1K\x1b[2K\x1b[3K\x1b[22K",
        b"\x1bH\x1b[g\x1b[0g\x1b[3g\x1b[1g\x1b[2g\x1b[4g\x1b[5g\x1b[99g\x1b[4294967295g\x1b[3;1g\x1b[0:3g\x1b[;3g",
        b"\x1b[ q\x1b[0 q\x1b[1 q\x1b[2 q\x1b[3 q\x1b[4 q\x1b[5 q\x1b[6 q\x1b[7 q\x1b[99 q\x1b[4294967295 q\x1b[2;9 q\x1b[3:1 q\x1b[;2 q",
        b"\x1b[>u\x1b[>1;2u\x1b[>3:5u\x1b[<u\x1b[<0u\x1b[<7u\x1b[=5u\x1b[=5;0u\x1b[=5;2u\x1b[=5:9;3:1u\x1b[=1;4u\x1b[=u\x1b[?u\x1b[?5u\x1b[>1 u\x1b[u\x1b[>4294967295u",
        b"\x1b[m\x1b[;1m\x1b[38;9;1;4:7;21;4:0;4m",
        b"\x1b[38:2::1:2:3;48;5;300;58;5;9;3m\x1b[91;107;59;39;49;221;222;99m",
        b"\x1b[38:2:4:5:6;48:5:7;38;2;1;2m",
        b"\x1b]133;A\x07",
        b"\x1b]133;B\x1b\\",
        b"\x1b]133;C\x07",
        b"\x1b]133;D\x07",
        b"\x1b]133;D;0\x07\x1b]133;A;aid=1;cl=m\x07",
        b"\x1b]133;Ax\x07",
        b"\x1b[r\x1b[0;0r\x1b[;r\x1b[3r\x1b[;4r\x1b[2;5r\x1b[5;2r\x1b[2;0r\x1b[2;99999999999r\x1b[2;5;7r\x1b[2:9;5:9r",
        b"",
        b"plain ASCII",
        "aé日😀".as_bytes(),
        b"\x80",
        b"\xc0\xaf",
        b"\xe6\x97a",
        b"\xe6\x1b7",
        b"a\r\n\x07\x08b",
        b"\t\x1b[A\x1b[0B\x1b[3e\x1b[C\x1b[2a\x1b[D\x1b[E\x1b[2F\x1b[G\x1b[5`\x1b[d\x1b[H\x1b[3;7H\x1b[;7f\x1b[2:5A\x1b[1;2I\x1b[Z\x1b[?5A\x1b[5$A",
        b"\x1b7",
        b"\x1b(0",
        b"\x1b)0\x0ex\x0fx",
        b"\x1b(C\x1b*A\x1b+0\x1bn\x1bo\x1b8",
        b"\x1b(%5\x1b-A",
        b"\x1b#8",
        b"\x1b !\"Fa",
        b"\x1b[m",
        b"\x1b[1;31m",
        b"\x1b[38:2::255:0:0m",
        b"\x1b[?25h",
        b"\x1b[J\x1b[0J\x1b[;J\x1b[2;5J\x1b[2:1J\x1b[22J\x1b[4J\x1b[?2J",
        b"\x1b[K\x1b[1K\x1b[3K\x1b[22K\x1b[?2K\x1b[2$K",
        b"\x1b[2 q",
        b"\x1b[?1$p",
        b"\x1b[m\x1b[;1m\x1b[38;9;1;4:7;21m\x1b[38:2::1:2:3;48;5;300;58;5;9m\x1b[91;107;59;221;222m\x1b[>4m\x1b[1$m",
        b"\x1b[1;2;3;4;7;38;9;1$r\x1b[0;0;0;0$t\x1b[1;1;1;1;38;9;1$t\x1b[*x\x1b[2*x\x1b[3*x\x1b[1!$t",
        b"\x1b[?1;25:1;9999h\x1b[4;20;25l\x1b[?s\x1b[?1000;1049r\x1b=\x1b>\x1b[>1h\x1b[?1!h\x1b[s\x1b#=",
        b"\x1b[> q\x1b[>1;2:1:2:3;0;4;4:1:1:2:2:9;7:1 q\x1b[>30;2:1:2:3 q\x1b[>7 q\x1b[>100 q\x1b[>101 q",
        b"\x1b[+T\x1b[0+T\x1b[5:1+T\x1b[1;2+T",
        b"\x1b[>1;2u\x1b[>u\x1b[<0u\x1b[<3u\x1b[=5:1;3u\x1b[=1;4u\x1b[=u\x1b[?u\x1b[?5u\x1b[>1 u\x1b[u",
        b"\x1b[1?2;3mA",
        b"\x1b]0;title\x07",
        b"\x1b]8;;https://example.com\x1b\\link",
        b"\x1b]133;A\x07$ \x1b]133;B\x1b\\ls\r\n\x1b]133;C\x07out\x1b]133;D;0\x07",
        b"\x1b]133;A;aid=1\x1b\\\x1b]133;E\x07\x1b]133\x07\x1b]0133;A\x07",
        b"\x1b]4;1;?;2;rgb:ff/00/00\x07\x1b]10;?;#123\x1b\\\x1b]104\x07\x1b]110;x\x07",
        b"\x1b]21;foreground=?;cursor;a\xffb=1;visual_bell=\x1b\\\x1b]0004;?\x07\x1b]4\x07",
        b"\x1b[c\x1b[0;5c\x1b[>c\x1b[1c\x1b[5n\x1b[6:1n\x1b[?6n\x1b[7n\x1b[$p\x1b[?1;2$p\x1b[?1!$p\x1b[1$$p",
        b"\x1b[#P\x1b[3;1#Q\x1b[#R\x1b[?#R\x1b]30001\x07\x1b]30101\x1b\\\x1b]30001;x\x07\x1b]030001\x07",
        b"\x1bD\x1bE\x1bM\x1bH\x1bc\x1b#8\x07\n\x0b\x0c\x1b[@\x1b[3@\x1b[P\x1b[2P\x1b[L\x1b[2L\x1b[M\x1b[2M\x1b[X\x1b[2X\x1b[S\x1b[2S\x1b[1;2S\x1b[T\x1b[2T\x1b[1;2T\x1b[r\x1b[2;5r\x1b[;4r\x1b[0;0r\x1b[g\x1b[3g\x1b[2g\x1b[3;1g\x1b[b\x1b[3b\x1b[99999999999b",
        b"\x1b[0 q\x1b[1 q\x1b[6 q\x1b[7 q\x1b[2;9 q\x1b[s\x1b[u\x1b[1s\x1b[?2@\x1b[$P\x1b[2 M\x1b[>2;4r\x1b[?3g\x1b[?2b\x1b D\x1b#E",
        b"\x1bP1;2$qm\x1b\\",
        b"\x1b_Ga=T,f=100;AAAA\x1b\\",
        b"\x1bXsecret\x1b\\a",
        b"\x1b^pm\x1b\\a",
        b"\x1b[1\x18a",
        b"\x1b]0;abc\x1ad",
        "x\x1b[1;38:2::1:2:3mé\x1b]0;タイトル\x07\x1bP1$rm\x1b\\\x1b_Ga=q\x1b\\\x1bXjunk\x1b\\日\x1b(0y".as_bytes(),
    ]
        }

        /// 決まった列を出す乱数（種が同じなら、いつも同じ列）。種に 0 を渡すと 0 しか出ないので、0 以外を渡す。
        pub(crate) struct XorShift(pub(crate) u64);

        impl XorShift {
            pub(crate) fn next(&mut self) -> u64 {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                self.0
            }
        }

        /// 制御のバイトに寄せたランダムな入力。半分のバイトを `SPECIAL` から選ぶ。
        pub(crate) fn random(seed: u64, len: usize) -> Vec<u8> {
            const SPECIAL: &[u8] = b"\x1b\x18\x1a\x07\x9c\x90\x9b\x9d\x98\x9e\x9f[]P_X^\\;:?><= 0123456789mHqGJKhlrstxT$*+\xe3\xe1\x85\xf0\xf4\xc0\xff\x7f\x00\n";
            let mut rng = XorShift(seed);
            (0..len)
                .map(|_| {
                    let r = rng.next();
                    if r.is_multiple_of(2) {
                        SPECIAL[(r >> 8) as usize % SPECIAL.len()]
                    } else {
                        (r >> 8) as u8
                    }
                })
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    //! 命令をまとめる所（[`Decoder`]）全体のテスト。アプリが送ったバイト列を渡し、[`Handler`] に届く命令の種類・
    //! 順序・引数を確かめる。各機能の命令の読み方は、その機能のモジュールのテストで調べる。ここでは特に次の境界を検証する。
    //! - 同じ構文を複数の機能が受理していないか（`at_most_one_feature_claims_a_sequence`）。
    //! - 命令に変換したときに、パーサーが読んだ情報が失われないか（`fixed_inputs_match_parser` など）。
    //! - 入力を分割しても、命令の区切りや振り分けが変わらないか。
    //! - どの機能のものでもない制御と、型の無いシーケンス（[`Raw`]）の扱い。

    use super::testing::{
        decode, decode_all_splits, groups, inputs, ps, raw_csi, typed_osc, Ev, ModeOp, Rec, RectOp,
        TabOp,
    };
    use super::*;
    use crate::protocols::modes::{Keypad, Kind};
    use crate::protocols::text::charsets::{Designation, GraphicSet, LockingShift};
    use crate::terminal::screen_ops::erase::Function;
    use terminal_control_functions::dec::{self, EscFinal};
    use terminal_control_functions::ecma48::{ControlSequence, CsiKey, IndependentControl, C0, C1};
    use terminal_control_functions::{kitty, xterm};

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

    /// 不正な UTF-8 は置換文字にし、SOS と PM の中身は捨てる。
    /// 各区間の直後の文字が欠けずに届くかを見る。
    #[test]
    fn text_resumes_after_invalid_utf8_and_discarded_strings() {
        assert_eq!(
            decode_all_splits(b"\xe6\x97a\x1bXsecret\x1b\\b\x1b^pm\x1b\\c"),
            vec![
                Ev::Print('\u{fffd}'),
                Ev::Print('a'),
                Ev::Print('b'),
                Ev::Print('c')
            ]
        );
    }

    /// 通常の文字に続く CR・LF・BEL が、それぞれカーソル・行送り・ベルの命令として入力順に届く。
    #[test]
    fn c0_is_control() {
        assert_eq!(
            decode_all_splits(b"a\r\n\x07"),
            vec![
                Ev::Print('a'),
                Ev::Cursor(cursor::Command::CarriageReturn),
                Ev::Index(lines::IndexCommand::LineFeed(lines::Control::Lf)),
                Ev::Terminal(state::Command::Bell),
            ]
        );
    }

    /// 同じ終端バイト 7 でも、ESC 7 はカーソル保存、ESC ( 7 は文字集合指定として届く。
    #[test]
    fn cursor_save_and_restore() {
        assert_eq!(
            decode_all_splits(b"\x1b7a\x1b8\x1b(7"),
            vec![
                Ev::Cursor(cursor::Command::Save),
                Ev::Print('a'),
                Ev::Cursor(cursor::Command::Restore),
                Ev::Charset(charsets::Command::Designate(Designation {
                    set: GraphicSet::G0,
                    final_byte: b'7',
                })),
            ]
        );
    }

    /// パーサーが分けた DCS のヘッダーと本文を、未対応の命令として欠落なく呼び出し側に渡す。
    #[test]
    fn dcs_preserves_header_and_data() {
        assert_eq!(
            decode_all_splits(b"\x1bP1;2$qm\x1b\\"),
            vec![Ev::Dcs {
                params: vec![vec![1], vec![2]],
                inter: b"$".to_vec(),
                marker: None,
                action: b'q',
                data: b"m".to_vec(),
            }]
        );
    }

    /// 画像以外の APC と空の APC が連続しても、独立した二つの生の命令として届く。
    #[test]
    fn apc_preserves_data() {
        assert_eq!(
            decode_all_splits(b"\x1b_Xa=q\x1b\\\x1b_\x1b\\"),
            vec![Ev::Apc(b"Xa=q".to_vec()), Ev::Apc(vec![])]
        );
    }

    /// CSI の途中で CAN が来たら、未完成の命令は発行せず、CAN と次の文字を順に渡す。
    #[test]
    fn can_cancels_sequence() {
        assert_eq!(
            decode_all_splits(b"\x1b[1\x18a"),
            vec![Ev::Control(0x18), Ev::Print('a')]
        );
    }

    /// Decoder に指定した長さの上限が内部のパーサーにも伝わり、呼び出し側に届く OSC の長さを制限する。
    #[test]
    fn string_length_is_capped() {
        let mut decoder = Decoder::with_max_string_len(4);
        let mut rec = Rec::default();
        decoder.advance(&mut rec, b"\x1b]9;abcdefgh\x07");
        assert_eq!(rec.0, vec![Ev::Osc(b"9;ab".to_vec(), true)]);
    }

    /// 未対応の OSC でも BEL と ST のどちらで終わったかを残し、ST の直後の文字は別に渡す。
    #[test]
    fn osc_terminated_by_bel_and_st() {
        assert_eq!(
            decode_all_splits(b"\x1b]9;t\x07"),
            vec![Ev::Osc(b"9;t".to_vec(), true)]
        );
        assert_eq!(
            decode_all_splits(b"\x1b]9;t\x1b\\x"),
            vec![Ev::Osc(b"9;t".to_vec(), false), Ev::Print('x')]
        );
    }

    /// 型を割り当てる機能の無い番号の OSC は、番号と終端を保って生のまま届く。
    #[test]
    fn unknown_osc_numbers_stay_raw() {
        let kinds = typed_osc(&decode_all_splits(b"\x1b]3;x\x07\x1b]9999;x\x07"));
        let s = |v: &str| v.to_string();
        assert_eq!(
            kinds,
            vec![
                ("raw", b"3;x".to_vec(), true, s("")),
                ("raw", b"9999;x".to_vec(), true, s("")),
            ]
        );
    }

    /// 型の付かない CSI でも、パーサーが区別した数値のまとまり、印、中間バイト、終端を復元できる。
    #[test]
    fn csi_preserves_params_intermediates_and_marker() {
        // 型の無い構文（中間バイト付きの SGR）
        assert_eq!(
            decode_all_splits(b"\x1b[1;38:5:196$m"),
            vec![Ev::Csi {
                params: vec![vec![1], vec![38, 5, 196]],
                inter: b"$".to_vec(),
                marker: None,
                action: b'm',
            }]
        );
        assert_eq!(
            decode_all_splits(b"\x1b[?1$w"),
            vec![Ev::Csi {
                params: vec![vec![1]],
                inter: b"$".to_vec(),
                marker: Some(b'?'),
                action: b'w',
            }]
        );
    }

    /// 既知の終端に別の印や中間バイトを付けたとき、該当する機能がなければ元の CSI や ESC を渡す。
    #[test]
    fn remaining_commands_with_marker_or_intermediate_stay_raw() {
        assert_eq!(
            decode_all_splits(
                b"\x1b[?2@\x1b[$P\x1b[>1L\x1b[2 M\x1b[?3X\x1b[?2S\x1b[2$T\x1b[>2;4r\x1b[2;4 r\x1b[?3g\x1b[3$g\x1b[?2b\x1b[2 b\x1b[=1 q\x1b[?2 q\x1b[2!q\x1b[2$q\x1b[>s\x1b[ s\x1b[$u\x1b D\x1b#E\x1b#D\x1b!c"
            ),
            vec![
                raw_csi(&[&[2]], b"", Some(b'?'), b'@'),
                raw_csi(&[], b"$", None, b'P'),
                raw_csi(&[&[1]], b"", Some(b'>'), b'L'),
                raw_csi(&[&[2]], b" ", None, b'M'),
                raw_csi(&[&[3]], b"", Some(b'?'), b'X'),
                raw_csi(&[&[2]], b"", Some(b'?'), b'S'),
                raw_csi(&[&[2]], b"$", None, b'T'),
                raw_csi(&[&[2], &[4]], b"", Some(b'>'), b'r'),
                raw_csi(&[&[2], &[4]], b" ", None, b'r'),
                raw_csi(&[&[3]], b"", Some(b'?'), b'g'),
                raw_csi(&[&[3]], b"$", None, b'g'),
                raw_csi(&[&[2]], b"", Some(b'?'), b'b'),
                raw_csi(&[&[2]], b" ", None, b'b'),
                raw_csi(&[&[1]], b" ", Some(b'='), b'q'),
                raw_csi(&[&[2]], b" ", Some(b'?'), b'q'),
                raw_csi(&[&[2]], b"!", None, b'q'),
                raw_csi(&[&[2]], b"$", None, b'q'),
                raw_csi(&[], b"", Some(b'>'), b's'),
                raw_csi(&[], b" ", None, b's'),
                raw_csi(&[], b"$", None, b'u'),
                Ev::Esc(b" ".to_vec(), b'D'),
                Ev::Esc(b"#".to_vec(), b'E'),
                Ev::Esc(b"#".to_vec(), b'D'),
                Ev::Esc(b"!".to_vec(), b'c'),
            ]
        );
    }

    /// u で終わる CSI を印で振り分ける。
    /// キーボード操作、未対応の指定、印のないカーソル復元を区別する。
    #[test]
    fn keyboard_commands() {
        use keyboard::flags::Function as F;
        assert_eq!(
            decode_all_splits(b"\x1b[>1;2u\x1b[<u\x1b[=5;2u\x1b[?u\x1b[=1;4u\x1b[>1 u\x1b[u"),
            vec![
                Ev::Keyboard {
                    function: F::Push { flags: 1 },
                    params: ps(&[&[1], &[2]])
                },
                Ev::Keyboard {
                    function: F::Pop { count: 1 },
                    params: vec![]
                },
                Ev::Keyboard {
                    function: F::Set {
                        flags: 5,
                        mode: kitty::keyboard::SetMode::Set
                    },
                    params: ps(&[&[5], &[2]])
                },
                Ev::Keyboard {
                    function: F::Query,
                    params: vec![]
                },
                raw_csi(&[&[1], &[4]], b"", Some(b'='), b'u'),
                raw_csi(&[&[1]], b" ", Some(b'>'), b'u'),
                Ev::Cursor(cursor::Command::RestoreSco),
            ]
        );
    }

    /// パーサーが分けた CSI のパラメーターを写して持つ（機能の関数に `Params` を渡すため）。
    #[derive(Default)]
    struct CsiParams(Option<Params>);

    impl Perform for CsiParams {
        fn csi_dispatch(&mut self, params: &Params, _: &[u8], _: Option<u8>, _: u8) {
            self.0 = Some(params.clone());
        }
    }

    /// 同じ構文を複数の機能が受理すると、振り分けの順番で結果が変わる。
    /// 各機能を直接呼び、受理する機能が高々一つか調べる。
    #[test]
    fn at_most_one_feature_claims_a_sequence() {
        for intermediates in [&b""[..], b"(", b")", b"*", b"+", b"-", b"#", b"(%", b" "] {
            for final_byte in 0x30..=0x7E {
                let claims = [
                    charsets::from_esc(intermediates, final_byte).is_some(),
                    cursor::from_esc(intermediates, final_byte).is_some(),
                    modes::from_esc(intermediates, final_byte).is_some(),
                    lines::index_from_esc(intermediates, final_byte).is_some(),
                    tab::from_esc(intermediates, final_byte).is_some(),
                    state::from_esc(intermediates, final_byte).is_some(),
                ];
                assert!(
                    claims.iter().filter(|&&c| c).count() <= 1,
                    "{intermediates:?} {final_byte:#x}"
                );
            }
        }
        // CSI の機能の関数。CSI に型を割り当てる機能を足したら、ここにも足す。
        let mut params = Vec::new();
        for input in [
            &b"\x1b[0m"[..],
            b"\x1b[5m",
            b"\x1b[6m",
            b"\x1b[0;5m",
            b"\x1b[2m",
            b"\x1b[30m",
            b"\x1b[1;2m",
        ] {
            let mut parser = Parser::new();
            let mut rec = CsiParams::default();
            parser.advance(&mut rec, input);
            params.push(rec.0.expect("CSI"));
        }
        params.push(Params::default());
        for marker in [None, Some(b'?'), Some(b'>'), Some(b'<'), Some(b'=')] {
            for intermediates in [&b""[..], b"$", b"#", b" ", b"*", b"+", b"!$", b"$$", b"!#"] {
                for action in 0x40..=0x7E {
                    for p in &params {
                        let claims = [
                            erase::from_csi(p, intermediates, marker, action).is_some(),
                            report::from_csi(p, intermediates, marker, action).is_some(),
                            color::stack::from_csi(p, intermediates, marker, action).is_some(),
                            cursor::from_csi(p, intermediates, marker, action).is_some(),
                            sgr::from_csi(p, intermediates, marker, action).is_some(),
                            rect::from_csi(p, intermediates, marker, action).is_some(),
                            modes::from_csi(p, intermediates, marker, action).is_some(),
                            multi_cursor::from_csi(p, intermediates, marker, action).is_some(),
                            lines::scroll_from_csi(p, intermediates, marker, action).is_some(),
                            lines::edit_from_csi(p, intermediates, marker, action).is_some(),
                            tab::from_csi(p, intermediates, marker, action).is_some(),
                            print::from_csi(p, intermediates, marker, action).is_some(),
                            keyboard::flags::from_csi(p, intermediates, marker, action).is_some(),
                        ];
                        assert!(
                            claims.iter().filter(|&&c| c).count() <= 1,
                            "{marker:?} {intermediates:?} {action:#x} {p:?}"
                        );
                    }
                }
            }
        }
        // C0 の機能の関数。
        for byte in 0x00..=0x1F {
            let claims = [
                charsets::from_control(byte).is_some(),
                cursor::from_control(byte).is_some(),
                lines::index_from_control(byte).is_some(),
                state::from_control(byte).is_some(),
            ];
            assert!(claims.iter().filter(|&&c| c).count() <= 1, "{byte:#x}");
        }
        // OSC の機能の関数。OSC に型を割り当てる機能を足したら、ここにも足す。
        for data in [
            &b"133;A"[..],
            b"133",
            b"0133;A",
            b"0;t",
            b"4;1;?",
            b"52;c;?",
            b"104",
            b"110;x",
            b"21;foreground=?",
            b"10",
            b"0004;?",
            b"30001",
            b"30101",
            b"30001;133",
            b"7501;x",
            b"1;x",
            b"2",
            b"22;?text",
            b"66;s=2;a",
            b"99;;x",
            b"5522",
            b"72;t=q",
            b"5113;ac=finish;id=a",
            b"",
        ] {
            let claims = [
                prompt::from_osc(data, true).is_some(),
                color::from_osc(data, true).is_some(),
                color::stack::from_osc(data, true).is_some(),
                clipboard::from_osc(data, true).is_some(),
                notification::from_osc(data, true).is_some(),
                title::from_osc(data, true).is_some(),
                pointer_shape::from_osc(data, true).is_some(),
                text_sizing::from_osc(data, true).is_some(),
                program_status::from_osc(data, true).is_some(),
                dnd::from_osc(data, true).is_some(),
                file_transfer::from_osc(data, true).is_some(),
            ];
            assert!(claims.iter().filter(|&&c| c).count() <= 1, "{data:?}");
        }
    }

    #[derive(Default)]
    struct PerformRec(Vec<Ev>);

    impl Perform for PerformRec {
        fn print(&mut self, c: char) {
            self.0.push(Ev::Print(c));
        }
        fn execute(&mut self, byte: u8) {
            self.0.push(Ev::Control(byte));
        }
        fn esc_dispatch(&mut self, inter: &[u8], byte: u8) {
            self.0.push(Ev::Esc(inter.to_vec(), byte));
        }
        fn csi_dispatch(&mut self, params: &Params, inter: &[u8], marker: Option<u8>, action: u8) {
            self.0.push(Ev::Csi {
                params: groups(params),
                inter: inter.to_vec(),
                marker,
                action,
            });
        }
        fn osc_dispatch(&mut self, data: &[u8], bell: bool) {
            self.0.push(Ev::Osc(data.to_vec(), bell));
        }
        fn dcs_dispatch(
            &mut self,
            params: &Params,
            inter: &[u8],
            marker: Option<u8>,
            action: u8,
            data: &[u8],
        ) {
            self.0.push(Ev::Dcs {
                params: groups(params),
                inter: inter.to_vec(),
                marker,
                action,
                data: data.to_vec(),
            });
        }
        fn apc_dispatch(&mut self, data: &[u8]) {
            self.0.push(Ev::Apc(data.to_vec()));
        }
    }

    /// キーとパラメーターから、パーサーが分けたときの CSI の構文に戻す。
    fn csi_syntax(key: CsiKey, params: Vec<Vec<u32>>) -> Ev {
        Ev::Csi {
            params,
            inter: key.intermediate.into_iter().collect(),
            marker: key.private_marker,
            action: key.final_byte,
        }
    }

    /// 型を割り当てた命令を、パーサーが分けたときの構文に戻す（[`Parser`] の結果と比べるため）。
    /// 値は規格定義の crate から作る（バイトのリテラルの期待値は、各機能のテストに書く）。
    /// 型を割り当てた命令は、元の構文に戻せる形（元の終端バイト・中身・パラメーター）を持つので、
    /// 戻したものはパーサーの結果と 1 対 1 で一致する。
    fn syntax(evs: Vec<Ev>) -> Vec<Ev> {
        evs.into_iter()
            .map(|ev| match ev {
                Ev::Charset(charsets::Command::Designate(d)) => {
                    Ev::Esc(vec![d.set.designator_94()], d.final_byte)
                }
                Ev::Charset(charsets::Command::Select(shift)) => match shift {
                    LockingShift::Ls0 => Ev::Control(u8::from(C0::Si)),
                    LockingShift::Ls1 => Ev::Control(u8::from(C0::So)),
                    LockingShift::Ls2 => Ev::Esc(vec![], u8::from(IndependentControl::Ls2)),
                    LockingShift::Ls3 => Ev::Esc(vec![], u8::from(IndependentControl::Ls3)),
                },
                Ev::Cursor(cursor::Command::Save) => Ev::Esc(vec![], u8::from(EscFinal::Decsc)),
                Ev::Cursor(cursor::Command::Restore) => Ev::Esc(vec![], u8::from(EscFinal::Decrc)),
                Ev::Cursor(cursor::Command::SaveSco) => {
                    csi_syntax(xterm::ControlSequence::Scosc.key(), vec![])
                }
                Ev::Cursor(cursor::Command::RestoreSco) => {
                    csi_syntax(xterm::ControlSequence::Scorc.key(), vec![])
                }
                Ev::CursorStyle { params, .. } => {
                    csi_syntax(dec::ControlSequence::Decscusr.key(), params)
                }
                Ev::Index(lines::IndexCommand::Index) => Ev::Esc(vec![], dec::C1::Ind.esc_final()),
                Ev::Index(lines::IndexCommand::NextLine) => Ev::Esc(vec![], C1::Nel.esc_final()),
                Ev::Index(lines::IndexCommand::ReverseIndex) => Ev::Esc(vec![], C1::Ri.esc_final()),
                Ev::Index(lines::IndexCommand::LineFeed(c)) => Ev::Control(match c {
                    lines::Control::Lf => u8::from(C0::Lf),
                    lines::Control::Vt => u8::from(C0::Vt),
                    lines::Control::Ff => u8::from(C0::Ff),
                }),
                Ev::Tab { op: TabOp::Set, .. } => Ev::Esc(vec![], C1::Hts.esc_final()),
                Ev::Tab { params, .. } => csi_syntax(ControlSequence::Tbc.key(), params),
                Ev::Edit { function, params } => csi_syntax(function.key(), params),
                Ev::Repeat { params, .. } => csi_syntax(ControlSequence::Rep.key(), params),
                Ev::Terminal(state::Command::Bell) => Ev::Control(u8::from(C0::Bel)),
                Ev::Terminal(state::Command::FullReset) => {
                    Ev::Esc(vec![], u8::from(IndependentControl::Ris))
                }
                Ev::Terminal(state::Command::AlignmentTest) => Ev::Esc(
                    vec![dec::HashFinal::INTERMEDIATE],
                    u8::from(dec::HashFinal::Decaln),
                ),
                Ev::Cursor(cursor::Command::Backspace) => Ev::Control(u8::from(C0::Bs)),
                Ev::Cursor(cursor::Command::Tab) => Ev::Control(u8::from(C0::Ht)),
                Ev::Cursor(cursor::Command::CarriageReturn) => Ev::Control(u8::from(C0::Cr)),
                Ev::CursorMove {
                    function, params, ..
                } => Ev::Csi {
                    params,
                    inter: vec![],
                    marker: None,
                    action: function.key().final_byte,
                },
                Ev::Prompt { data, bell, .. } => Ev::Osc(data, bell),
                Ev::Colour { data, bell, .. } => Ev::Osc(data, bell),
                Ev::Clipboard { data, bell, .. } => Ev::Osc(data, bell),
                Ev::Notification { data, bell, .. } => Ev::Osc(data, bell),
                Ev::TypedOsc { data, bell, .. } => Ev::Osc(data, bell),
                Ev::Erase { function, params } => Ev::Csi {
                    params,
                    inter: vec![],
                    marker: None,
                    action: match function {
                        Function::InPage(_) => ControlSequence::Ed.key().final_byte,
                        Function::InLine(_) => ControlSequence::El.key().final_byte,
                        Function::Characters(_) => ControlSequence::Ech.key().final_byte,
                    },
                },
                Ev::Report { query, params } => csi_syntax(query.key(), params),
                Ev::ColourStackCsi { function, params } => csi_syntax(function.csi_key(), params),
                Ev::ColourStackOsc { function, bell } => {
                    let number = function.osc_number().expect("OSC の形のある操作");
                    Ev::Osc(number.to_string().into_bytes(), bell)
                }
                Ev::Rendition { params, .. } => csi_syntax(ControlSequence::Sgr.key(), params),
                Ev::Rect { op, params } => csi_syntax(
                    match op {
                        RectOp::Change(..) => dec::ControlSequence::Deccara.key(),
                        RectOp::Reverse(..) => dec::ControlSequence::Decrara.key(),
                        RectOp::Extent(_) => dec::ControlSequence::Decsace.key(),
                    },
                    params,
                ),
                Ev::Mode {
                    op: ModeOp::Keypad(k),
                    ..
                } => Ev::Esc(
                    vec![],
                    match k {
                        Keypad::Application => u8::from(EscFinal::Deckpam),
                        Keypad::Numeric => u8::from(EscFinal::Deckpnm),
                    },
                ),
                Ev::Mode { op, params } => csi_syntax(
                    match op {
                        ModeOp::Set(Kind::Ansi, _) => ControlSequence::Sm.key(),
                        ModeOp::Reset(Kind::Ansi, _) => ControlSequence::Rm.key(),
                        ModeOp::Set(Kind::Private, _) => dec::ControlSequence::Decset.key(),
                        ModeOp::Reset(Kind::Private, _) => dec::ControlSequence::Decrst.key(),
                        ModeOp::Save(_) => xterm::ControlSequence::Xtsave.key(),
                        ModeOp::Restore(_) => xterm::ControlSequence::Xtrestore.key(),
                        ModeOp::Keypad(_) => unreachable!(),
                    },
                    params,
                ),
                Ev::MultiCursor { params, .. } => {
                    csi_syntax(kitty::ControlSequence::MultipleCursors.key(), params)
                }
                Ev::Scroll { function, params } => csi_syntax(function.key(), params),
                Ev::Keyboard { function, params } => csi_syntax(function.key(), params),
                Ev::Graphics(control, payload) => {
                    let mut data = vec![b'G'];
                    data.extend(control);
                    if let Some(payload) = payload {
                        data.push(b';');
                        data.extend(payload);
                    }
                    Ev::Apc(data)
                }
                ev => ev,
            })
            .collect()
    }

    /// UTF-8 や制御シーケンスの途中で入力が途切れても、一括で渡したときと同じ命令が同じ順で届く。
    #[test]
    fn fixed_inputs_are_split_invariant() {
        for input in inputs::fixed() {
            decode_all_splits(input);
        }
    }

    /// 回数の途中や区切り文字の直後で書き込みが途切れても、桁や引数の境界がずれない。
    /// 最大値を超える数も含め、分割した結果を一括入力と比較する。
    #[test]
    fn count_commands_are_split_invariant() {
        for action in ['@', 'P', 'L', 'M', 'X', 'S', 'T', 'b'] {
            for params in [
                "",
                "0",
                ";",
                "3",
                "4294967295",
                "99999999999",
                "2;9",
                "0;9",
                "5:7",
                ";5",
            ] {
                let input = format!("\x1b[{params}{action}");
                decode_all_splits(input.as_bytes());
            }
        }
    }

    /// 型付き命令から元の構文を再構成し、同じ入力を Parser だけで読んだ結果と比べて情報の欠落を検出する。
    #[test]
    fn fixed_inputs_match_parser() {
        for input in inputs::fixed() {
            let mut parser = Parser::new();
            let mut rec = PerformRec::default();
            parser.advance(&mut rec, input);
            assert_eq!(syntax(decode(input)), rec.0, "Parser と一致: {input:?}");
        }
    }

    /// 乱数で作った入力を途中で切り、分割による差と Parser との差を調べる。
    /// 次の入力に未完成の命令を持ち越す場合も比べる。
    #[test]
    fn random_inputs_match_parser_and_are_split_invariant() {
        let mut rng = inputs::XorShift(0x9E37_79B9_7F4A_7C15);
        let mut decoder = Decoder::new();
        let mut parser = Parser::new();
        let mut rec = Rec::default();
        let mut perform_rec = PerformRec::default();
        for _ in 0..2000 {
            let seed = rng.next();
            let len = (rng.next() % 301) as usize;
            let input = inputs::random(seed, len);
            let cut = (rng.next() % (input.len() as u64 + 1)) as usize;

            let whole = decode(&input);
            let mut whole_parser = Parser::new();
            let mut whole_rec = PerformRec::default();
            whole_parser.advance(&mut whole_rec, &input);
            assert_eq!(
                syntax(whole.clone()),
                whole_rec.0,
                "Parser と一致: seed={seed:#x}"
            );

            let mut split = Decoder::new();
            let mut split_rec = Rec::default();
            split.advance(&mut split_rec, &input[..cut]);
            split.advance(&mut split_rec, &input[cut..]);
            assert_eq!(split_rec.0, whole, "{cut} で分割: seed={seed:#x}");

            // 同じ Decoder と Parser を使い続け、前の入力の途中の状態も引き継ぐ。
            decoder.advance(&mut rec, &input[..cut]);
            decoder.advance(&mut rec, &input[cut..]);
            parser.advance(&mut perform_rec, &input);
            assert_eq!(
                syntax(std::mem::take(&mut rec.0)),
                perform_rec.0,
                "状態を引き継ぐ: seed={seed:#x}"
            );
            perform_rec.0.clear();
        }
    }

    mod allocations {
        //! [`Decoder`] が、命令を渡すたびにヒープを確保しないことを確かめる。
        //!
        //! この crate の単体テストのバイナリーの中だけで（`#[cfg(test)]`）、確保の回数を数える `#[global_allocator]` を置く。
        //! 並んで走るほかのテストのスレッドの確保が混ざらないよう、数えるのは、スレッドごとの印を立てている間の、
        //! そのスレッドの確保だけにする。印の無いスレッドでは、確保をそのまま [`System`] に渡すだけで、ほかのテストの
        //! 動きは変えない。

        use crate::protocols::graphics::protocol::Request;
        use crate::protocols::modes;
        use crate::protocols::text::rect;
        use crate::protocols::window::pointer_shape;
        use crate::terminal::decode::{Command, Decoder, Handler};
        use std::alloc::{GlobalAlloc, Layout, System};
        use std::cell::Cell;
        use terminal_control_functions::kitty::graphics::DisplayKey;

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
                            modes::Command::Set(m)
                            | modes::Command::Reset(m)
                            | modes::Command::Save(modes::Selection::Listed(m))
                            | modes::Command::Restore(modes::Selection::Listed(m)) => {
                                m.into_iter().count()
                            }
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
                            Some(
                                pointer_shape::Request::Set(n) | pointer_shape::Request::Push(n),
                            ) => 1 + n.into_iter().count(),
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
                        if let Request::TransmitAndDisplay {
                            transmission,
                            display,
                        } = c.request()
                        {
                            self.items += usize::from(transmission.format().is_ok());
                            self.items += usize::from(display.signed(DisplayKey::ZIndex).is_ok());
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
                input
                    .extend_from_slice(b"\x1b[1;38:2::255:0:0m\x1b[?25h\x1b[2 q\x1b7\x1b(0q\x1b(B");
                input.extend_from_slice(b"\x1b]0;title\x07\x1b]8;;https://example.com\x1b\\");
                input.extend_from_slice(b"\x1b]133;A\x07\x1b]133;D;0\x1b\\");
                input.extend_from_slice(
                    b"\x1b]4;1;?;2;rgb:ff/00/00\x07\x1b]10;?;#123;RED@0.5\x1b\\",
                );
                input.extend_from_slice(
                    b"\x1b]104\x07\x1b]21;foreground=?;cursor;a\xffb=1;visual_bell=\x07",
                );
                input.extend_from_slice(b"\x1b[2J\x1b[K\x1b[2;5:1J\x1b[3X");
                input.extend_from_slice(
                    b"\x1bD\x1bE\x1bM\x1bH\x1b[3g\x1b[@\x1b[2P\x1b[3L\x1b[M\x1b[2S\x1b[T",
                );
                input.extend_from_slice(
                    b"\x1b[2;9r\x1b[3b\x1b[s\x1b[u\n\x0b\x0c\x07\x00\x1b#8\x1bc",
                );
                input.extend_from_slice(b"\x1b[c\x1b[6n\x1b[?25$p\x1b[#P\x1b[#R\x1b]30001\x07");
                input.extend_from_slice(b"\x1b[A\x1b[3;7H\x1b[2:5d\x1b[;9f\x1b[4I\x1b[Z\r\t\x08");
                input.extend_from_slice(
                    b"\x1b[38;5;1;48;2;1;2;3;4:3m\x1b[m\x1b[1;1;2;2;1;38;9;1\x24r\x1b[1;1;2;2\x24t\x1b[2*x",
                );
                input.extend_from_slice(
                    b"\x1b[?1;25;1049h\x1b[4l\x1b[?s\x1b[?1000;1006r\x1b=\x1b>\x1b[2+T",
                );
                input.extend_from_slice(
                    b"\x1b[>1;2:1:1:2:2;4:1:1:2:2;4;0 q\x1b[>30;2:1:2:3 q\x1b[>100 q",
                );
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
            assert!(
                first.prints > 0 && first.controls > 0 && first.sequences > 0 && first.requests > 0
            );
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
    }
}
