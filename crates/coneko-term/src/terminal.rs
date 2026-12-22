//! ターミナル本体。バイト列を受け取り、命令の読み取り（`decode.rs` の `Decoder`）が分けた命令で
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
//! APC で送られた画像は [`crate::protocols::graphics`] が受け取って持つ。返事は同じ出口に入る。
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
//! 端末は、`src/` の直下に兄弟で並ぶ機能（[`crate::screen`]・[`crate::protocols::keyboard`]・[`crate::protocols::mouse`]・
//! [`crate::protocols::clipboard`]・[`crate::protocols::dnd`]・[`crate::protocols::file_transfer`]・[`crate::protocols::notification`]・[`crate::protocols::color`]・
//! [`crate::protocols::shell`]・[`crate::protocols::graphics`]）を組み合わせ、副作用を受け持つ。機能は命令の型と読み書き、自分の状態と
//! 実行を持ち、実行の結果（PTY へ返すバイト列、ホストへ知らせるもの）を返す。それを出口に入れ、[`Event`] に
//! するのは端末がする。依存の向きは `support` ← 機能 ← 端末で、機能は端末を使わない。このモジュールは公開しない
//! （公開するのは [`Terminal`]・[`Event`]・[`Modes`]・[`UnhandledReply`] で、crate の根が再公開する）。
//!
//! - このファイル: [`Terminal`] と [`Event`] の定義、初期化、書き込みの繰り返し（入力処理）、リセット、画面・モード・
//!   イベントの基本の読み書き、PTY への出力の取り出し、フォーカスの報告、色とプログラムの状態の公開 API。
//! - 命令の流れ:
//!   - `decode.rs`: バイト列を各機能の命令の型に分ける（`Command`・`Decoder`）。パーサーは `support::vt::parser`、
//!     命令の型と読み取り（`from_*`）は各機能が持ち、ここはそれを呼んで 1 つの `Command` にまとめる。
//!   - `dispatch.rs`: 分けた命令を 1 つずつ受け取り、仕事量を足し、OSC なら呼ぶ側への転送を確かめ、読み書きする
//!     状態の項目だけを借りて機能の実行を呼び、返った出力を出口に入れ、[`Event`] にする。
//!   - `state.rs`: 端末の状態（`State`）の定義・初期化・リセット（RIS）。どの機能の状態も `State` の項目として持つ。
//!   - `outbox.rs`: PTY への返事とイベントの出口、返事の予算。`pending.rs`: 書きかけ（REP・OSC 66 の字、
//!     行送り）の持ち越し。
//! - ホストとのやりとりの種類ごとの公開 API（`impl Terminal`。機能の関数を呼び、返った出力を出口に入れる）:
//!   - `input.rs`: キー・マウス・ホイールの報告と貼り付け（機能は [`crate::protocols::keyboard`]・[`crate::protocols::mouse`]）。
//!   - `transfer.rs`: クリップボード・drag and drop・ファイル転送の答え（機能は [`crate::protocols::clipboard`]・[`crate::protocols::dnd`]・
//!     [`crate::protocols::file_transfer`]）と、ホストが処理しない要求への既定の応答（[`UnhandledReply`]）。
//!   - `window.rs`（子は `title`・`pointer_shape`）: 題名（OSC 0・1・2）・ポインターの形（OSC 22）・通知の
//!     イベントと答え（通知そのものは [`crate::protocols::notification`]）。
//!   - `images.rs`: 画像（[`crate::protocols::graphics`]）の実行の出力（返事・残った行送り）を出口と持ち越しに書くことと、
//!     画像の公開 API。
//! - 端末の中だけの機能:
//!   - `screen_ops/`: 画面操作（カーソル・消去・行の操作・タブ・追加のカーソル・矩形の領域への属性）。画面の状態
//!     そのものを持つ [`crate::screen`] に、命令を当てる側。
//!   - `text/`: 文字（字の書き込みと REP・文字集合・SGR・OSC 66）。
//!   - `modes.rs`: モード（DECSET・DECRST・SM・RM・XTSAVE・XTRESTORE と [`Modes`]）。
//!   - `report.rs`: 問い合わせ（DA・DSR・DECRQM）の読み取りと返事。
//!   - `serialize.rs`（子は `attrs`・`lines`・`buffer`・`images`）: 画面の書き出し（[`Terminal::serialize`]）。

// 機能のテスト（`crate::protocols::clipboard`・`crate::protocols::graphics` など）が命令の型とテスト用の記録役（`decode::testing`）を使う
pub(crate) mod decode;
mod dispatch;
mod images;
mod input;
mod modes;
mod outbox;
mod pending;
mod report;
mod screen_ops;
mod serialize;
mod state;
mod text;
mod transfer;
mod window;

pub use modes::Modes;
pub use transfer::UnhandledReply;

// 使う側に見せるプロトコルのモジュール。`Terminal` の引数・戻り値と `Event` に出る型を持つ（crate の根が公開する）。
pub use crate::protocols::{
    clipboard, color, dnd, file_transfer, graphics, keyboard, mouse, notification, shell,
};

use crate::protocols::clipboard::{ClipboardLocation, ClipboardReadRequest, ClipboardWrite};
use crate::protocols::color::{ColorChanges, Colors, Theme};
use crate::protocols::dnd::DndEvent;
use crate::protocols::file_transfer::FileTransferEvent;
use crate::protocols::notification::Notification;
use crate::protocols::shell::{ProgramStatus, ProgramStatusChange};
use crate::screen::Screen;
use decode::Decoder;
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
    mouse_reporter: crate::protocols::mouse::Reporter,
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
        self.mouse_reporter = Default::default();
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
        self.state.outbox.send(bytes);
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

// ---- 色（[`crate::protocols::color`]）----

impl Terminal {
    /// いまの色（プログラムが OSC 4・10・11・12・21 で変えたものを含む）。描画はこれを使う。
    pub fn colors(&self) -> &Colors {
        self.state.colours.colors()
    }

    /// 前に呼んでから変わった色（256 色の表か、それ以外か）。呼ぶと両方の印を消す。
    /// プログラムが OSC 4・10・11・12・21 などで変えたとき、テーマを変えたとき（両方）、
    /// 積み重ねから戻したとき、RIS で戻したときに立つ。前と同じ値を書いただけなら立たない。
    pub fn take_color_changes(&mut self) -> ColorChanges {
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
}

// ---- プログラムの状態（[`crate::protocols::shell`] の OSC 7501）----

impl Terminal {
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
}
