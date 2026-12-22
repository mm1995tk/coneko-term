//! 分けて届いた入力の読み方（命令の読み取り `Decoder` が持つ状態）と、複数の OSC の機能の組み立て・返答を通して
//! 検査する。
//!
//! 題名・ポインターの形・字の大きさ・プログラムの状態と、分けて送るクリップボードの書き込み（OSC 5522）・
//! 通知（OSC 99）を 1 つの入力に混ぜ、1 バイトずつ書いても、どこで 2 つに分けても、まとめて書いたのと同じ
//! イベント・返答・画面・ポインターの形になることを確かめる。入力の区切りは、OSC を読み終える前の状態と、
//! 各機能が組み立て途中で持つ状態の両方にかかわるので、1 つの機能の型だけでは確かめられない。

use super::*;

/// 書いた後のイベント・PTY への出力・画面・ポインターの形（どれも `Debug` の書き方）。
fn run(input: &[u8], cuts: impl IntoIterator<Item = usize>) -> (String, Vec<u8>, String) {
    let mut t = Terminal::new(5, 20);
    let mut from = 0;
    for cut in cuts.into_iter().chain([input.len()]) {
        t.write(&input[from..cut]);
        from = cut;
    }
    (
        format!("{:?}", t.take_events()),
        t.take_output(),
        format!("{:?} {:?}", t.screen(), t.pointer_shape()),
    )
}

/// 題名（UTF-8 でない字・`;` の無いもの）・ポインターの形の設定と問い合わせ・字の大きさ・プログラムの状態の
/// 問い合わせと設定を 1 つにしたもの。
const WINDOW_TEXT_SHELL: &[u8] = b"\x1b]0;t\xffi\x07\x1b]1;icon\x1b\\\x1b]2\x07\
\x1b]22;>wait,help\x07\x1b]22;?__current__,text,bogus\x1b\\\x1b]22;<\x07\
\x1b]66;s=2;ab\x07\x1b]66;w=2:s=2;c\x1b\\x\x1b]66;;plain\x07\
\x1b]7501;?\x1b\\\x1b]7501;id=a/b:state=blocked:kind=auth:progress=7:title=dA\x07\x1b]7501;id=a:state=clear\x07";

/// 分けて送る書き込み・別名・不正な書き込み・読み取り・OSC 52・分けて送る通知・問い合わせを 1 つにしたもの。
const CLIPBOARD_NOTIFICATION: &str = "\x1b]5522;type=write:id=w\x1b\\\
\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;aG\x1b\\\
\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;k=\x07\
\x1b]5522;type=walias:mime=dGV4dC9wbGFpbg==;VVRGOF9TVFJJTkc=\x1b\\\
\x1b]5522;type=wdata\x1b\\\
\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime=YQ==;!!!!\x1b\\\x1b]5522;type=wdata\x1b\\\
\x1b]5522;type=read:id=r;Lg==\x1b\\\
\x1b]52;c;aGk\x07\x1b]52;q;?\x1b\\\x1b]52;p;?\x07\
\x1b]99;i=n:d=0:t=dA==;Hel\x1b\\\x1b]99;i=n:p=body:e=1;d29y\x1b\\\
\x1b]99;i=q:p=?;\x07";

/// 題名・ポインターの形・字の大きさ・プログラムの状態の OSC を混ぜた入力は、どう分けて書いても同じ結果になる。
#[test]
fn title_pointer_text_sizing_and_program_status() {
    let whole = run(WINDOW_TEXT_SHELL, []);
    assert!(whole.0.contains("Title("), "{}", whole.0);
    assert!(whole.0.contains("ProgramStatus("), "{}", whole.0);
    assert!(!whole.1.is_empty());
    // 1 バイトずつ
    assert_eq!(run(WINDOW_TEXT_SHELL, 1..WINDOW_TEXT_SHELL.len()), whole);
    // どこで 2 つに分けても
    for cut in 0..=WINDOW_TEXT_SHELL.len() {
        assert_eq!(run(WINDOW_TEXT_SHELL, [cut]), whole, "{cut} で分割");
    }
}

/// 分けて送るクリップボードの書き込みと読み取り・OSC 52・分けて送る通知を混ぜた入力は、どう分けて書いても
/// 同じ結果になる。
#[test]
fn clipboard_and_notification() {
    let input = CLIPBOARD_NOTIFICATION.as_bytes();
    let whole = run(input, []);
    assert!(whole.0.contains("ClipboardWrite"), "{}", whole.0);
    assert!(whole.0.contains("Notification("), "{}", whole.0);
    assert!(!whole.1.is_empty());
    // 1 バイトずつ
    assert_eq!(run(input, 1..input.len()), whole);
    // どこで 2 つに分けても
    for cut in 0..=input.len() {
        assert_eq!(run(input, [cut]), whole, "{cut} で分割");
    }
}
