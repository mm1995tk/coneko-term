//! drag and drop（OSC 72）と file transfer（OSC 5113）の、`;` の有無・数の読み方・分けた入力・登録した OSC への
//! 転送・自動の返事と呼ぶ側の出力の区別のテスト。1 つの OSC の読み方とパケットのバイト列は、
//! `coneko_term_codec::command::transfer` の `dnd` と `file_transfer` のテストが確かめる。

use crate::terminal::{DndEvent, DndLocation, DndOperations, Event, FileTransferEvent, Terminal};

/// 書いた後のイベント（`Debug` の書き方）と PTY への出力。
fn run(input: &[u8], cuts: impl IntoIterator<Item = usize>) -> (String, Vec<u8>) {
    let mut t = Terminal::new(5, 20);
    let mut from = 0;
    for cut in cuts.into_iter().chain([input.len()]) {
        t.write(&input[from..cut]);
        from = cut;
    }
    (format!("{:?}", t.take_events()), t.take_output())
}

fn dnd(t: &mut Terminal) -> Vec<DndEvent> {
    t.take_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Dnd(d) => Some(*d),
            _ => None,
        })
        .collect()
}

fn file_transfer(t: &mut Terminal) -> Vec<FileTransferEvent> {
    t.take_events()
        .into_iter()
        .filter_map(|e| match e {
            Event::FileTransfer(f) => Some(*f),
            _ => None,
        })
        .collect()
}

const LOC: DndLocation = DndLocation {
    x: 1,
    y: 1,
    pixel_x: 13,
    pixel_y: 25,
};

/// 問い合わせ・分けて送る受け付け（途中の問い合わせと割り込み）・ドロップの前の頼み・組めない頼み・申し出・
/// 身振りの前の申し出・始まる前のデータ・file transfer のセッションを 1 つにしたもの。
const MIXED: &str = "\x1b]72;t=q:i=7\x07\
\x1b]72;t=a:i=3:m=1;text/pl\x1b\\\x1b]72;t=q\x1b\\\x1b]72;m=0;ain image/png\x1b\\\
\x1b]72;t=z:m=1;abc\x1b\\\x1b]72;t=a;text/plain\x1b\\\
\x1b]72;t=r:x=1\x1b\\\x1b]72;t=r:x=0:y=-1\x07\x1b]72;t=r:o=1\x1b\\\
\x1b]72;t=o:x=1:i=9;1:mid\x1b\\\x1b]72;t=o:o=3;text/plain\x1b\\\x1b]72;t=e;YQ==\x1b\\\
\x1b]5113;ac=send;id=s;q=1\x1b\\\x1b]5113;ac=file;id=s;fid=f;n=YQ==;sz=3\x07\
\x1b]5113;ac=data;id=s;fid=f;d=AQID\x1b\\\x1b]5113;ac=end_data;id=s;fid=f\x1b\\\
\x1b]5113;ac=finish;id=s\x1b\\";

#[test]
fn split_input_gives_the_same_events_and_replies() {
    let input = MIXED.as_bytes();
    let whole = run(input, []);
    assert!(whole.0.contains("DropEnabled"), "{}", whole.0);
    assert!(whole.0.contains("DragEnabled"), "{}", whole.0);
    assert!(whole.0.contains("FileTransfer(Data"), "{}", whole.0);
    assert_eq!(
        String::from_utf8(whole.1.clone()).unwrap(),
        "\x1b]72;t=q:i=7\x1b\\\x1b]72;t=q\x1b\\\
\x1b]72;t=R:x=1:i=3;EPERM\x1b\\\x1b]72;t=R:x=0:y=-1:i=3;ENOENT\x1b\\\x1b]72;t=R:i=3;EPERM\x1b\\\
\x1b]72;t=E:i=9;EPERM\x1b\\\x1b]72;t=E:i=9;EINVAL\x1b\\"
    );
    // 1 バイトずつ
    assert_eq!(run(input, 1..input.len()), whole);
    // どこで 2 つに分けても
    for cut in 0..=input.len() {
        assert_eq!(run(input, [cut]), whole, "{cut} で分割");
    }
}

#[test]
fn osc_72_without_semicolon_does_nothing_but_empty_text_accepts() {
    let mut t = Terminal::new(5, 20);
    t.write(b"\x1b]72\x1b\\\x1b]72\x07");
    assert!(t.take_events().is_empty());
    assert!(t.take_output().is_empty());
    assert!(!t.drop_accepting());
    // `;` の後ろが空なら、`t` を省いた `t=a`（MIME の種類は無し）
    t.write(b"\x1b]72;\x1b\\");
    assert_eq!(dnd(&mut t), vec![DndEvent::DropEnabled { mimes: vec![] }]);
    assert!(t.drop_accepting());
    assert!(t.take_output().is_empty());
}

#[test]
fn osc_5113_without_semicolon_does_nothing() {
    let mut t = Terminal::new(5, 20);
    t.write(b"\x1b]5113\x1b\\\x1b]5113;\x1b\\");
    assert!(t.take_events().is_empty());
    assert!(t.take_output().is_empty());
}

#[test]
fn more_other_than_exactly_one_ends_the_chunks() {
    let mut t = Terminal::new(5, 20);
    // `m=01` は続きなし: その場で受け付ける
    t.write(b"\x1b]72;t=a:m=01;a/b\x1b\\");
    assert_eq!(
        dnd(&mut t),
        vec![DndEvent::DropEnabled {
            mimes: vec!["a/b".into()]
        }]
    );
    // `m=1` の後の `m=2` は、続きのうちの最後
    t.write(b"\x1b]72;t=a:m=1;c/\x1b\\\x1b]72;m=2;d\x1b\\");
    assert_eq!(
        dnd(&mut t),
        vec![DndEvent::DropEnabled {
            mimes: vec!["c/d".into()]
        }]
    );
    // `x=+5` は 5 として読む（ドロップの前の頼みなので、キーを付けて断る）
    t.write(b"\x1b]72;t=r:x=+5\x1b\\");
    assert_eq!(t.take_output(), b"\x1b]72;t=R:x=5;EPERM\x1b\\");
}

#[test]
fn file_transfer_quiet_and_numbers_are_read_as_strings() {
    let mut t = Terminal::new(5, 20);
    t.write(
        b"\x1b]5113;ac=send;id=a;q=01\x1b\\\x1b]5113;ac=send;id=b;q=+1\x1b\\\x1b]5113;ac=receive;id=c;sz=+3\x1b\\",
    );
    assert!(file_transfer(&mut t).is_empty());
    t.write(b"\x1b]5113;ac=receive;id=c;sz=03;q=2\x1b\\");
    let evs = file_transfer(&mut t);
    assert!(matches!(
        evs.as_slice(),
        [FileTransferEvent::Receive(s)] if s.paths == Some(3) && s.quiet == 2
    ));
    // `q=2` なので、成功もエラーも省く
    t.file_transfer_ok("c", None, None, None);
    t.file_transfer_refuse("c");
    assert!(t.take_output().is_empty());
}

#[test]
fn registered_numbers_are_forwarded_without_changing_state() {
    let mut t = Terminal::new(5, 20);
    t.register_osc(72);
    t.register_osc(5113);
    t.write(b"\x1b]72;t=a;text/plain\x1b\\\x1b]72;t=q\x1b\\\x1b]5113;ac=finish;id=s\x07");
    assert_eq!(
        t.take_events(),
        vec![
            Event::Osc {
                ident: 72,
                data: b"t=a;text/plain".to_vec()
            },
            Event::Osc {
                ident: 72,
                data: b"t=q".to_vec()
            },
            Event::Osc {
                ident: 5113,
                data: b"ac=finish;id=s".to_vec()
            },
        ]
    );
    assert!(t.take_output().is_empty());
    assert!(!t.drop_accepting());
}

#[test]
fn automatic_replies_use_the_reply_budget_but_caller_output_does_not() {
    let mut t = Terminal::new(5, 20);
    t.write(b"\x1b]72;t=a;text/plain\x1b\\");
    t.take_events();
    // PTY からの問い合わせへの返事は、予算が無ければ出ない
    t.write(b"\x1b]72;t=q:i=123456789");
    t.exhaust_reply_budget();
    t.write(b"\x1b\\");
    assert!(t.take_output().is_empty());
    // 呼ぶ側の公開のメソッドの出力は、予算に関係なく出る
    assert!(t.drop_move(LOC, &["text/plain".to_string()], DndOperations::default()));
    assert_eq!(
        t.take_output(),
        b"\x1b]72;t=m:x=1:y=1:X=13:Y=25:o=0;text/plain\x1b\\"
    );
    t.file_transfer_canceled("f");
    assert_eq!(
        t.take_output(),
        b"\x1b]5113;ac=status;id=f;st=Q0FOQ0VMRUQ=\x1b\\"
    );
}
