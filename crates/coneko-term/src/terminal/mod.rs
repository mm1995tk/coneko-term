//! ターミナル本体。バイト列を受け取り、コーデック（`coneko_term_codec::command::Decoder`）が分けた命令で
//! 画面（[`crate::screen`]）を動かす。
//!
//! 対応するシーケンスは xterm.js 6.0.0 の対応表で Supported のもののうち、OSC 8（リンク）を
//! 除いたもの、と、kitty の OSC 66（text sizing）と multiple cursors（`CSI > ... SP q`）、OSC 22（mouse pointer shapes）、OSC 21（color control）と色の積み重ね（`CSI # P`・`CSI # Q`・`CSI # R`、OSC 30001、OSC 30101）、OSC 7501（Program Status Protocol）。kitty の miscellaneous protocol extensions のうち、
//! モードの保存と復元（`CSI ? s`・`CSI ? r`）、SGR 221・222、マウスが窓から出た報告（[`Terminal::report_mouse_leave`]）、
//! `CSI 22 J` も扱う。知らないシーケンスは捨てる。
//!
//! # 外へ出すもの（[`Event`]）
//!
//! BEL・題名の変更・通知（OSC 99）・クリップボード（OSC 5522）・drag and drop（OSC 72）・file transfer（OSC 5113）・プログラムの状態の記録の変化（OSC 7501）は [`Event`] になって溜まる。[`Terminal::take_events`] で取り出す。
//! 呼ぶ側が取り出さないと溜まり続けるので、`write` のたびに取り出すこと。
//!
//! # PTY へ送るバイト列（出口は 1 つ）
//!
//! 問い合わせへの返事（DA1・DA2・DSR・DECRQM・色の問い合わせ）と、フォーカスの報告は、
//! ターミナルから PTY へ送るバイト列になって溜まる。[`Terminal::take_output`] で取り出して
//! PTY に書く。キーボード（#9）とマウス（#10）のバイト列も、[`Terminal::queue_output`] で
//! 同じ出口に入れる。呼ぶ側が取り出さないと溜まり続けるので、`write` のたびに取り出すこと。
//!
//! # 画像（kitty graphics）
//!
//! APC で送られた画像は [`crate::graphics`] が受け取って持つ。返事は同じ出口に入る。
//!
//! # モード
//!
//! DECSET・DECRST と SM・RM は [`Modes`]（[`Terminal::modes`]）と [`Screen`] の公開の項目が
//! 持つ。対応するモードは次のとおり。DECRQM は、これ以外のモードに 0（知らない）を返す。
//!
//! - ANSI: 4（IRM）、20（LNM）
//! - DEC: 1、6、7、9、12、25、45、47、66、1000、1002、1003、1004、1005、1006、1015、1016、
//!   1047、1048、1049、2004、2026、5522
//!
//! `CSI ? Pm s`（XTSAVE）と `CSI ? Pm r`（XTRESTORE）は、DEC のモードを保存・復元する。`Pm` が無いときは
//! （kitty の拡張）、副作用の無いモード（DECOM と画面を切り替えるモードを除く）をすべて。
//!
//! # 画面の状態のうち、ここで持つもの
//!
//! 矩形の領域への属性（DECCARA・DECRARA）の範囲の選び方（DECSACE）、
//! 文字集合（G0〜G3 と GL）、直前に書いた字（REP 用）、DECSC で保存した文字集合。

#[cfg(test)]
mod attribute_mode_tests;
#[cfg(test)]
mod before_after;
#[cfg(test)]
mod budget_bench;
#[cfg(test)]
mod budget_inputs;
#[cfg(test)]
mod budget_tests;
mod charsets;
#[cfg(test)]
mod charsets_tests;
mod clipboard;
#[cfg(test)]
mod clipboard_notification_tests;
mod color_control;
#[cfg(test)]
mod color_control_tests;
#[cfg(test)]
mod color_state_tests;
#[cfg(test)]
mod cursor_tests;
mod dnd;
#[cfg(test)]
mod dnd_file_transfer_tests;
#[cfg(test)]
mod dnd_tests;
mod file_transfer;
#[cfg(test)]
mod image_feed_tests;
#[cfg(test)]
mod keyboard_mouse_tests;
mod kitty_keyboard;
#[cfg(test)]
mod misc_tests;
#[cfg(test)]
mod mode_tests;
mod modes;
mod multi_cursor;
#[cfg(test)]
mod multi_cursor_tests;
mod notification;
mod outbox;
mod pointer_shape;
#[cfg(test)]
mod pointer_shape_tests;
mod program_status;
#[cfg(test)]
mod program_status_tests;
mod rect;
#[cfg(test)]
mod rect_tests;
#[cfg(test)]
mod reply_budget_tests;
mod report;
#[cfg(test)]
mod report_tests;
mod serialize;
#[cfg(test)]
mod serialize_tests;
mod sgr;
mod shell_input;
#[cfg(test)]
mod shell_input_tests;
#[cfg(test)]
mod tests;
mod text_sizing;
#[cfg(test)]
mod text_sizing_tests;
mod text_writer;
mod theme;
#[cfg(test)]
mod title_pointer_status_tests;
#[cfg(test)]
mod unscroll_tests;

pub use clipboard::{
    ClipboardItem, ClipboardLocation, ClipboardReadError, ClipboardReadRequest, ClipboardWrite,
    ClipboardWriteError,
};
use color_control::ColorState;
pub use color_control::Colors;
pub use dnd::{
    DndError, DndEvent, DndLocation, DndOperation, DndOperations, DragEntryForm, DragEntryKey,
    DragImage, DragImageFormat, DragOffer, DropForm, DropRequest,
};
pub use file_transfer::{
    FileCompression, FileTransferData, FileTransferError, FileTransferEvent, FileTransferFile,
    FileTransferListing, FileTransferStart, FileTransmission, FileType,
};
pub use kitty_keyboard::{KeyboardFlagStack, DISAMBIGUATE, MAX_DEPTH as KEYBOARD_STACK_DEPTH};
pub use modes::{Modes, MouseEncoding, MouseProtocol};
pub use notification::{Actions, Notification, NotificationSupport, When};
pub use program_status::{ProgramKind, ProgramState, ProgramStatus, ProgramStatusChange};
pub use theme::{Rgb, Theme};

use crate::graphics::{DeleteSpec, DeleteTarget, Effect, Graphics, Image, PlacedImage, Placement};
use crate::mouse::{self, MouseAction, MouseButton, MouseEvent};
use crate::parser::Params;
use crate::screen::{CursorShape, Feed, Screen, SizedBlock};
use crate::work;
use charsets::Charsets;
use coneko_term_codec::charset;
use coneko_term_codec::clipboard as clipboard_codec;
use coneko_term_codec::colour::{self, ControlReply, Query, Request};
use coneko_term_codec::command::{Command, Decoder, Handler, Raw};
use coneko_term_codec::cursor::{self, Motion};
use coneko_term_codec::dnd as dnd_codec;
use coneko_term_codec::erase::{self, InLine, InPage};
use coneko_term_codec::file_transfer as file_transfer_codec;
use coneko_term_codec::graphics;
use coneko_term_codec::notification as notification_codec;
use coneko_term_codec::pointer_shape as pointer_shape_codec;
use coneko_term_codec::program_status as program_status_codec;
use coneko_term_codec::prompt::{self, PromptMark};
use coneko_term_codec::scroll;
use coneko_term_codec::text_sizing as text_sizing_codec;
use coneko_term_codec::title;
use outbox::Outbox;
#[cfg(test)]
use outbox::{MAX_REPLY_BUDGET, REPLY_BUDGET_PER_BYTE};
use shell_input::ShellInput;
use std::collections::VecDeque;
use text_writer::{LastChar, TextWriter};

/// REP の繰り返しの上限。
const MAX_REPEAT: usize = 65535;

/// ターミナルが外へ知らせること。
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// BEL。
    Bell,
    /// ウィンドウの題名が変わった（OSC 0、OSC 2）。
    Title(String),
    /// アイコンの名前が変わった（OSC 0、OSC 1）。
    IconName(String),
    /// 通知（OSC 99）が 1 つそろった。
    Notification(Box<Notification>),
    /// アプリケーションが通知を閉じるよう求めた（`p=close`）。
    NotificationClose {
        /// `i=`。
        id: String,
    },
    /// アプリケーションが対応を尋ねた（`p=?`）。[`Terminal::notification_query_reply`] で答える。
    NotificationQuery {
        /// `i=`（無ければ空）。
        id: String,
    },
    /// アプリケーションが生きている通知を尋ねた（`p=alive`）。
    /// [`Terminal::notification_alive_reply`] で答える。
    NotificationAlive {
        /// `i=`（無ければ空）。
        id: String,
    },
    /// クリップボードへの書き込み（OSC 5522 の `type=write`、または OSC 52）がそろった。呼ぶ側は、書き込みを
    /// 許すなら OS のクリップボードへ書き、どちらにしても [`Terminal::clipboard_write_reply`] で答える。
    ClipboardWrite(Box<ClipboardWrite>),
    /// クリップボードの読み取りの頼み（OSC 5522 の `type=read`、または OSC 52 の `?`）。許すかどうかは呼ぶ側が決め、
    /// [`Terminal::clipboard_read_reply_types`]・[`Terminal::clipboard_read_reply_data`]・
    /// [`Terminal::clipboard_read_reply_error`] のどれかで答える。
    ClipboardRead {
        /// `id`（無ければ空）。答えに渡す。
        id: String,
        /// 読む先。
        location: ClipboardLocation,
        /// 頼まれたもの。
        request: ClipboardReadRequest,
    },
    /// kitty の drag and drop protocol（OSC 72）のイベント。
    Dnd(Box<DndEvent>),
    /// kitty の file transfer protocol（OSC 5113）の、クライアントからの命令。許すかどうかとファイルの
    /// 読み書きは呼ぶ側が決め、`Terminal::file_transfer_*` で答える。
    FileTransfer(Box<FileTransferEvent>),
    /// プログラムの状態の記録（kitty の OSC 7501）が変わった、または消えた。
    ProgramStatus(Box<ProgramStatusChange>),
    /// [`Terminal::register_osc`] で登録した番号の OSC が来た。`data` は番号と `;` のあとの
    /// バイト列（`;` が無ければ空）。
    Osc {
        /// OSC の番号。
        ident: u32,
        /// 番号のあとのバイト列。
        data: Vec<u8>,
    },
}

/// 動きの報告の重なりを見分ける印（位置、ボタン、修飾キー）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MouseMoveKey {
    pos: (u64, u64),
    button: MouseButton,
    mods: (bool, bool, bool),
}

/// 1 つのシーケンスがする仕事のうち、まだしていない分。字をたくさん書くシーケンス（REP・OSC 66）と、
/// 行をたくさん送る画像の配置は、その場ではせずにここへ置き、書き込みの繰り返しが 1 歩ずつ進める。
/// 残りがある間は、新しいバイトを読まない（だから、どこで区切っても最後の画面は同じになる）。
#[derive(Debug)]
enum Pending {
    /// REP。`ch` をあと `left` 回書く。
    Repeat { ch: char, left: usize },
    /// OSC 66 のふつうの字。`text` の `at` バイト目から先を書く。
    Plain { text: String, at: usize },
    /// OSC 66 の大きさを変えた字。左から順に書く。
    Blocks(VecDeque<SizedBlock>),
    /// 画像の配置のあとの行送り。IND をあと何回するか。
    Feed(Feed),
}

/// ターミナル。`write` にバイト列を渡すと、画面が変わる。
#[derive(Debug)]
pub struct Terminal {
    decoder: Decoder,
    state: State,
    /// 直前に報告した動き。同じ位置の動きを続けて報告しないために覚える。
    last_mouse_move: Option<MouseMoveKey>,
}

#[derive(Debug)]
struct State {
    screen: Screen,
    /// 出口（PTY へ送るバイト列・イベント・返答の残り枠）。RIS と [`Terminal::reset`] では、
    /// 入れるだけで、消さず、枠も変えない。
    outbox: Outbox,
    /// 文字集合（G0〜G3 と GL）と、DECSC で保存した組。
    charsets: Charsets,
    /// 直前に書いた字（REP で繰り返す）。
    last_char: LastChar,
    /// シェルの入力の状態（OSC 133）。
    shell_input: ShellInput,
    /// DECSACE。真なら矩形の領域（`CSI 2 * x`）、偽なら行の流れに沿った範囲（既定）。
    rect_extent: bool,
    modes: Modes,
    /// kitty keyboard protocol のフラグの積み重ね。主画面（0）と代替画面（1）で別々。
    keyboard_flags: [KeyboardFlagStack; 2],
    /// テーマ・いまの色・色の積み重ね・変更の印。
    colours: ColorState,
    /// 呼ぶ側が拾う OSC の番号。
    osc_handlers: Vec<u32>,
    /// kitty graphics で受け取った画像。
    graphics: Graphics,
    /// 組み立て中の通知（OSC 99）。
    notifications: notification::Notifications,
    /// 組み立て中のクリップボードへの書き込み（OSC 5522）。
    clipboard: clipboard::Clipboard,
    /// kitty の drag and drop protocol（OSC 72）の状態。
    dnd: dnd::Dnd,
    /// kitty の file transfer protocol（OSC 5113）の、セッションごとの quiet。
    file_transfer: file_transfer::FileTransfer,
    /// kitty の mouse pointer shapes（OSC 22）の、主画面と代替画面の形の積み重ね。
    pointer_shapes: pointer_shape::PointerShapes,
    /// プログラムの状態の記録（OSC 7501）。
    program_status: program_status::Records,
    /// `CSI ? s` で保存したモード（番号と、設定中か）。
    saved_modes: std::collections::BTreeMap<u32, bool>,
    /// 今の書き込み（[`Terminal::write_budgeted`] か [`Terminal::write`] の 1 回）で使った仕事量
    /// （[`crate::work`]）。書き込みの初めに 0 にする。画面を作り直しても消えない。
    spent: u64,
    /// 書く字の残り。RIS と [`Terminal::reset`] で空にする。
    pending: Option<Pending>,
}

impl Terminal {
    /// `rows` 行 `cols` 列のターミナル。
    pub fn new(rows: usize, cols: usize) -> Terminal {
        Terminal::with_screen(Screen::new(rows, cols))
    }

    /// 作っておいた画面を使う（スクロールバックの行数を変えたいときなど）。
    pub fn with_screen(screen: Screen) -> Terminal {
        Terminal {
            decoder: Decoder::new(),
            last_mouse_move: None,
            state: State {
                screen,
                outbox: Outbox::default(),
                charsets: Charsets::default(),
                last_char: LastChar::default(),
                shell_input: ShellInput::default(),
                rect_extent: false,
                modes: Modes::default(),
                keyboard_flags: Default::default(),
                colours: ColorState::default(),
                osc_handlers: Vec::new(),
                graphics: Graphics::default(),
                notifications: Default::default(),
                clipboard: Default::default(),
                dnd: Default::default(),
                file_transfer: Default::default(),
                pointer_shapes: Default::default(),
                program_status: Default::default(),
                saved_modes: Default::default(),
                spent: 0,
                pending: None,
            },
        }
    }

    /// バイト列を書く。途中で切れた字やシーケンスは、次の `write` に続く。
    ///
    /// 渡した分を全部処理してから戻る。[`Terminal::write_budgeted`] が残した書きかけ
    /// （[`Terminal::write_pending`]）があれば、先にそれを書き切る。
    pub fn write(&mut self, bytes: &[u8]) {
        self.run(bytes, None);
    }

    /// バイト列を、仕事量が `budget` に届くまで書き、処理したバイト数を返す。描く側が、1 回の
    /// 書き込みにかける時間を押さえるために使う（重い入力でも、少しずつ処理して間に描ける）。
    ///
    /// 仕事量の単位は「セル 1 つぶんの処理」で、入力の 1 バイトと、字を 1 つ書くことが 1。消す・
    /// 送る・挿すなどは、触ったセルと行の数から数える。時計は見ないので、同じ入力はいつも同じ所で
    /// 区切れる。`budget` を超えるのは、最後の 1 歩（1 バイトの処理）の分だけ。`budget` が 0 でも
    /// 1 歩は進む。
    ///
    /// 返った数が `bytes.len()` より小さければ、残りを次の呼び出しに渡す。字をたくさん書く
    /// シーケンス（REP・OSC 66）と、行をたくさん送る画像の配置は、シーケンスの途中でも戻る。そのときは、
    /// シーケンスの最後のバイトまでを処理済みと数え、まだ書いていない字と送っていない行はターミナルが
    /// 持つ（[`Terminal::write_pending`] が真）。次の `write_budgeted`（空のバイト列でもよい）か `write` が、新しいバイトを読む前に
    /// 続きを書く。「返った数が `bytes.len()` で、`write_pending` が偽」が、渡した分の終わり。
    ///
    /// どう区切っても、結果は [`Terminal::write`] で 1 回で書いたときと同じ。
    pub fn write_budgeted(&mut self, bytes: &[u8], budget: u64) -> usize {
        self.run(bytes, Some(budget))
    }

    /// [`Terminal::write_budgeted`] が、シーケンスの途中で戻って、書きかけの字か送りかけの行を
    /// 残しているか。書きかけは [`Terminal::reset`] で捨てる。[`Terminal::resize`] では残り、続きは
    /// 新しい大きさの画面に書く（送りかけの行は、新しい大きさの画面で IND を残りの回数する）。[`Terminal::serialize`] には入らない。
    pub fn write_pending(&self) -> bool {
        self.state.pending.is_some()
    }

    /// 書き込みの繰り返し。入力のバイトを数える所（仕事量と返事の予算）と、予算に届いたかを見る所は、
    /// ここだけ。
    /// `budget` が `None` なら、全部を処理し終えるまで戻らない。
    fn run(&mut self, bytes: &[u8], budget: Option<u64>) -> usize {
        self.state.spent = 0;
        let mut read = 0;
        let mut rest = bytes.iter();
        loop {
            // 1 歩。書く字の残りがあれば 1 つ書き、無ければ次の 1 バイトを数えてからコーデックに渡す。
            if self.state.pending.is_some() {
                self.state.write_pending_step();
            } else if let Some(&b) = rest.next() {
                self.state.charge(1);
                self.state.outbox.earn(1);
                self.decoder.advance_byte(&mut self.state, b);
                read += 1;
            } else {
                break;
            }
            self.state.collect_work();
            if let Some(budget) = budget {
                if self.state.spent >= budget {
                    break;
                }
            }
        }
        read
    }

    /// 今の（直前の）書き込みで使った仕事量。
    #[cfg(test)]
    pub(crate) fn work_spent(&self) -> u64 {
        self.state.spent
    }

    /// 返事の予算の残り。
    #[cfg(test)]
    pub(crate) fn reply_budget(&self) -> usize {
        self.state.outbox.reply_budget()
    }

    /// 返事の予算を 0 にする。
    #[cfg(test)]
    pub(crate) fn exhaust_reply_budget(&mut self) {
        self.state.outbox.exhaust_reply_budget();
    }

    /// 画面。
    pub fn screen(&self) -> &Screen {
        &self.state.screen
    }

    /// 画面を変える。描いたあとに `take_dirty_rows` を呼ぶときなど。
    pub fn screen_mut(&mut self) -> &mut Screen {
        &mut self.state.screen
    }

    /// 完全に初期状態へ戻す（RIS と同じ）。溜まっているイベントと出力、登録した OSC の番号、
    /// テーマは残す。
    pub fn reset(&mut self) {
        self.decoder = Decoder::new();
        self.state.full_reset();
        self.last_mouse_move = None;
    }

    /// OSC の番号 `ident` を呼ぶ側で拾う。その番号の OSC は、ターミナルは処理せず
    /// [`Event::Osc`] になる（0・1・2・4・10・11・12 を登録すると、内蔵の処理の代わりになる）。
    pub fn register_osc(&mut self, ident: u32) {
        if !self.state.osc_handlers.contains(&ident) {
            self.state.osc_handlers.push(ident);
        }
    }

    /// [`Terminal::register_osc`] の登録を外す。
    pub fn unregister_osc(&mut self, ident: u32) {
        self.state.osc_handlers.retain(|&i| i != ident);
    }

    /// 大きさを変える。
    pub fn resize(&mut self, rows: usize, cols: usize) {
        self.state.screen.resize(rows, cols);
    }

    /// 溜まったイベントを古い順に取り出す。
    pub fn take_events(&mut self) -> Vec<Event> {
        self.state.outbox.take_events()
    }

    /// アプリケーションキーパッドか（`ESC =` と `CSI ? 66 h` で真、`ESC >` と `CSI ? 66 l` で偽）。
    pub fn application_keypad(&self) -> bool {
        self.state.modes.application_keypad
    }

    /// モードの状態。
    pub fn modes(&self) -> &Modes {
        &self.state.modes
    }

    /// いまの画面の kitty keyboard protocol のフラグ（`CSI ? u` で答える値）。
    pub fn keyboard_flags(&self) -> u32 {
        self.state.active_keyboard_flags().flags()
    }

    /// PTY へ送るバイト列を取り出す。問い合わせへの返事など、ターミナルが出したものが
    /// 出た順に入っている。
    ///
    /// ターミナルが自分で返す答え（問い合わせへの返事）の量は、入力の量で決まる。入力 1 バイトに
    /// つき 16 バイトまでで、使わなかった分は 64 KiB まで持ち越す。それを超える答えは、丸ごと
    /// 送らない。キー入力・貼り付け（[`Terminal::queue_output`]）、マウスとフォーカスの報告、
    /// アプリケーションが答えるデータ（クリップボード・drag and drop・ファイル転送・通知）は、
    /// この量に含まない。
    ///
    /// 出口に上限は無い。書き込みのたびに取り出すこと。取り出さない分は、入力の量に比例して溜まる。
    pub fn take_output(&mut self) -> Vec<u8> {
        self.state.outbox.take_output()
    }

    /// PTY へ送るバイト列を出口に入れる。キーボードやマウスのバイト列は、これで返事と
    /// 同じ出口から出す。
    pub fn queue_output(&mut self, bytes: &[u8]) {
        self.state.outbox.send(bytes);
    }

    /// 通知（OSC 99）が押されたことを、アプリケーションへ返す。`button` はボタンの番号（1 始まり）。
    /// 通知の `a` に `report` があるときだけ送ること。`i=` の無い通知には `i=0` で返す（仕様）。
    pub fn notification_activated(&mut self, id: &str, button: Option<u32>) {
        self.queue_output(&notification::activated(id, button));
    }

    /// 通知が閉じられたことを、アプリケーションへ返す。通知の `c=1` のときだけ送ること。
    pub fn notification_closed(&mut self, id: &str) {
        self.queue_output(&notification::closed(id));
    }

    /// `p=?` の問い合わせ（[`Event::NotificationQuery`]）に答える。
    pub fn notification_query_reply(&mut self, id: &str, support: &NotificationSupport) {
        self.queue_output(&notification::query_reply(id, support));
    }

    /// `p=alive` の問い合わせ（[`Event::NotificationAlive`]）に答える。`ids` は生きている通知の `i=`。
    pub fn notification_alive_reply(&mut self, id: &str, ids: &[String]) {
        self.queue_output(&notification::alive_reply(id, ids));
    }

    /// クリップボードへの書き込み（[`Event::ClipboardWrite`]）に答える。成功なら `Ok(())`
    /// （`status=DONE`）、書き込みを許さない・できないときはそのエラー。OSC 52 の書き込み（`id` が
    /// `osc52:` で始まるもの）には返事が無いので、何も送らない。
    pub fn clipboard_write_reply(&mut self, id: &str, result: Result<(), ClipboardWriteError>) {
        let out = self.state.clipboard.reply_write(id, result);
        self.queue_output(&out);
    }

    /// 種類の一覧の頼み（[`ClipboardReadRequest::Types`]）に答える。`mimes` が空なら、データの無い `OK` と `DONE` だけを返す。
    /// OSC 52 の読み取りには、中身の無い OSC 52 の返事（`OSC 52 ; Pc ;`）を送る。
    pub fn clipboard_read_reply_types(&mut self, id: &str, mimes: &[String]) {
        let out = self.state.clipboard.reply_read_types(id, mimes);
        self.queue_output(&out);
    }

    /// データの頼み（[`ClipboardReadRequest::Mimes`]）に答える。`items` は、頼まれた種類のうち
    /// 渡せるもの。空なら、データの無い `OK` と `DONE` だけを返す。場所が無いときは `clipboard_read_reply_error` の `Enosys`。
    /// OSC 52 の読み取りには、`text/plain` の項目だけを OSC 52 の形（`OSC 52 ; Pc ; base64`）で送る。
    /// その項目が無ければ中身の無い返事。
    pub fn clipboard_read_reply_data(&mut self, id: &str, items: &[ClipboardItem]) {
        let out = self.state.clipboard.reply_read_data(id, items);
        self.queue_output(&out);
    }

    /// 読み取りの頼み（[`Event::ClipboardRead`]）を断る・失敗を知らせる。許さないなら `Eperm`。
    /// OSC 52 の読み取りには、どのエラーでも中身の無い OSC 52 の返事（`OSC 52 ; Pc ;`）を送る。
    pub fn clipboard_read_reply_error(&mut self, id: &str, error: ClipboardReadError) {
        let out = self.state.clipboard.reply_read_error(id, error);
        self.queue_output(&out);
    }

    // ---- kitty の drag and drop protocol（OSC 72）----

    /// プログラムがドロップを受け付けると言っているか（`t=a` のあと、`t=A` の前）。
    /// 偽の間、`drop_*` は何もしない。
    pub fn drop_accepting(&self) -> bool {
        self.state.dnd.accepting()
    }

    /// プログラムが受け付けると言った MIME の種類（`t=a` のペイロード。空でもよい）。
    pub fn drop_accepted_mimes(&self) -> &[String] {
        self.state.dnd.accept_mimes()
    }

    /// プログラムが `t=a:x=1` で渡した機械の ID。GUI は、自分の機械の ID と比べて、別の機械なら
    /// [`DropForm::Mime`] の `remote` を真にする（知らない版の ID は別の機械として扱う）。
    pub fn drop_machine_id(&self) -> Option<&str> {
        self.state.dnd.machine_id()
    }

    /// ドラッグが窓の上を動いた。`mimes` はドラッグされているものの MIME の種類、`allowed` は
    /// 許す操作。MIME の一覧は、最初の移動と変わったときだけ PTY へ付ける。受け付けていないとき・
    /// 位置が負のときは何もせず、偽を返す。
    pub fn drop_move(
        &mut self,
        location: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
    ) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drop_move(out, location, mimes, allowed));
        self.state.flush_dnd_events();
        ok
    }

    /// ドラッグが窓から出た（`x`・`y` が -1 の `t=m`）。ドラッグの途中で持っていたデータは捨てる。
    /// 窓の上に無かったときは何もせず、偽を返す。
    pub fn drop_leave(&mut self) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drop_leave(out));
        self.state.flush_dnd_events();
        ok
    }

    /// ドロップされた（`t=M`）。`mimes` は落とされたものの MIME の種類で、空ではいけない。
    /// `from_this_window` は、ドラッグがこの窓から始まったか（真なら、遠くの機械向けの
    /// ファイルの読み取りを `EPERM` で断る。仕様）。
    pub fn drop_drop(
        &mut self,
        location: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
        from_this_window: bool,
    ) -> bool {
        let ok = self.state.outbox.send_with(|out| {
            self.state
                .dnd
                .drop_drop(out, location, mimes, allowed, from_this_window)
        });
        self.state.flush_dnd_events();
        ok
    }

    /// [`DndEvent::DropRequest`] に、データで答える。データは全部を一度に渡す
    /// （4096 バイトのパケットに分けて、終わりの空のパケットまで出す）。
    pub fn drop_data_reply(&mut self, request: &DropRequest, form: DropForm, data: &[u8]) {
        self.state
            .outbox
            .send_with(|out| self.state.dnd.drop_data_reply(out, request, form, data));
        self.state.flush_dnd_events();
    }

    /// [`DndEvent::DropRequest`] に、エラーで答える（`t=R`）。`description` は省いてよい。
    pub fn drop_error_reply(&mut self, request: &DropRequest, error: DndError, description: &str) {
        self.state.outbox.send_with(|out| {
            self.state
                .dnd
                .drop_error_reply(out, request, error, description)
        });
        self.state.flush_dnd_events();
    }

    /// プログラムがドラッグを始められると言っているか（`t=o:x=1` のあと、`t=o:x=2` の前）。
    pub fn drag_offers_enabled(&self) -> bool {
        self.state.dnd.offers_enabled()
    }

    /// プログラムが `t=o:x=1` で渡した機械の ID。
    pub fn drag_machine_id(&self) -> Option<&str> {
        self.state.dnd.offer_machine_id()
    }

    /// ドラッグの身振りを見つけた。プログラムへ `t=o`（位置つき）を送り、続く申し出を 1 回だけ
    /// 受ける。申し出ていないとき・ドラッグの途中のときは何もせず、偽を返す。
    pub fn drag_gesture(&mut self, location: DndLocation) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drag_gesture(out, location));
        self.state.flush_dnd_events();
        ok
    }

    /// [`DndEvent::DragStart`] に答える: OS のドラッグが始まった（`t=E ; OK`）。
    pub fn drag_started(&mut self) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drag_started(out));
        self.state.flush_dnd_events();
        ok
    }

    /// [`DndEvent::DragStart`] に失敗で答える、またはドラッグを止める（`t=E`）。すでにユーザーが
    /// 取り消していたら `Eperm`、画像が大きすぎれば `Efbig`。ドラッグの状態は捨てる。
    pub fn drag_error(&mut self, error: DndError, description: &str) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drag_error(out, error, description));
        self.state.flush_dnd_events();
        ok
    }

    /// ドラッグが受け入れられた（`t=e:x=1`）。`index` は、相手が欲しがりそうな MIME の種類（0 始まり）。
    pub fn drag_accepted(&mut self, index: u32) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drag_accepted(out, index));
        self.state.flush_dnd_events();
        ok
    }

    /// 相手が行いそうな操作が変わった（`t=e:x=2`）。`None` は受け付けない。
    pub fn drag_action(&mut self, operation: Option<DndOperation>) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drag_action(out, operation));
        self.state.flush_dnd_events();
        ok
    }

    /// ドラッグが相手に落とされた（`t=e:x=3`）。このあと [`DndEvent::DragData`] の頼みが来る。
    pub fn drag_dropped(&mut self) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drag_dropped(out));
        self.state.flush_dnd_events();
        ok
    }

    /// ドラッグが終わった（`t=e:x=4`）。`canceled` が真ならユーザーが取り消した。
    /// ドラッグの状態は捨てる。
    pub fn drag_finished(&mut self, canceled: bool) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drag_finished(out, canceled));
        self.state.flush_dnd_events();
        ok
    }

    /// MIME の種類 `index`（0 始まり）のデータをプログラムに頼む（`t=e:x=5`）。答えは
    /// [`DndEvent::DragData`] か [`DndEvent::DragDataError`]。
    pub fn drag_data_request(&mut self, index: u32) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drag_data_request(out, index));
        self.state.flush_dnd_events();
        ok
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目をプログラムに
    /// 頼む（`t=k`）。答えは [`DndEvent::DragEntry`]。
    pub fn drag_entry_request(&mut self, index: u32) -> bool {
        let ok = self
            .state
            .outbox
            .send_with(|out| self.state.dnd.drag_entry_request(out, index));
        self.state.flush_dnd_events();
        ok
    }

    /// ファイル転送のセッションの始まり（[`FileTransferEvent::Send`]・[`FileTransferEvent::Receive`]）を
    /// 許す（`status=OK`）。`file_id` が `Some` なら、そのファイル（ディレクトリ）の受け付け。
    /// `size` は書き終えたバイト数（`end_data` のあと）、`name` は受け取りの一覧の終わりに付ける
    /// ホームディレクトリ。`q` に従って、省くことがある。
    pub fn file_transfer_ok(
        &mut self,
        id: &str,
        file_id: Option<&str>,
        size: Option<u64>,
        name: Option<&str>,
    ) {
        self.file_transfer_status(file_transfer_codec::StatusReply {
            id,
            file_id,
            status: file_transfer_codec::ReplyStatus::Success(file_transfer_codec::Status::Ok),
            size,
            rsync: false,
            name,
        });
    }

    /// ファイルを受け付けた（`status=STARTED`）。`rsync` は、署名を送れる（`tt=rsync`）とき。
    pub fn file_transfer_started(&mut self, id: &str, file_id: &str, rsync: bool) {
        self.file_transfer_status(file_transfer_codec::StatusReply {
            id,
            file_id: Some(file_id),
            status: file_transfer_codec::ReplyStatus::Success(file_transfer_codec::Status::Started),
            size: None,
            rsync,
            name: None,
        });
    }

    /// データのパケットを書いた（`status=PROGRESS`）。`written` は、ここまでに書いたバイト数。
    pub fn file_transfer_progress(&mut self, id: &str, file_id: &str, written: u64) {
        self.file_transfer_status(file_transfer_codec::StatusReply {
            id,
            file_id: Some(file_id),
            status: file_transfer_codec::ReplyStatus::Success(
                file_transfer_codec::Status::Progress,
            ),
            size: Some(written),
            rsync: false,
            name: None,
        });
    }

    /// エラーで答える。`file_id` が `None` ならセッション全体のエラー（`finish` のときなど）。
    /// `message` は省いてよい。
    pub fn file_transfer_error(
        &mut self,
        id: &str,
        file_id: Option<&str>,
        error: FileTransferError,
        message: &str,
    ) {
        self.file_transfer_status(file_transfer_codec::StatusReply {
            id,
            file_id,
            status: file_transfer_codec::ReplyStatus::Error(error, message),
            size: None,
            rsync: false,
            name: None,
        });
    }

    /// セッションの始まりを断る（`status=EPERM:User refused the transfer`）。
    pub fn file_transfer_refuse(&mut self, id: &str) {
        self.file_transfer_error(
            id,
            None,
            FileTransferError::Eperm,
            "User refused the transfer",
        );
    }

    /// 取り消し（[`FileTransferEvent::Cancel`]）に答える（`status=CANCELED`）。
    pub fn file_transfer_canceled(&mut self, id: &str) {
        self.file_transfer_status(file_transfer_codec::StatusReply {
            id,
            file_id: None,
            status: file_transfer_codec::ReplyStatus::Success(
                file_transfer_codec::Status::Canceled,
            ),
            size: None,
            rsync: false,
            name: None,
        });
    }

    /// 受け取りの一覧に項目を 1 つ足す（`ac=file`）。全部並べたら、`file_transfer_ok` に `name`
    /// （ホームディレクトリ）を付けて終える。
    pub fn file_transfer_listing(&mut self, id: &str, entry: &FileTransferListing) {
        self.state
            .outbox
            .send_with(|out| file_transfer_codec::write_listing(out, id, entry));
    }

    /// 受け取るファイルのデータを送る（`ac=data`、4096 バイトごとのパケット）。`last` が真なら、
    /// 最後のパケットを `end_data` にする（`bytes` が空でも `end_data` を 1 つ送る）。圧縮と rsync の
    /// 差分は、呼ぶ側が作ったバイト列をそのまま渡す。
    pub fn file_transfer_data(&mut self, id: &str, file_id: &str, bytes: &[u8], last: bool) {
        self.state
            .outbox
            .send_with(|out| file_transfer_codec::write_data(out, id, file_id, bytes, last));
    }

    fn file_transfer_status(&mut self, reply: file_transfer_codec::StatusReply) {
        self.state
            .outbox
            .send_with(|out| self.state.file_transfer.status(out, &reply));
    }

    /// 受け取った画像を ID で引く（kitty graphics の `i=`）。
    pub fn image(&self, id: u32) -> Option<&Image> {
        self.state.graphics.get(id)
    }

    /// 受け取った画像を番号で引く（`I=`）。同じ番号の画像が複数あるときは、いちばん新しいもの。
    pub fn image_by_number(&self, number: u32) -> Option<&Image> {
        self.state.graphics.get_by_number(number)
    }

    /// 持っている画像を古い順に。
    pub fn images(&self) -> impl Iterator<Item = &Image> {
        self.state.graphics.iter()
    }

    /// 持っている画像のバイト列の合計。
    pub fn image_bytes(&self) -> usize {
        self.state.graphics.bytes()
    }

    /// 画像 `id` のいまのコマの表示時間が過ぎたと知らせ、次のコマへ進める。進んだら `true`。
    /// 止まっているとき、画像が無いとき、最後のコマで次を待つときは `false`。
    /// 時計は持たないので、いつ呼ぶかは呼ぶ側が決める（表示時間は [`crate::graphics::Animation::gaps`]）。
    pub fn animation_step(&mut self, id: u32) -> bool {
        self.state.graphics.step_animation(id)
    }

    /// 画像の合計の大きさの上限（バイト）。既定は [`crate::graphics::DEFAULT_QUOTA`]。
    pub fn image_quota(&self) -> usize {
        self.state.graphics.quota()
    }

    /// 画像の合計の大きさの上限を変える。超えている分は、古い画像から捨てる。
    pub fn set_image_quota(&mut self, bytes: usize) {
        self.state.graphics.set_quota(bytes);
        self.state.drop_removed_images();
    }

    /// 画面に置いてある画像の配置を、上の行から順に。今の画面（主画面か代替画面）のもので、
    /// スクロールバックの中のものも含む。
    pub fn placements(&self) -> Vec<PlacedImage> {
        let mut out: Vec<PlacedImage> = self
            .state
            .screen
            .placements()
            .into_iter()
            .map(|(row, p)| PlacedImage {
                row,
                placement: p.clone(),
            })
            .collect();
        out.extend(crate::graphics::derive_placeholders(
            &self.state.graphics,
            self.state.screen.rows_with_index(),
        ));
        out
    }

    /// セルの大きさ（画素。幅, 高さ）。
    pub fn cell_size(&self) -> (u32, u32) {
        self.state.graphics.cell_size()
    }

    /// セルの大きさを教える。`c`・`r` が無い画像の配置の大きさを決めるのに使う。0 は無視する。
    /// 既定は [`crate::graphics::DEFAULT_CELL_SIZE`]。
    pub fn set_cell_size(&mut self, width: u32, height: u32) {
        self.state.graphics.set_cell_size(width, height);
    }

    /// OSC 22 で決まった、いまのポインターの形（CSS の `cursor` の値）。今の画面のもので、
    /// 決まっていなければ `None`（形は呼ぶ側の自由）。
    pub fn pointer_shape(&self) -> Option<&'static str> {
        self.state
            .pointer_shapes
            .current(self.state.screen.is_alt_screen())
    }

    /// マウスの報告が有効か（`CSI ? 9 h`、`1000`、`1002`、`1003` のどれか）。
    pub fn mouse_reporting(&self) -> bool {
        self.state.modes.mouse_protocol != MouseProtocol::None
    }

    /// マウスのイベントを報告する。今のモードが報告しないイベント（と、書き方で表せない位置）は
    /// 何もせず `false`。報告するときは、バイト列を [`Terminal::take_output`] の出口に入れて `true`。
    /// 位置が前と同じ動きは、続けて報告しない（`false`）。
    pub fn report_mouse(&mut self, event: &MouseEvent) -> bool {
        let m = &self.state.modes;
        let Some(bytes) = mouse::encode(m.mouse_protocol, m.mouse_encoding, event) else {
            return false;
        };
        if event.action == MouseAction::Move {
            let pixels = m.mouse_encoding == MouseEncoding::SgrPixels;
            let key = MouseMoveKey {
                pos: if pixels {
                    (event.x as u64, event.y as u64)
                } else {
                    (event.col as u64, event.row as u64)
                },
                button: event.button,
                mods: (event.shift, event.alt, event.ctrl),
            };
            if self.last_mouse_move == Some(key) {
                return false;
            }
            self.last_mouse_move = Some(key);
        } else {
            self.last_mouse_move = None;
        }
        self.state.outbox.send(&bytes);
        true
    }

    /// マウスが窓から出たことを報告する（kitty の拡張）。ピクセル単位の SGR（`CSI ? 1016 h`）で、
    /// すべての動きを報告する（`CSI ? 1003 h`）ときだけ、ボタン 3（押していない）の動きに 128 を足した
    /// 報告（`CSI < 163 ; 0 ; 0 M`）を出口に入れて `true`。位置は仕様で無視されるので 0 にする。
    pub fn report_mouse_leave(&mut self) -> bool {
        let m = &self.state.modes;
        if m.mouse_protocol != MouseProtocol::Any || m.mouse_encoding != MouseEncoding::SgrPixels {
            return false;
        }
        self.last_mouse_move = None;
        self.state
            .outbox
            .send_with(coneko_term_codec::mouse::write_leave);
        true
    }

    /// いま持っているプログラムの状態の記録（OSC 7501）。更新が古い順で、id は根の記録が空。
    /// `app` は、報告に無ければ親の記録から引き継いだもの。
    pub fn program_status(&self) -> Vec<(String, ProgramStatus)> {
        self.state.program_status.all()
    }

    /// 動いている・待っている状態の記録（working・blocked・idle）を消す。プロセスが終わったときに呼ぶ
    /// （シェルのプロンプトは OSC 133 の `A` で、ターミナルが自分で気づく）。
    pub fn program_status_drop_running(&mut self) {
        self.state.drop_running_program_status();
    }

    /// キーを押したことを知らせる。終わった・失敗した状態の記録（done・error）を消す
    /// （窓がフォーカスを得たときは [`Terminal::set_focus`] が同じことをする）。
    pub fn program_status_key_pressed(&mut self) {
        self.state.drop_finished_program_status();
    }

    /// いまの色（プログラムが OSC 4・10・11・12・21 で変えたものを含む）。描画はこれを使う。
    pub fn colors(&self) -> &Colors {
        self.state.colours.colors()
    }

    /// 前に呼んでから色が変わったか。呼ぶと印を消す。
    pub fn take_colors_changed(&mut self) -> bool {
        self.state.colours.take_changed()
    }

    /// 色の既定になるテーマ。
    pub fn theme(&self) -> &Theme {
        self.state.colours.theme()
    }

    /// 色の問い合わせに返すテーマを変える。
    pub fn set_theme(&mut self, theme: Theme) {
        self.state.colours.set_theme(theme);
    }

    /// ウィンドウがフォーカスを得た・失ったことを知らせる。フォーカスの報告（`CSI ? 1004 h`）が
    /// 有効なら、`CSI I`（得た）か `CSI O`（失った）を出口に入れる。
    pub fn set_focus(&mut self, focused: bool) {
        if focused {
            self.state.drop_finished_program_status();
        }
        if self.state.modes.send_focus {
            self.queue_output(if focused { b"\x1b[I" } else { b"\x1b[O" });
        }
    }
}

/// `index` 番目のパラメーターの先頭の値。無いときは `None`。
fn raw(params: &Params, index: usize) -> Option<u32> {
    params.get(index).and_then(|p| p.first().copied())
}

/// `index` 番目のパラメーター。無いか 0 のときは `default`。
fn arg(params: &Params, index: usize, default: usize) -> usize {
    match raw(params, index) {
        None | Some(0) => default,
        Some(v) => v as usize,
    }
}

impl State {
    /// 仕事量を足す。あふれず、上限で止まる。
    fn charge(&mut self, n: usize) {
        self.spent = self.spent.saturating_add(n as u64);
    }

    /// 画面と画像の側が溜めた仕事量を回収して、今の書き込みで使った量に足す。
    fn collect_work(&mut self) {
        self.spent = self
            .spent
            .saturating_add(self.screen.take_work())
            .saturating_add(self.graphics.take_work());
    }

    /// 残りを 1 歩ぶん進める（REP とふつうの字は 1 字、大きさを変えた字は四角 1 つ、行送りは
    /// カーソルを下げるか範囲の高さまで送る）。
    fn write_pending_step(&mut self) {
        match self.pending.take() {
            Some(Pending::Repeat { ch, left }) => {
                self.text_writer().repeat(ch);
                if left > 1 {
                    self.pending = Some(Pending::Repeat { ch, left: left - 1 });
                }
            }
            Some(Pending::Plain { text, at }) => {
                let Some(c) = text[at..].chars().next() else {
                    return;
                };
                self.text_writer().put(c);
                let at = at + c.len_utf8();
                if at < text.len() {
                    self.pending = Some(Pending::Plain { text, at });
                }
            }
            Some(Pending::Blocks(mut blocks)) => {
                if let Some(block) = blocks.pop_front() {
                    self.screen.print_sized(block);
                }
                if blocks.is_empty() {
                    self.last_char.forget();
                } else {
                    self.pending = Some(Pending::Blocks(blocks));
                }
            }
            Some(Pending::Feed(mut feed)) => {
                self.screen.feed_step(&mut feed);
                if !feed.is_done() {
                    self.pending = Some(Pending::Feed(feed));
                }
            }
            None => {}
        }
    }

    /// 追加のカーソルをすべて消す。
    fn clear_extra_cursors(&mut self) {
        self.charge(work::cells(self.screen.extra_cursors.len()));
        self.screen.extra_cursors.clear();
    }

    /// 入力への返事（自動応答）を出口に入れる（[`Outbox::reply`]）。返答の残り枠に足りなければ、
    /// その返事は丸ごと捨てる。捨てる返事も、作った長さを仕事量に数える。呼ぶ側が起こした出力
    /// （キー・マウス・フォーカス・アプリケーションが答えるデータ）は、[`Outbox::send`] で入れる。
    fn reply_bytes(&mut self, bytes: &[u8]) {
        self.outbox.reply(&mut self.spent, bytes);
    }

    /// 入力への返事（自動応答）を、出口の末尾へ `write` に直接書かせて入れる
    /// （[`Outbox::reply_with`]）。コーデックの書き出し関数（`&mut Vec<u8>` に書くもの）をそのまま
    /// 渡せる。枠に足りなければ書いた分を捨て、捨てても書いた長さを仕事量に数える。
    fn reply_with(&mut self, write: impl FnOnce(&mut Vec<u8>)) {
        self.outbox.reply_with(&mut self.spent, write);
    }

    /// 1 から数えた行の指定を、画面の行（0 始まり）にする。原点モードでは範囲の中に収める。
    fn row_from_param(&self, n: usize) -> usize {
        if self.modes.origin {
            let (top, bottom) = self.screen.scroll_region();
            top.saturating_add(n - 1).min(bottom)
        } else {
            n - 1
        }
    }

    /// カーソルを左上へ。原点モードではスクロール範囲の左上。
    fn home_cursor(&mut self) {
        let y = self.row_from_param(1);
        self.screen.set_cursor(0, y);
    }

    /// BS。逆方向の折り返し（45）では、前の行から折り返された行の行頭から、前の行の末尾へ戻る。
    fn backspace(&mut self) {
        let c = self.screen.cursor();
        if self.modes.reverse_wraparound
            && c.x == 0
            && c.y > self.screen.scroll_region().0
            && self.screen.row(c.y - 1).is_wrapped()
        {
            let cols = self.screen.cols();
            self.screen.set_cursor(cols - 1, c.y - 1);
        } else {
            self.screen.backspace();
        }
    }

    fn move_cursor_to(&mut self, x: usize, y: usize) {
        self.screen.set_cursor(x, y);
    }

    fn cursor_up(&mut self, n: usize) {
        let c = self.screen.cursor();
        let (top, _) = self.screen.scroll_region();
        let limit = if c.y >= top { top } else { 0 };
        self.move_cursor_to(c.x, c.y.saturating_sub(n).max(limit));
    }

    fn cursor_down(&mut self, n: usize) {
        let c = self.screen.cursor();
        let (_, bottom) = self.screen.scroll_region();
        let limit = if c.y <= bottom {
            bottom
        } else {
            self.screen.rows() - 1
        };
        self.move_cursor_to(c.x, c.y.saturating_add(n).min(limit));
    }

    fn cursor_forward(&mut self, n: usize) {
        let c = self.screen.cursor();
        self.move_cursor_to(c.x.saturating_add(n), c.y);
    }

    fn cursor_backward(&mut self, n: usize) {
        let c = self.screen.cursor();
        self.move_cursor_to(c.x.saturating_sub(n), c.y);
    }

    /// 字を書く処理に、画面・シェルの入力の状態・直前の字だけを貸す。
    fn text_writer(&mut self) -> TextWriter<'_> {
        TextWriter {
            screen: &mut self.screen,
            shell: &self.shell_input,
            last: &mut self.last_char,
        }
    }

    fn erase_in_display(&mut self, range: InPage) {
        let c = self.screen.cursor();
        let (rows, cols) = (self.screen.rows(), self.screen.cols());
        match range {
            InPage::ToEnd => {
                self.screen.erase_cells(c.y, c.x, cols);
                for y in c.y + 1..rows {
                    self.screen.erase_cells(y, 0, cols);
                }
            }
            InPage::FromStart => {
                for y in 0..c.y {
                    self.screen.erase_cells(y, 0, cols);
                }
                self.screen.erase_cells(c.y, 0, c.x + 1);
            }
            InPage::All | InPage::ScrollbackThenAll => {
                if range == InPage::ScrollbackThenAll {
                    // kitty: 先に画面の内容（字と画像）をスクロールバックへ移す
                    self.screen.move_to_scrollback();
                }
                self.screen.clear_visible_placements();
                self.clear_extra_cursors();
                for y in 0..rows {
                    self.screen.erase_cells(y, 0, cols);
                }
            }
            InPage::SavedLines => {
                self.clear_extra_cursors();
                self.screen.clear_scrollback();
            }
            InPage::Other(_) => {}
        }
    }

    fn erase_in_line(&mut self, range: InLine) {
        let c = self.screen.cursor();
        let cols = self.screen.cols();
        match range {
            InLine::ToEnd => self.screen.erase_cells(c.y, c.x, cols),
            InLine::FromStart => self.screen.erase_cells(c.y, 0, c.x + 1),
            InLine::All => self.screen.erase_cells(c.y, 0, cols),
            InLine::Other(_) => {}
        }
    }

    fn set_scroll_region(&mut self, params: &Params) {
        let rows = self.screen.rows();
        let top = arg(params, 0, 1);
        let bottom = arg(params, 1, rows).min(rows);
        if top == 1 && bottom == rows {
            self.screen.reset_scroll_region();
            self.home_cursor();
        } else if top >= 1 && self.screen.set_scroll_region(top - 1, bottom - 1) {
            self.home_cursor();
        }
    }

    fn set_cursor_style(&mut self, ps: u32) {
        let (shape, blinking) = match ps {
            0 | 1 => (CursorShape::Block, true),
            2 => (CursorShape::Block, false),
            3 => (CursorShape::Underline, true),
            4 => (CursorShape::Underline, false),
            5 => (CursorShape::Bar, true),
            6 => (CursorShape::Bar, false),
            _ => return,
        };
        self.screen.cursor_shape = shape;
        self.screen.cursor_blinking = blinking;
    }

    fn save_cursor(&mut self) {
        self.screen.save_cursor();
        self.charsets.save();
    }

    fn restore_cursor(&mut self) {
        self.screen.restore_cursor();
        self.charsets.restore();
        if self.modes.origin {
            // 原点モードでは、カーソルはスクロール範囲の外に出ない（xterm.js の _restrictCursor）。
            let (top, bottom) = self.screen.scroll_region();
            let c = self.screen.cursor();
            self.screen.set_cursor(c.x, c.y.clamp(top, bottom));
        }
    }

    /// 捨てた画像の配置を消し、画像のコマンドが頼んだ仕事（置く、消す）をする。
    fn apply_graphics(&mut self) {
        self.drop_removed_images();
        for effect in self.graphics.take_effects() {
            match effect {
                Effect::Place {
                    mut placement,
                    move_cursor,
                } => {
                    let c = self.screen.cursor();
                    let (cols, rows) = (placement.cols as usize, placement.rows as usize);
                    placement.col = c.x;
                    self.screen.add_placement(placement);
                    if move_cursor {
                        // カーソルを下げる所だけをその場でし、送る行は 1 歩ずつ送る（行送りは
                        // カーソルを動かさないので、先にカーソルを右へ動かしても同じ）。
                        let feed = self.screen.feed_start(rows.saturating_sub(1));
                        let y = self.screen.cursor().y;
                        self.screen.set_cursor(c.x.saturating_add(cols), y);
                        if !feed.is_done() {
                            debug_assert!(self.pending.is_none());
                            self.pending = Some(Pending::Feed(feed));
                        }
                    }
                }
                Effect::Delete(spec) => self.delete_placements(spec),
            }
            self.drop_removed_images();
        }
    }

    fn drop_removed_images(&mut self) {
        let removed = self.graphics.take_removed();
        if !removed.is_empty() {
            self.screen.drop_image_placements(&removed);
        }
    }

    /// `a=d`。
    fn delete_placements(&mut self, spec: DeleteSpec) {
        let rows = self.screen.rows() as i64;
        let c = self.screen.cursor();
        // 見えている画面にかかるか。
        let visible = |row: i64, p: &Placement| row + i64::from(p.rows) > 0 && row < rows;
        // 画面のセル (x, y)（0 始まり）にかかるか。
        let covers = |row: i64, p: &Placement, x: usize, y: usize| {
            let (y, r) = (y as i64, i64::from(p.rows));
            row <= y && y < row + r && p.col <= x && x < p.col + p.cols as usize
        };
        // 1 始まりの値を 0 始まりに（0 は 1 と同じ）。
        let cell = |v: u32| (v.max(1) - 1) as usize;
        let hit = |row: i64, p: &Placement| match spec.target {
            DeleteTarget::All => visible(row, p),
            DeleteTarget::Image { id, placement } => {
                p.image_id == id && (placement == 0 || p.placement_id == placement)
            }
            DeleteTarget::Cursor => visible(row, p) && covers(row, p, c.x, c.y),
            DeleteTarget::Cell { x, y } => visible(row, p) && covers(row, p, cell(x), cell(y)),
            DeleteTarget::CellZ { x, y, z } => {
                visible(row, p) && p.z == z && covers(row, p, cell(x), cell(y))
            }
            DeleteTarget::Column(x) => {
                let x = cell(x);
                visible(row, p) && p.col <= x && x < p.col + p.cols as usize
            }
            DeleteTarget::Row(y) => {
                let y = cell(y) as i64;
                visible(row, p) && row <= y && y < row + i64::from(p.rows)
            }
            DeleteTarget::Z(z) => visible(row, p) && p.z == z,
        };
        let mut ids = self.screen.retain_placements(|row, p| !hit(row, p));
        if let DeleteTarget::Image { id, .. } = spec.target {
            ids.push(id);
        }
        if spec.free {
            self.charge(ids.len());
            ids.sort_unstable();
            ids.dedup();
            for id in ids {
                if !self.screen.image_is_placed(id) {
                    self.graphics.remove(id);
                }
            }
        }
    }

    /// OSC 133 の印を見て、シェルが入力を受けている間かどうかを覚える。呼ぶ側が 133 を拾う（`register_osc`）
    /// ときも、ここは見る。`A`・`B` で始まり、`C`・`D` で終わる。
    fn track_shell_input(&mut self, mark: PromptMark) {
        if let Some(line) = self.shell_input.mark(mark) {
            text_writer::apply_line_mark(&mut self.screen, line);
        }
    }

    fn full_reset(&mut self) {
        self.pending = None;
        self.screen.reset();
        self.charsets.reset();
        self.shell_input.reset();
        self.last_char.forget();
        self.rect_extent = false;
        self.modes = Modes::default();
        self.keyboard_flags = Default::default();
        self.graphics.clear();
        self.notifications.clear();
        self.clipboard.clear();
        self.dnd.reset();
        self.file_transfer.clear();
        self.pointer_shapes.clear();
        self.saved_modes.clear();
        let gone = self.program_status.clear(None);
        self.push_program_status(gone);
        self.colours.reset();
        // リセットで出るのはイベントだけ（PTY へ出すものは無い）
        self.flush_dnd_events();
    }

    /// OSC 72 の状態が溜めたイベントを、イベントの列へ移す。PTY へ出すバイト列は、`Dnd` のメソッドが
    /// 引数の領域に直に書く（呼ぶ側の公開のメソッドなら出力、PTY からの入力なら返事。[`State::dnd_osc`]）。
    fn flush_dnd_events(&mut self) {
        for ev in self.dnd.take_events() {
            self.outbox.push_event(Event::Dnd(Box::new(ev)));
        }
    }

    fn push_program_status(&mut self, changes: Vec<ProgramStatusChange>) {
        for c in changes {
            self.outbox.push_event(Event::ProgramStatus(Box::new(c)));
        }
    }

    // `osc_dispatch` から移したプログラムの状態の OSC（7501）。仕事量も、そこで数えていたのと同じく中身全部の長さで数える。
    fn program_status_osc(&mut self, command: program_status_codec::Command<'_>) {
        use program_status_codec::Report;
        self.charge(work::DISPATCH + work::cells(command.data().len()));
        if self.forward_osc(command.number(), command.text()) {
            return;
        }
        let changes = match command.report() {
            Some(Report::Query) => {
                let terminator = command.terminator();
                self.reply_with(|out| program_status_codec::write_query_reply(out, terminator));
                return;
            }
            Some(Report::Set { id, status }) => self
                .program_status
                .set(id.to_string(), ProgramStatus::from_report(status)),
            Some(Report::Clear { id }) => self.program_status.clear(id),
            None => return,
        };
        self.push_program_status(changes);
    }

    // `osc_dispatch` から移した題名の OSC（0・1・2）。仕事量も、そこで数えていたのと同じく中身全部の長さで数える。
    fn title(&mut self, command: title::Command<'_>) {
        self.charge(work::DISPATCH + work::cells(command.data().len()));
        if self.forward_osc(command.number(), command.text()) {
            return;
        }
        let Some(name) = command.title() else {
            return;
        };
        let text = || String::from_utf8_lossy(name).into_owned();
        match command.function() {
            title::Function::IconNameAndWindowTitle => {
                self.outbox.push_event(Event::IconName(text()));
                self.outbox.push_event(Event::Title(text()));
            }
            title::Function::IconName => self.outbox.push_event(Event::IconName(text())),
            title::Function::WindowTitle => self.outbox.push_event(Event::Title(text())),
        }
    }

    // `osc_dispatch` から移したポインターの形の OSC（22）。仕事量も、そこで数えていたのと同じく中身全部の長さで数える。
    fn pointer_shape_osc(&mut self, command: pointer_shape_codec::Command<'_>) {
        self.charge(work::DISPATCH + work::cells(command.data().len()));
        if self.forward_osc(command.number(), command.text()) {
            return;
        }
        let Some(request) = command.request() else {
            return;
        };
        let alt = self.screen.is_alt_screen();
        if let Some(answers) = self.pointer_shapes.apply(alt, request) {
            let mut reply = Vec::new();
            pointer_shape_codec::write_query_reply(&mut reply, answers, command.terminator());
            self.reply_bytes(&reply);
        }
    }

    // `osc_dispatch` から移した字の大きさの OSC（66）。仕事量も、そこで数えていたのと同じく中身全部の長さで数える。
    fn text_sizing(&mut self, command: text_sizing_codec::Command<'_>) {
        self.charge(work::DISPATCH + work::cells(command.data().len()));
        if self.forward_osc(command.number(), command.text()) {
            return;
        }
        match command.sized_text().map(text_sizing::layout) {
            // 字はここでは書かず、残りとして置く（書き込みの繰り返しが 1 つずつ書く）
            Some(text_sizing::Parsed::Plain(text)) => {
                self.pending = Some(Pending::Plain { text, at: 0 });
            }
            Some(text_sizing::Parsed::Blocks(blocks)) => {
                if blocks.is_empty() {
                    self.last_char.forget();
                } else {
                    self.pending = Some(Pending::Blocks(blocks.into()));
                }
            }
            None => {}
        }
    }

    fn drop_running_program_status(&mut self) {
        use program_status::ProgramState::*;
        let gone = self
            .program_status
            .remove_where(|_, s| matches!(s.state, Idle | Working | Blocked));
        self.push_program_status(gone);
    }

    fn drop_finished_program_status(&mut self) {
        use program_status::ProgramState::*;
        let gone = self
            .program_status
            .remove_where(|_, s| matches!(s.state, Done | Error));
        self.push_program_status(gone);
    }

    fn active_keyboard_flags(&self) -> &KeyboardFlagStack {
        &self.keyboard_flags[usize::from(self.screen.is_alt_screen())]
    }

    fn active_keyboard_flags_mut(&mut self) -> &mut KeyboardFlagStack {
        &mut self.keyboard_flags[usize::from(self.screen.is_alt_screen())]
    }

    /// 呼ぶ側が OSC の番号 `ident` を登録していれば（`register_osc`）、`text`（最初の `;` の後ろ）を
    /// [`Event::Osc`] にして出し、真を返す。
    fn forward_osc(&mut self, ident: u32, text: &[u8]) -> bool {
        if !self.osc_handlers.contains(&ident) {
            return false;
        }
        self.outbox.push_event(Event::Osc {
            ident,
            data: text.to_vec(),
        });
        true
    }

    /// 型を割り当てていない OSC。呼ぶ側が登録した番号へ転送するだけ（ほかは何もしない）。
    fn osc(&mut self, data: &[u8]) {
        let end = data.iter().position(|&b| b == b';').unwrap_or(data.len());
        if let Some(ident) = std::str::from_utf8(&data[..end])
            .ok()
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<u32>().ok())
        {
            self.forward_osc(ident, data.get(end + 1..).unwrap_or(&[]));
        }
    }
}

/// コーデックが分けた命令を、1 つずつ実行する。命令の種類ごとに、下の `State` のメソッドへ振り分ける。
/// 型を割り当てた命令を足したときは、ここに腕を足し、その命令を `Raw` の腕から外す。
impl Handler for State {
    // 呼ぶ所（パーサーの字・制御・各シーケンスの所）ごとに展開させ、`match` を消して各メソッドを直に呼ばせる。
    // `#[inline]` だけだと展開されず、通常の字の書き込みが数 % 遅くなった（4 MiB の ASCII で 3〜5 %）。
    #[inline(always)]
    fn command(&mut self, command: Command<'_>) {
        match command {
            Command::Print(c) => self.print(c),
            Command::Control(byte) => self.execute(byte),
            Command::Charset(command) => self.charset(command),
            Command::Cursor(command) => self.cursor(command),
            Command::Prompt(command) => self.prompt(command),
            Command::Colour(command) => self.colour(command),
            Command::Erase(command) => self.erase(command),
            Command::Report(command) => self.report(command),
            Command::ColourStack(command) => self.colour_stack(command),
            Command::Rendition(command) => self.rendition(command),
            Command::Rect(command) => self.rect(command),
            Command::Mode(command) => self.mode(command),
            Command::MultiCursor(command) => self.multi_cursor(command),
            Command::Scroll(command) => self.scroll(command),
            Command::Keyboard(command) => self.keyboard(command),
            Command::Clipboard(command) => self.clipboard_osc(command),
            Command::Notification(command) => self.notification_osc(command),
            Command::Title(command) => self.title(command),
            Command::PointerShape(command) => self.pointer_shape_osc(command),
            Command::TextSizing(command) => self.text_sizing(command),
            Command::ProgramStatus(command) => self.program_status_osc(command),
            Command::DragAndDrop(command) => self.dnd_osc(command),
            Command::FileTransfer(command) => self.file_transfer_osc(command),
            Command::Graphics(command) => self.graphics_command(command),
            Command::Raw(Raw::Esc {
                intermediates,
                final_byte,
            }) => self.esc_dispatch(intermediates, final_byte),
            Command::Raw(Raw::Csi {
                params,
                intermediates,
                marker,
                action,
            }) => self.csi_dispatch(params, intermediates, marker, action),
            Command::Raw(Raw::Osc {
                data,
                bell_terminated: _,
            }) => self.osc_dispatch(data),
            Command::Raw(Raw::Dcs {
                params,
                intermediates,
                marker,
                action,
                data,
            }) => self.dcs_dispatch(params, intermediates, marker, action, data),
            // `G` 以外の APC は、仕事量を数えるだけ。
            Command::Raw(Raw::Apc { data }) => {
                self.charge(work::DISPATCH + work::cells(data.len()))
            }
        }
    }
}

// 命令ごとの実行。中身は、パーサーの `Perform` を実装していたときのまま。
impl State {
    fn print(&mut self, c: char) {
        let c = self.charsets.map(c);
        self.text_writer().put(c);
    }

    fn execute(&mut self, byte: u8) {
        self.charge(work::DISPATCH);
        match byte {
            0x07 => self.outbox.push_event(Event::Bell),
            0x0A..=0x0C => {
                self.screen.index();
                if self.modes.linefeed_newline {
                    self.screen.carriage_return();
                }
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], byte: u8) {
        self.charge(work::DISPATCH);
        match (intermediates, byte) {
            ([], b'D') => self.screen.index(),
            ([], b'E') => {
                self.screen.carriage_return();
                self.screen.index();
            }
            ([], b'H') => self.screen.set_tab_stop(),
            ([], b'M') => self.screen.reverse_index(),
            ([], b'c') => self.full_reset(),
            ([b'#'], b'8') => self.screen.fill_with('E'),
            _ => {}
        }
    }

    // `execute`・`esc_dispatch` から移した命令。仕事量も、そこで数えていたのと同じく 1 回数える。
    fn charset(&mut self, command: charset::Command) {
        self.charge(work::DISPATCH);
        self.charsets.apply(command);
    }

    // `esc_dispatch`・`execute`・`csi_dispatch` から移したカーソルの命令。仕事量も、そこで数えていたのと同じく 1 回数える。
    // 移動先（スクロール範囲・原点モード・折り返し・タブ位置・画面の端）は、ここで端末の状態を見て決める。
    fn cursor(&mut self, command: cursor::Command<'_>) {
        self.charge(work::DISPATCH);
        match command {
            cursor::Command::Save => self.save_cursor(),
            cursor::Command::Restore => self.restore_cursor(),
            cursor::Command::Move(m) => self.move_cursor(m.motion),
            cursor::Command::Backspace => self.backspace(),
            cursor::Command::Tab => self.screen.tab(),
            cursor::Command::CarriageReturn => self.screen.carriage_return(),
        }
    }

    fn move_cursor(&mut self, motion: Motion) {
        // 数と位置は 1 以上（コーデックが省略値を当てている）
        let count = |n: u32| n as usize;
        let c = self.screen.cursor();
        match motion {
            Motion::Up(n) => self.cursor_up(count(n)),
            Motion::Down(n) => self.cursor_down(count(n)),
            Motion::Forward(n) => self.cursor_forward(count(n)),
            Motion::Backward(n) => self.cursor_backward(count(n)),
            Motion::NextLine(n) => {
                self.cursor_down(count(n));
                self.screen.carriage_return();
            }
            Motion::PrecedingLine(n) => {
                self.cursor_up(count(n));
                self.screen.carriage_return();
            }
            Motion::Column(n) => self.move_cursor_to(count(n) - 1, c.y),
            Motion::Row(n) => self.move_cursor_to(c.x, self.row_from_param(count(n))),
            Motion::Position { row, column } => {
                self.move_cursor_to(count(column) - 1, self.row_from_param(count(row)))
            }
            Motion::ForwardTab(n) => {
                for _ in 0..count(n).min(self.screen.cols()) {
                    self.screen.tab();
                }
            }
            Motion::BackwardTab(n) => {
                for _ in 0..count(n).min(self.screen.cols()) {
                    self.screen.back_tab();
                }
            }
        }
    }

    // `csi_dispatch` から移した ED・EL。仕事量も、そこで数えていたのと同じく 1 回数える。
    // 値の解釈はコーデックで済んでいるので、`command.params` は読まない。
    fn erase(&mut self, command: erase::Command<'_>) {
        self.charge(work::DISPATCH);
        match command.function {
            erase::Function::InPage(range) => self.erase_in_display(range),
            erase::Function::InLine(range) => self.erase_in_line(range),
        }
    }

    // `csi_dispatch` から移した kitty の unscroll。仕事量も、そこで数えていたのと同じく 1 回数える。
    fn scroll(&mut self, command: scroll::Command<'_>) {
        self.charge(work::DISPATCH);
        match command.function {
            scroll::Function::Unscroll(n) => self.screen.unscroll(n as usize),
        }
    }

    // `osc_dispatch` から移した OSC 133。仕事量も、そこで数えていたのと同じく中身全部の長さで数える。
    fn prompt(&mut self, command: prompt::Command<'_>) {
        self.charge(work::DISPATCH + work::cells(command.data.len()));
        if let Some(mark) = command.mark {
            self.track_shell_input(mark);
        }
        if self.forward_osc(prompt::Command::NUMBER, command.text()) {
            return;
        }
        if command.mark == Some(PromptMark::PromptStart) {
            // 新しいシェルのプロンプト。動いている・待っている状態の記録は、もう古い
            self.drop_running_program_status();
        }
    }

    // `osc_dispatch` から移したクリップボードの OSC（52・5522）。仕事量も、そこで数えていたのと同じく中身全部の長さで
    // 数える。分けて送られた 5522 の書き込みは、最後のパケットで全部をまとめて戻すので、その分も足す。
    fn clipboard_osc(&mut self, command: clipboard_codec::Command<'_>) {
        self.charge(work::DISPATCH + work::cells(command.data().len()));
        if self.forward_osc(command.number(), command.text()) {
            return;
        }
        match self.clipboard.command(command) {
            Some(clipboard::Output::Event(ev)) => {
                if let (clipboard_codec::Function::Kitty, Event::ClipboardWrite(w)) =
                    (command.function(), &ev)
                {
                    let bytes: usize = w.items.iter().map(|i| i.data.len()).sum();
                    self.charge(work::cells(bytes));
                }
                self.outbox.push_event(ev)
            }
            Some(clipboard::Output::Reply(bytes)) => self.reply_bytes(&bytes),
            None => {}
        }
    }

    // `osc_dispatch` から移した通知の OSC（99）。仕事量も、そこで数えていたのと同じく中身全部の長さで数える。
    fn notification_osc(&mut self, command: notification_codec::Command<'_>) {
        use notification::Output;
        self.charge(work::DISPATCH + work::cells(command.data().len()));
        if self.forward_osc(command.number(), command.text()) {
            return;
        }
        let ev = match self.notifications.command(command) {
            Some(Output::Notification(n)) => Event::Notification(n),
            Some(Output::Close(id)) => Event::NotificationClose { id },
            Some(Output::Query(id)) => Event::NotificationQuery { id },
            Some(Output::Alive(id)) => Event::NotificationAlive { id },
            None => return,
        };
        self.outbox.push_event(ev);
    }

    // `osc_dispatch` から移した drag and drop の OSC（72）。仕事量も、そこで数えていたのと同じく中身全部の長さで数える。
    // PTY からの入力で出た返事（問い合わせの返事・断り）は、ここで渡す領域に書かせ、返事の予算を通す。
    // 1 回の入力で出た返事（パケットの並び）は、まとめて 1 つの返事として扱う。
    fn dnd_osc(&mut self, command: dnd_codec::Command<'_>) {
        self.charge(work::DISPATCH + work::cells(command.data().len()));
        if self.forward_osc(command.number(), command.text()) {
            return;
        }
        let Some(packet) = command.packet() else {
            return;
        };
        let mut replies = Vec::new();
        self.dnd.packet(packet, &mut replies);
        self.flush_dnd_events();
        if !replies.is_empty() {
            self.reply_bytes(&replies);
        }
    }

    // `osc_dispatch` から移した file transfer の OSC（5113）。仕事量も、そこで数えていたのと同じく中身全部の長さで
    // 数える。PTY からの命令には返事を出さない（返事は `Terminal::file_transfer_*` から出る）。
    fn file_transfer_osc(&mut self, command: file_transfer_codec::Command<'_>) {
        self.charge(work::DISPATCH + work::cells(command.data().len()));
        if self.forward_osc(command.number(), command.text()) {
            return;
        }
        if let Some(ev) = self.file_transfer.command(command) {
            self.outbox.push_event(ev);
        }
    }

    // `osc_dispatch` から移した色の OSC（4・10〜12・104・110〜112・21）。仕事量も、そこで数えていたのと同じく
    // 中身全部の長さで数える。色の変化は、全部を当てた後に 1 回だけ反映する。
    fn colour(&mut self, command: colour::Command<'_>) {
        self.charge(work::DISPATCH + work::cells(command.data().len()));
        if self.forward_osc(command.number(), command.text()) {
            return;
        }
        let terminator = command.terminator();
        let mut colors = self.colours.edit();
        let mut control = Vec::new();
        let mut control_reply = ControlReply::new(&mut control);
        for request in command.requests() {
            match request {
                Request::Set { target, colour } => colors.set(target, Some(colour)),
                Request::Dynamic { target } => colors.set(target, None),
                Request::Reset { target } => colors.reset(target),
                Request::ResetPalette => colors.reset_palette(),
                // xterm は、問い合わせ 1 つごとに返答 1 つ（返答の残り枠も 1 つずつ判定する）
                Request::Query(Query::Xterm(target)) => {
                    if let Some(c) = colors.get(target.into()) {
                        let mut reply = Vec::new();
                        colour::write_query_reply(&mut reply, target, c, terminator);
                        self.reply_bytes(&reply);
                    }
                }
                Request::Query(Query::Control { target, key }) => {
                    control_reply.colour(key, colors.get(target));
                }
                Request::Unknown { key } => control_reply.unknown(key),
            }
        }
        if control_reply.finish(terminator) {
            self.reply_bytes(&control);
        }
        self.colours.commit(colors);
    }

    fn csi_dispatch(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        marker: Option<u8>,
        action: u8,
    ) {
        self.charge(work::DISPATCH);
        if marker.is_some() {
            return;
        }
        if intermediates == b" " {
            if action == b'q' {
                self.set_cursor_style(raw(params, 0).unwrap_or(0));
            }
            return;
        }
        if !intermediates.is_empty() {
            return;
        }
        let n = arg(params, 0, 1);
        let c = self.screen.cursor();
        match action {
            b'X' => self.screen.erase_cells(c.y, c.x, c.x.saturating_add(n)),
            b'@' => self.screen.insert_cells(n),
            b'P' => self.screen.delete_cells(n),
            b'L' => self.screen.insert_lines(n),
            b'M' => self.screen.delete_lines(n),
            b'S' if params.len() <= 1 => self.screen.scroll_up_discard(n),
            b'T' if params.len() <= 1 => self.screen.scroll_down(n),
            b'r' => self.set_scroll_region(params),
            b'g' => match raw(params, 0).unwrap_or(0) {
                0 => self.screen.clear_tab_stop(),
                3 => self.screen.clear_all_tab_stops(),
                _ => {}
            },
            b'b' => {
                // 字はここでは書かず、残りとして置く（書き込みの繰り返しが 1 つずつ書く）
                if let Some(ch) = self.last_char.repeatable() {
                    self.pending = Some(Pending::Repeat {
                        ch,
                        left: n.min(MAX_REPEAT),
                    });
                }
            }
            b's' if params.is_empty() => self.save_cursor(),
            b'u' if params.is_empty() => self.restore_cursor(),
            _ => {}
        }
    }

    // 文字列を終えるバイト 1 つで、溜めた文字列の全部を読み解く。その分を、長さから足す。
    fn osc_dispatch(&mut self, data: &[u8]) {
        self.charge(work::DISPATCH + work::cells(data.len()));
        self.osc(data);
    }

    fn dcs_dispatch(
        &mut self,
        _params: &Params,
        _intermediates: &[u8],
        _marker: Option<u8>,
        _action: u8,
        data: &[u8],
    ) {
        self.charge(work::DISPATCH + work::cells(data.len()));
    }

    /// kitty graphics の命令（APC `G`）。
    fn graphics_command(&mut self, command: graphics::Command<'_>) {
        self.charge(work::DISPATCH + work::cells(command.body_len()));
        let mut out = Vec::new();
        self.graphics.command(command, &mut out);
        if !out.is_empty() {
            self.reply_bytes(&out);
        }
        self.apply_graphics();
    }
}
