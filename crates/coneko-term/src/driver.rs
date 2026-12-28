//! 入出力の係（driver）。公開の [`Terminal`] はここにある。バイト列を受け取り、命令の読み取り（`decode.rs` の `Decoder`）が分けた命令で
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
//! APC で送られた画像は [`crate::semantics::display::graphics`] が受け取って持つ。返事は同じ出口に入る。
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
//! # 端末の状態
//!
//! 画面と各プロトコルの状態（文字集合、直前に書いた字、DECSACE の範囲の選び方、モード、色、画像など）は、
//! 端末の状態（[`crate::terminal`]）が同じ並びに持つ。ここ（入出力の係）は、その横に入出力の項目（出口・
//! 呼ぶ側が拾う OSC の番号・仕事量・書きかけの持ち越し）と、プロトコルが自分の型のまま持つやり取りの途中
//! （画像の分割送信・通知・クリップボード・drag and drop）を持つ。
//!
//! # 作り
//!
//! 端末は、端末の状態（[`crate::terminal`]。画面 [`crate::screen`] と各機能の状態。純粋な計算だけ）と、`src/semantics/` の下の 3 つの組に並ぶ機能（入力を PTY へ送るバイト列に
//! する [`crate::semantics::input`]、画面を書き換える [`crate::semantics::display`]、外とやり取りする
//! [`crate::semantics::external`]）と組に入らないモード（[`crate::semantics::modes`]）と端末そのものへの命令
//! （[`crate::semantics::device`]）を組み合わせ、副作用を受け持つ。機能は命令の型と読み書きと実行を持ち、実行は
//! 命令を端末の状態の子に当てて（いくつかに触れるときは組み合わせて）、結果（PTY へ返す返答、ホストへ知らせるもの、
//! 持ち越して書く字）を値で返す。それを出口に入れ、[`Event`] にし、ある機能の出力をほかの機能の呼び出しに変えるのは
//! 入出力の係（ここ）がする。依存の向きは `support` ← `vt`・端末の状態 ← 機能 ← 入出力の係。このモジュールは公開しない（公開するのは [`Terminal`]・[`Event`]・[`Modes`]・[`UnhandledReply`] で、
//! crate の根が再公開する）。
//!
//! PTY からの入力とアプリからの入力は、同じ形で流れる。バイト列は `decode.rs` が、アプリの入力は公開のメソッドが
//! 命令にし、`dispatch.rs` が機能に当てて、出力を出口と [`Event`] に入れる。
//!
//! - このファイル: [`Terminal`] と [`Event`] の定義、初期化、書き込みの繰り返し（入力処理）と、公開のメソッド全部。
//!   状態を読むだけのメソッド（画面・モード・色・画像・drag and drop の状態など）は状態を読んで返し、ほかのメソッドは
//!   アプリの入力の命令（`input.rs` の `Input`）を作って `Terminal::input` に渡すだけの 1 行にしてある。機能ごとに
//!   `// ----` の見出しで分ける。
//! - 命令の流れ:
//!   - `decode.rs`: バイト列を各機能の命令の型に分ける（`Command`・`Decoder`）。パーサーは `vt::parser`、
//!     命令の型と読み取り（`from_*`）は各機能が持ち、ここはそれを呼んで 1 つの `Command` にまとめる。
//!   - `input.rs`: アプリからの入力（キー・マウス・ホイール・貼り付け・フォーカス・大きさ・ホストの答えなど）の命令
//!     （`Input`）と、ホストが処理しない要求への既定の応答（[`UnhandledReply`]）を答えの命令に変えること。
//!   - `dispatch.rs`: 2 つの命令を 1 つずつ受け取り、読み書きする状態の項目だけを借りて機能の実行を呼び、返った出力を
//!     出口に入れ、[`Event`] にし、機能をまたぐ変換（代替画面のホイールを矢印キーにするなど）をする。PTY からの命令では
//!     仕事量を足し、OSC なら呼ぶ側への転送を確かめ、自動の返事は返答の残り枠を通す。
//!   - `state.rs`: 入出力の係の状態（`State`）の定義・初期化・リセット（RIS）。端末の状態（`crate::terminal::State`）を
//!     1 つの項目に持ち、その横に入出力の項目と、プロトコルのやり取りの途中を持つ（マウスの報告の記録だけは
//!     [`Terminal`] が持つ）。端末そのものへの命令（BEL・RIS・DECSTR）の型と読み取りは `crate::semantics::device` にある。
//!   - `outbox.rs`: PTY への返事とイベントの出口、返事の予算、出口と仕事量をいっしょに借りる `Sink`、機能の出力を
//!     イベントにして出口に入れること。`pending.rs`: 書きかけ（REP・OSC 66 の字、行送り、捨てる scrollback の片付け、OSC 5522 の書き込みの組み立て）の持ち越し。
//! - 入出力の係の中だけの機能:
//!   - `serialize.rs`（子は `attrs`・`lines`・`buffer`・`images`）: 画面の書き出し（[`Terminal::serialize`]）。
//! - テストのときだけ: `budget.rs`（子は `before_after`・`bench`）: 予算つきの書き込みの検査（1 回の仕事量の上限・
//!   どう区切っても同じ結果になること）と、変更の前後の比較・重さの計測の道具。

#[cfg(test)]
mod budget;
mod decode;
mod dispatch;
mod input;
mod outbox;
mod pending;
mod serialize;
mod state;

pub use crate::terminal::modes::Modes;
pub use input::UnhandledReply;

// 使う側に見せるプロトコルのモジュール。`Terminal` の引数・戻り値と `Event` に出る型を持つ（crate の根が公開する）。
pub use crate::semantics::display::graphics;
pub use crate::semantics::external::{clipboard, color, dnd, file_transfer, notification};
pub use crate::semantics::input::{keyboard, mouse};

/// プログラムの状態の報告（OSC 7501）の型。記録の読み出しは [`Terminal::program_status`]、記録の変化は
/// [`Event::ProgramStatus`] で知らせる。
///
/// 中身はプログラムの状態の記録の型で、公開のパス（`coneko_term::shell`）を保つためにここで束ねる。
pub mod shell {
    pub use crate::terminal::program_status::{
        ProgramKind, ProgramState, ProgramStatus, ProgramStatusChange,
    };
}

use crate::semantics::display::graphics::{Image, PlacedImage};
use crate::semantics::external::clipboard::{
    ClipboardItem, ClipboardLocation, ClipboardReadError, ClipboardReadRequest, ClipboardWrite,
    ClipboardWriteError,
};
use crate::semantics::external::color::{ColorChanges, Colors, Theme};
use crate::semantics::external::dnd::{
    DndError, DndEvent, DndLocation, DndOperation, DndOperations, DropForm, DropRequest,
};
use crate::semantics::external::file_transfer::{
    FileTransferError, FileTransferEvent, FileTransferListing,
};
use crate::semantics::external::notification::{Notification, NotificationSupport};
use crate::semantics::input::keyboard::{KeyEncoding, KeyEvent};
use crate::semantics::input::mouse::{MouseButton, MouseEvent, MouseProtocol, WheelAction};
use crate::terminal::program_status::{ProgramStatus, ProgramStatusChange};
use crate::terminal::screen::Screen;
use decode::Decoder;
use input::Input;
#[cfg(test)]
use outbox::{MAX_REPLY_BUDGET, REPLY_BUDGET_PER_BYTE};
use state::State;

/// ターミナルが外へ知らせること。
///
/// 答えを待つ要求（クリップボード・drag and drop・ファイル転送）をホストが処理しないときは、
/// [`Terminal::decline`] で既定の応答（断る・取り消しを認める）を返す。取り出すだけでは何も返さない。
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

/// ターミナル。`write` にバイト列を渡すと、画面が変わる。
#[derive(Debug)]
pub struct Terminal {
    decoder: Decoder,
    state: State,
    /// マウスの報告の記録（直前に報告した動き）。同じ位置の動きを続けて報告しないために覚える。
    mouse_reporter: crate::semantics::input::mouse::Reporter,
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
            mouse_reporter: Default::default(),
            state: State::new(screen),
        }
    }

    /// バイト列を書く。途中で切れた字やシーケンスは、次の `write` に続く。
    ///
    /// 渡した分を全部処理してから戻る。[`Terminal::write_budgeted`] が残した書きかけ
    /// （[`Terminal::write_pending`]）があれば、先にそれを書き切る。
    ///
    /// 呼ぶ側が答える要求（通知の問い合わせ・クリップボードの読み取りなど）のあとに来た問い合わせ（DA1 など）にも、
    /// 戻る前に自動の返事をするので、呼ぶ側の答えはその後ろに並ぶ。要求の順に答えるには
    /// [`Terminal::write_budgeted`] を使う。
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
    /// 持つ（[`Terminal::write_pending`] が真）。scrollback の消去（ED 3）と RIS で捨てる古い行の片付けと、
    /// OSC 5522 の書き込みの終わりの組み立て（溜めたデータを 1 つにまとめる・別名へ写す）も、同じように残りとして持つ。次の `write_budgeted`（空のバイト列でもよい）か `write` が、新しいバイトを読む前に
    /// 続きを書く。「返った数が `bytes.len()` で、`write_pending` が偽」が、渡した分の終わり。
    ///
    /// 呼ぶ側が答える要求のイベント（クリップボードの読み書き、通知の `p=?`・`p=alive`、ドロップのデータの頼み、
    /// ドラッグを始める求め、ファイル転送の命令、[`Terminal::register_osc`] で拾った OSC）が溜まったときは、`budget` が
    /// 残っていても、そのシーケンスまでで戻る。呼び出しのたびに [`Terminal::take_events`] で取り出して、その場で
    /// 答えれば（または [`Terminal::decline`] すれば）、答えは、続く入力への自動の返事より先に並ぶ。
    ///
    /// どう区切っても、結果は [`Terminal::write`] で 1 回で書いたときと同じ。
    pub fn write_budgeted(&mut self, bytes: &[u8], budget: u64) -> usize {
        self.run(bytes, Some(budget))
    }

    /// [`Terminal::write_budgeted`] が、シーケンスの途中で戻って、書きかけの字か送りかけの行を
    /// 残しているか（scrollback の片付けと、OSC 5522 の書き込みの組み立てと、分けて届いた画像のデータをまとめる処理の残りも含む）。書きかけは [`Terminal::reset`] で捨てる
    /// （組み立ての途中の書き込みは知らせず、画像は入らない）。[`Terminal::resize`] では残り、続きは
    /// 新しい大きさの画面に書く（送りかけの行は、新しい大きさの画面で IND を残りの回数する）。[`Terminal::serialize`] には入らない。
    pub fn write_pending(&self) -> bool {
        self.state.pending.is_some()
    }

    /// 書き込みの繰り返し。入力のバイトを数える所と、予算に届いたかを見る所は、ここだけ。
    /// `budget` が `None` なら、全部を処理し終えるまで戻らない。
    ///
    /// 1 歩は「持ち越し（[`pending::Pending`]）を 1 歩進める」か、持ち越しが無ければ「入力を 1 バイト
    /// 読む」。予算は 1 歩のあとに見るので、`budget` が 0 でも 1 歩は進む。`budget` があるときは、呼ぶ側が答える
    /// 要求をその 1 歩が出したかも見る（出したら、続きを読む前に答えられるように戻る）。
    fn run(&mut self, bytes: &[u8], budget: Option<u64>) -> usize {
        self.state.work.start();
        let mut read = 0;
        let mut events = self.state.outbox.events_after(0).len();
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
            let queued = self.state.outbox.events_after(events);
            if budget.is_some() && queued.iter().any(Event::awaits_answer) {
                break;
            }
            events += queued.len();
        }
        read
    }

    /// 入力を 1 バイト読む。仕事量に 1 を足し、返答の残り枠を 1 バイトぶん増やしてから、命令の読み取り（`Decoder`）に渡す。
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
        &self.state.terminal.screen
    }

    /// 見えている画面の、前に呼んでから変わった行（一番上が 0）。呼ぶと「変わった」の印を消す（スクロールバックの行の印も）。
    pub fn take_dirty_rows(&mut self) -> Vec<usize> {
        self.state.terminal.screen.take_dirty_rows()
    }

    /// カーソルが点滅するかの既定を決め、今のカーソルにも当てる。RIS・DECSTR と、既定の形を選ぶ DECSCUSR（`CSI 0 SP q`）は、
    /// この既定に戻す。決めなければ点滅しない。
    pub fn set_default_cursor_blinking(&mut self, blinking: bool) {
        self.input(Input::CursorBlinking(blinking));
    }

    /// 画面の状態を、新しい `Terminal`（同じ大きさ）に書けば同じ画面になるバイト列にして返す。
    ///
    /// `max_scrollback` は、主画面の scrollback を新しいほうから何行まで書くか。
    /// 何を書き何を書かないかは、書き出しのモジュール（`driver/serialize.rs`）の説明を見ること。
    /// 返すバイト列に問い合わせは入っていない。書いても `take_output` は空のまま。
    pub fn serialize(&self, max_scrollback: usize) -> Vec<u8> {
        self.serialize_with_image_base64_limit(max_scrollback, serialize::MAX_IMAGE_BASE64_LEN)
    }

    /// 完全に初期状態へ戻す（RIS と同じ）。溜まっているイベントと出力、登録した OSC の番号、
    /// テーマは残す。
    pub fn reset(&mut self) {
        self.input(Input::Reset);
    }

    /// OSC の番号 `ident` を呼ぶ側で拾う。その番号の OSC は、ターミナルは処理せず
    /// [`Event::Osc`] になる（0・1・2・4・10・11・12 を登録すると、内蔵の処理の代わりになる）。
    pub fn register_osc(&mut self, ident: u32) {
        self.input(Input::RegisterOsc(ident));
    }

    /// [`Terminal::register_osc`] の登録を外す。
    pub fn unregister_osc(&mut self, ident: u32) {
        self.input(Input::UnregisterOsc(ident));
    }

    /// 大きさを変える。
    pub fn resize(&mut self, rows: usize, cols: usize) {
        self.input(Input::Resize { rows, cols });
    }

    /// 溜まったイベントを古い順に取り出す。
    pub fn take_events(&mut self) -> Vec<Event> {
        self.state.outbox.take_events()
    }

    /// モードの状態。
    pub fn modes(&self) -> &Modes {
        &self.state.terminal.modes
    }

    /// いまの画面の kitty keyboard protocol のフラグ（`CSI ? u` で答える値）。
    pub fn keyboard_flags(&self) -> u32 {
        let terminal = &self.state.terminal;
        terminal
            .keyboard_flags
            .get(terminal.screen.is_alt_screen())
            .flags()
    }

    /// PTY へ送るバイト列を取り出す。問い合わせへの返事など、ターミナルが出したものが
    /// 出た順に入っている。
    ///
    /// ターミナルが自分で返す答え（問い合わせへの返事）の量は、入力の量で決まる。入力 1 バイトに
    /// つき 16 バイトまでで、使わなかった分は 64 KiB まで持ち越す。それを超える答えは、丸ごと
    /// 送らない。キー入力（[`Terminal::queue_output`]）・貼り付け（[`Terminal::paste`]）、マウスとフォーカスの報告、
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
        self.input(Input::Bytes(bytes));
    }

    /// ウィンドウがフォーカスを得た・失ったことを知らせる。フォーカスの報告（`CSI ? 1004 h`）が
    /// 有効なら、`CSI I`（得た）か `CSI O`（失った）を出口に入れる。
    pub fn set_focus(&mut self, focused: bool) {
        self.input(Input::Focus(focused));
    }
}

// ---- 色（[`crate::semantics::external::color`]）----

impl Terminal {
    /// いまの色（プログラムが OSC 4・10・11・12・21 で変えたものを含む）。描画はこれを使う。
    pub fn colors(&self) -> &Colors {
        self.state.terminal.colours.colors()
    }

    /// 前に呼んでから変わった色（256 色の表か、それ以外か）。呼ぶと両方の印を消す。
    /// プログラムが OSC 4・10・11・12・21 などで変えたとき、テーマを変えたとき（両方）、
    /// 積み重ねから戻したとき、RIS で戻したときに立つ。前と同じ値を書いただけなら立たない。
    pub fn take_color_changes(&mut self) -> ColorChanges {
        self.state.terminal.colours.take_changed()
    }

    /// 色の既定になるテーマ。
    pub fn theme(&self) -> &Theme {
        self.state.terminal.colours.theme()
    }

    /// 色の問い合わせに返すテーマを変える。
    pub fn set_theme(&mut self, theme: Theme) {
        self.input(Input::Theme(theme));
    }
}

// ---- プログラムの状態（[`crate::semantics::external::program_status`] の OSC 7501）----

impl Terminal {
    /// いま持っているプログラムの状態の記録（OSC 7501）。更新が古い順で、id は根の記録が空。
    /// `app` は、報告に無ければ親の記録から引き継いだもの。
    pub fn program_status(&self) -> Vec<(String, ProgramStatus)> {
        self.state.terminal.program_status.all()
    }

    /// 動いている・待っている状態の記録（working・blocked・idle）を消す。プロセスが終わったときに呼ぶ
    /// （シェルのプロンプトは OSC 133 の `A` で、ターミナルが自分で気づく）。
    pub fn program_status_drop_running(&mut self) {
        self.input(Input::ProgramExited);
    }

    /// キーを押したことを知らせる。終わった・失敗した状態の記録（done・error）を消す
    /// （窓がフォーカスを得たときは [`Terminal::set_focus`] が同じことをする）。
    pub fn program_status_key_pressed(&mut self) {
        self.input(Input::KeyPressed);
    }
}

// ---- キー・マウス・ホイール・貼り付け（[`crate::semantics::input::keyboard`]・[`crate::semantics::input::mouse`]・[`crate::semantics::input::paste`]） ----

impl Terminal {
    /// キー入力を、いまの DECCKM と、いまの画面（主画面・代替画面）の kitty のフラグに応じた形で `out` の後ろに書く。
    /// 出口には入れない。何も書かなければ `out` を変えず、[`KeyEncoding::None`] を返す。
    ///
    /// 送る前にバイト列を見て決めたい入力元（ブラウザーは、字を keydown と keypress のどちらで送るかを結果から
    /// 決める）が使う。送るときは [`Terminal::queue_output`] に渡す。そうでなければ [`Terminal::report_key`] を使う。
    pub fn encode_key(&self, out: &mut Vec<u8>, event: &KeyEvent<'_>) -> KeyEncoding {
        let t = &self.state.terminal;
        let modes = keyboard::key_modes(&t.modes, t.keyboard_flags.get(t.screen.is_alt_screen()));
        keyboard::encode(out, event, modes)
    }

    /// キー入力を報告する。[`Terminal::encode_key`] と同じ形で書いたバイト列を、[`Terminal::take_output`] の出口に
    /// 入れる。何も送らなければ [`KeyEncoding::None`]。
    ///
    /// IME で確定した文字列は、キー入力ではないので、ここに渡さず [`Terminal::queue_output`] で字のまま送る。
    pub fn report_key(&mut self, event: &KeyEvent<'_>) -> KeyEncoding {
        self.input(Input::Key(event)).key()
    }

    /// マウスの報告が有効か（`CSI ? 9 h`、`1000`、`1002`、`1003` のどれか）。
    pub fn mouse_reporting(&self) -> bool {
        self.state.terminal.modes.mouse_protocol != MouseProtocol::None
    }

    /// マウスのイベントを報告する。今のモードが報告しないイベント（と、書き方で表せない位置）は
    /// 何もせず `false`。報告するときは、バイト列を [`Terminal::take_output`] の出口に入れて `true`。
    /// 位置が前と同じ動きは、続けて報告しない（`false`）。
    pub fn report_mouse(&mut self, event: &MouseEvent) -> bool {
        self.input(Input::Mouse(event)).sent()
    }

    /// マウスが窓から出たことを報告する（kitty の拡張）。ピクセル単位の SGR（`CSI ? 1016 h`）で、
    /// すべての動きを報告する（`CSI ? 1003 h`）ときだけ、ボタン 3（押していない）の動きに 128 を足した
    /// 報告（`CSI < 163 ; 0 ; 0 M`）を出口に入れて `true`。位置は仕様で無視されるので 0 にする。
    pub fn report_mouse_leave(&mut self) -> bool {
        self.input(Input::MouseLeave).sent()
    }

    /// ホイールのボタン `button`（[`MouseButton::WheelUp`] など）の操作を、いまの端末がどう扱うか。何も送らない。
    /// `shift` は Shift を押しているか。
    ///
    /// ホストが行の数を数える前に、数えるかどうか（端数を持ち越すか）を決めるのに使う。
    pub fn wheel_action(&self, button: MouseButton, shift: bool) -> WheelAction {
        mouse::wheel_action(
            button,
            shift,
            self.mouse_reporting(),
            self.screen().is_alt_screen(),
        )
    }

    /// ホイールの操作を `count` 回分（行か列の数）送る。`event.button` はホイールのボタン、`event.action` は
    /// 見ない。扱い方は [`Terminal::wheel_action`] と同じで、送るものは [`Terminal::take_output`] の出口に入れる。
    ///
    /// - [`WheelAction::Report`]: `count` 回、[`Terminal::report_mouse`] と同じ報告を入れる。`count` が 0 でも
    ///   `Report` を返す。
    /// - [`WheelAction::CursorKeys`]: 上か下の矢印キーを `count` 個続けて入れる。`count` が 0 なら何もせず
    ///   [`WheelAction::None`] を返す（ホストに既定の動きを任せる）。
    /// - [`WheelAction::Scrollback`]・[`WheelAction::None`]: 何も送らず、そのまま返す。
    pub fn report_wheel(&mut self, event: &MouseEvent, count: usize) -> WheelAction {
        self.input(Input::Wheel { event, count }).wheel()
    }

    /// 貼り付ける。改行（LF と CR LF）は CR にそろえ、bracketed paste（`CSI ? 2004 h`）が有効なら
    /// `ESC [ 200 ~` と `ESC [ 201 ~` で囲む。囲むときは、中身にある囲みの印（7 ビットの `ESC [` と
    /// 8 ビットの U+009B で始まる形）を除く。バイト列は [`Terminal::take_output`] の出口に入れる。
    ///
    /// 出口に何か入れたら `true`。空の文字列を囲まずに貼り付けたときだけ `false`。
    /// キー入力などのバイト列には、この変換をしない（[`Terminal::queue_output`] を使う）。
    pub fn paste(&mut self, text: &str) -> bool {
        self.input(Input::Paste(text)).sent()
    }
}

// ---- クリップボードの頼みへの答え（[`crate::semantics::external::clipboard`]） ----

impl Terminal {
    /// クリップボードへの書き込み（[`Event::ClipboardWrite`]）に答える。成功なら `Ok(())`
    /// （`status=DONE`）、書き込みを許さない・できないときはそのエラー。OSC 52 の書き込み（`id` が
    /// `osc52:` で始まるもの）には返事が無いので、何も送らない。
    ///
    /// クリップボードの頼みへの答えは、どれも 1 つの頼みに 1 度だけ送る。リセット（RIS を含む）の前の頼みと、
    /// 答え終わった頼みには、何も送らない。答えは 64 個まで待ち、超えたら、書き込みは古いものの答えを送らず、
    /// 読み取りはイベントにせずに `EBUSY` を返す（OSC 52 の読み取りは、古いものの答えを送らない）。
    pub fn clipboard_write_reply(&mut self, id: &str, result: Result<(), ClipboardWriteError>) {
        self.input(Input::Clipboard(clipboard::Answer::Write { id, result }));
    }

    /// 種類の一覧の頼み（[`ClipboardReadRequest::Types`]）に答える。`mimes` が空なら、データの無い `OK` と `DONE` だけを返す。
    /// OSC 52 の読み取りには、中身の無い OSC 52 の返事（`OSC 52 ; Pc ;`）を送る。
    pub fn clipboard_read_reply_types(&mut self, id: &str, mimes: &[String]) {
        self.input(Input::Clipboard(clipboard::Answer::ReadTypes { id, mimes }));
    }

    /// データの頼み（[`ClipboardReadRequest::Mimes`]）に答える。`items` は、頼まれた種類のうち
    /// 渡せるもの。空なら、データの無い `OK` と `DONE` だけを返す。場所が無いときは `clipboard_read_reply_error` の `Enosys`。
    /// OSC 52 の読み取りには、`text/plain` の項目だけを OSC 52 の形（`OSC 52 ; Pc ; base64`）で送る。
    /// その項目が無ければ中身の無い返事。
    pub fn clipboard_read_reply_data(&mut self, id: &str, items: &[ClipboardItem]) {
        self.input(Input::Clipboard(clipboard::Answer::ReadData { id, items }));
    }

    /// 読み取りの頼み（[`Event::ClipboardRead`]）を断る・失敗を知らせる。許さないなら `Eperm`。
    /// OSC 52 の読み取りには、どのエラーでも中身の無い OSC 52 の返事（`OSC 52 ; Pc ;`）を送る。
    pub fn clipboard_read_reply_error(&mut self, id: &str, error: ClipboardReadError) {
        self.input(Input::Clipboard(clipboard::Answer::ReadError { id, error }));
    }
}

// ---- OS のドラッグとドロップの状況を渡す（[`crate::semantics::external::dnd`]） ----

impl Terminal {
    /// プログラムがドロップを受け付けると言っているか（`t=a` のあと、`t=A` の前）。
    /// 偽の間、`drop_*` は何もしない。
    pub fn drop_accepting(&self) -> bool {
        self.state.terminal.drag_and_drop.drops.accepting()
    }

    /// プログラムが受け付けると言った MIME の種類（`t=a` のペイロード。空でもよい）。
    pub fn drop_accepted_mimes(&self) -> &[String] {
        self.state.terminal.drag_and_drop.drops.mimes()
    }

    /// プログラムが `t=a:x=1` で渡した機械の ID。GUI は、自分の機械の ID と比べて、別の機械なら
    /// [`DropForm::Mime`] の `remote` を真にする（知らない版の ID は別の機械として扱う）。
    pub fn drop_machine_id(&self) -> Option<&str> {
        self.state.terminal.drag_and_drop.drops.machine_id()
    }

    /// ドラッグが窓の上を動いた。`mimes` はドラッグされているものの MIME の種類、`allowed` は
    /// 許す操作。MIME の一覧は、最初の移動と、変わったときと、プログラムが受け付け直した
    /// あとだけ PTY へ付ける。空白か制御文字を含む種類・
    /// 255 字を超える種類・256 個を超えた分は、プログラムに伝えない。受け付けていないとき・位置が負のときは
    /// 何もせず、偽を返す。
    pub fn drop_move(
        &mut self,
        location: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
    ) -> bool {
        self.input(Input::Dnd(dnd::Answer::DropMove {
            location,
            mimes,
            allowed,
        }))
        .sent()
    }

    /// ドラッグが窓から出た（`x`・`y` が -1 の `t=m`）。ドラッグの途中で持っていたデータは捨てる。
    /// 窓の上に無かったときは何もせず、偽を返す。
    pub fn drop_leave(&mut self) -> bool {
        self.input(Input::Dnd(dnd::Answer::DropLeave)).sent()
    }

    /// ドロップされた（`t=M`）。`mimes` は落とされたものの MIME の種類で、伝えない種類は [`Terminal::drop_move`] と
    /// 同じ。伝えるものが 1 つも無ければ何もせず、偽を返す。データの頼みの番号は、この `mimes` の中のものになる。
    /// `from_this_window` は、ドラッグがこの窓から始まったか（真なら、遠くの機械向けの
    /// ファイルの読み取りを `EPERM` で断る。仕様）。
    pub fn drop_drop(
        &mut self,
        location: DndLocation,
        mimes: &[String],
        allowed: DndOperations,
        from_this_window: bool,
    ) -> bool {
        self.input(Input::Dnd(dnd::Answer::DropDrop {
            location,
            mimes,
            allowed,
            from_this_window,
        }))
        .sent()
    }

    /// [`DndEvent::DropRequest`] に、データで答える。`request` は、受け取ったものをそのまま渡す。
    /// 終わったドロップの頼みと、答え終わった頼みには、何も送らない。データは全部を一度に渡す
    /// （4096 バイトのパケットに分けて、終わりの空のパケットまで出す）。ディレクトリの handle に使えない値
    /// （[`DropForm::is_reserved_handle`]）なら、`EIO` で答え、
    /// ドロップは [`Terminal::drop_error_reply`] と同じように終わる。
    pub fn drop_data_reply(&mut self, request: &DropRequest, form: DropForm, data: &[u8]) {
        self.input(Input::Dnd(dnd::Answer::DropData {
            request,
            form,
            data,
        }));
    }

    /// [`DndEvent::DropRequest`] に、エラーで答える（`t=R`）。`request` は、受け取ったものをそのまま渡す。
    /// `description` は省いてよい。ドロップはここで終わり（仕様）、[`DndEvent::DropFinished`]（取り消し）がイベントの列に入る。
    /// 答えを待っていたほかの頼みにも、もう答えられない。
    pub fn drop_error_reply(&mut self, request: &DropRequest, error: DndError, description: &str) {
        self.input(Input::Dnd(dnd::Answer::DropError {
            request,
            error,
            description,
        }));
    }

    /// プログラムがドラッグを始められると言っているか（`t=o:x=1` のあと、`t=o:x=2` の前）。
    pub fn drag_offers_enabled(&self) -> bool {
        self.state.terminal.drag_and_drop.drags.enabled()
    }

    /// プログラムが `t=o:x=1` で渡した機械の ID。
    pub fn drag_machine_id(&self) -> Option<&str> {
        self.state.terminal.drag_and_drop.drags.machine_id()
    }

    /// ドラッグの身振りを見つけた。プログラムへ `t=o`（位置つき）を送り、続く申し出を 1 回だけ
    /// 受ける。申し出ていないとき・ドラッグの途中のときは何もせず、偽を返す。
    pub fn drag_gesture(&mut self, location: DndLocation) -> bool {
        self.input(Input::Dnd(dnd::Answer::DragGesture(location)))
            .sent()
    }

    /// いまのドラッグの番号（[`DragOffer::drag`](dnd::DragOffer::drag)）。身振りのあとの申し出を受けてから、ドラッグが終わるまで。
    /// ほかのときは `None`。
    ///
    /// 答えと進み具合の知らせ（`drag_started` から `drag_entry_request` まで）は、どれも、どのドラッグのものかを
    /// `drag` に受け取る。[`DndEvent::DragStart`] で受け取った番号を渡すこと。いまのドラッグの番号でなければ、
    /// 何もせず、偽を返す（終わったドラッグへの遅れた知らせを、次のドラッグに当てないため）。
    pub fn current_drag(&self) -> Option<u32> {
        self.state.dnd.current_drag()
    }

    /// [`DndEvent::DragStart`] に答える: OS のドラッグが始まった（`t=E ; OK`）。
    pub fn drag_started(&mut self, drag: u32) -> bool {
        self.drag_report(drag, dnd::DragReport::Started)
    }

    /// [`DndEvent::DragStart`] に失敗で答える、またはドラッグを止める（`t=E`）。すでにユーザーが
    /// 取り消していたら `Eperm`、画像が大きすぎれば `Efbig`。ドラッグの状態は捨てる。
    pub fn drag_error(&mut self, drag: u32, error: DndError, description: &str) -> bool {
        self.drag_report(drag, dnd::DragReport::Error { error, description })
    }

    /// ドラッグが受け入れられた（`t=e:x=1`）。`index` は、相手が欲しがりそうな MIME の種類（0 始まり）。
    pub fn drag_accepted(&mut self, drag: u32, index: u32) -> bool {
        self.drag_report(drag, dnd::DragReport::Accepted(index))
    }

    /// 相手が行いそうな操作が変わった（`t=e:x=2`）。`None` は受け付けない。
    pub fn drag_action(&mut self, drag: u32, operation: Option<DndOperation>) -> bool {
        self.drag_report(drag, dnd::DragReport::Action(operation))
    }

    /// ドラッグが相手に落とされた（`t=e:x=3`）。このあと [`DndEvent::DragData`] の頼みが来る。
    pub fn drag_dropped(&mut self, drag: u32) -> bool {
        self.drag_report(drag, dnd::DragReport::Dropped)
    }

    /// ドラッグが終わった（`t=e:x=4`）。`canceled` が真ならユーザーが取り消した。
    /// ドラッグの状態は捨てる。
    pub fn drag_finished(&mut self, drag: u32, canceled: bool) -> bool {
        self.drag_report(drag, dnd::DragReport::Finished(canceled))
    }

    /// MIME の種類 `index`（0 始まり）のデータをプログラムに頼む（`t=e:x=5`）。答えは
    /// [`DndEvent::DragData`] か [`DndEvent::DragDataError`]。
    pub fn drag_data_request(&mut self, drag: u32, index: u32) -> bool {
        self.drag_report(drag, dnd::DragReport::DataRequest(index))
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目をプログラムに
    /// 頼む（`t=k`）。答えは [`DndEvent::DragEntry`]。
    pub fn drag_entry_request(&mut self, drag: u32, index: u32) -> bool {
        self.drag_report(drag, dnd::DragReport::EntryRequest(index))
    }

    fn drag_report(&mut self, drag: u32, report: dnd::DragReport<'_>) -> bool {
        self.input(Input::Dnd(dnd::Answer::Drag { drag, report }))
            .sent()
    }
}

// ---- ファイル転送の命令への答え（[`crate::semantics::external::file_transfer`]） ----

impl Terminal {
    /// ファイル転送のセッションの始まり（[`FileTransferEvent::Send`]・[`FileTransferEvent::Receive`]）を
    /// 許す（`status=OK`）。`file_id` が `Some` なら、そのファイル（ディレクトリ）の受け付け。
    /// `size` は書き終えたバイト数（`end_data` のあと）、`name` は受け取りの一覧の終わりに付ける
    /// ホームディレクトリ。`q` に従って、省くことがある。
    ///
    /// `file_transfer_*` のどれも、開いていないセッション（始まっていない・RIS か [`Terminal::reset`] の前の・
    /// 取り消しに答え終わった `id`）には何も送らない。`finish` のあとの答えは送る。`id` か `file_id`
    /// （一覧の項目では `request_id`）が空か、`[0-9A-Za-z_:./@-]` のほかの字を含むときも、何も送らない。
    pub fn file_transfer_ok(
        &mut self,
        id: &str,
        file_id: Option<&str>,
        size: Option<u64>,
        name: Option<&str>,
    ) {
        self.input(Input::FileTransfer(file_transfer::Reply::ok(
            id, file_id, size, name,
        )));
    }

    /// ファイルを受け付けた（`status=STARTED`）。`rsync` は、署名を送れる（`tt=rsync`）とき。
    pub fn file_transfer_started(&mut self, id: &str, file_id: &str, rsync: bool) {
        self.input(Input::FileTransfer(file_transfer::Reply::started(
            id, file_id, rsync,
        )));
    }

    /// データのパケットを書いた（`status=PROGRESS`）。`written` は、ここまでに書いたバイト数。
    pub fn file_transfer_progress(&mut self, id: &str, file_id: &str, written: u64) {
        self.input(Input::FileTransfer(file_transfer::Reply::progress(
            id, file_id, written,
        )));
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
        self.input(Input::FileTransfer(file_transfer::Reply::error(
            id, file_id, error, message,
        )));
    }

    /// セッションの始まりを断る（`status=EPERM:User refused the transfer`）。
    pub fn file_transfer_refuse(&mut self, id: &str) {
        self.input(Input::FileTransfer(file_transfer::Reply::refuse(id)));
    }

    /// 取り消し（[`FileTransferEvent::Cancel`]）に答える（`status=CANCELED`）。
    pub fn file_transfer_canceled(&mut self, id: &str) {
        self.input(Input::FileTransfer(file_transfer::Reply::canceled(id)));
    }

    /// 受け取りの一覧に項目を 1 つ足す（`ac=file`）。全部並べたら、`file_transfer_ok` に `name`
    /// （ホームディレクトリ）を付けて終える。
    pub fn file_transfer_listing(&mut self, id: &str, entry: &FileTransferListing) {
        self.input(Input::FileTransfer(file_transfer::Reply::Listing {
            id,
            entry,
        }));
    }

    /// 受け取るファイルのデータを送る（`ac=data`、4096 バイトごとのパケット）。`last` が真なら、
    /// 最後のパケットを `end_data` にする（`bytes` が空でも `end_data` を 1 つ送る）。圧縮と rsync の
    /// 差分は、呼ぶ側が作ったバイト列をそのまま渡す。
    pub fn file_transfer_data(&mut self, id: &str, file_id: &str, bytes: &[u8], last: bool) {
        self.input(Input::FileTransfer(file_transfer::Reply::Data {
            id,
            file_id,
            bytes,
            last,
        }));
    }
}

// ---- ホストが処理しない要求への既定の応答（`input.rs` の [`UnhandledReply`]） ----

impl Terminal {
    /// ホストが処理しないと決めたイベントに、既定の応答を返す（[`Event::unhandled_reply`]）。
    /// 答えを待たないイベントには何もしない。ホストが自分で答えたイベントには呼ばないこと
    /// （二重に答えるか、同じ `id` の別の頼みに答えることになる）。
    pub fn decline(&mut self, event: &Event) {
        self.input(Input::Decline(event));
    }

    /// 既定の応答を返す。PTY へ送るバイト列は [`Terminal::take_output`] で取り出す。
    pub fn send_unhandled_reply(&mut self, reply: &UnhandledReply) {
        self.input(Input::Unhandled(reply));
    }
}

// ---- ポインターの形と通知への答え（[`crate::semantics::external::window`]・[`crate::semantics::external::notification`]） ----

impl Terminal {
    /// OSC 22 で決まった、いまのポインターの形（CSS の `cursor` の値）。今の画面のもので、
    /// 決まっていなければ `None`（形は呼ぶ側の自由）。
    pub fn pointer_shape(&self) -> Option<&'static str> {
        let terminal = &self.state.terminal;
        terminal
            .pointer_shapes
            .get(terminal.screen.is_alt_screen())
            .current()
    }

    /// 通知（OSC 99）が押されたことを、アプリケーションへ返す。`button` はボタンの番号（1 始まり）。
    /// 通知の `a` に `report` があるときだけ送ること。`i=` の無い通知には `i=0` で返す（仕様）。
    pub fn notification_activated(&mut self, id: &str, button: Option<u32>) {
        self.input(Input::Notification(notification::Reply::Activated {
            id,
            button,
        }));
    }

    /// 通知が閉じられたことを、アプリケーションへ返す。通知の `c=1` のときだけ送ること。
    pub fn notification_closed(&mut self, id: &str) {
        self.input(Input::Notification(notification::Reply::Closed { id }));
    }

    /// `p=?` の問い合わせ（[`Event::NotificationQuery`]）に答える。
    pub fn notification_query_reply(&mut self, id: &str, support: &NotificationSupport) {
        self.input(Input::Notification(notification::Reply::Query {
            id,
            support,
        }));
    }

    /// `p=alive` の問い合わせ（[`Event::NotificationAlive`]）に答える。`ids` は生きている通知の `i=`。
    pub fn notification_alive_reply(&mut self, id: &str, ids: &[String]) {
        self.input(Input::Notification(notification::Reply::Alive { id, ids }));
    }
}

// ---- 画像（[`crate::semantics::display::graphics`]） ----

impl Terminal {
    /// 受け取った画像を ID で引く（kitty graphics の `i=`）。
    pub fn image(&self, id: u32) -> Option<&Image> {
        self.state.terminal.images.get(id)
    }

    /// 受け取った画像を番号で引く（`I=`）。同じ番号の画像が複数あるときは、いちばん新しいもの。
    pub fn image_by_number(&self, number: u32) -> Option<&Image> {
        self.state.terminal.images.get_by_number(number)
    }

    /// 持っている画像を古い順に。
    pub fn images(&self) -> impl Iterator<Item = &Image> {
        self.state.terminal.images.iter()
    }

    /// 持っている画像のバイト列の合計。
    pub fn image_bytes(&self) -> usize {
        self.state.terminal.images.bytes()
    }

    /// 画像 `id` のいまのコマの表示時間が過ぎたと知らせ、次のコマへ進める。進んだら `true`。
    /// 止まっているとき、画像が無いとき、最後のコマで次を待つときは `false`。
    /// 時計は持たないので、いつ呼ぶかは呼ぶ側が決める（表示時間は [`crate::semantics::display::graphics::Animation::gaps`]）。
    pub fn animation_step(&mut self, id: u32) -> bool {
        self.input(Input::AnimationStep(id)).stepped()
    }

    /// 画像の合計の大きさの上限（バイト）。既定は [`crate::semantics::display::graphics::DEFAULT_QUOTA`]。
    pub fn image_quota(&self) -> usize {
        self.state.terminal.images.quota()
    }

    /// 画像の合計の大きさの上限を変える。超えている分は、古い画像から捨てる。
    pub fn set_image_quota(&mut self, bytes: usize) {
        self.input(Input::ImageQuota(bytes));
    }

    /// 画面に置いてある画像の配置を、上の行から順に。今の画面（主画面か代替画面）のもので、
    /// スクロールバックの中のものも含む。
    pub fn placements(&self) -> Vec<PlacedImage> {
        let terminal = &self.state.terminal;
        graphics::placements(&terminal.images, &terminal.screen)
    }

    /// [`Terminal::placements`] のうち、`offset` 行（0 なら一番下。スクロールバックの行数まで）
    /// さかのぼった表示の範囲にかかるもの。描くたびに呼ぶときは、こちらを使う（スクロールバックの全部の行を
    /// 読まない）。行の数え方は同じ（見えている画面の一番上が 0 で、スクロールバックの中は負）。
    pub fn visible_placements(&self, offset: usize) -> Vec<PlacedImage> {
        let terminal = &self.state.terminal;
        graphics::visible_placements(&terminal.images, &terminal.screen, offset)
    }

    /// セルの大きさ（画素。幅, 高さ）。
    pub fn cell_size(&self) -> (u32, u32) {
        self.state.terminal.images.cell_size()
    }

    /// セルの大きさを教える。`c`・`r` が無い画像の配置の大きさを決めるのに使う。0 は無視する。
    /// 既定は [`crate::semantics::display::graphics::DEFAULT_CELL_SIZE`]。
    pub fn set_cell_size(&mut self, width: u32, height: u32) {
        self.input(Input::CellSize { width, height });
    }
}
