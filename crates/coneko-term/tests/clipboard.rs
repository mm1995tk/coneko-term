//! クリップボード（xterm の OSC 52・kitty の OSC 5522）の結合テスト。公開 API（[`Terminal::write`] と
//! `clipboard_*_reply` のメソッド、イベント、PTY への出力）だけを使う。
//!
//! 組み立て・上限・場所の選び方は、それぞれの型を直に動かす単体テスト
//! （`src/protocols/external/clipboard/osc52.rs`・`osc5522.rs` の中のテスト）で検査する。ここに置くのは、
//! 端末への入力から呼ぶ側の答えまでを通さないと検査できないものに限る。各テストの頭のコメントに、
//! ここに置く理由を書く。

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use coneko_term::clipboard::{
    ClipboardItem, ClipboardLocation, ClipboardReadError, ClipboardReadRequest, ClipboardWriteError,
};
use coneko_term::{Event, Terminal};

fn term() -> Terminal {
    Terminal::new(5, 20)
}

fn events(t: &mut Terminal, input: &str) -> Vec<Event> {
    t.write(input.as_bytes());
    t.take_events()
}

fn b64(s: &str) -> String {
    BASE64.encode(s.as_bytes())
}

fn text(data: &[u8]) -> ClipboardItem {
    ClipboardItem {
        mime: "text/plain".into(),
        data: data.to_vec(),
    }
}

/// OSC 5522 の書き込みを、イベントから呼ぶ側の答えまで通す。`id` が答えの返事に戻ることと、答えが 1 つの
/// 書き込みに 1 度だけであることを確かめる。
#[test]
fn osc5522_write_is_answered_with_its_id() {
    let mut t = term();
    let write = format!(
        "\x1b]5522;type=write:id=w1\x1b\\\
         \x1b]5522;type=wdata:mime={};{}\x1b\\\
         \x1b]5522;type=wdata\x1b\\",
        b64("text/plain"),
        b64("hi")
    );
    let ev = events(&mut t, &write);
    let [Event::ClipboardWrite(w)] = ev.as_slice() else {
        panic!("expected one write, got {ev:?}");
    };
    assert_eq!(w.items, vec![text(b"hi")]);
    assert!(t.take_output().is_empty());
    let id = w.id.clone();
    t.clipboard_write_reply(&id, Ok(()));
    t.clipboard_write_reply(&id, Err(ClipboardWriteError::Eperm));
    assert_eq!(
        t.take_output(),
        b"\x1b]5522;type=write:status=DONE:id=w1\x1b\\"
    );
    events(&mut t, &write);
    t.clipboard_write_reply(&id, Err(ClipboardWriteError::Eperm));
    assert_eq!(
        t.take_output(),
        b"\x1b]5522;type=write:status=EPERM:id=w1\x1b\\"
    );
}

/// 分けて届いた大きいデータは、組み立ての残りを持ち越してからイベントになる。予算つきの書き込みはそのイベントで
/// 戻るので、答えは続く問い合わせ（DA1）の返事より先に、1 度だけ出る。組み立ての途中でリセットしたら、答えは出ない。
#[test]
fn a_large_osc5522_write_is_answered_before_the_next_query() {
    let data = vec![b'x'; 150 * 1024];
    let mut write = "\x1b]5522;type=write:id=w\x1b\\".to_string();
    for part in BASE64.encode(&data).as_bytes().chunks(30_001) {
        let (mime, part) = (b64("text/plain"), std::str::from_utf8(part).unwrap());
        write += &format!("\x1b]5522;type=wdata:mime={mime};{part}\x1b\\");
    }
    write += "\x1b]5522;type=wdata\x07";
    let input = format!("{write}\x1b[c");

    let mut t = term();
    assert_eq!(t.write_budgeted(input.as_bytes(), u64::MAX), write.len());
    let ev = t.take_events();
    let [Event::ClipboardWrite(w)] = ev.as_slice() else {
        panic!("expected one write, got {} events", ev.len());
    };
    assert!(w.items == [text(&data)]);
    assert!(!t.write_pending());
    t.clipboard_write_reply("w", Ok(()));
    t.write(b"\x1b[c");
    t.clipboard_write_reply("w", Ok(()));
    assert_eq!(
        t.take_output(),
        b"\x1b]5522;type=write:status=DONE:id=w\x1b\\\x1b[?1;2c"
    );

    let mut read = 0;
    while !t.write_pending() {
        read += t.write_budgeted(&input.as_bytes()[read..], 0);
    }
    assert_eq!(read, write.len());
    t.reset();
    t.clipboard_write_reply("w", Ok(()));
    t.write(b"\x1b[c");
    assert!(t.take_events().is_empty());
    assert_eq!(t.take_output(), b"\x1b[?1;2c");
}

/// 不正な書き込みへの端末自身の返事が、イベントを出さずに PTY への出力に届くこと（返事の出口を通す）。
#[test]
fn invalid_osc5522_write_is_answered_by_the_terminal() {
    let mut t = term();
    let ev = events(
        &mut t,
        &format!(
            "\x1b]5522;type=write:id=w\x1b\\\
             \x1b]5522;type=wdata:mime={};!!!!\x1b\\\
             \x1b]5522;type=wdata\x1b\\",
            b64("text/plain")
        ),
    );
    assert!(ev.is_empty());
    assert_eq!(
        t.take_output(),
        b"\x1b]5522;type=write:status=EINVAL:id=w\x1b\\"
    );
}

/// OSC 5522 の読み取りの頼みに、3 つの答えのメソッドがそれぞれ OSC 5522 の形で、頼みの数だけ返すこと。
#[test]
fn osc5522_reads_are_answered_in_the_osc5522_form() {
    let mut t = term();
    let read = format!("\x1b]5522;type=read:id=r;{}\x1b\\", b64("text/plain"));
    // 頼んでいない `id` には答えない
    t.clipboard_read_reply_data("r", &[text(b"hi")]);
    assert_eq!(t.take_output(), b"");
    let ev = events(&mut t, &read);
    assert_eq!(
        ev,
        vec![Event::ClipboardRead {
            id: "r".into(),
            location: ClipboardLocation::Clipboard,
            request: ClipboardReadRequest::Mimes(vec!["text/plain".into()]),
        }]
    );
    t.clipboard_read_reply_data("r", &[text(b"hi")]);
    assert_eq!(
        t.take_output(),
        format!(
            "\x1b]5522;type=read:status=OK:id=r\x1b\\\
             \x1b]5522;type=read:status=DATA:mime={}:id=r;aGk=\x1b\\\
             \x1b]5522;type=read:status=DONE:id=r\x1b\\",
            b64("text/plain")
        )
        .into_bytes()
    );
    // 同じ `id` の頼みが 2 つ待っていれば、答えも 2 つ
    events(&mut t, &read.repeat(2));
    t.clipboard_read_reply_types("r", &["text/plain".into()]);
    assert_eq!(
        t.take_output(),
        format!(
            "\x1b]5522;type=read:status=OK:id=r\x1b\\\
             \x1b]5522;type=read:status=DATA:mime=Lg==:id=r;{}\x1b\\\
             \x1b]5522;type=read:status=DONE:id=r\x1b\\",
            b64("text/plain")
        )
        .into_bytes()
    );
    t.clipboard_read_reply_error("r", ClipboardReadError::Eperm);
    assert_eq!(
        t.take_output(),
        b"\x1b]5522;type=read:status=EPERM:id=r\x1b\\"
    );
    t.clipboard_read_reply_error("r", ClipboardReadError::Eperm);
    assert_eq!(t.take_output(), b"");
}

/// OSC 52 の書き込みは `text/plain` のイベントになり、呼ぶ側が答えても何も出さないこと（`id` で
/// OSC 52 と見分ける共通側の振り分けを通す）。
#[test]
fn osc52_write_becomes_a_text_plain_clipboard_write() {
    let mut t = term();
    let ev = events(&mut t, "\x1b]52;c;aGVsbG8g5pel5pys\x07");
    let [Event::ClipboardWrite(w)] = ev.as_slice() else {
        panic!("expected one write, got {ev:?}");
    };
    assert_eq!(w.location, ClipboardLocation::Clipboard);
    assert_eq!(w.items, vec![text("hello 日本".as_bytes())]);
    let id = w.id.clone();
    t.clipboard_write_reply(&id, Ok(()));
    t.clipboard_write_reply(&id, Err(ClipboardWriteError::Enosys));
    assert_eq!(t.take_output(), b"");
}

/// OSC 52 の読み取りに、頼みと同じ場所と終わりの字で、`text/plain` の項目だけを入れて 1 度だけ答えること。
#[test]
fn osc52_read_is_answered_in_the_osc52_form() {
    let mut t = term();
    let ev = events(&mut t, "\x1b]52;c;?\x07");
    let [Event::ClipboardRead {
        id,
        location,
        request,
    }] = ev.as_slice()
    else {
        panic!("expected one read, got {ev:?}");
    };
    assert_eq!(*location, ClipboardLocation::Clipboard);
    assert_eq!(
        *request,
        ClipboardReadRequest::Mimes(vec!["text/plain".into()])
    );
    let id = id.clone();
    t.clipboard_read_reply_data(
        &id,
        &[
            ClipboardItem {
                mime: "image/png".into(),
                data: vec![1, 2],
            },
            ClipboardItem {
                mime: "text/plain;charset=utf-8".into(),
                data: b"ab".to_vec(),
            },
        ],
    );
    assert_eq!(t.take_output(), b"\x1b]52;c;YWI=\x07");
    t.clipboard_read_reply_data(&id, &[text(b"x")]);
    assert_eq!(t.take_output(), b"");
}

/// OSC 52 の読み取りを断った・失敗した・一覧で答えた・テキストが無いときは、どのメソッドでも中身の無い
/// OSC 52 の返事になること。扱わない場所の読み取りには、イベントを出さず端末が答えること。
#[test]
fn osc52_refused_or_empty_reads_get_an_empty_reply() {
    let mut t = term();
    for e in [
        ClipboardReadError::Eperm,
        ClipboardReadError::Ebusy,
        ClipboardReadError::Enosys,
    ] {
        let ev = events(&mut t, "\x1b]52;p;?\x1b\\");
        let [Event::ClipboardRead { id, location, .. }] = ev.as_slice() else {
            panic!("{ev:?}");
        };
        assert_eq!(*location, ClipboardLocation::Primary);
        let id = id.clone();
        t.clipboard_read_reply_error(&id, e);
        assert_eq!(t.take_output(), b"\x1b]52;p;\x1b\\");
    }
    let read_id = |t: &mut Terminal| match events(t, "\x1b]52;;?\x07").as_slice() {
        [Event::ClipboardRead { id, .. }] => id.clone(),
        other => panic!("{other:?}"),
    };
    let id = read_id(&mut t);
    t.clipboard_read_reply_data(&id, &[]);
    assert_eq!(t.take_output(), b"\x1b]52;c;\x07");
    let id = read_id(&mut t);
    t.clipboard_read_reply_types(&id, &["text/plain".into()]);
    assert_eq!(t.take_output(), b"\x1b]52;c;\x07");
    // cut buffer だけの読み取りは、イベントにせず中身の無い返事。
    assert!(events(&mut t, "\x1b]52;0;?\x07").is_empty());
    assert_eq!(t.take_output(), b"\x1b]52;0;\x07");
}

/// OSC 52 の読み取りを待っていても、OSC 5522 の `id` への答えは OSC 5522 の形のままであること。
#[test]
fn osc5522_replies_are_unchanged_while_an_osc52_read_waits() {
    let mut t = term();
    t.write(b"\x1b]52;c;?\x07\x1b]5522;type=read:id=r;Lg==\x1b\\");
    t.take_events();
    t.clipboard_read_reply_error("r", ClipboardReadError::Eperm);
    assert_eq!(
        t.take_output(),
        b"\x1b]5522;type=read:status=EPERM:id=r\x1b\\"
    );
}

/// 端末のリセット（RIS）で、組み立て中の書き込みと、答えを待つ読み取り・書き込みを捨てること。
#[test]
fn reset_drops_pending_writes_and_reads() {
    let mut t = term();
    let ev = events(
        &mut t,
        "\x1b]52;c;?\x07\x1b]5522;type=read:id=r;Lg==\x1b\\\
         \x1b]5522;type=write:id=w\x1b\\\x1b]5522;type=wdata\x1b\\\x1b]5522;type=write\x1b\\",
    );
    let [Event::ClipboardRead { id, .. }, _, _] = ev.as_slice() else {
        panic!("{ev:?}");
    };
    let id = id.clone();
    t.write(b"\x1bc");
    t.take_events();
    t.write(b"\x1b]5522;type=wdata\x1b\\");
    assert!(t.take_events().is_empty());
    t.clipboard_read_reply_data(&id, &[text(b"x")]);
    t.clipboard_read_reply_types("r", &[]);
    t.clipboard_write_reply("w", Ok(()));
    assert_eq!(t.take_output(), b"");
}

/// DECRQM がモード 5522（貼り付けのイベント）を知っていること。モードは端末の状態を通して見る。
#[test]
fn mode_5522_is_known_to_decrqm() {
    let mut t = term();
    t.write(b"\x1b[?5522$p");
    assert_eq!(t.take_output(), b"\x1b[?5522;2$y");
    t.write(b"\x1b[?5522h\x1b[?5522$p");
    assert!(t.modes().clipboard_paste_events);
    assert_eq!(t.take_output(), b"\x1b[?5522;1$y");
}

/// 呼ぶ側が登録した OSC 52・5522 は、組み立てずにそのまま転送する。登録の判断は端末の入口でするので、
/// クリップボードの型だけでは検査できない。
#[test]
fn registered_clipboard_oscs_are_forwarded_without_being_assembled() {
    let mut t = term();
    t.register_osc(5522);
    t.register_osc(52);
    let ev = events(
        &mut t,
        "\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime=YQ==;!!!!\x1b\\\x1b]52;c;?\x07",
    );
    assert_eq!(
        ev,
        vec![
            Event::Osc {
                ident: 5522,
                data: b"type=write".to_vec()
            },
            Event::Osc {
                ident: 5522,
                data: b"type=wdata:mime=YQ==;!!!!".to_vec()
            },
            Event::Osc {
                ident: 52,
                data: b"c;?".to_vec()
            },
        ]
    );
    // 組み立てていないので、不正な書き込みの返事（EINVAL）も出ない
    assert!(t.take_output().is_empty());
    // 終わりのパケットが来ても、書き込みは始まっていない
    assert_eq!(
        events(&mut t, "\x1b]5522;type=wdata\x1b\\").len(),
        1,
        "転送だけ"
    );
}

/// OSC 52 の読み取りは、端末が答えを待つものを 64 件まで覚え、超えたぶんは古いものから忘れる。読み取りの
/// イベントは上限にかかわらずすべて出す。OSC 52 の `id` に書き込みの返事を渡しても何も出さない。イベントから
/// 答えのメソッドまでを通して確かめるので、ここに置く（忘れる順は単体テストでも確かめる）。
#[test]
fn osc52_reads_waiting_for_an_answer_are_capped_at_64() {
    let mut t = term();
    let ids: Vec<String> = events(&mut t, &"\x1b]52;c;?\x07".repeat(65))
        .into_iter()
        .map(|e| match e {
            Event::ClipboardRead { id, .. } => id,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ids.len(), 65);
    // いちばん古いものは忘れた
    t.clipboard_read_reply_types(&ids[0], &[]);
    assert!(t.take_output().is_empty());
    t.clipboard_read_reply_types(&ids[1], &[]);
    assert_eq!(t.take_output(), b"\x1b]52;c;\x07");
    t.clipboard_write_reply(&ids[2], Err(ClipboardWriteError::Eperm));
    assert!(
        t.take_output().is_empty(),
        "OSC 52 には書き込みの返事が無い"
    );
}

/// OSC 5522 の読み取りも、答えを待つものは 64 件まで。超えた頼みはイベントにせず、その場で `EBUSY` を返す。
/// 1 つ答えれば、また受ける。書き込みは、答えない呼ぶ側にも届くように、64 件を超えてもイベントにする。
#[test]
fn osc5522_reads_over_the_waiting_limit_get_ebusy() {
    let mut t = term();
    let read = "\x1b]5522;type=read:id=r;Lg==\x1b\\";
    assert_eq!(events(&mut t, &read.repeat(64)).len(), 64);
    assert!(events(&mut t, read).is_empty());
    assert_eq!(
        t.take_output(),
        b"\x1b]5522;type=read:status=EBUSY:id=r\x1b\\"
    );
    t.clipboard_read_reply_error("r", ClipboardReadError::Eperm);
    assert_eq!(events(&mut t, read).len(), 1);
    let write = "\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata\x1b\\";
    assert_eq!(events(&mut t, &write.repeat(65)).len(), 65);
}

/// 端末が読む長さの上限（2 MiB）を超えた OSC 52 は、途中までを書き込みにせず、全部捨てる。`Pc` の長さで
/// base64 の切れ目が変わっても同じ。次の命令は読める。端末の読み取りの上限を通すのでここに置く。
#[test]
fn an_osc52_write_over_the_length_limit_is_dropped_whole() {
    let data = "QUJD".repeat(600 * 1024);
    for pc in ["", "c", "pc", "spc"] {
        let mut t = term();
        assert!(events(&mut t, &format!("\x1b]52;{pc};{data}\x07")).is_empty());
        let ev = events(&mut t, "\x1b]52;c;aGk=\x07");
        assert!(matches!(&ev[..], [Event::ClipboardWrite(w)] if w.items == [text(b"hi")]));
    }
}
