//! 端末の状態（[`State`]）。画面と、各プロトコルの状態を同じ並びに持つ。公開しない（子の [`screen`] だけは、crate の根が公開する）。
//!
//! プロトコルの命令は、どれもこの状態のどこかを書き換える。だから端末の状態を真ん中に置く。子のモジュールは、
//! それぞれ 1 つの状態と、その状態への純粋な操作を持つ（画面 [`screen`]、文字集合 [`charsets`]、直前の字
//! [`last_char`]、シェルの入力 [`shell_input`]、モード [`modes`]、キーボードのフラグ [`keyboard_flags`]、色
//! [`colors`]、画像の表 [`images`]、ポインターの形 [`pointer_shapes`]、ファイル転送のセッション [`file_transfer`]、
//! プログラムの状態の記録 [`program_status`]、drag and drop の受け付けと申し出 [`drag_and_drop`]）。子は
//! `support` と自分だけを使い、ほかの子も親も使わない（例外は無い）。親のここは、子を組み合わせた状態を持つ。
//!
//! 通知（OSC 99）・クリップボード（OSC 52・5522）・drag and drop（OSC 72）・画像の分割送信の途中は、ここに入れない
//! （drag and drop のうち、取り消すまで続く受け付けと申し出だけは [`drag_and_drop`] に置く）。
//! どれも、いくつかのシーケンスに分けて送られる命令の続きか、呼ぶ側やプログラムの答え待ちで、命令の読み書きと
//! 切り離せない（返事の終わりの字のような線の上の値も持つ）。プロトコルの型のまま、入出力の係が持つ。
//!
//! ここは純粋な計算だけをする。VT の構文もプロトコルも入出力の係も使わない（依存の向きは `support` ← `terminal` ←
//! `protocols` ← `driver`）。命令を読んで状態に当て、いくつかの子を組み合わせること（字を書いて行に印を付ける、
//! カーソルの保存で文字集合も保存する、モードの切り替えと保存・復元など）はプロトコルがする。親のここがするのは、
//! 全部の子を初期に戻す RIS（[`State::full_reset`]）だけ。

// 画面（セル・カーソル・スクロールバック・代替画面）。公開する（crate の根が `coneko_term::screen` として出す）。
pub mod screen;

// 各プロトコルの状態と、その状態への純粋な操作。子どうしは使い合わない。
pub(crate) mod charsets;
pub(crate) mod colors;
pub(crate) mod drag_and_drop;
pub(crate) mod file_transfer;
pub(crate) mod images;
pub(crate) mod keyboard_flags;
pub(crate) mod last_char;
pub(crate) mod modes;
pub(crate) mod pointer_shapes;
pub(crate) mod program_status;
pub(crate) mod shell_input;

use charsets::Charsets;
use colors::ColorState;
use drag_and_drop::DragAndDrop;
use images::Images;
use keyboard_flags::KeyboardFlagStack;
use last_char::LastChar;
use modes::{Modes, SavedModes};
use pointer_shapes::PointerShapeStack;
use program_status::{ProgramStatusChange, Records};
use screen::{Extent, PerScreen, Released, Screen};
use shell_input::ShellInput;

/// 端末の状態。画面と各プロトコルの状態を、同じ並びに持つ。
#[derive(Debug)]
pub(crate) struct State {
    /// 画面（セル・カーソル・スクロールバック・代替画面）。
    pub(crate) screen: Screen,
    /// 文字集合（G0〜G3 と GL）。
    pub(crate) charsets: Charsets,
    /// カーソルの保存（DECSC）といっしょに保存した文字集合。主画面と代替画面で別々。その画面に保存したカーソル
    /// （[`Screen::saved_cursor`]）があるときだけ意味を持つ。
    pub(crate) saved_charsets: PerScreen<Charsets>,
    /// 直前に書いた字（REP で繰り返す）。
    pub(crate) last_char: LastChar,
    /// シェルの入力の状態（OSC 133）。
    pub(crate) shell_input: ShellInput,
    /// DECSACE で選んだ、矩形の領域への属性（DECCARA・DECRARA）の範囲の形。既定は行の流れに沿った範囲。
    pub(crate) rect_extent: Extent,
    /// 画面の外に出ないモード（DECSET・DECRST と SM・RM）。
    pub(crate) modes: Modes,
    /// `CSI ? s` で保存したモード（番号と、設定中か）。
    pub(crate) saved_modes: SavedModes,
    /// kitty keyboard protocol のフラグの積み重ね。主画面と代替画面で別々。
    pub(crate) keyboard_flags: PerScreen<KeyboardFlagStack>,
    /// テーマ・いまの色・色の積み重ね・変更の印。
    pub(crate) colours: ColorState,
    /// kitty graphics で受け取った画像。
    pub(crate) images: Images,
    /// kitty の file transfer protocol（OSC 5113）の、セッションごとの quiet。
    pub(crate) file_transfer: file_transfer::FileTransfer,
    /// kitty の mouse pointer shapes（OSC 22）の形の積み重ね。主画面と代替画面で別々。
    pub(crate) pointer_shapes: PerScreen<PointerShapeStack>,
    /// プログラムの状態の記録（OSC 7501）。
    pub(crate) program_status: Records,
    /// kitty の drag and drop protocol（OSC 72）の、ドロップの受け付けとドラッグの申し出。
    pub(crate) drag_and_drop: DragAndDrop,
}

impl State {
    /// 画面 `screen` の、初めの状態。
    pub(crate) fn new(screen: Screen) -> State {
        State {
            screen,
            charsets: Charsets::default(),
            saved_charsets: Default::default(),
            last_char: LastChar::default(),
            shell_input: ShellInput::default(),
            rect_extent: Extent::Stream,
            modes: Modes::default(),
            saved_modes: Default::default(),
            keyboard_flags: Default::default(),
            colours: ColorState::default(),
            images: Images::default(),
            file_transfer: Default::default(),
            pointer_shapes: Default::default(),
            program_status: Default::default(),
            drag_and_drop: Default::default(),
        }
    }

    /// RIS と [`crate::Terminal::reset`]。初期状態へ戻し、消えたプログラムの状態の記録と、画面から外した前の行を返す。
    /// テーマは残す。前の行の解放は、呼ぶ側が後に回す（[`Screen::release_step`]）。
    ///
    /// 項目を分解してから書くので、`State` に項目を足したときに、ここで扱うかを決め忘れるとコンパイルが通らない。
    #[must_use]
    pub(crate) fn full_reset(&mut self) -> (Vec<ProgramStatusChange>, Released) {
        let State {
            screen,
            charsets,
            saved_charsets,
            last_char,
            shell_input,
            rect_extent,
            modes,
            saved_modes,
            keyboard_flags,
            colours,
            images,
            file_transfer,
            pointer_shapes,
            program_status,
            drag_and_drop,
        } = self;
        let released = screen.reset_released();
        *charsets = Charsets::default();
        *saved_charsets = Default::default();
        shell_input.reset();
        last_char.forget();
        *rect_extent = Extent::Stream;
        *modes = Modes::default();
        *keyboard_flags = Default::default();
        images.clear();
        file_transfer.clear();
        *pointer_shapes = Default::default();
        saved_modes.clear();
        drag_and_drop.reset();
        let gone = program_status.clear(None);
        colours.reset();
        (gone, released)
    }
}
