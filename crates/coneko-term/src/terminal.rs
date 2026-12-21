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
//!
//! # 作り
//!
//! - このファイル: [`Terminal`] と公開 API のすべて、書き込みの繰り返し。
//! - `state.rs`: 端末の状態（`State`）の定義・初期化・リセット（RIS）。
//! - `dispatch.rs`: コーデックの命令を 1 つずつ受け取り、仕事量を足し、OSC なら呼ぶ側への転送を確かめ、
//!   読み書きする状態の項目だけを借りて個別の操作を呼ぶ。
//! - 機能ごとのファイル（`print.rs`・`cursor.rs`・`erase.rs`・`lines.rs`・`modes.rs` など）: 個別の操作。
//!   `State` 全体ではなく、引数の型に並べた項目だけを読み書きする。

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
mod cursor;
mod cursor_move;
#[cfg(test)]
mod cursor_tests;
mod dispatch;
mod dnd;
#[cfg(test)]
mod dnd_file_transfer_tests;
#[cfg(test)]
mod dnd_tests;
mod erase;
mod erase_plan;
mod file_transfer;
#[cfg(test)]
mod image_feed_tests;
mod images;
#[cfg(test)]
mod keyboard_mouse_tests;
mod kitty_keyboard;
mod lines;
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
mod pending;
mod pointer_shape;
#[cfg(test)]
mod pointer_shape_tests;
mod print;
mod program_status;
#[cfg(test)]
mod program_status_tests;
mod prompt;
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
mod state;
#[cfg(test)]
mod tests;
mod text_sizing;
#[cfg(test)]
mod text_sizing_tests;
mod text_writer;
mod theme;
mod title;
#[cfg(test)]
mod title_pointer_status_tests;
#[cfg(test)]
mod unscroll_tests;
mod work_meter;

pub use clipboard::{
    ClipboardItem, ClipboardLocation, ClipboardReadError, ClipboardReadRequest, ClipboardWrite,
    ClipboardWriteError,
};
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

use crate::graphics::{Image, PlacedImage};
use crate::mouse::{self, MouseAction, MouseButton, MouseEvent};
use crate::screen::Screen;
use coneko_term_codec::command::transfer::file_transfer as file_transfer_codec;
use coneko_term_codec::command::Decoder;
#[cfg(test)]
use outbox::{MAX_REPLY_BUDGET, REPLY_BUDGET_PER_BYTE};
#[cfg(test)]
use pending::Pending;
use state::State;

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

/// ターミナル。`write` にバイト列を渡すと、画面が変わる。
#[derive(Debug)]
pub struct Terminal {
    decoder: Decoder,
    state: State,
    /// 直前に報告した動き。同じ位置の動きを続けて報告しないために覚える。
    last_mouse_move: Option<MouseMoveKey>,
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
            state: State::new(screen),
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

    /// 書き込みの繰り返し。入力のバイトを数える所と、予算に届いたかを見る所は、ここだけ。
    /// `budget` が `None` なら、全部を処理し終えるまで戻らない。
    ///
    /// 1 歩は「持ち越し（[`pending::Pending`]）を 1 歩進める」か、持ち越しが無ければ「入力を 1 バイト
    /// 読む」。予算は 1 歩のあとに見るので、`budget` が 0 でも 1 歩は進む。
    fn run(&mut self, bytes: &[u8], budget: Option<u64>) -> usize {
        self.state.work.start();
        let mut read = 0;
        loop {
            if !self.state.resume_step() {
                let Some(&b) = bytes.get(read) else {
                    break;
                };
                self.read_byte(b);
                read += 1;
            }
            self.state.collect_work();
            if self.state.work.reached(budget) {
                break;
            }
        }
        read
    }

    /// 入力を 1 バイト読む。仕事量に 1 を足し、返答の残り枠を 1 バイトぶん増やしてから、コーデックに渡す。
    /// 仕事量（この書き込みで使った量）と返答の残り枠（自動応答に使えるバイト数）は別の量で、どちらも
    /// 入力のバイト数から決まるので、ここで並べて足す。
    fn read_byte(&mut self, b: u8) {
        self.state.charge(1);
        self.state.outbox.earn(1);
        self.decoder.advance_byte(&mut self.state, b);
    }

    /// 今の（直前の）書き込みで使った仕事量。
    #[cfg(test)]
    pub(crate) fn work_spent(&self) -> u64 {
        self.state.work.spent()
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

    /// 画面の状態を、新しい `Terminal`（同じ大きさ）に書けば同じ画面になるバイト列にして返す。
    ///
    /// `max_scrollback` は、主画面の scrollback を新しいほうから何行まで書くか。
    /// 何を書き何を書かないかは、書き出しのモジュール（`terminal/serialize.rs`）の説明を見ること。
    /// 返すバイト列に問い合わせは入っていない。書いても `take_output` は空のまま。
    pub fn serialize(&self, max_scrollback: usize) -> Vec<u8> {
        self.serialize_with_image_base64_limit(max_scrollback, serialize::MAX_IMAGE_BASE64_LEN)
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
        images::drop_removed_images(&mut self.state.graphics, &mut self.state.screen);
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
            .send_with(coneko_term_codec::command::input::mouse::write_leave);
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
