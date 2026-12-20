//! ECMA-48 の制御文字と端末拡張の識別子を公開 API で組み合わせ、固定のバイト列と照合する。

use terminal_control_functions::ecma48::{CsiKey, C0, C1};
use terminal_control_functions::kitty::{
    clipboard, colour, dnd, file_transfer, keyboard, multi_cursor, notification, pointer_shape,
    text_sizing, ControlSequence, OperatingSystemCommand as K, Report,
};
use terminal_control_functions::rex;

#[derive(Default)]
struct Buf(Vec<u8>);

impl Buf {
    fn byte(&mut self, b: u8) -> &mut Self {
        self.0.push(b);
        self
    }

    fn bytes(&mut self, bs: &[u8]) -> &mut Self {
        self.0.extend_from_slice(bs);
        self
    }

    fn str(&mut self, s: &str) -> &mut Self {
        self.bytes(s.as_bytes())
    }

    fn number(&mut self, n: u32) -> &mut Self {
        self.str(&n.to_string())
    }

    /// `CSI` と私用の印。パラメーターはこのあと書き、[`Buf::csi_end`] で閉じる。
    fn csi(&mut self, key: CsiKey) -> &mut Self {
        self.byte(u8::from(C0::Esc)).byte(b'[');
        if let Some(marker) = key.private_marker {
            self.byte(marker);
        }
        self
    }

    /// 中間バイトと終端バイト。
    fn csi_end(&mut self, key: CsiKey) -> &mut Self {
        if let Some(intermediate) = key.intermediate {
            self.byte(intermediate);
        }
        self.byte(key.final_byte)
    }

    /// `OSC 番号`。本文はこのあと書く。
    fn osc(&mut self, number: u32) -> &mut Self {
        self.byte(u8::from(C0::Esc))
            .byte(C1::Osc.esc_final())
            .number(number)
    }

    fn st(&mut self) -> &mut Self {
        self.byte(u8::from(C0::Esc)).byte(C1::St.esc_final())
    }

    fn bel(&mut self) -> &mut Self {
        self.byte(u8::from(C0::Bel))
    }

    fn get(&self) -> &[u8] {
        &self.0
    }
}

// キーボード設定と入力報告の CSI で、修飾キーやイベント番号が正しい欄に入ることを確かめる。
#[test]
fn keyboard_sequences() {
    let push = ControlSequence::PushKeyboardFlags.key();
    let mut b = Buf::default();
    b.csi(push)
        .number(keyboard::DISAMBIGUATE_ESCAPE_CODES)
        .csi_end(push);
    assert_eq!(b.get(), b"\x1b[>1u");

    let mut b = Buf::default();
    b.csi(push).number(0).csi_end(push);
    assert_eq!(b.get(), b"\x1b[>0u");

    let pop = ControlSequence::PopKeyboardFlags.key();
    let mut b = Buf::default();
    b.csi(pop).number(2).csi_end(pop);
    assert_eq!(b.get(), b"\x1b[<2u");

    let set = ControlSequence::SetKeyboardFlags.key();
    let mut b = Buf::default();
    b.csi(set)
        .number(0)
        .byte(keyboard::FIELD_SEPARATOR)
        .number(u32::from(keyboard::SetMode::Replace))
        .csi_end(set);
    assert_eq!(b.get(), b"\x1b[=0;1u");

    let all = keyboard::DISAMBIGUATE_ESCAPE_CODES
        | keyboard::REPORT_EVENT_TYPES
        | keyboard::REPORT_ALTERNATE_KEYS
        | keyboard::REPORT_ALL_KEYS_AS_ESCAPE_CODES
        | keyboard::REPORT_ASSOCIATED_TEXT;
    let mut b = Buf::default();
    b.csi(set)
        .number(all)
        .byte(keyboard::FIELD_SEPARATOR)
        .number(u32::from(keyboard::SetMode::Reset))
        .csi_end(set);
    assert_eq!(b.get(), b"\x1b[=31;3u");

    // 問い合わせと、その返答（同じキー）。
    let query = ControlSequence::QueryKeyboardFlags.key();
    let mut b = Buf::default();
    b.csi(query).csi_end(query);
    assert_eq!(b.get(), b"\x1b[?u");
    let mut b = Buf::default();
    b.csi(query).number(0).csi_end(query);
    assert_eq!(b.get(), b"\x1b[?0u");

    // キーの報告: `a`（97）を ctrl で離した。
    let report = Report::Key.key();
    let mut b = Buf::default();
    b.csi(report)
        .number(97)
        .byte(keyboard::FIELD_SEPARATOR)
        .number(keyboard::MODIFIER_CTRL + keyboard::MODIFIER_OFFSET)
        .byte(keyboard::SUBFIELD_SEPARATOR)
        .number(u32::from(keyboard::EventType::Release))
        .csi_end(report);
    assert_eq!(b.get(), b"\x1b[97;5:3u");
}

// カーソル追加とスクロール取り消しの CSI で、私用の印と中間バイトの位置を確かめる。
#[test]
fn screen_sequences() {
    let unscroll = ControlSequence::Unscroll.key();
    let mut b = Buf::default();
    b.csi(unscroll).number(3).csi_end(unscroll);
    assert_eq!(b.get(), b"\x1b[3+T");

    let cursors = ControlSequence::MultipleCursors.key();
    // 対応の問い合わせ。
    let mut b = Buf::default();
    b.csi(cursors).csi_end(cursors);
    assert_eq!(b.get(), b"\x1b[> q");

    // `y:x` の組のカーソルを消す。
    let mut b = Buf::default();
    b.csi(cursors)
        .number(u32::from(multi_cursor::Command::Remove))
        .byte(multi_cursor::FIELD_SEPARATOR)
        .number(u32::from(multi_cursor::CoordinateType::Points))
        .byte(multi_cursor::SUBFIELD_SEPARATOR)
        .number(1)
        .byte(multi_cursor::SUBFIELD_SEPARATOR)
        .number(2)
        .csi_end(cursors);
    assert_eq!(b.get(), b"\x1b[>0;2:1:2 q");

    // 画面全体の四角に縦棒のカーソルを置く。
    let mut b = Buf::default();
    b.csi(cursors)
        .number(u32::from(multi_cursor::Command::Beam))
        .byte(multi_cursor::FIELD_SEPARATOR)
        .number(u32::from(multi_cursor::CoordinateType::Rectangles))
        .csi_end(cursors);
    assert_eq!(b.get(), b"\x1b[>2;4 q");

    // 置いたカーソルの問い合わせへの返答。
    let mut b = Buf::default();
    b.csi(cursors)
        .number(u32::from(multi_cursor::Command::QueryCursors))
        .byte(multi_cursor::FIELD_SEPARATOR)
        .number(u32::from(multi_cursor::Command::FollowMain))
        .byte(multi_cursor::SUBFIELD_SEPARATOR)
        .number(u32::from(multi_cursor::CoordinateType::Points))
        .byte(multi_cursor::SUBFIELD_SEPARATOR)
        .number(4)
        .byte(multi_cursor::SUBFIELD_SEPARATOR)
        .number(5)
        .csi_end(cursors);
    assert_eq!(b.get(), b"\x1b[>100;29:2:4:5 q");

    // 色の問い合わせへの返答。
    let mut b = Buf::default();
    b.csi(cursors)
        .number(u32::from(multi_cursor::Command::QueryColours))
        .byte(multi_cursor::FIELD_SEPARATOR)
        .number(u32::from(multi_cursor::Command::TextColour))
        .byte(multi_cursor::SUBFIELD_SEPARATOR)
        .number(u32::from(multi_cursor::ColourSpace::Special))
        .byte(multi_cursor::FIELD_SEPARATOR)
        .number(u32::from(multi_cursor::Command::CursorColour))
        .byte(multi_cursor::SUBFIELD_SEPARATOR)
        .number(u32::from(multi_cursor::ColourSpace::Indexed))
        .byte(multi_cursor::SUBFIELD_SEPARATOR)
        .number(3)
        .csi_end(cursors);
    assert_eq!(b.get(), b"\x1b[>101;30:1;40:5:3 q");
}

// 拡張ごとの OSC 番号と本文の区切りを組み合わせ、BEL と ST で終わる列を確かめる。
#[test]
fn osc_sequences() {
    // OSC 21。
    let mut b = Buf::default();
    b.osc(u32::from(K::ColourControl))
        .byte(colour::KEY_SEPARATOR)
        .str(colour::NamedColourKey::Foreground.name())
        .byte(colour::KEY_VALUE_SEPARATOR)
        .byte(colour::QUERY)
        .byte(colour::KEY_SEPARATOR)
        .number(4)
        .byte(colour::KEY_VALUE_SEPARATOR)
        .byte(colour::QUERY)
        .st();
    assert_eq!(b.get(), b"\x1b]21;foreground=?;4=?\x1b\\");

    // OSC 22。
    let mut b = Buf::default();
    b.osc(u32::from(K::PointerShape))
        .byte(b';')
        .byte(u8::from(pointer_shape::Operation::Set))
        .str(pointer_shape::Shape::Crosshair.name())
        .bel();
    assert_eq!(b.get(), b"\x1b]22;=crosshair\x07");
    let mut b = Buf::default();
    b.osc(u32::from(K::PointerShape))
        .byte(b';')
        .byte(u8::from(pointer_shape::Operation::Query))
        .str(pointer_shape::Shape::Pointer.name())
        .byte(pointer_shape::NAME_SEPARATOR)
        .str(pointer_shape::QueryName::Current.name())
        .st();
    assert_eq!(b.get(), b"\x1b]22;?pointer,__current__\x1b\\");
    let mut b = Buf::default();
    b.osc(u32::from(K::PointerShape))
        .byte(b';')
        .byte(u8::from(pointer_shape::Support::Supported))
        .byte(pointer_shape::NAME_SEPARATOR)
        .str(pointer_shape::NO_SHAPE)
        .st();
    assert_eq!(b.get(), b"\x1b]22;1,0\x1b\\");

    // OSC 66。
    let mut b = Buf::default();
    b.osc(u32::from(K::TextSizing))
        .byte(text_sizing::METADATA_END)
        .byte(u8::from(text_sizing::MetadataKey::Scale))
        .byte(text_sizing::KEY_VALUE_SEPARATOR)
        .number(2)
        .byte(text_sizing::KEY_SEPARATOR)
        .byte(u8::from(text_sizing::MetadataKey::VerticalAlignment))
        .byte(text_sizing::KEY_VALUE_SEPARATOR)
        .number(u32::from(text_sizing::VerticalAlignment::Centre))
        .byte(text_sizing::METADATA_END)
        .byte(b'a')
        .bel();
    assert_eq!(b.get(), b"\x1b]66;s=2:v=2;a\x07");

    // OSC 72。
    let mut b = Buf::default();
    b.osc(u32::from(K::DragAndDrop))
        .byte(dnd::METADATA_END)
        .byte(u8::from(dnd::MetadataKey::EventType))
        .byte(dnd::KEY_VALUE_SEPARATOR)
        .byte(u8::from(dnd::EventType::AcceptDrops))
        .byte(dnd::KEY_SEPARATOR)
        .byte(u8::from(dnd::MetadataKey::Operation))
        .byte(dnd::KEY_VALUE_SEPARATOR)
        .number(u32::from(dnd::DropOperation::Copy))
        .byte(dnd::METADATA_END)
        .str("text/plain")
        .byte(dnd::MIME_SEPARATOR)
        .str("text/uri-list")
        .st();
    assert_eq!(b.get(), b"\x1b]72;t=a:o=1;text/plain text/uri-list\x1b\\");

    // OSC 99。
    let mut b = Buf::default();
    b.osc(u32::from(K::Notification))
        .byte(notification::METADATA_END)
        .byte(u8::from(notification::MetadataKey::Identifier))
        .byte(notification::KEY_VALUE_SEPARATOR)
        .number(1)
        .byte(notification::KEY_SEPARATOR)
        .byte(u8::from(notification::MetadataKey::PayloadType))
        .byte(notification::KEY_VALUE_SEPARATOR)
        .str(notification::PayloadType::Title.name())
        .byte(notification::METADATA_END)
        .str("hi")
        .st();
    assert_eq!(b.get(), b"\x1b]99;i=1:p=title;hi\x1b\\");
    let mut b = Buf::default();
    b.osc(u32::from(K::Notification))
        .byte(notification::METADATA_END)
        .byte(u8::from(notification::MetadataKey::Actions))
        .byte(notification::KEY_VALUE_SEPARATOR)
        .str(notification::Action::Report.name())
        .byte(notification::LIST_SEPARATOR)
        .byte(notification::ACTION_DISABLE)
        .str(notification::Action::Focus.name())
        .byte(notification::KEY_SEPARATOR)
        .byte(u8::from(notification::MetadataKey::Done))
        .byte(notification::KEY_VALUE_SEPARATOR)
        .number(u32::from(notification::Done::Incomplete))
        .byte(notification::METADATA_END)
        .str("x")
        .st();
    assert_eq!(b.get(), b"\x1b]99;a=report,-focus:d=0;x\x1b\\");
    let mut b = Buf::default();
    b.osc(u32::from(K::Notification))
        .byte(notification::METADATA_END)
        .byte(u8::from(notification::MetadataKey::Identifier))
        .byte(notification::KEY_VALUE_SEPARATOR)
        .str("n")
        .byte(notification::KEY_SEPARATOR)
        .byte(u8::from(notification::MetadataKey::PayloadType))
        .byte(notification::KEY_VALUE_SEPARATOR)
        .str(notification::PayloadType::Close.name())
        .byte(notification::METADATA_END)
        .str(notification::UNTRACKED)
        .st();
    assert_eq!(b.get(), b"\x1b]99;i=n:p=close;untracked\x1b\\");

    // OSC 5113。
    let mut b = Buf::default();
    b.osc(u32::from(K::FileTransfer))
        .byte(file_transfer::KEY_SEPARATOR)
        .str(file_transfer::Key::Action.name())
        .byte(file_transfer::KEY_VALUE_SEPARATOR)
        .str(file_transfer::Action::Send.name())
        .byte(file_transfer::KEY_SEPARATOR)
        .str(file_transfer::Key::Id.name())
        .byte(file_transfer::KEY_VALUE_SEPARATOR)
        .str("test")
        .byte(file_transfer::KEY_SEPARATOR)
        .str(file_transfer::Key::Size.name())
        .byte(file_transfer::KEY_VALUE_SEPARATOR)
        .number(3)
        .st();
    assert_eq!(b.get(), b"\x1b]5113;ac=send;id=test;sz=3\x1b\\");

    // OSC 5522。
    let mut b = Buf::default();
    b.osc(u32::from(K::Clipboard))
        .byte(clipboard::METADATA_END)
        .str(clipboard::MetadataKey::Type.name())
        .byte(clipboard::KEY_VALUE_SEPARATOR)
        .str(clipboard::Type::Read.name())
        .byte(clipboard::KEY_SEPARATOR)
        .str(clipboard::MetadataKey::Location.name())
        .byte(clipboard::KEY_VALUE_SEPARATOR)
        .str(clipboard::Location::Primary.name())
        .byte(clipboard::METADATA_END)
        .str("dGV4dC9wbGFpbg==")
        .st();
    assert_eq!(
        b.get(),
        b"\x1b]5522;type=read:loc=primary;dGV4dC9wbGFpbg==\x1b\\"
    );
    let mut b = Buf::default();
    b.osc(u32::from(K::Clipboard))
        .byte(clipboard::METADATA_END)
        .str(clipboard::MetadataKey::Type.name())
        .byte(clipboard::KEY_VALUE_SEPARATOR)
        .str(clipboard::Type::Write.name())
        .byte(clipboard::KEY_SEPARATOR)
        .str(clipboard::MetadataKey::Status.name())
        .byte(clipboard::KEY_VALUE_SEPARATOR)
        .str(clipboard::Status::Done.name())
        .st();
    assert_eq!(b.get(), b"\x1b]5522;type=write:status=DONE\x1b\\");

    // OSC 30001・30101（本文なし）。
    let mut b = Buf::default();
    b.osc(u32::from(K::PushColours)).bel();
    assert_eq!(b.get(), b"\x1b]30001\x07");
    let mut b = Buf::default();
    b.osc(u32::from(K::PopColours)).st();
    assert_eq!(b.get(), b"\x1b]30101\x1b\\");
}

// Rex の状態報告と問い合わせで、OSC の終端と本文中の各区切りを組み合わせて確認する。
#[test]
fn program_status_sequences() {
    let p = u32::from(rex::OperatingSystemCommand::ProgramStatus);
    let mut b = Buf::default();
    b.osc(p)
        .byte(b';')
        .str(rex::Key::State.name())
        .byte(rex::KEY_VALUE_SEPARATOR)
        .str(rex::State::Working.name())
        .byte(rex::KEY_SEPARATOR)
        .str(rex::Key::App.name())
        .byte(rex::KEY_VALUE_SEPARATOR)
        .str("rsync")
        .byte(rex::KEY_SEPARATOR)
        .str(rex::Key::Progress.name())
        .byte(rex::KEY_VALUE_SEPARATOR)
        .number(40)
        .byte(rex::KEY_SEPARATOR)
        .str(rex::Key::Id.name())
        .byte(rex::KEY_VALUE_SEPARATOR)
        .str("a")
        .byte(rex::ID_SEGMENT_SEPARATOR)
        .str("b")
        .st();
    assert_eq!(
        b.get(),
        b"\x1b]7501;state=working:app=rsync:progress=40:id=a/b\x1b\\"
    );
    let mut b = Buf::default();
    b.osc(p)
        .byte(b';')
        .byte(rex::QUERY)
        .byte(rex::KEY_SEPARATOR)
        .str(rex::ReplyKey::Kinds.name())
        .byte(rex::KEY_VALUE_SEPARATOR)
        .str(rex::Kind::Permission.name())
        .byte(rex::LIST_SEPARATOR)
        .str(rex::Kind::Auth.name())
        .st();
    assert_eq!(b.get(), b"\x1b]7501;?:kinds=permission,auth\x1b\\");
}

// OSC 72 のイベントごとに、座標や状態を示すキーと値が期待する列になることを確かめる。
#[test]
fn dnd_sequences() {
    /// `OSC 72 ; t=字` まで。
    fn start(b: &mut Buf, event: dnd::EventType) {
        b.osc(u32::from(K::DragAndDrop))
            .byte(dnd::METADATA_END)
            .byte(u8::from(dnd::MetadataKey::EventType))
            .byte(dnd::KEY_VALUE_SEPARATOR)
            .byte(u8::from(event));
    }
    /// `:キー=数`。
    fn key(b: &mut Buf, key: dnd::MetadataKey, value: i32) {
        b.byte(dnd::KEY_SEPARATOR)
            .byte(u8::from(key))
            .byte(dnd::KEY_VALUE_SEPARATOR);
        if value < 0 {
            b.byte(b'-');
        }
        b.number(value.unsigned_abs());
    }

    // ドラッグが受け取られた（MIME の種類の 0 番）。
    let mut b = Buf::default();
    start(&mut b, dnd::EventType::OfferEvent);
    key(
        &mut b,
        dnd::MetadataKey::X,
        u32::from(dnd::OfferEvent::Accepted) as i32,
    );
    key(&mut b, dnd::MetadataKey::Y, 0);
    b.st();
    assert_eq!(b.get(), b"\x1b]72;t=e:x=1:y=0\x1b\\");

    // 使う人がやめて、ドラッグが終わった。
    let mut b = Buf::default();
    start(&mut b, dnd::EventType::OfferEvent);
    key(
        &mut b,
        dnd::MetadataKey::X,
        u32::from(dnd::OfferEvent::Finished) as i32,
    );
    key(
        &mut b,
        dnd::MetadataKey::Y,
        u32::from(dnd::FinishOutcome::Canceled) as i32,
    );
    b.st();
    assert_eq!(b.get(), b"\x1b]72;t=e:x=4:y=1\x1b\\");

    // ドラッグを申し出られるようにする（ペイロードは版の付いた機械の ID）。
    let mut b = Buf::default();
    start(&mut b, dnd::EventType::Offer);
    key(
        &mut b,
        dnd::MetadataKey::X,
        u32::from(dnd::OfferSwitch::Enable) as i32,
    );
    b.byte(dnd::METADATA_END)
        .str(dnd::MACHINE_ID_VERSION)
        .byte(dnd::MACHINE_ID_VERSION_SEPARATOR)
        .str("ab12")
        .st();
    assert_eq!(b.get(), b"\x1b]72;t=o:x=1;1:ab12\x1b\\");

    // 機械の ID だけを渡すパケット。
    let mut b = Buf::default();
    start(&mut b, dnd::EventType::AcceptDrops);
    key(&mut b, dnd::MetadataKey::X, dnd::ACCEPT_MACHINE_ID_X);
    b.byte(dnd::METADATA_END).str("1:ab12").st();
    assert_eq!(b.get(), b"\x1b]72;t=a:x=1;1:ab12\x1b\\");

    // ドラッグを始められた返答と、ドラッグ全体をやめる知らせ。
    let mut b = Buf::default();
    start(&mut b, dnd::EventType::OfferError);
    b.byte(dnd::METADATA_END).str(dnd::STATUS_OK).st();
    assert_eq!(b.get(), b"\x1b]72;t=E;OK\x1b\\");
    let mut b = Buf::default();
    start(&mut b, dnd::EventType::OfferError);
    key(&mut b, dnd::MetadataKey::Y, dnd::CANCEL_DRAG_Y);
    b.st();
    assert_eq!(b.get(), b"\x1b]72;t=E:y=-1\x1b\\");

    // 分からない誤りと説明。
    let mut b = Buf::default();
    start(&mut b, dnd::EventType::RequestError);
    b.byte(dnd::METADATA_END)
        .str(dnd::ERROR_UNKNOWN)
        .byte(dnd::ERROR_SEPARATOR)
        .str("bad")
        .st();
    assert_eq!(b.get(), b"\x1b]72;t=R;EUNKNOWN:bad\x1b\\");

    // ドラッグが窓から出た。
    let mut b = Buf::default();
    start(&mut b, dnd::EventType::DropMove);
    key(&mut b, dnd::MetadataKey::X, dnd::LEFT_WINDOW);
    key(&mut b, dnd::MetadataKey::Y, dnd::LEFT_WINDOW);
    b.st();
    assert_eq!(b.get(), b"\x1b]72;t=m:x=-1:y=-1\x1b\\");

    // 遠くの機械へのドラッグの項目: ディレクトリ（ハンドル 2）の中身の一覧は NUL で区切る。
    let mut b = Buf::default();
    start(&mut b, dnd::EventType::RemoteData);
    key(&mut b, dnd::MetadataKey::X, 1);
    key(&mut b, dnd::MetadataKey::PixelX, 2);
    b.byte(dnd::METADATA_END)
        .str("a")
        .byte(dnd::ENTRY_SEPARATOR)
        .str("b")
        .st();
    assert_eq!(b.get(), b"\x1b]72;t=k:x=1:X=2;a\x00b\x1b\\");
    assert!(![dnd::ENTRY_FILE, dnd::ENTRY_SYMLINK].contains(&2));
}

// 複数の拡張で同じ文字や番号を使う場合に、機能ごとの解釈を混同しないことを確かめる。
#[test]
fn same_value_in_different_contexts() {
    use terminal_control_functions::{t416, xterm};
    // `CSI > SP q` は追加のカーソルで、`CSI SP q`（DECSCUSR）と `CSI > q`（XTVERSION）は kitty ではない。
    assert_eq!(
        ControlSequence::from_key(CsiKey::new(None, Some(b' '), b'q')),
        None
    );
    assert_eq!(
        ControlSequence::from_key(CsiKey::new(Some(b'>'), None, b'q')),
        None
    );
    // `CSI + T` は unscroll で、`CSI T`（SD）ではない。
    assert_eq!(
        ControlSequence::from_key(CsiKey::new(None, None, b'T')),
        None
    );
    // 色の種類の 2・5 は SGR の色の指定と同じだが、0・1 は追加のカーソルにしかない。
    assert_eq!(
        t416::ColourSpecification::try_from(2),
        Ok(t416::ColourSpecification::Direct)
    );
    assert_eq!(
        multi_cursor::ColourSpace::try_from(1),
        Ok(multi_cursor::ColourSpace::Special)
    );
    // 52 は xterm の OSC で、kitty の番号ではない。5522 は kitty の OSC で、xterm の番号ではない。
    assert_eq!(K::try_from(52), Err(52));
    assert_eq!(xterm::OperatingSystemCommand::try_from(5522), Err(5522));
    // 7501 は Rex の番号で、kitty の番号ではない。
    assert_eq!(K::try_from(7501), Err(7501));
    // o はドラッグ操作と通知の表示条件で意味が変わる。
    assert_eq!(
        dnd::MetadataKey::try_from(b'o'),
        Ok(dnd::MetadataKey::Operation)
    );
    assert_eq!(
        notification::MetadataKey::try_from(b'o'),
        Ok(notification::MetadataKey::Occasion)
    );
    // `d` は通知では塊の終わりの印、text sizing では分母、drag and drop にはない。
    assert_eq!(
        notification::MetadataKey::try_from(b'd'),
        Ok(notification::MetadataKey::Done)
    );
    assert_eq!(
        text_sizing::MetadataKey::try_from(b'd'),
        Ok(text_sizing::MetadataKey::Denominator)
    );
    assert_eq!(dnd::MetadataKey::try_from(b'd'), Err(b'd'));
    // `OK` はクリップボードと file transfer の両方にあるが、`DONE` はクリップボードだけ。
    assert_eq!(
        clipboard::Status::try_from(b"OK".as_slice()),
        Ok(clipboard::Status::Ok)
    );
    assert_eq!(
        file_transfer::Status::try_from(b"OK".as_slice()),
        Ok(file_transfer::Status::Ok)
    );
    assert_eq!(
        file_transfer::Status::try_from(b"DONE".as_slice()),
        Err(b"DONE".as_slice())
    );
    // `?` は通知ではペイロードの種類で、OSC 21 と OSC 22 と OSC 7501 では問い合わせの字。
    assert_eq!(
        notification::PayloadType::try_from(b"?".as_slice()),
        Ok(notification::PayloadType::Query)
    );
    assert_eq!(colour::QUERY, b'?');
    assert_eq!(u8::from(pointer_shape::Operation::Query), b'?');
    assert_eq!(rex::QUERY, b'?');
}
