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
mod before_after;
#[cfg(test)]
mod budget_bench;
#[cfg(test)]
mod budget_inputs;
#[cfg(test)]
mod budget_tests;
mod clipboard;
mod color_control;
#[cfg(test)]
mod color_control_tests;
mod dnd;
#[cfg(test)]
mod dnd_tests;
mod file_transfer;
#[cfg(test)]
mod image_feed_tests;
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
mod serialize;
#[cfg(test)]
mod serialize_tests;
mod sgr;
#[cfg(test)]
mod tests;
mod text_sizing;
#[cfg(test)]
mod text_sizing_tests;
mod theme;
#[cfg(test)]
mod unscroll_tests;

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

use crate::graphics::{DeleteSpec, DeleteTarget, Effect, Graphics, Image, PlacedImage, Placement};
use crate::mouse::{self, MouseAction, MouseButton, MouseEvent};
use crate::parser::Params;
use crate::screen::{CursorShape, Feed, Screen, SizedBlock};
use crate::work;
use coneko_term_codec::charset::{self, Charset94, GraphicSet};
use coneko_term_codec::command::{Command, Decoder, Handler, Raw};
use coneko_term_codec::cursor;
use std::collections::VecDeque;
use unicode_width::UnicodeWidthChar;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Charset {
    Ascii,
    Uk,
    DecSpecial,
}

/// 枠 G0〜G3 の、`charsets` の添字。
fn graphic_set_index(set: GraphicSet) -> usize {
    match set {
        GraphicSet::G0 => 0,
        GraphicSet::G1 => 1,
        GraphicSet::G2 => 2,
        GraphicSet::G3 => 3,
    }
}

impl Charset {
    /// 指定の文字集合。定義に無いもの・まだ扱わないもの（`None` など）は ASCII として扱う。
    fn from_designated(charset: Option<Charset94>) -> Charset {
        match charset {
            Some(Charset94::DecSpecialGraphics) => Charset::DecSpecial,
            Some(Charset94::Uk) => Charset::Uk,
            _ => Charset::Ascii,
        }
    }

    fn map(self, c: char) -> char {
        match self {
            Charset::Ascii => c,
            Charset::Uk => {
                if c == '#' {
                    '£'
                } else {
                    c
                }
            }
            Charset::DecSpecial => match c {
                '_' => ' ',
                '`' => '◆',
                'a' => '▒',
                'b' => '␉',
                'c' => '␌',
                'd' => '␍',
                'e' => '␊',
                'f' => '°',
                'g' => '±',
                'h' => '␤',
                'i' => '␋',
                'j' => '┘',
                'k' => '┐',
                'l' => '┌',
                'm' => '└',
                'n' => '┼',
                'o' => '⎺',
                'p' => '⎻',
                'q' => '─',
                'r' => '⎼',
                's' => '⎽',
                't' => '├',
                'u' => '┤',
                'v' => '┴',
                'w' => '┬',
                'x' => '│',
                'y' => '≤',
                'z' => '≥',
                '{' => 'π',
                '|' => '≠',
                '}' => '£',
                '~' => '·',
                _ => c,
            },
        }
    }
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
    events: Vec<Event>,
    /// G0〜G3。
    charsets: [Charset; 4],
    /// GL に呼び出している G0〜G3 の番号。
    gl: usize,
    saved_charsets: Option<([Charset; 4], usize)>,
    last_char: Option<char>,
    /// シェルが入力を受けている間（OSC 133 の `A` から `C` または `D` まで）。この間に書いた行に印をつける。
    shell_input: bool,
    /// シェルが OSC 133 の `C` を一度でも出したか。出していないシェル（`A` だけ、`A` と `D` だけ）では、入力の行と出力の行を
    /// 区別できないので、プロンプトの始まりの印をつけない（幅が変わっても、今まで通り組み直す）。
    shell_marks_output: bool,
    /// DECSACE。真なら矩形の領域（`CSI 2 * x`）、偽なら行の流れに沿った範囲（既定）。
    rect_extent: bool,
    modes: Modes,
    /// kitty keyboard protocol のフラグの積み重ね。主画面（0）と代替画面（1）で別々。
    keyboard_flags: [KeyboardFlagStack; 2],
    theme: Theme,
    /// いまの色（OSC 4・10・11・12・21 で変わる。既定は `theme`）。
    colors: Colors,
    /// 色の積み重ね（XTPUSHCOLORS・OSC 30001）。
    color_stack: color_control::ColorStack,
    /// 色が変わって、呼ぶ側がまだ見ていない。
    colors_changed: bool,
    /// PTY へ送るバイト列。
    output: Vec<u8>,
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
    /// ターミナルが自分で返す答え（問い合わせへの返事）に、いま使ってよいバイト数。入力 1 バイトで
    /// [`REPLY_BUDGET_PER_BYTE`] 増え、[`MAX_REPLY_BUDGET`] で止まる。初めは満杯。RIS と
    /// [`Terminal::reset`] では変えない。
    reply_budget: usize,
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
                events: Vec::new(),
                charsets: [Charset::Ascii; 4],
                gl: 0,
                saved_charsets: None,
                last_char: None,
                shell_input: false,
                shell_marks_output: false,
                rect_extent: false,
                modes: Modes::default(),
                keyboard_flags: Default::default(),
                theme: Theme::default(),
                colors: Colors::from_theme(&Theme::default()),
                color_stack: Default::default(),
                colors_changed: false,
                output: Vec::new(),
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
                reply_budget: MAX_REPLY_BUDGET,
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
                self.state.earn_reply_budget(1);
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
        self.state.reply_budget
    }

    /// 返事の予算を 0 にする。
    #[cfg(test)]
    pub(crate) fn exhaust_reply_budget(&mut self) {
        self.state.reply_budget = 0;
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
        std::mem::take(&mut self.state.events)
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
        std::mem::take(&mut self.state.output)
    }

    /// PTY へ送るバイト列を出口に入れる。キーボードやマウスのバイト列は、これで返事と
    /// 同じ出口から出す。
    pub fn queue_output(&mut self, bytes: &[u8]) {
        self.state.output.extend_from_slice(bytes);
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
        let ok = self.state.dnd.drop_move(location, mimes, allowed);
        self.state.flush_dnd();
        ok
    }

    /// ドラッグが窓から出た（`x`・`y` が -1 の `t=m`）。ドラッグの途中で持っていたデータは捨てる。
    /// 窓の上に無かったときは何もせず、偽を返す。
    pub fn drop_leave(&mut self) -> bool {
        let ok = self.state.dnd.drop_leave();
        self.state.flush_dnd();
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
        let ok = self
            .state
            .dnd
            .drop_drop(location, mimes, allowed, from_this_window);
        self.state.flush_dnd();
        ok
    }

    /// [`DndEvent::DropRequest`] に、データで答える。データは全部を一度に渡す
    /// （4096 バイトのパケットに分けて、終わりの空のパケットまで出す）。
    pub fn drop_data_reply(&mut self, request: &DropRequest, form: DropForm, data: &[u8]) {
        self.state.dnd.drop_data_reply(request, form, data);
        self.state.flush_dnd();
    }

    /// [`DndEvent::DropRequest`] に、エラーで答える（`t=R`）。`description` は省いてよい。
    pub fn drop_error_reply(&mut self, request: &DropRequest, error: DndError, description: &str) {
        self.state.dnd.drop_error_reply(request, error, description);
        self.state.flush_dnd();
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
        let ok = self.state.dnd.drag_gesture(location);
        self.state.flush_dnd();
        ok
    }

    /// [`DndEvent::DragStart`] に答える: OS のドラッグが始まった（`t=E ; OK`）。
    pub fn drag_started(&mut self) -> bool {
        let ok = self.state.dnd.drag_started();
        self.state.flush_dnd();
        ok
    }

    /// [`DndEvent::DragStart`] に失敗で答える、またはドラッグを止める（`t=E`）。すでにユーザーが
    /// 取り消していたら `Eperm`、画像が大きすぎれば `Efbig`。ドラッグの状態は捨てる。
    pub fn drag_error(&mut self, error: DndError, description: &str) -> bool {
        let ok = self.state.dnd.drag_error(error, description);
        self.state.flush_dnd();
        ok
    }

    /// ドラッグが受け入れられた（`t=e:x=1`）。`index` は、相手が欲しがりそうな MIME の種類（0 始まり）。
    pub fn drag_accepted(&mut self, index: u32) -> bool {
        let ok = self.state.dnd.drag_accepted(index);
        self.state.flush_dnd();
        ok
    }

    /// 相手が行いそうな操作が変わった（`t=e:x=2`）。`None` は受け付けない。
    pub fn drag_action(&mut self, operation: Option<DndOperation>) -> bool {
        let ok = self.state.dnd.drag_action(operation);
        self.state.flush_dnd();
        ok
    }

    /// ドラッグが相手に落とされた（`t=e:x=3`）。このあと [`DndEvent::DragData`] の頼みが来る。
    pub fn drag_dropped(&mut self) -> bool {
        let ok = self.state.dnd.drag_dropped();
        self.state.flush_dnd();
        ok
    }

    /// ドラッグが終わった（`t=e:x=4`）。`canceled` が真ならユーザーが取り消した。
    /// ドラッグの状態は捨てる。
    pub fn drag_finished(&mut self, canceled: bool) -> bool {
        let ok = self.state.dnd.drag_finished(canceled);
        self.state.flush_dnd();
        ok
    }

    /// MIME の種類 `index`（0 始まり）のデータをプログラムに頼む（`t=e:x=5`）。答えは
    /// [`DndEvent::DragData`] か [`DndEvent::DragDataError`]。
    pub fn drag_data_request(&mut self, index: u32) -> bool {
        let ok = self.state.dnd.drag_data_request(index);
        self.state.flush_dnd();
        ok
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目をプログラムに
    /// 頼む（`t=k`）。答えは [`DndEvent::DragEntry`]。
    pub fn drag_entry_request(&mut self, index: u32) -> bool {
        let ok = self.state.dnd.drag_entry_request(index);
        self.state.flush_dnd();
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
        self.file_transfer_status(file_transfer::Status {
            id,
            file_id,
            text: "OK",
            error: None,
            size,
            rsync: false,
            name,
        });
    }

    /// ファイルを受け付けた（`status=STARTED`）。`rsync` は、署名を送れる（`tt=rsync`）とき。
    pub fn file_transfer_started(&mut self, id: &str, file_id: &str, rsync: bool) {
        self.file_transfer_status(file_transfer::Status {
            id,
            file_id: Some(file_id),
            text: "STARTED",
            error: None,
            size: None,
            rsync,
            name: None,
        });
    }

    /// データのパケットを書いた（`status=PROGRESS`）。`written` は、ここまでに書いたバイト数。
    pub fn file_transfer_progress(&mut self, id: &str, file_id: &str, written: u64) {
        self.file_transfer_status(file_transfer::Status {
            id,
            file_id: Some(file_id),
            text: "PROGRESS",
            error: None,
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
        self.file_transfer_status(file_transfer::Status {
            id,
            file_id,
            text: "",
            error: Some((error, message)),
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
        self.file_transfer_status(file_transfer::Status {
            id,
            file_id: None,
            text: "CANCELED",
            error: None,
            size: None,
            rsync: false,
            name: None,
        });
    }

    /// 受け取りの一覧に項目を 1 つ足す（`ac=file`）。全部並べたら、`file_transfer_ok` に `name`
    /// （ホームディレクトリ）を付けて終える。
    pub fn file_transfer_listing(&mut self, id: &str, entry: &FileTransferListing) {
        self.queue_output(&file_transfer::listing(id, entry));
    }

    /// 受け取るファイルのデータを送る（`ac=data`、4096 バイトごとのパケット）。`last` が真なら、
    /// 最後のパケットを `end_data` にする（`bytes` が空でも `end_data` を 1 つ送る）。圧縮と rsync の
    /// 差分は、呼ぶ側が作ったバイト列をそのまま渡す。
    pub fn file_transfer_data(&mut self, id: &str, file_id: &str, bytes: &[u8], last: bool) {
        self.queue_output(&file_transfer::data(id, file_id, bytes, last));
    }

    fn file_transfer_status(&mut self, reply: file_transfer::Status) {
        let out = self.state.file_transfer.status(&reply);
        self.queue_output(&out);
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
        self.state.output.extend_from_slice(&bytes);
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
        self.queue_output(b"\x1b[<163;0;0M");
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
        &self.state.colors
    }

    /// 前に呼んでから色が変わったか。呼ぶと印を消す。
    pub fn take_colors_changed(&mut self) -> bool {
        std::mem::take(&mut self.state.colors_changed)
    }

    /// 色の既定になるテーマ。
    pub fn theme(&self) -> &Theme {
        &self.state.theme
    }

    /// 色の問い合わせに返すテーマを変える。
    pub fn set_theme(&mut self, theme: Theme) {
        self.state.colors = Colors::from_theme(&theme);
        self.state.theme = theme;
        self.state.colors_changed = true;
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

/// 入力 1 バイトで増える、返事の予算（[`State::reply_bytes`]）のバイト数。
const REPLY_BUDGET_PER_BYTE: usize = 16;

/// 返事の予算の上限（使わなかった分を持ち越せる量）。初めの予算もこの値。
const MAX_REPLY_BUDGET: usize = 64 * 1024;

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
                self.screen.print(ch);
                if left > 1 {
                    self.pending = Some(Pending::Repeat { ch, left: left - 1 });
                }
            }
            Some(Pending::Plain { text, at }) => {
                let Some(c) = text[at..].chars().next() else {
                    return;
                };
                self.put(c);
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
                    self.last_char = None;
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

    /// 入力 `n` バイトぶん、返事の予算を増やす。[`MAX_REPLY_BUDGET`] で止まる。
    fn earn_reply_budget(&mut self, n: usize) {
        self.reply_budget = self
            .reply_budget
            .saturating_add(n.saturating_mul(REPLY_BUDGET_PER_BYTE))
            .min(MAX_REPLY_BUDGET);
    }

    /// 返事を出口に入れる（[`State::reply_bytes`]）。
    fn reply(&mut self, s: &str) {
        self.reply_bytes(s.as_bytes());
    }

    /// 入力への返事を出口に入れる。ターミナルが自分で返す答えは、すべてここを通す。返事の予算に
    /// 足りなければ、その返事は捨てる（途中で切ると壊れたシーケンスになるので、丸ごと捨てる）。
    /// 呼ぶ側が起こした出力（キー・マウス・フォーカス・アプリケーションが答えるデータ）は、ここを
    /// 通さず出口へそのまま入れる。
    fn reply_bytes(&mut self, bytes: &[u8]) {
        // 捨てる返事も、組み立ての手間はかかっているので、先に仕事量へ足す
        self.charge(bytes.len());
        if bytes.len() > self.reply_budget {
            return;
        }
        self.reply_budget -= bytes.len();
        self.output.extend_from_slice(bytes);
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

    fn put(&mut self, c: char) {
        self.screen.print(c);
        if self.shell_input {
            self.screen.mark_input();
        }
        self.last_char = Some(c);
    }

    fn erase_in_display(&mut self, mode: u32) {
        let c = self.screen.cursor();
        let (rows, cols) = (self.screen.rows(), self.screen.cols());
        match mode {
            0 => {
                self.screen.erase_cells(c.y, c.x, cols);
                for y in c.y + 1..rows {
                    self.screen.erase_cells(y, 0, cols);
                }
            }
            1 => {
                for y in 0..c.y {
                    self.screen.erase_cells(y, 0, cols);
                }
                self.screen.erase_cells(c.y, 0, c.x + 1);
            }
            2 | 22 => {
                if mode == 22 {
                    // kitty: 先に画面の内容（字と画像）をスクロールバックへ移す
                    self.screen.move_to_scrollback();
                }
                self.screen.clear_visible_placements();
                self.clear_extra_cursors();
                for y in 0..rows {
                    self.screen.erase_cells(y, 0, cols);
                }
            }
            3 => {
                self.clear_extra_cursors();
                self.screen.clear_scrollback();
            }
            _ => {}
        }
    }

    fn erase_in_line(&mut self, mode: u32) {
        let c = self.screen.cursor();
        let cols = self.screen.cols();
        match mode {
            0 => self.screen.erase_cells(c.y, c.x, cols),
            1 => self.screen.erase_cells(c.y, 0, c.x + 1),
            2 => self.screen.erase_cells(c.y, 0, cols),
            _ => {}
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
        self.saved_charsets = Some((self.charsets, self.gl));
    }

    fn restore_cursor(&mut self) {
        self.screen.restore_cursor();
        let (charsets, gl) = self.saved_charsets.unwrap_or(([Charset::Ascii; 4], 0));
        self.charsets = charsets;
        self.gl = gl;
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

    /// OSC 133 を見て、シェルが入力を受けている間かどうかを覚える。呼ぶ側が 133 を拾う（`register_osc`）
    /// ときも、ここは見る。`A`・`B` で始まり、`C`・`D` で終わる。
    fn track_shell_input(&mut self, data: &[u8]) {
        if let Some(rest) = data.strip_prefix(b"133;") {
            match rest.first() {
                Some(b'A') => {
                    self.shell_input = true;
                    if self.shell_marks_output {
                        self.screen.mark_prompt_start();
                    }
                }
                Some(b'B') => self.shell_input = true,
                Some(b'C') => {
                    self.shell_input = false;
                    self.shell_marks_output = true;
                }
                Some(b'D') => self.shell_input = false,
                _ => {}
            }
        }
    }

    fn full_reset(&mut self) {
        self.pending = None;
        self.screen.reset();
        self.charsets = [Charset::Ascii; 4];
        self.gl = 0;
        self.saved_charsets = None;
        self.shell_input = false;
        self.shell_marks_output = false;
        self.last_char = None;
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
        self.color_stack.clear();
        self.set_colors(Colors::from_theme(&self.theme));
        // 作り直した OSC 72 の状態は、出口へ出すものを持たない（イベントだけ）
        self.flush_dnd();
    }

    /// OSC 72 の状態が溜めたイベントと出力を、出口へ移す。呼ぶ側が起こした分（公開のメソッド）に
    /// 使う。出力は、返事の予算を通さずにそのまま入れる。
    fn flush_dnd(&mut self) {
        let out = self.take_dnd();
        self.output.extend_from_slice(&out);
    }

    /// OSC 72 の入力を処理したあとに、溜めたイベントと返事を出口へ移す。返事は返事の予算を通す。
    /// 1 回の入力で出た返事（パケットの並び）は、まとめて 1 つの返事として扱う。
    fn flush_dnd_reply(&mut self) {
        let out = self.take_dnd();
        if !out.is_empty() {
            self.reply_bytes(&out);
        }
    }

    /// OSC 72 の状態が溜めたイベントをイベントの列へ移し、出力を取り出す。
    fn take_dnd(&mut self) -> Vec<u8> {
        for ev in self.dnd.take_events() {
            self.events.push(Event::Dnd(Box::new(ev)));
        }
        self.dnd.take_out()
    }

    fn push_program_status(&mut self, changes: Vec<ProgramStatusChange>) {
        for c in changes {
            self.events.push(Event::ProgramStatus(Box::new(c)));
        }
    }

    /// OSC 7501。`body` は `7501;` のあと、`total` は OSC の本体の長さ。
    fn program_status_osc(&mut self, body: &[u8], total: usize, bell: bool) {
        use program_status::Report;
        let changes = match program_status::parse(body, total) {
            Some(Report::Query) => {
                let st = if bell { "\x07" } else { "\x1b\\" };
                self.reply(&format!("\x1b]{}{st}", program_status::QUERY_REPLY));
                return;
            }
            Some(Report::Set { id, status }) => self.program_status.set(id, status),
            Some(Report::Clear { id }) => self.program_status.clear(id.as_deref()),
            None => return,
        };
        self.push_program_status(changes);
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

    /// 主画面と代替画面を切り替える。カーソルの位置は引き継ぐ（xterm.js と同じ）。
    fn switch_screen(&mut self, alt: bool) {
        if self.screen.is_alt_screen() == alt {
            return;
        }
        let c = self.screen.cursor();
        if alt {
            self.screen.enter_alt_screen();
        } else {
            self.screen.leave_alt_screen();
        }
        self.screen.set_cursor(c.x, c.y);
    }

    /// SM・RM（`private` が偽）と DECSET・DECRST（真）。
    fn set_mode(&mut self, private: bool, mode: u32, on: bool) {
        if !private {
            match mode {
                4 => self.screen.insert_mode = on,
                20 => self.modes.linefeed_newline = on,
                _ => {}
            }
            return;
        }
        match mode {
            1 => self.modes.application_cursor_keys = on,
            6 => {
                self.modes.origin = on;
                self.home_cursor();
            }
            7 => self.screen.wraparound = on,
            9 => self.set_mouse_protocol(MouseProtocol::X10, on),
            12 => self.screen.cursor_blinking = on,
            25 => self.screen.cursor_visible = on,
            45 => self.modes.reverse_wraparound = on,
            47 | 1047 => self.switch_screen(on),
            1048 => {
                if on {
                    self.save_cursor();
                } else {
                    self.restore_cursor();
                }
            }
            1049 => {
                if on {
                    if !self.screen.is_alt_screen() {
                        self.save_cursor();
                    }
                    self.switch_screen(true);
                } else if self.screen.is_alt_screen() {
                    self.switch_screen(false);
                    self.restore_cursor();
                }
            }
            66 => self.modes.application_keypad = on,
            1000 => self.set_mouse_protocol(MouseProtocol::Vt200, on),
            1002 => self.set_mouse_protocol(MouseProtocol::Drag, on),
            1003 => self.set_mouse_protocol(MouseProtocol::Any, on),
            1004 => self.modes.send_focus = on,
            1005 => self.set_mouse_encoding(MouseEncoding::Utf8, on),
            1006 => self.set_mouse_encoding(MouseEncoding::Sgr, on),
            1015 => self.set_mouse_encoding(MouseEncoding::Urxvt, on),
            1016 => self.set_mouse_encoding(MouseEncoding::SgrPixels, on),
            2004 => self.modes.bracketed_paste = on,
            2026 => self.modes.synchronized_output = on,
            5522 => self.modes.clipboard_paste_events = on,
            _ => {}
        }
    }

    fn set_mouse_protocol(&mut self, p: MouseProtocol, on: bool) {
        self.modes.mouse_protocol = if on { p } else { MouseProtocol::None };
    }

    fn set_mouse_encoding(&mut self, e: MouseEncoding, on: bool) {
        self.modes.mouse_encoding = if on { e } else { MouseEncoding::Default };
    }

    /// 副作用の無いモード（`CSI ? s` に番号が無いときの対象）。DECOM（6）はカーソルを動かし、
    /// 47・1047・1048・1049 は画面とカーソルを動かすので入れない。
    const SIDE_EFFECT_FREE_MODES: [u32; 18] = [
        1, 7, 9, 12, 25, 45, 66, 1000, 1002, 1003, 1004, 1005, 1006, 1015, 1016, 2004, 2026, 5522,
    ];

    /// XTSAVE（`CSI ? Pm s`）。番号を並べたら、そのモードを保存する。kitty の拡張で、番号が無いときは
    /// 副作用の無いモードをすべて保存する。保存は 1 つのモードに 1 つで、保存し直すと置き換わる。
    /// 画面を切り替えるモード（47・1047・1048・1049）と、知らないモードは無視する。
    fn save_modes(&mut self, params: &Params) {
        let list: Vec<u32> = if params.is_empty() {
            Self::SIDE_EFFECT_FREE_MODES.to_vec()
        } else {
            params.iter().map(|p| p[0]).collect()
        };
        for m in list {
            if matches!(m, 47 | 1047 | 1048 | 1049) {
                continue;
            }
            match self.mode_status(true, m) {
                1 => self.saved_modes.insert(m, true),
                2 => self.saved_modes.insert(m, false),
                _ => continue,
            };
        }
    }

    /// XTRESTORE（`CSI ? Pm r`）。番号を並べたら、保存してあるそのモードを戻す。kitty の拡張で、番号が
    /// 無いときは保存してあるモードをすべて戻す。保存していないモードは触らない。
    fn restore_modes(&mut self, params: &Params) {
        let list: Vec<u32> = if params.is_empty() {
            self.saved_modes.keys().copied().collect()
        } else {
            params.iter().map(|p| p[0]).collect()
        };
        let wanted: Vec<(u32, bool)> = list
            .into_iter()
            .filter_map(|m| self.saved_modes.get(&m).map(|&on| (m, on)))
            .filter(|&(m, on)| self.mode_status(true, m) != if on { 1 } else { 2 })
            .collect();
        // マウスの報告の種類は互いに打ち消し合うので、解除を先に、設定を後にする。
        for on in [false, true] {
            for &(m, _) in wanted.iter().filter(|(_, o)| *o == on) {
                self.set_mode(true, m, on);
            }
        }
    }

    /// DECRQM の Ps。0 は知らないモード、1 は設定中、2 は解除中。
    fn mode_status(&self, private: bool, mode: u32) -> u8 {
        let m = &self.modes;
        let v = if !private {
            match mode {
                4 => self.screen.insert_mode,
                20 => m.linefeed_newline,
                _ => return 0,
            }
        } else {
            match mode {
                1 => m.application_cursor_keys,
                6 => m.origin,
                7 => self.screen.wraparound,
                9 => m.mouse_protocol == MouseProtocol::X10,
                12 => self.screen.cursor_blinking,
                25 => self.screen.cursor_visible,
                45 => m.reverse_wraparound,
                47 | 1047 | 1049 => self.screen.is_alt_screen(),
                // 1048 は保存の操作で、状態ではない。
                66 => m.application_keypad,
                1000 => m.mouse_protocol == MouseProtocol::Vt200,
                1002 => m.mouse_protocol == MouseProtocol::Drag,
                1003 => m.mouse_protocol == MouseProtocol::Any,
                1004 => m.send_focus,
                1005 => m.mouse_encoding == MouseEncoding::Utf8,
                1006 => m.mouse_encoding == MouseEncoding::Sgr,
                1015 => m.mouse_encoding == MouseEncoding::Urxvt,
                1016 => m.mouse_encoding == MouseEncoding::SgrPixels,
                2004 => m.bracketed_paste,
                2026 => m.synchronized_output,
                5522 => m.clipboard_paste_events,
                _ => return 0,
            }
        };
        if v {
            1
        } else {
            2
        }
    }

    /// SM・RM・DECSET・DECRST・DA・DSR・DECRQM。扱ったら真。
    fn mode_or_query(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        marker: Option<u8>,
        action: u8,
    ) -> bool {
        let first = raw(params, 0).unwrap_or(0);
        match (marker, intermediates, action) {
            (None | Some(b'?'), [], b'h' | b'l') => {
                for p in params {
                    self.set_mode(marker.is_some(), p[0], action == b'h');
                }
            }
            (None, [], b'c') if first == 0 => self.reply("\x1b[?1;2c"),
            (Some(b'>'), [], b'c') if first == 0 => self.reply("\x1b[>0;276;0c"),
            (None, [], b'n') => match first {
                5 => self.reply("\x1b[0n"),
                6 => self.report_cursor(false),
                _ => {}
            },
            (Some(b'?'), [], b'n') if first == 6 => self.report_cursor(true),
            (None | Some(b'?'), [b'$'], b'p') => {
                let private = marker.is_some();
                let status = self.mode_status(private, first);
                let q = if private { "?" } else { "" };
                self.reply(&format!("\x1b[{q}{first};{status}$y"));
            }
            (Some(b'?'), [], b's') => self.save_modes(params),
            (Some(b'?'), [], b'r') => self.restore_modes(params),
            (None, [b'#'], b'P') => self.push_colors(first as usize),
            (None, [b'#'], b'Q') => self.pop_colors(first as usize),
            (None, [b'#'], b'R') => {
                let (idx, count) = self.color_stack.report();
                self.reply(&format!("\x1b[{idx};{count}#Q"));
            }
            (Some(b'>'), [], b'u') => self.active_keyboard_flags_mut().push(first),
            (Some(b'<'), [], b'u') => {
                let n = if first == 0 { 1 } else { first as usize };
                self.active_keyboard_flags_mut().pop(n);
            }
            (Some(b'='), [], b'u') => {
                let mode = raw(params, 1).filter(|&m| m != 0).unwrap_or(1);
                self.active_keyboard_flags_mut().modify(first, mode);
            }
            (Some(b'?'), [], b'u') => {
                let flags = self.active_keyboard_flags().flags();
                self.reply(&format!("\x1b[?{flags}u"));
            }
            _ => return false,
        }
        true
    }

    fn active_keyboard_flags(&self) -> &KeyboardFlagStack {
        &self.keyboard_flags[usize::from(self.screen.is_alt_screen())]
    }

    fn active_keyboard_flags_mut(&mut self) -> &mut KeyboardFlagStack {
        &mut self.keyboard_flags[usize::from(self.screen.is_alt_screen())]
    }

    /// CPR。原点モードでは、スクロール範囲の上端からの行を返す。
    fn report_cursor(&mut self, private: bool) {
        let c = self.screen.cursor();
        let top = if self.modes.origin {
            self.screen.scroll_region().0
        } else {
            0
        };
        let q = if private { "?" } else { "" };
        self.reply(&format!(
            "\x1b[{q}{};{}R",
            c.y.saturating_sub(top) + 1,
            c.x + 1
        ));
    }

    fn reply_color(&mut self, ps: &str, color: Rgb, bell: bool) {
        let st = if bell { "\x07" } else { "\x1b\\" };
        let rgb = theme::to_xparse_color(color);
        self.reply(&format!("\x1b]{ps};{rgb}{st}"));
    }

    fn set_colors(&mut self, colors: Colors) {
        if self.colors != colors {
            self.colors = colors;
            self.colors_changed = true;
        }
    }

    /// OSC 4・10・11・12。`?` は問い合わせ、色の指定は書き込み。
    fn osc_color(&mut self, cmd: &[u8], rest: &str, bell: bool) {
        let mut colors = self.colors.clone();
        if cmd == b"4" {
            let mut it = rest.split(';');
            while let (Some(idx), Some(spec)) = (it.next(), it.next()) {
                let Ok(i) = idx.parse::<u8>() else { continue };
                if spec == "?" {
                    let color = colors.palette[i as usize];
                    self.reply_color(&format!("4;{i}"), color, bell);
                } else if let Some(c) = color_control::parse_color(spec) {
                    colors.palette[i as usize] = c;
                }
            }
            self.set_colors(colors);
            return;
        }
        // 10・11・12。続く指定は、次の番号（11・12）に当たる。
        let first: u8 = match cmd {
            b"10" => 10,
            b"11" => 11,
            _ => 12,
        };
        for (k, spec) in rest.split(';').enumerate() {
            let ps = first + k as u8;
            if ps > 12 {
                break;
            }
            let slot = match ps {
                10 => &mut colors.foreground,
                11 => &mut colors.background,
                _ => &mut colors.cursor,
            };
            if spec == "?" {
                let color = *slot;
                self.reply_color(&ps.to_string(), color, bell);
            } else if let Some(c) = color_control::parse_color(spec) {
                *slot = c;
            }
        }
        self.set_colors(colors);
    }

    /// OSC 104（引数なしは 256 色すべて）・110・111・112。色を既定に戻す。
    fn osc_color_reset(&mut self, cmd: &[u8], rest: &str) {
        let defaults = Colors::from_theme(&self.theme);
        let mut colors = self.colors.clone();
        match cmd {
            b"104" if rest.is_empty() => colors.palette = defaults.palette,
            b"104" => {
                for i in rest.split(';').filter_map(|s| s.parse::<u8>().ok()) {
                    colors.palette[i as usize] = defaults.palette[i as usize];
                }
            }
            b"110" => colors.foreground = defaults.foreground,
            b"111" => colors.background = defaults.background,
            _ => colors.cursor = defaults.cursor,
        }
        self.set_colors(colors);
    }

    /// OSC 21（kitty の color control）。
    fn osc_color_control(&mut self, rest: &str, bell: bool) {
        let defaults = Colors::from_theme(&self.theme);
        let mut colors = self.colors.clone();
        let reply = color_control::osc21(&mut colors, &defaults, rest);
        self.set_colors(colors);
        if let Some(body) = reply {
            let st = if bell { "\x07" } else { "\x1b\\" };
            self.reply(&format!("\x1b]21;{body}{st}"));
        }
    }

    fn push_colors(&mut self, n: usize) {
        let current = self.colors.clone();
        self.color_stack.push(&current, n);
    }

    fn pop_colors(&mut self, n: usize) {
        if let Some(c) = self.color_stack.pop(n) {
            self.set_colors(c);
        }
    }

    fn osc(&mut self, data: &[u8], bell: bool) {
        self.track_shell_input(data);
        let end = data.iter().position(|&b| b == b';').unwrap_or(data.len());
        if let Some(ident) = std::str::from_utf8(&data[..end])
            .ok()
            .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|i| self.osc_handlers.contains(i))
        {
            let rest = data.get(end + 1..).unwrap_or(&[]).to_vec();
            self.events.push(Event::Osc { ident, data: rest });
            return;
        }
        match data {
            b"30001" => return self.push_colors(0),
            b"30101" => return self.pop_colors(0),
            b"104" | b"110" | b"111" | b"112" => {
                let cmd = data.to_vec();
                return self.osc_color_reset(&cmd, "");
            }
            _ => {}
        }
        let Some(sep) = data.iter().position(|&b| b == b';') else {
            return;
        };
        let text = || String::from_utf8_lossy(&data[sep + 1..]).into_owned();
        match &data[..sep] {
            b"0" => {
                self.events.push(Event::IconName(text()));
                self.events.push(Event::Title(text()));
            }
            b"1" => self.events.push(Event::IconName(text())),
            b"2" => self.events.push(Event::Title(text())),
            b"99" => {
                use notification::Output;
                let ev = match self.notifications.osc(&data[sep + 1..]) {
                    Some(Output::Notification(n)) => Event::Notification(n),
                    Some(Output::Close(id)) => Event::NotificationClose { id },
                    Some(Output::Query(id)) => Event::NotificationQuery { id },
                    Some(Output::Alive(id)) => Event::NotificationAlive { id },
                    None => return,
                };
                self.events.push(ev);
            }
            b"7501" => self.program_status_osc(&data[sep + 1..], data.len(), bell),
            b"133" if data.get(sep + 1) == Some(&b'A') => {
                // 新しいシェルのプロンプト。動いている・待っている状態の記録は、もう古い
                self.drop_running_program_status();
            }
            b"5522" => match self.clipboard.osc(&data[sep + 1..]) {
                Some(clipboard::Output::Event(ev)) => {
                    // 分けて送られた書き込みは、最後のパケットで全部をまとめて戻す
                    if let Event::ClipboardWrite(w) = &ev {
                        let bytes: usize = w.items.iter().map(|i| i.data.len()).sum();
                        self.charge(work::cells(bytes));
                    }
                    self.events.push(ev)
                }
                Some(clipboard::Output::Reply(bytes)) => self.reply_bytes(&bytes),
                None => {}
            },
            b"52" => match self.clipboard.osc52(&data[sep + 1..], bell) {
                Some(clipboard::Output::Event(ev)) => self.events.push(ev),
                Some(clipboard::Output::Reply(bytes)) => self.reply_bytes(&bytes),
                None => {}
            },
            b"5113" => {
                if let Some(ev) = self.file_transfer.osc(&data[sep + 1..]) {
                    self.events.push(ev);
                }
            }
            b"66" => match text_sizing::parse(&data[sep + 1..]) {
                // 字はここでは書かず、残りとして置く（書き込みの繰り返しが 1 つずつ書く）
                Some(text_sizing::Parsed::Plain(text)) => {
                    self.pending = Some(Pending::Plain { text, at: 0 });
                }
                Some(text_sizing::Parsed::Blocks(blocks)) => {
                    if blocks.is_empty() {
                        self.last_char = None;
                    } else {
                        self.pending = Some(Pending::Blocks(blocks.into()));
                    }
                }
                None => {}
            },
            b"22" => {
                let alt = self.screen.is_alt_screen();
                if let Some(reply) = self.pointer_shapes.osc(alt, &data[sep + 1..]) {
                    let st = if bell { "\x07" } else { "\x1b\\" };
                    self.reply(&format!("\x1b]{reply}{st}"));
                }
            }
            b"72" => {
                self.dnd.osc(&data[sep + 1..]);
                self.flush_dnd_reply();
            }
            cmd @ (b"4" | b"10" | b"11" | b"12") => {
                let rest = text();
                self.osc_color(cmd, &rest, bell);
            }
            cmd @ (b"104" | b"110" | b"111" | b"112") => {
                let rest = text();
                self.osc_color_reset(cmd, &rest);
            }
            b"21" => {
                let rest = text();
                self.osc_color_control(&rest, bell);
            }
            _ => {}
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
                bell_terminated,
            }) => self.osc_dispatch(data, bell_terminated),
            Command::Raw(Raw::Dcs {
                params,
                intermediates,
                marker,
                action,
                data,
            }) => self.dcs_dispatch(params, intermediates, marker, action, data),
            Command::Raw(Raw::Apc { data }) => self.apc_dispatch(data),
        }
    }
}

// 命令ごとの実行。中身は、パーサーの `Perform` を実装していたときのまま。
impl State {
    fn print(&mut self, c: char) {
        let c = if c.is_ascii() {
            self.charsets[self.gl].map(c)
        } else {
            c
        };
        self.put(c);
    }

    fn execute(&mut self, byte: u8) {
        self.charge(work::DISPATCH);
        match byte {
            0x07 => self.events.push(Event::Bell),
            0x08 => self.backspace(),
            0x09 => self.screen.tab(),
            0x0A..=0x0C => {
                self.screen.index();
                if self.modes.linefeed_newline {
                    self.screen.carriage_return();
                }
            }
            0x0D => self.screen.carriage_return(),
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
            ([], b'=') => self.modes.application_keypad = true,
            ([], b'>') => self.modes.application_keypad = false,
            ([b'#'], b'8') => self.screen.fill_with('E'),
            _ => {}
        }
    }

    // `execute`・`esc_dispatch` から移した命令。仕事量も、そこで数えていたのと同じく 1 回数える。
    fn charset(&mut self, command: charset::Command) {
        self.charge(work::DISPATCH);
        match command {
            charset::Command::Designate(d) => {
                self.charsets[graphic_set_index(d.set)] = Charset::from_designated(d.charset());
            }
            charset::Command::Select(shift) => self.gl = graphic_set_index(shift.invokes()),
        }
    }

    fn cursor(&mut self, command: cursor::Command) {
        self.charge(work::DISPATCH);
        match command {
            cursor::Command::Save => self.save_cursor(),
            cursor::Command::Restore => self.restore_cursor(),
        }
    }

    fn csi_dispatch(
        &mut self,
        params: &Params,
        intermediates: &[u8],
        marker: Option<u8>,
        action: u8,
    ) {
        self.charge(work::DISPATCH);
        if self.mode_or_query(params, intermediates, marker, action) {
            return;
        }
        if marker == Some(b'>') && intermediates == b" " {
            if action == b'q' {
                self.multi_cursor(params);
            }
            return;
        }
        if marker.is_some() {
            return;
        }
        if intermediates == b" " {
            if action == b'q' {
                self.set_cursor_style(raw(params, 0).unwrap_or(0));
            }
            return;
        }
        if intermediates == b"$" {
            match action {
                b'r' => self.deccara(params, false),
                b't' => self.deccara(params, true),
                _ => {}
            }
            return;
        }
        if intermediates == b"*" {
            if action == b'x' {
                self.decsace(params);
            }
            return;
        }
        if intermediates == b"+" {
            // kitty unscrolling。SD に似ているが、空きにスクロールバックの行を戻す。
            if action == b'T' && params.len() <= 1 {
                self.screen.unscroll(arg(params, 0, 1));
            }
            return;
        }
        if !intermediates.is_empty() {
            return;
        }
        let n = arg(params, 0, 1);
        let c = self.screen.cursor();
        match action {
            b'A' => self.cursor_up(n),
            b'B' | b'e' => self.cursor_down(n),
            b'C' | b'a' => self.cursor_forward(n),
            b'D' => self.cursor_backward(n),
            b'E' => {
                self.cursor_down(n);
                self.screen.carriage_return();
            }
            b'F' => {
                self.cursor_up(n);
                self.screen.carriage_return();
            }
            b'G' | b'`' => self.move_cursor_to(n - 1, c.y),
            b'H' | b'f' => self.move_cursor_to(arg(params, 1, 1) - 1, self.row_from_param(n)),
            b'd' => self.move_cursor_to(c.x, self.row_from_param(n)),
            b'J' => self.erase_in_display(raw(params, 0).unwrap_or(0)),
            b'K' => self.erase_in_line(raw(params, 0).unwrap_or(0)),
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
            b'I' => {
                for _ in 0..n.min(self.screen.cols()) {
                    self.screen.tab();
                }
            }
            b'Z' => {
                for _ in 0..n.min(self.screen.cols()) {
                    self.screen.back_tab();
                }
            }
            b'b' => {
                // 幅 0 の字（結合文字など）は前の字に足されるだけなので、繰り返さない
                // 字はここでは書かず、残りとして置く（書き込みの繰り返しが 1 つずつ書く）
                if let Some(ch) = self.last_char.filter(|c| c.width() != Some(0)) {
                    self.pending = Some(Pending::Repeat {
                        ch,
                        left: n.min(MAX_REPEAT),
                    });
                }
            }
            b'm' => {
                let mut pen = self.screen.pen;
                sgr::apply(&mut pen, params);
                self.screen.pen = pen;
            }
            b's' if params.is_empty() => self.save_cursor(),
            b'u' if params.is_empty() => self.restore_cursor(),
            _ => {}
        }
    }

    // 文字列を終えるバイト 1 つで、溜めた文字列の全部を読み解く。その分を、長さから足す。
    fn osc_dispatch(&mut self, data: &[u8], bell_terminated: bool) {
        self.charge(work::DISPATCH + work::cells(data.len()));
        self.osc(data, bell_terminated);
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

    fn apc_dispatch(&mut self, data: &[u8]) {
        self.charge(work::DISPATCH + work::cells(data.len()));
        let mut out = Vec::new();
        self.graphics.apc(data, &mut out);
        if !out.is_empty() {
            self.reply_bytes(&out);
        }
        self.apply_graphics();
    }
}
