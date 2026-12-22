//! xterm の OSC 52（`OSC 52 ; Pc ; Pd`）の、書き込みのイベント化と、答えを待つ読み取りの対応付け。
//!
//! 書き込みは 1 つのシーケンスでそろうので、状態を持たない。読み取りは、イベントに付けた `id` と、
//! 返事に要る `Pc` と終わりの字を、呼ぶ側が答えるまで覚えておく。返事の形は共通側（[`super`]）の
//! 説明を参照。

use coneko_term_codec::command::transfer::clipboard::{
    self as codec, Selection, SelectionData, Terminator,
};
use coneko_term_codec::support::base64;

use super::{ClipboardItem, ClipboardReadRequest, ClipboardWrite, Output, MAX_WRITE_BYTES};
use crate::terminal::Event;

/// OSC 52 のイベントの `id` の頭。OSC 5522 の `id` には `:` が入らない（[`codec::clean_id`]）。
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
pub(in crate::terminal) struct Osc52 {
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
        Some(Output::Event(Event::ClipboardWrite(Box::new(
            ClipboardWrite {
                id,
                location,
                items: vec![ClipboardItem {
                    mime: TEXT_PLAIN.to_string(),
                    data,
                }],
            },
        ))))
    }

    /// 読み取り（`Pd` が `?`）。扱わない場所だけなら、その場で中身の無い返事にする。
    fn read(&mut self, s: &Selection<'_>, terminator: Terminator) -> Output {
        let selection = s.reply_selection().to_vec();
        let Some(location) = s.location else {
            let mut out = Vec::new();
            codec::write_selection_reply(&mut out, &selection, b"", terminator);
            return Output::Reply(out);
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
        Output::Event(Event::ClipboardRead {
            id,
            location,
            request: ClipboardReadRequest::Mimes(vec![TEXT_PLAIN.to_string()]),
        })
    }

    fn next_id(&mut self) -> String {
        self.seq += 1;
        format!("{OSC52_ID}{}", self.seq)
    }

    /// 答えを待つ読み取りを取り出し、`data` を入れた返事にする。待っていなければ空。
    pub(super) fn answer(&mut self, id: &str, data: &[u8]) -> Vec<u8> {
        let Some(i) = self.reads.iter().position(|r| r.id == id) else {
            return Vec::new();
        };
        let r = self.reads.remove(i);
        let mut out = Vec::new();
        codec::write_selection_reply(&mut out, &r.selection, data, r.terminator);
        out
    }

    /// `items` のうち `text/plain`（引数は問わない）の項目で答える。無ければ中身の無い返事。
    pub(super) fn answer_items(&mut self, id: &str, items: &[ClipboardItem]) -> Vec<u8> {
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
    //! OSC 52 の状態（[`Osc52`]）の単体テスト。
    //!
    //! `Terminal` を通さず、型を直に動かして、出したイベントと返事を見る。シーケンスは仕様の形の文字列から
    //! コーデックで読む。`Pc` の読み方と返事のバイト列の書き方はコーデックのテストが確かめるので、ここでは
    //! どの場所をイベントにするか・捨てるかと、読み取りと答えの対応付けを見る。`Terminal` の入力から
    //! 呼ぶ側の答えまでの流れは結合テスト（`tests/clipboard.rs`）に置く。

    use coneko_term_codec::command::transfer::clipboard::{self as codec, Request};

    use super::super::osc52::{Osc52, MAX_READS};
    use super::super::*;

    /// `52;` に続く文字列を 1 つのシーケンスとして渡す。`bell` は BEL で終わったか。
    fn send(c: &mut Osc52, body: &str, bell: bool) -> Option<Output> {
        let data = format!("52;{body}");
        let command = codec::from_osc(data.as_bytes(), bell).expect("OSC 52");
        match command.request() {
            Some(Request::Selection(s)) => c.command(s, command.terminator()),
            None => None,
            Some(other) => panic!("OSC 52 として読めない: {other:?}"),
        }
    }

    /// 読み取りを頼み、イベントに付いた `id` を返す。
    fn read(c: &mut Osc52, body: &str, bell: bool) -> String {
        match send(c, body, bell) {
            Some(Output::Event(Event::ClipboardRead { id, .. })) => id,
            other => panic!("expected a read, got {other:?}"),
        }
    }

    #[test]
    fn write_selection_and_padding() {
        let mut c = Osc52::default();
        let mut loc = |s: &str| match send(&mut c, s, true) {
            Some(Output::Event(Event::ClipboardWrite(w))) => {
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
        let a = read(&mut c, "c;?", true);
        let b = read(&mut c, "c;?", true);
        assert_ne!(a, b);
        assert!(osc52::is_osc52_id(&a) && osc52::is_osc52_id(&b));
        // OSC 5522 の `id` には `:` が入らないので、OSC 52 のものと見なさない。
        assert!(!osc52::is_osc52_id(&codec::clean_id("osc52:1")));
    }

    #[test]
    fn a_read_is_answered_once_with_its_selection_and_terminator() {
        let mut c = Osc52::default();
        let bel = read(&mut c, "c;?", true);
        let st = read(&mut c, "p;?", false);
        // 答える順は頼みの順でなくてよい。
        assert_eq!(c.answer(&st, b"x"), b"\x1b]52;p;eA==\x1b\\");
        assert_eq!(c.answer(&bel, b"ab"), b"\x1b]52;c;YWI=\x07");
        // 2 度目の答えと、知らない `id` には何も出さない。
        assert_eq!(c.answer(&bel, b"ab"), b"");
        assert_eq!(c.answer("osc52:999", b"ab"), b"");
    }

    #[test]
    fn answer_items_picks_text_plain() {
        let mut c = Osc52::default();
        let id = read(&mut c, "c;?", true);
        let out = c.answer_items(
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
        );
        assert_eq!(out, b"\x1b]52;c;YWI=\x07");
        // `text/plain` が無ければ中身の無い返事。
        let id = read(&mut c, "c;?", true);
        assert_eq!(c.answer_items(&id, &[]), b"\x1b]52;c;\x07");
    }

    #[test]
    fn a_read_of_an_unhandled_selection_is_answered_at_once() {
        let mut c = Osc52::default();
        assert_eq!(
            send(&mut c, "0;?", true),
            Some(Output::Reply(b"\x1b]52;0;\x07".to_vec()))
        );
        assert_eq!(
            send(&mut c, "q;?", false),
            Some(Output::Reply(b"\x1b]52;q;\x1b\\".to_vec()))
        );
    }

    #[test]
    fn the_oldest_read_is_forgotten_past_the_limit() {
        let mut c = Osc52::default();
        let first = read(&mut c, "c;?", true);
        let second = read(&mut c, "c;?", true);
        for _ in 1..MAX_READS {
            read(&mut c, "c;?", true);
        }
        assert_eq!(c.answer(&first, b""), b"");
        assert_eq!(c.answer(&second, b""), b"\x1b]52;c;\x07");
    }

    #[test]
    fn clear_forgets_the_reads() {
        let mut c = Osc52::default();
        let id = read(&mut c, "c;?", true);
        c.clear();
        assert_eq!(c.answer(&id, b"x"), b"");
        // 通し番号は続くので、前の `id` に答えが混ざらない。
        assert_ne!(read(&mut c, "c;?", true), id);
    }
}
