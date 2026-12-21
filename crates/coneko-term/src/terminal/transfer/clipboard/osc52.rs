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
