//! kitty の clipboard protocol（OSC 5522）と xterm の OSC 52: 命令の読み取りと返事の書き出し、書き込みの
//! 組み立てとイベント。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/clipboard/>
//!
//! 番号・キー・値・区切りの定義は `terminal-control-functions` の `xterm` と `kitty::clipboard` のものを使う。
//!
//! 1 つの OSC を読んで値にすること（`Command::request`）と、PTY へ返す返事のバイト列を書くことは、バイト列と
//! 命令の型だけを扱う関数でする。その上で、読んだパケットを組み立てて外へ知らせるもの（端末がイベント
//! [`crate::Event::ClipboardWrite`]・[`crate::Event::ClipboardRead`] にする）を返すところと、返事の形を選ぶ
//! ところまでを行う。OS のクリップボードにつなぐことと、読み取りを許すかどうかの判断は呼ぶ側（GUI）がする。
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
//! - ここ（共通側）: 公開の型、2 つの OSC をまとめた命令の型（`Command`）とその読み取り（`from_osc`）、
//!   2 つの命令の状態をまとめる `Clipboard`、命令の振り分け、呼ぶ側の答えを `id` で OSC 52 と OSC 5522 に
//!   振り分けて返事（`Reply`）にすること、命令 1 つの処理（`apply`。外へ知らせるもの `Output` を返す）、
//!   両方で使う書き込みの大きさの上限。
//! - `osc52`: OSC 52 の中身（`Pc ; Pd`）の読み取りと返事の書き出し、書き込みの組み立てと、答えを待つ
//!   読み取りの対応付け（`osc52::Osc52`）。
//! - `osc5522`: OSC 5522 のパケットの読み取りと返事の書き出し、分けて送られる書き込みの組み立て・MIME の
//!   種類・別名と、読み取りの頼み、その返事（`osc5522::Osc5522`）。
//!
//! 2 つの命令は互いの状態を読まない。状態は端末が持ち、返したものをイベントと PTY への返事にすることは端末
//! （`terminal/dispatch.rs`）がする。呼ぶ側の答え（[`crate::Terminal`] の `clipboard_*`）は、端末が `Answer` に
//! して `Clipboard::answer` に渡し、返った返事を出口に入れる。

mod osc52;
mod osc5522;

use std::borrow::Cow;

use terminal_control_functions::kitty::clipboard::METADATA_END;
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;
use terminal_control_functions::xterm::OperatingSystemCommand as XtermOsc;

use osc52::Selection;
use osc5522::Packet;

use crate::support::vt::osc;
use crate::support::vt::osc::Terminator;
use crate::support::work::{self, WorkMeter};

/// 1 つの書き込みの大きさの上限（バイト）。OSC 52 と OSC 5522 で同じ。仕様（OSC 5522）は 64 MB 以上を
/// 受けることを求める。
const MAX_WRITE_BYTES: usize = 64 * 1024 * 1024;

/// どちらのクリップボードか。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClipboardLocation {
    /// OS の主のクリップボード（`loc` が無いとき）。
    #[default]
    Clipboard,
    /// primary selection（`loc=primary`）。
    Primary,
}

/// 書き込みの返事のエラー。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClipboardWriteError {
    /// 入出力のエラー。
    Eio,
    /// パケットが不正。
    Einval,
    /// 書き込み先（primary selection）が無い。
    Enosys,
    /// 許されない。
    Eperm,
    /// 一時的に使えない。
    Ebusy,
    /// 大きすぎる。
    Efbig,
}

/// 読み取りの返事のエラー。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClipboardReadError {
    /// 頼まれた場所が無い（`loc=primary` に対応していないなど）。
    Enosys,
    /// 許されない。
    Eperm,
    /// 一時的に使えない。
    Ebusy,
}

/// クリップボードの OSC の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Function {
    /// xterm の OSC 52（`52 ; Pc ; Pd`）。
    Selection,
    /// kitty の OSC 5522（`5522 ; メタデータ ; ペイロード`）。
    Kitty,
}

/// クリップボードの OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Command<'a> {
    function: Function,
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の種類。
    pub fn function(self) -> Function {
        self.function
    }

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        match self.function {
            Function::Selection => u32::from(XtermOsc::ManipulateSelectionData),
            Function::Kitty => u32::from(KittyOsc::Clipboard),
        }
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`52;c;?` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        osc::split(self.data).1
    }

    /// OSC の終わり。
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 中身を読む。Ps の後に `;` が無いもの、読めない形のものは `None`。
    ///
    /// - OSC 52: `Pc ; Pd` の `;` が無い、`Pc` に知らない字がある（`c` `p` `q` `s` `0`〜`7` 以外）。
    /// - OSC 5522: メタデータが UTF-8 でない。
    pub fn request(self) -> Option<Request<'a>> {
        let sep = self.data.iter().position(|&b| b == METADATA_END)?;
        let rest = &self.data[sep + 1..];
        match self.function {
            Function::Selection => osc52::selection(rest).map(Request::Selection),
            Function::Kitty => osc5522::packet(rest).map(Request::Packet),
        }
    }
}

/// クリップボードの OSC の中身。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Request<'a> {
    /// OSC 52。
    Selection(Selection<'a>),
    /// OSC 5522 のパケット 1 つ。
    Packet(Packet<'a>),
}

/// OSC の中身をクリップボードの命令にする。Ps（最初の `;` の前）がちょうど `52` か `5522` でなければ `None`
/// （`0052` などは扱わない）。中身が読めない形でも `Some` を返す（[`Command::request`] が `None`）。
#[inline]
pub(crate) fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let number = osc::number(osc::split(data).0)?;
    let function = match XtermOsc::try_from(number) {
        Ok(XtermOsc::ManipulateSelectionData) => Function::Selection,
        _ => match KittyOsc::try_from(number) {
            Ok(KittyOsc::Clipboard) => Function::Kitty,
            _ => return None,
        },
    };
    Some(Command {
        function,
        data,
        terminator: Terminator::from_bell(bell_terminated),
    })
}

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

/// クリップボードの OSC 1 つのうち、外へ知らせるもの。端末が、書き込みと読み取りの頼みはホストへの
/// イベント（`Event::ClipboardWrite`・`Event::ClipboardRead`）に、返事は PTY への自動の返事にする。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Output {
    /// 書き込みがそろった。
    Write(Box<ClipboardWrite>),
    /// 読み取りを頼まれた。
    Read {
        /// `id`（無ければ空）。答えに渡す。
        id: String,
        /// 読む先。
        location: ClipboardLocation,
        /// 頼まれたもの。
        request: ClipboardReadRequest,
    },
    /// ターミナル自身の返事（OSC 5522 の不正な書き込みへの返事、OSC 52 の扱わない場所の読み取りへの
    /// 中身の無い返事）。
    Reply(Reply<'static>),
}

/// PTY へ送る返事 1 つ。命令への返事（[`Output::Reply`]）と、呼ぶ側の答え（[`Clipboard`] の `reply_*`）から
/// 作る。端末が [`Reply::write`] で出口に書く。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reply<'a> {
    /// OSC 52 の読み取りへの返事（`OSC 52 ; Pc ; base64`）。
    Selection {
        /// 返事に入れる `Pc`。
        selection: Vec<u8>,
        /// 渡すデータ（base64 にする前）。空なら中身の無い返事。
        data: &'a [u8],
        /// 頼みの終わりの字（返事も同じ字で終える）。
        terminator: Terminator,
    },
    /// OSC 5522 の書き込みへの返事。成功なら `status=DONE`、失敗ならそのエラー。
    Write {
        /// 書き込みの `id`。
        id: Cow<'a, str>,
        /// 結果。
        result: Result<(), ClipboardWriteError>,
    },
    /// OSC 5522 の読み取りの失敗の返事。
    ReadError {
        /// 読み取りの `id`。
        id: &'a str,
        /// エラー。
        error: ClipboardReadError,
    },
    /// OSC 5522 の種類の一覧への返事。
    ReadTypes {
        /// 読み取りの `id`。
        id: &'a str,
        /// 渡せる種類。
        mimes: &'a [String],
    },
    /// OSC 5522 のデータの読み取りへの返事。
    ReadData {
        /// 読み取りの `id`。
        id: &'a str,
        /// 渡すデータ。
        items: &'a [ClipboardItem],
    },
}

impl Reply<'_> {
    /// 返事のバイト列を `out` の後ろに書く。
    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        match self {
            Reply::Selection {
                selection,
                data,
                terminator,
            } => osc52::write_selection_reply(out, selection, data, *terminator),
            Reply::Write { id, result } => osc5522::write_write_reply(out, id, *result),
            Reply::ReadError { id, error } => osc5522::write_read_error(out, id, *error),
            Reply::ReadTypes { id, mimes } => osc5522::write_read_types_reply(out, id, mimes),
            Reply::ReadData { id, items } => osc5522::write_read_data_reply(
                out,
                id,
                items.iter().map(|i| (i.mime.as_str(), i.data.as_slice())),
            ),
        }
    }
}

/// 呼ぶ側の答え（[`crate::Terminal`] の `clipboard_*`）。[`Clipboard::answer`] が、PTY へ送る返事にする。
#[derive(Clone, Copy, Debug)]
pub(crate) enum Answer<'a> {
    /// 書き込み（[`crate::Event::ClipboardWrite`]）への答え。
    Write {
        /// 書き込みの `id`。
        id: &'a str,
        /// 成功なら `Ok(())`。
        result: Result<(), ClipboardWriteError>,
    },
    /// 種類の一覧の頼みへの答え。
    ReadTypes {
        /// 読み取りの `id`。
        id: &'a str,
        /// 渡せる種類。
        mimes: &'a [String],
    },
    /// データの頼みへの答え。
    ReadData {
        /// 読み取りの `id`。
        id: &'a str,
        /// 渡せる項目。
        items: &'a [ClipboardItem],
    },
    /// 読み取りの断り・失敗。
    ReadError {
        /// 読み取りの `id`。
        id: &'a str,
        /// エラー。
        error: ClipboardReadError,
    },
}

/// クリップボードの状態。OSC 52 と OSC 5522 の状態を 1 つずつ持つ。
#[derive(Debug, Default)]
pub(crate) struct Clipboard {
    osc52: osc52::Osc52,
    osc5522: osc5522::Osc5522,
}

impl Clipboard {
    /// 組み立て中の書き込みと、答えを待つ読み取りを捨てる。
    pub(crate) fn clear(&mut self) {
        self.osc52.clear();
        self.osc5522.clear();
    }

    /// クリップボードの OSC（52・5522）を 1 つ処理する。
    fn command(&mut self, command: Command<'_>) -> Option<Output> {
        match command.request()? {
            Request::Selection(s) => self.osc52.command(s, command.terminator()),
            Request::Packet(p) => self.osc5522.packet(&p),
        }
    }

    /// 呼ぶ側の答えを、PTY へ送る返事にする。送るものが無ければ `None`。
    pub(crate) fn answer<'a>(&mut self, answer: Answer<'a>) -> Option<Reply<'a>> {
        match answer {
            Answer::Write { id, result } => self.reply_write(id, result),
            Answer::ReadTypes { id, mimes } => self.reply_read_types(id, mimes),
            Answer::ReadData { id, items } => self.reply_read_data(id, items),
            Answer::ReadError { id, error } => self.reply_read_error(id, error),
        }
    }

    /// 書き込みへの返事。OSC 52 の書き込みには返事が無い（`None`）。
    fn reply_write<'a>(
        &mut self,
        id: &'a str,
        result: Result<(), ClipboardWriteError>,
    ) -> Option<Reply<'a>> {
        if osc52::is_osc52_id(id) {
            return None;
        }
        Some(Reply::Write {
            id: Cow::Borrowed(id),
            result,
        })
    }

    /// 種類の一覧への返事。OSC 52 は一覧を頼まないので、来たら中身の無い返事にする。答えを待つ OSC 52 の読み取りが
    /// 無ければ `None`。
    fn reply_read_types<'a>(&mut self, id: &'a str, mimes: &'a [String]) -> Option<Reply<'a>> {
        if osc52::is_osc52_id(id) {
            return self.osc52.answer(id, b"");
        }
        Some(Reply::ReadTypes { id, mimes })
    }

    /// データの読み取りへの返事。OSC 52 には、`text/plain` の項目だけを入れる。答えを待つ OSC 52 の読み取りが
    /// 無ければ `None`。
    fn reply_read_data<'a>(
        &mut self,
        id: &'a str,
        items: &'a [ClipboardItem],
    ) -> Option<Reply<'a>> {
        if osc52::is_osc52_id(id) {
            return self.osc52.answer_items(id, items);
        }
        Some(Reply::ReadData { id, items })
    }

    /// 読み取りの失敗の返事。OSC 52 では中身の無い返事にする。答えを待つ OSC 52 の読み取りが無ければ `None`。
    fn reply_read_error<'a>(
        &mut self,
        id: &'a str,
        error: ClipboardReadError,
    ) -> Option<Reply<'a>> {
        if osc52::is_osc52_id(id) {
            return self.osc52.answer(id, b"");
        }
        Some(Reply::ReadError { id, error })
    }
}

/// OSC 52・5522 を 1 つ処理し、外へ知らせるものを返す。分けて送られた 5522 の書き込みは、最後のパケットで
/// 全部をまとめて戻すので、その長さを仕事量に足す。
pub(crate) fn apply(
    clipboard: &mut Clipboard,
    work: &mut WorkMeter,
    command: Command<'_>,
) -> Option<Output> {
    let output = clipboard.command(command)?;
    if let (Function::Kitty, Output::Write(w)) = (command.function(), &output) {
        let bytes: usize = w.items.iter().map(|i| i.data.len()).sum();
        work.charge(work::cells(bytes));
    }
    Some(output)
}

#[cfg(test)]
mod tests {
    //! 2 つの OSC をまとめた命令の読み取りのテスト。期待値はバイトのリテラルで書き、テストする側のコードから
    //! 作らない。OSC 52 と OSC 5522 の中身の読み方は、それぞれのファイルのテストにある。

    use super::*;
    use crate::terminal::decode::testing::{decode_all_splits, Ev};

    #[test]
    fn numbers() {
        let c = from_osc(b"52;c;?", true).unwrap();
        assert_eq!(c.function(), Function::Selection);
        assert_eq!(c.number(), 52);
        assert_eq!(c.text(), b"c;?");
        assert_eq!(c.data(), b"52;c;?");
        assert_eq!(c.terminator(), Terminator::Bel);
        let c = from_osc(b"5522;type=read", false).unwrap();
        assert_eq!(c.function(), Function::Kitty);
        assert_eq!(c.number(), 5522);
        assert_eq!(c.terminator(), Terminator::St);
        for other in [
            &b"052;c;?"[..],
            b"05522;type=read",
            b"53;c;?",
            b"5523;",
            b"",
            b"x",
        ] {
            assert_eq!(from_osc(other, false), None, "{other:?}");
        }
        // `;` が無ければ、命令ではあるが中身は読まない
        assert_eq!(from_osc(b"52", false).unwrap().request(), None);
        assert_eq!(from_osc(b"5522", false).unwrap().request(), None);
    }

    /// クリップボードの命令を続けて送る。
    /// 番号、本文、終端が隣の命令と混ざらず、先頭にゼロのある番号は未解釈のまま届く。
    #[test]
    fn clipboard_osc_is_typed() {
        let events = decode_all_splits(
            b"\x1b]52;c;?\x07\x1b]5522;type=read;Lg==\x1b\\\x1b]052;c;?\x07\x1b]5522\x07",
        );
        let kinds: Vec<(&str, Vec<u8>, bool)> = events
            .iter()
            .map(|e| match e {
                Ev::Clipboard { data, bell, .. } => ("clipboard", data.clone(), *bell),
                Ev::Osc(data, bell) => ("raw", data.clone(), *bell),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("clipboard", b"52;c;?".to_vec(), true),
                ("clipboard", b"5522;type=read;Lg==".to_vec(), false),
                // 先頭が `0` の Ps は型を割り当てない
                ("raw", b"052;c;?".to_vec(), true),
                ("clipboard", b"5522".to_vec(), true),
            ]
        );
    }
}
