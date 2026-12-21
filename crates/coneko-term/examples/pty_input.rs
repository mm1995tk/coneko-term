//! 入力（キー・貼り付け・ホイール）を端末に渡し、PTY へ送るバイト列を取り出す例。
//!
//! 実行: `cargo run -p coneko-term --example pty_input`
//!
//! ネイティブのアプリは、この順で端末を使う。
//!
//! 1. PTY から読んだバイト列を [`Terminal::write`] に渡す。
//! 2. 利用者の入力を [`Terminal::report_key`]・[`Terminal::paste`]・[`Terminal::report_wheel`] に渡す。
//!    どの形のバイト列にするかは、端末がいまのモードを見て決める。
//! 3. [`Terminal::take_output`] で取り出したバイト列を PTY に書く。
//! 4. [`Terminal::take_events`] で取り出したイベントのうち、扱わないものは [`Terminal::decline`] に渡す。
//!
//! ブラウザー（DOM・WASM）にも GUI の部品にも依存しない。ここでは PTY の代わりに、決まったバイト列を使う。

use coneko_term::keyboard::{Key, KeyEvent, Modifiers};
use coneko_term::mouse::{MouseAction, MouseButton, MouseEvent, WheelAction};
use coneko_term::Terminal;

/// PTY へ送るバイト列を取り出して表示し、返す。実際のアプリは、ここで PTY に書く。
fn send(label: &str, terminal: &mut Terminal) -> Vec<u8> {
    let bytes = terminal.take_output();
    println!("{label}: {:?}", String::from_utf8_lossy(&bytes));
    bytes
}

fn main() {
    let mut terminal = Terminal::new(24, 80); // 行数, 列数

    // キー入力。既定のモードでは、字はそのまま、上矢印は CSI A。
    terminal.report_key(&KeyEvent::press(Key::Char('a')).with_text("a"));
    terminal.report_key(&KeyEvent::press(Key::Char('c')).with_modifiers(Modifiers::CTRL));
    terminal.report_key(&KeyEvent::press(Key::Up));
    assert_eq!(send("キー", &mut terminal), b"a\x03\x1b[A");

    // プログラムが DECCKM（アプリケーションカーソルキー）を有効にすると、同じ上矢印が SS3 A になる。
    terminal.write(b"\x1b[?1h");
    terminal.report_key(&KeyEvent::press(Key::Up));
    assert_eq!(send("キー（DECCKM）", &mut terminal), b"\x1bOA");

    // 貼り付け。改行は CR にそろえる。bracketed paste が有効なら、囲みの印を付ける。
    terminal.paste("echo 1\necho 2");
    assert_eq!(send("貼り付け", &mut terminal), b"echo 1\recho 2");
    terminal.write(b"\x1b[?2004h");
    terminal.paste("echo 1\necho 2");
    assert_eq!(
        send("貼り付け（bracketed paste）", &mut terminal),
        b"\x1b[200~echo 1\recho 2\x1b[201~"
    );

    // ホイール。主画面でマウスの報告が無ければ、端末は何も送らず、履歴を動かすことをアプリに任せる。
    let wheel_up = MouseEvent::new(MouseButton::WheelUp, MouseAction::Press, 0, 0);
    assert_eq!(terminal.report_wheel(&wheel_up, 3), WheelAction::Scrollback);
    assert_eq!(send("ホイール（主画面）", &mut terminal), b"");

    // 代替画面（エディターやページャー）では、ホイールを矢印キーにして送る。
    terminal.write(b"\x1b[?1049h");
    assert_eq!(terminal.report_wheel(&wheel_up, 3), WheelAction::CursorKeys);
    assert_eq!(
        send("ホイール（代替画面）", &mut terminal),
        b"\x1bOA\x1bOA\x1bOA"
    );

    // プログラムがマウスの報告を頼んでいれば、ホイールも報告にする（SGR の書き方）。
    terminal.write(b"\x1b[?1000h\x1b[?1006h");
    assert_eq!(terminal.report_wheel(&wheel_up, 1), WheelAction::Report);
    assert_eq!(send("ホイール（報告）", &mut terminal), b"\x1b[<64;1;1M");

    // プログラムからの頼み（ここでは OSC 52 のクリップボードの読み取り）はイベントで届く。
    // 扱わないものは decline に渡すと、プログラムが待ち続けないように既定の返事を送る。
    terminal.write(b"\x1b]52;c;?\x07");
    for event in terminal.take_events() {
        println!("イベント: {event:?}");
        terminal.decline(&event);
    }
    assert_eq!(send("既定の返事", &mut terminal), b"\x1b]52;c;\x07");
}
