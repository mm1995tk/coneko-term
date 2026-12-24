//! xterm の OSC 52（`OSC 52 ; Pc ; Pd`）: 中身の読み取りと返事の書き出し、書き込みのイベント化と、
//! 答えを待つ読み取りの対応付け。
//!
//! 書き込みは 1 つのシーケンスでそろうので、状態を持たない。読み取りは、イベントに付けた `id` と、
//! 返事に要る `Pc` と終わりの字を、呼ぶ側が答えるまで覚えておく。返事の形は共通側（[`super`]）の
//! 説明を参照。

use std::io::Write as _;

use terminal_control_functions::kitty::clipboard::METADATA_END;
use terminal_control_functions::xterm::{self, OperatingSystemCommand as XtermOsc};

use super::{
    ClipboardItem, ClipboardLocation, ClipboardReadRequest, ClipboardWrite, Output, Reply,
    MAX_WRITE_BYTES,
};
use crate::support::base64;
use crate::vt::osc;
use crate::vt::osc::Terminator;

/// OSC 52 の中身（`Pc ; Pd`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection<'a> {
    /// `Pc`。字は `c` `p` `q` `s` `0`〜`7` だけと確かめてある。
    pub selection: &'a [u8],
    /// 読み書きする場所。`c` があるか `Pc` が空なら主のクリップボード、`c` が無くて `p` か `s` があれば
    /// primary selection。secondary selection（`q`）と cut buffer（`0`〜`7`）だけのときは `None`
    /// （扱わない）。
    pub location: Option<ClipboardLocation>,
    /// `Pd`。
    pub data: SelectionData<'a>,
}

impl<'a> Selection<'a> {
    /// 読み取りの返答に書く `Pc`。`Pc` が空なら `c`（主のクリップボードを読んだので）。
    pub fn reply_selection(&self) -> &'a [u8] {
        const CLIPBOARD: &[u8] = &[xterm::Selection::Clipboard as u8];
        if self.selection.is_empty() {
            CLIPBOARD
        } else {
            self.selection
        }
    }
}

/// OSC 52 の `Pd`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionData<'a> {
    /// `?`。読み取りの頼み。
    Query,
    /// 書き込むデータ（base64 のまま。[`crate::support::base64::decode_unpadded`] で戻す）。
    Write(&'a [u8]),
}

pub(super) fn selection(rest: &[u8]) -> Option<Selection<'_>> {
    let sep = rest.iter().position(|&b| b == METADATA_END)?;
    let (pc, pd) = (&rest[..sep], &rest[sep + 1..]);
    if !pc.iter().all(|&b| xterm::Selection::try_from(b).is_ok()) {
        return None;
    }
    let has = |s: xterm::Selection| pc.contains(&u8::from(s));
    let location = if pc.is_empty() || has(xterm::Selection::Clipboard) {
        Some(ClipboardLocation::Clipboard)
    } else if has(xterm::Selection::Primary) || has(xterm::Selection::Select) {
        Some(ClipboardLocation::Primary)
    } else {
        None
    };
    let data = if pd == [xterm::QUERY] {
        SelectionData::Query
    } else {
        SelectionData::Write(pd)
    };
    Some(Selection {
        selection: pc,
        location,
        data,
    })
}

/// OSC 52 の読み取りへの返事（`ESC ] 52 ; Pc ; base64`）を、`terminator` で終えて書く。
pub(super) fn write_selection_reply(
    out: &mut Vec<u8>,
    selection: &[u8],
    data: &[u8],
    terminator: Terminator,
) {
    osc::write_start(out);
    let _ = write!(out, "{}", u32::from(XtermOsc::ManipulateSelectionData));
    out.push(METADATA_END);
    out.extend_from_slice(selection);
    out.push(METADATA_END);
    out.extend_from_slice(base64::encode(data).as_bytes());
    terminator.write(out);
}

/// OSC 52 のイベントの `id` の頭。OSC 5522 の `id` には `:` が入らない（[`super::osc5522::clean_id`]）。
const OSC52_ID: &str = "osc52:";
/// 答えを待つ読み取りの数の上限。超えたら古いものを忘れる（その答えは出さない）。
pub(super) const MAX_READS: usize = 64;
const TEXT_PLAIN: &str = "text/plain";

/// `id` が OSC 52 のイベントに付けたものか。
pub(super) fn is_osc52_id(id: &str) -> bool {
    id.starts_with(OSC52_ID)
}

/// OSC 52 の状態: 答えを待つ読み取りと、`id` の通し番号。
#[derive(Debug, Default)]
pub(super) struct Osc52 {
    /// 答えを待つ読み取り（古い順）。
    reads: Vec<Read>,
    /// イベントに付けた `id` の通し番号。
    seq: u64,
}

/// 答えを待つ読み取り。
#[derive(Debug)]
struct Read {
    id: String,
    /// 返事に入れる `Pc`。
    selection: Vec<u8>,
    /// 頼みの終わりの字（返事も同じ字で終える）。
    terminator: Terminator,
}

impl Osc52 {
    /// 答えを待つ読み取りを忘れる。通し番号は続ける。
    pub(super) fn clear(&mut self) {
        self.reads.clear();
    }

    /// OSC 52 を 1 つ処理する。`terminator` は頼みの終わりの字。
    pub(super) fn command(&mut self, s: Selection<'_>, terminator: Terminator) -> Option<Output> {
        let data = match s.data {
            SelectionData::Query => return Some(self.read(&s, terminator)),
            SelectionData::Write(data) => data,
        };
        let location = s.location?;
        if data.len() / 4 * 3 > MAX_WRITE_BYTES {
            return None;
        }
        let data = base64::decode_unpadded(data)?;
        let id = self.next_id();
        Some(Output::Write {
            write: Box::new(ClipboardWrite {
                id,
                location,
                items: vec![ClipboardItem {
                    mime: TEXT_PLAIN.to_string(),
                    data,
                }],
            }),
            work: 0,
        })
    }

    /// 読み取り（`Pd` が `?`）。扱わない場所だけなら、その場で中身の無い返事にする。
    fn read(&mut self, s: &Selection<'_>, terminator: Terminator) -> Output {
        let selection = s.reply_selection().to_vec();
        let Some(location) = s.location else {
            return Output::Reply(Reply::Selection {
                selection,
                data: b"",
                terminator,
            });
        };
        let id = self.next_id();
        if self.reads.len() >= MAX_READS {
            self.reads.remove(0);
        }
        self.reads.push(Read {
            id: id.clone(),
            selection,
            terminator,
        });
        Output::Read {
            id,
            location,
            request: ClipboardReadRequest::Mimes(vec![TEXT_PLAIN.to_string()]),
        }
    }

    fn next_id(&mut self) -> String {
        self.seq += 1;
        format!("{OSC52_ID}{}", self.seq)
    }

    /// 答えを待つ読み取りを取り出し、`data` を入れた返事にする。待っていなければ `None`。
    pub(super) fn answer<'a>(&mut self, id: &str, data: &'a [u8]) -> Option<Reply<'a>> {
        let i = self.reads.iter().position(|r| r.id == id)?;
        let r = self.reads.remove(i);
        Some(Reply::Selection {
            selection: r.selection,
            data,
            terminator: r.terminator,
        })
    }

    /// `items` のうち `text/plain`（引数は問わない）の項目で答える。無ければ中身の無い返事。
    pub(super) fn answer_items<'a>(
        &mut self,
        id: &str,
        items: &'a [ClipboardItem],
    ) -> Option<Reply<'a>> {
        let text = items.iter().find(|i| {
            i.mime
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case(TEXT_PLAIN)
        });
        self.answer(id, text.map_or(&[][..], |i| &i.data))
    }
}

#[cfg(test)]
mod tests {
    //! OSC 52 の中身の読み取りと返事の書き出し、状態（[`Osc52`]）の単体テスト。
    //!
    //! `Pc` の読み方と返事のバイト列は、期待値をバイトのリテラルで書き、テストする側のコードから作らない。
    //! 状態は `Terminal` を通さず、型を直に動かして、出したイベントと返事を見る。シーケンスは仕様の形の
    //! 文字列から [`from_osc`](super::super::from_osc) で読む。ここでは、どの場所をイベントにするか・捨てるかと、
    //! 読み取りと答えの対応付けを見る。`Terminal` の入力から呼ぶ側の答えまでの流れは結合テスト
    //! （`tests/clipboard.rs`）に置く。

    use super::super::osc52::{write_selection_reply, Osc52, Selection, SelectionData, MAX_READS};

    /// 答え（[`Osc52::answer`] など）が書く返事。答えが無ければ空。
    fn written(reply: Option<Reply<'_>>) -> Vec<u8> {
        let mut out = Vec::new();
        if let Some(r) = reply {
            r.write(&mut out);
        }
        out
    }
    use super::super::osc5522::clean_id;
    use super::super::*;

    /// `52;` に続く文字列を、終わりの字 `terminator` の 1 つのシーケンスとして渡す。
    fn send(c: &mut Osc52, body: &str, terminator: Terminator) -> Option<Output> {
        let data = format!("52;{body}");
        let command = from_osc(data.as_bytes(), terminator).expect("OSC 52");
        match command.request() {
            Some(Request::Selection(s)) => c.command(s, command.terminator()),
            None => None,
            Some(other) => panic!("OSC 52 として読めない: {other:?}"),
        }
    }

    /// 読み取りを頼み、イベントに付いた `id` を返す。
    fn read(c: &mut Osc52, body: &str, terminator: Terminator) -> String {
        match send(c, body, terminator) {
            Some(Output::Read { id, .. }) => id,
            other => panic!("expected a read, got {other:?}"),
        }
    }

    #[test]
    fn write_selection_and_padding() {
        let mut c = Osc52::default();
        let mut loc = |s: &str| match send(&mut c, s, Terminator::Bel) {
            Some(Output::Write { write: w, work }) => {
                assert_eq!(work, 0);
                assert_eq!(w.items.len(), 1);
                assert_eq!(w.items[0].mime, "text/plain");
                Some((w.location, w.items[0].data.clone()))
            }
            None => None,
            other => panic!("{other:?}"),
        };
        // `Pc` が空でも主のクリップボード。
        assert_eq!(
            loc(";YWI="),
            Some((ClipboardLocation::Clipboard, b"ab".to_vec()))
        );
        assert_eq!(
            loc("sc;YQ==").map(|l| l.0),
            Some(ClipboardLocation::Clipboard)
        );
        assert_eq!(loc("p;YQ==").map(|l| l.0), Some(ClipboardLocation::Primary));
        assert_eq!(loc("s;YQ==").map(|l| l.0), Some(ClipboardLocation::Primary));
        // `q`（secondary selection）が混ざっても、`c` があれば主のクリップボード。
        assert_eq!(
            loc("cq;YQ==").map(|l| l.0),
            Some(ClipboardLocation::Clipboard)
        );
        // 詰め物を省いた base64 も受ける。
        assert_eq!(
            loc("c;YWI"),
            Some((ClipboardLocation::Clipboard, b"ab".to_vec()))
        );
        // secondary selection・cut buffer だけ・知らない字・読めない base64 は捨てる。
        for bad in ["0;YQ==", "q;YQ==", "x;YQ==", "c;Y", "c;!!!!"] {
            assert_eq!(loc(bad), None, "{bad}");
        }
    }

    #[test]
    fn ids_are_numbered_and_marked() {
        let mut c = Osc52::default();
        let a = read(&mut c, "c;?", Terminator::Bel);
        let b = read(&mut c, "c;?", Terminator::Bel);
        assert_ne!(a, b);
        assert!(osc52::is_osc52_id(&a) && osc52::is_osc52_id(&b));
        // OSC 5522 の `id` には `:` が入らないので、OSC 52 のものと見なさない。
        assert!(!osc52::is_osc52_id(&clean_id("osc52:1")));
    }

    #[test]
    fn a_read_is_answered_once_with_its_selection_and_terminator() {
        let mut c = Osc52::default();
        let bel = read(&mut c, "c;?", Terminator::Bel);
        let st = read(&mut c, "p;?", Terminator::St);
        // 答える順は頼みの順でなくてよい。
        assert_eq!(written(c.answer(&st, b"x")), b"\x1b]52;p;eA==\x1b\\");
        assert_eq!(written(c.answer(&bel, b"ab")), b"\x1b]52;c;YWI=\x07");
        // 2 度目の答えと、知らない `id` には何も出さない。
        assert_eq!(written(c.answer(&bel, b"ab")), b"");
        assert_eq!(written(c.answer("osc52:999", b"ab")), b"");
    }

    #[test]
    fn answer_items_picks_text_plain() {
        let mut c = Osc52::default();
        let id = read(&mut c, "c;?", Terminator::Bel);
        let out = written(c.answer_items(
            &id,
            &[
                ClipboardItem {
                    mime: "image/png".into(),
                    data: vec![1, 2],
                },
                ClipboardItem {
                    mime: " Text/Plain ; charset=utf-8".into(),
                    data: b"ab".to_vec(),
                },
            ],
        ));
        assert_eq!(out, b"\x1b]52;c;YWI=\x07");
        // `text/plain` が無ければ中身の無い返事。
        let id = read(&mut c, "c;?", Terminator::Bel);
        assert_eq!(written(c.answer_items(&id, &[])), b"\x1b]52;c;\x07");
    }

    #[test]
    fn a_read_of_an_unhandled_selection_is_answered_at_once() {
        let mut c = Osc52::default();
        let reply = |c: &mut Osc52, body, terminator| match send(c, body, terminator) {
            Some(Output::Reply(r)) => written(Some(r)),
            other => panic!("expected a reply, got {other:?}"),
        };
        assert_eq!(reply(&mut c, "0;?", Terminator::Bel), b"\x1b]52;0;\x07");
        assert_eq!(reply(&mut c, "q;?", Terminator::St), b"\x1b]52;q;\x1b\\");
    }

    #[test]
    fn the_oldest_read_is_forgotten_past_the_limit() {
        let mut c = Osc52::default();
        let first = read(&mut c, "c;?", Terminator::Bel);
        let second = read(&mut c, "c;?", Terminator::Bel);
        for _ in 1..MAX_READS {
            read(&mut c, "c;?", Terminator::Bel);
        }
        assert_eq!(written(c.answer(&first, b"")), b"");
        assert_eq!(written(c.answer(&second, b"")), b"\x1b]52;c;\x07");
    }

    #[test]
    fn clear_forgets_the_reads() {
        let mut c = Osc52::default();
        let id = read(&mut c, "c;?", Terminator::Bel);
        c.clear();
        assert_eq!(written(c.answer(&id, b"x")), b"");
        // 通し番号は続くので、前の `id` に答えが混ざらない。
        assert_ne!(read(&mut c, "c;?", Terminator::Bel), id);
    }

    fn request(data: &[u8]) -> Option<Request<'_>> {
        from_osc(data, Terminator::St)
            .expect("52 か 5522")
            .request()
    }

    fn sel(data: &[u8]) -> Selection<'_> {
        match request(data) {
            Some(Request::Selection(s)) => s,
            other => panic!("{other:?}"),
        }
    }

    fn out(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut v = Vec::new();
        f(&mut v);
        v
    }

    #[test]
    fn selection_locations() {
        let s = sel(b"52;c;?");
        assert_eq!(s.selection, b"c");
        assert_eq!(s.location, Some(ClipboardLocation::Clipboard));
        assert_eq!(s.data, SelectionData::Query);
        assert_eq!(s.reply_selection(), b"c");
        let s = sel(b"52;;aGk=");
        assert_eq!(s.location, Some(ClipboardLocation::Clipboard));
        assert_eq!(s.data, SelectionData::Write(b"aGk="));
        assert_eq!(s.reply_selection(), b"c");
        assert_eq!(sel(b"52;pc;?").location, Some(ClipboardLocation::Clipboard));
        assert_eq!(sel(b"52;p;?").location, Some(ClipboardLocation::Primary));
        assert_eq!(sel(b"52;s0;?").location, Some(ClipboardLocation::Primary));
        assert_eq!(sel(b"52;s0;?").reply_selection(), b"s0");
        assert_eq!(sel(b"52;q;?").location, None);
        assert_eq!(sel(b"52;01234567;?").location, None);
        // `?` のほかに字があれば書き込み
        assert_eq!(sel(b"52;c;??").data, SelectionData::Write(b"??"));
        assert_eq!(sel(b"52;c;").data, SelectionData::Write(b""));
    }

    #[test]
    fn selection_rejections() {
        assert_eq!(request(b"52;c"), None);
        assert_eq!(request(b"52;"), None);
        assert_eq!(request(b"52;x;?"), None);
        assert_eq!(request(b"52;c8;?"), None);
        assert_eq!(request(b"52;C;?"), None);
    }

    #[test]
    fn selection_reply() {
        assert_eq!(
            out(|o| write_selection_reply(o, b"c", b"hi", Terminator::Bel)),
            b"\x1b]52;c;aGk=\x07"
        );
        assert_eq!(
            out(|o| write_selection_reply(o, b"p", b"", Terminator::St)),
            b"\x1b]52;p;\x1b\\"
        );
    }
}
