//! kitty の clipboard protocol（OSC 5522）と xterm の OSC 52 の、組み立てとイベント。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/clipboard/>
//!
//! 1 つの OSC を読むことと、PTY へ返す返事のバイト列を書くことは、コーデック
//! （`coneko_term_codec::command::transfer::clipboard`）がする。ここでは、読んだパケットを組み立ててイベント
//! （[`crate::Event::ClipboardWrite`]、[`crate::Event::ClipboardRead`]）にするところと、返事の形を選ぶところまでを
//! 行う。OS のクリップボードにつなぐことと、読み取りを許すかどうかの判断は呼ぶ側（GUI）がする。
//!
//! - 書き込み（`type=write`、`type=wdata`、`type=walias`）は、MIME の種類ごとのデータを溜めて、
//!   終わりの `type=wdata`（`mime` もデータも無い）が来たところで 1 つのイベントにする。別名
//!   （`walias`）は、別名ごとに同じデータを持つ項目に広げる。成功の返事（`status=DONE`）は
//!   呼ぶ側が [`crate::Terminal::clipboard_write_reply`] で出す。
//! - 書き込みのパケットが不正（base64 が読めない、`mime` が無い、`loc` が知らない値）なら `EINVAL`、
//!   大きすぎれば `EFBIG` を、ここですぐ返す。エラーのあとは、次の `type=write` まで書き込みの
//!   パケットを読み捨てる（仕様）。
//! - 読み取り（`type=read`）は、読み取れない形（base64 が読めない、MIME の種類が無い、`loc` が
//!   知らない値）なら黙って捨てる（仕様: 読み取りにはエラーの状態が無い）。
//! - `id` は返事にそのまま入るので、`[a-zA-Z0-9_+.-]` 以外の字は取り除く（仕様）。
//! - 知らない `type` やキーは捨てる。
//!
//! xterm の OSC 52（`OSC 52 ; Pc ; Pd`）も、同じイベントにする。OSC 52 で書くプログラム
//! （Claude Code など）は多く、OSC 5522 だけではその書き込みが届かないため。
//!
//! - 書き込み（`Pd` が base64）は、`text/plain` の項目を 1 つ持つ [`crate::Event::ClipboardWrite`]
//!   にする。OSC 52 には書き込みの返事が無いので、その答えは何も出さない。
//! - 読み取り（`Pd` が `?`）は、`text/plain` を頼む [`crate::Event::ClipboardRead`] にする。答えは
//!   OSC 52 の形（`OSC 52 ; Pc ; base64 ST`）で、頼みと同じ終わりの字（BEL か ST）で出す。
//!   断られた・失敗した・テキストが無いときは、中身の無い返事（`OSC 52 ; Pc ; ST`）にする。
//! - `Pc` は、`c` があるか空なら主のクリップボード、`c` が無くて `p` か `s` があれば primary
//!   selection。secondary selection（`q`）と cut buffer（`0`〜`7`）は扱わず、それだけのときは、
//!   書き込みは捨て、読み取りには中身の無い返事をする。`Pc` に知らない字があれば、シーケンスを
//!   捨てる。
//! - イベントの `id` は、ここで `osc52:` で始まる値を付ける（OSC 5522 の `id` には `:` が
//!   入らないので、混ざらない）。答えの関数は、この `id` を見て返事の形を選ぶ。
//!
//! # 作り
//!
//! - ここ（共通側）: 公開の型、2 つの命令をまとめる [`Clipboard`]、命令の振り分け、呼ぶ側の答えを
//!   `id` で OSC 52 と OSC 5522 に振り分けること、イベントと返事の出口（[`osc`]）、呼ぶ側の API
//!   （`impl Terminal`）、両方で使う書き込みの大きさの上限。
//! - `osc52`: OSC 52 の書き込みのイベント化と、答えを待つ読み取りの対応付け（[`osc52::Osc52`]）。
//! - `osc5522`: OSC 5522 の分けて送られる書き込みの組み立て・MIME の種類・別名と、読み取りの頼み、
//!   その返事（[`osc5522::Osc5522`]）。
//!
//! 2 つの命令は互いの状態を読まない。

pub(in crate::terminal) mod osc52;
#[cfg(test)]
mod osc52_tests;
pub(in crate::terminal) mod osc5522;
#[cfg(test)]
mod osc5522_tests;

use coneko_term_codec::command::transfer::clipboard::{self as codec, Request};
#[cfg(test)]
use coneko_term_codec::support::base64;

pub use coneko_term_codec::command::transfer::clipboard::{
    ClipboardLocation, ClipboardReadError, ClipboardWriteError,
};

use crate::terminal::state::Sink;
use crate::terminal::Event;
use crate::terminal::Terminal;
use crate::work;

/// 1 つの書き込みの大きさの上限（バイト）。OSC 52 と OSC 5522 で同じ。仕様（OSC 5522）は 64 MB 以上を
/// 受けることを求める。
pub(in crate::terminal) const MAX_WRITE_BYTES: usize = 64 * 1024 * 1024;

/// テストで使う、厳密な base64 の読み方。
#[cfg(test)]
pub(in crate::terminal) use base64::decode as decode_base64;
/// テストで使う base64 の書き方。
#[cfg(test)]
pub(in crate::terminal) use base64::encode as encode_base64;

/// 1 つの MIME の種類のデータ。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipboardItem {
    /// MIME の種類（`text/plain` など）。
    pub mime: String,
    /// データ（戻したあとのバイト列）。
    pub data: Vec<u8>,
}

/// そろった書き込み。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipboardWrite {
    /// `id`（無ければ空）。[`crate::Terminal::clipboard_write_reply`] に渡す。
    pub id: String,
    /// 書き込み先。
    pub location: ClipboardLocation,
    /// MIME の種類ごとのデータ。別名は広げてある。
    pub items: Vec<ClipboardItem>,
}

/// 読み取りの頼み。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipboardReadRequest {
    /// あるデータの種類の一覧がほしい（ペイロードが `.`）。許可は求めなくてよい（仕様）。
    Types,
    /// これらの MIME の種類のデータがほしい（先に書いたものほど優先）。
    Mimes(Vec<String>),
}

/// クリップボードの OSC 1 つのうち、外へ知らせるもの。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::terminal) enum Output {
    /// 書き込みがそろった・読み取りを頼まれた。
    Event(Event),
    /// ターミナル自身の返事（OSC 5522 の不正な書き込みへの返事、OSC 52 の扱わない場所の読み取りへの
    /// 中身の無い返事）。
    Reply(Vec<u8>),
}

/// クリップボードの状態。OSC 52 と OSC 5522 の状態を 1 つずつ持つ。
#[derive(Debug, Default)]
pub(in crate::terminal) struct Clipboard {
    osc52: osc52::Osc52,
    osc5522: osc5522::Osc5522,
}

impl Clipboard {
    /// 組み立て中の書き込みと、答えを待つ読み取りを捨てる。
    pub(in crate::terminal) fn clear(&mut self) {
        self.osc52.clear();
        self.osc5522.clear();
    }

    /// クリップボードの OSC（52・5522）を 1 つ処理する。
    pub(in crate::terminal) fn command(&mut self, command: codec::Command<'_>) -> Option<Output> {
        match command.request()? {
            Request::Selection(s) => self.osc52.command(s, command.terminator()),
            Request::Packet(p) => self.osc5522.packet(&p),
        }
    }

    /// 書き込みへの返事。OSC 52 の書き込みには返事が無い。
    pub(in crate::terminal) fn reply_write(
        &mut self,
        id: &str,
        result: Result<(), ClipboardWriteError>,
    ) -> Vec<u8> {
        if osc52::is_osc52_id(id) {
            return Vec::new();
        }
        osc5522::write_reply(id, result)
    }

    /// 種類の一覧への返事。OSC 52 は一覧を頼まないので、来たら中身の無い返事にする。
    pub(in crate::terminal) fn reply_read_types(&mut self, id: &str, mimes: &[String]) -> Vec<u8> {
        if osc52::is_osc52_id(id) {
            return self.osc52.answer(id, b"");
        }
        osc5522::read_types_reply(id, mimes)
    }

    /// データの読み取りへの返事。OSC 52 には、`text/plain` の項目だけを入れる。
    pub(in crate::terminal) fn reply_read_data(
        &mut self,
        id: &str,
        items: &[ClipboardItem],
    ) -> Vec<u8> {
        if osc52::is_osc52_id(id) {
            return self.osc52.answer_items(id, items);
        }
        osc5522::read_data_reply(id, items)
    }

    /// 読み取りの失敗の返事。OSC 52 では中身の無い返事にする。
    pub(in crate::terminal) fn reply_read_error(
        &mut self,
        id: &str,
        e: ClipboardReadError,
    ) -> Vec<u8> {
        if osc52::is_osc52_id(id) {
            return self.osc52.answer(id, b"");
        }
        osc5522::read_error_reply(id, e)
    }
}

/// OSC 52・5522。分けて送られた 5522 の書き込みは、最後のパケットで全部をまとめて戻すので、その長さを
/// 仕事量に足す。ターミナル自身の返事は、返答の残り枠を通す。
pub(in crate::terminal) fn osc(
    clipboard: &mut Clipboard,
    mut sink: Sink<'_>,
    command: codec::Command<'_>,
) {
    match clipboard.command(command) {
        Some(Output::Event(ev)) => {
            if let (codec::Function::Kitty, Event::ClipboardWrite(w)) = (command.function(), &ev) {
                let bytes: usize = w.items.iter().map(|i| i.data.len()).sum();
                sink.charge(work::cells(bytes));
            }
            sink.push_event(ev)
        }
        Some(Output::Reply(bytes)) => sink.reply_bytes(&bytes),
        None => {}
    }
}

// ---- 呼ぶ側の API（クリップボードの頼みへの答え）----

impl Terminal {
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
}
