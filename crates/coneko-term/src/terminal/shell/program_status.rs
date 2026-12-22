//! プログラムの状態の報告（Program Status Protocol、OSC 7501、改訂 0.4）: 報告の読み取りと問い合わせへの返答の
//! 書き出し、記録とイベント。プログラムが「いま何をしているか」（idle・working・done・blocked・error）を端末へ伝える。
//!
//! キー・値・区切り・上限の定義は `terminal-control-functions` の `rex` のものを使う。
//!
//! 1 つの報告を読んで、上限と文法を確かめた値にすること（[`Command::report`]）と、返答のバイト列を書くこと
//! （[`write_query_reply`]）に加えて、記録（id ごとに 1 つ）を持ち、記録が変わったら [`ProgramStatusChange`] を
//! [`Event`] として出すところまで受け持つ。何をどう見せるか（タブの印、通知など）は呼ぶ側が決める。
//!
//! 記録の寿命:
//!
//! - RIS は全部の記録を消す。DECSTR は消さない。
//! - 新しいシェルのプロンプト（OSC 133 の `A`）が来ると、working・blocked・idle の記録を消す。
//!   プロセスの終了（kitty の `launch --hold` のプログラムの終了）は端末の外のことなので、
//!   呼ぶ側が [`Terminal::program_status_drop_running`](crate::terminal::Terminal::program_status_drop_running)
//!   で知らせる。
//! - done・error の記録は、窓がフォーカスを得たとき（[`Terminal::set_focus`](crate::terminal::Terminal::set_focus)）
//!   か、キーを押したとき（[`Terminal::program_status_key_pressed`](crate::terminal::Terminal::program_status_key_pressed)）に消える。

use terminal_control_functions::rex::{
    self, is_segment_byte, is_value_byte, Key, ReplyKey, KEY_SEPARATOR, KEY_VALUE_SEPARATOR,
    LIST_SEPARATOR, MAX_APP_BYTES, MAX_ID_BYTES, MAX_ID_DEPTH, MAX_ID_SEGMENT_BYTES, MAX_KEY_BYTES,
    MAX_MESSAGE_DECODED_BYTES, MAX_MESSAGE_ENCODED_BYTES, MAX_PROGRESS, MAX_SEQUENCE_BYTES,
    MAX_TITLE_DECODED_BYTES, MAX_TITLE_ENCODED_BYTES, QUERY,
};

use crate::support::vt::osc::Terminator;
use crate::support::vt::{base64, osc};
use crate::terminal::outbox::Outbox;
use crate::terminal::state::Sink;
use crate::terminal::Event;
use crate::terminal::Terminal;
/// `id` の部分どうしの区切り。
use terminal_control_functions::rex::ID_SEGMENT_SEPARATOR;
/// 端末ごとの記録の数の上限（規格の上限。規格の下限は 64）。あふれたら、最後に変わったのが一番古い記録を消す。
use terminal_control_functions::rex::MAX_RECORDS;

/// 列全体の上限（[`MAX_SEQUENCE_BYTES`]）のうち、OSC の中身の外にあるもの（`ESC ]` と ST）の長さ。
const FRAMING: usize = 4;

/// プログラムの状態。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProgramState {
    /// 待っている（次の指示を）。
    Idle,
    /// 動いている。
    Working,
    /// 一区切りの仕事が終わった。結果はまだ見られていない。
    Done,
    /// 利用者が何かするまで進めない。
    Blocked,
    /// 失敗して止まった。
    Error,
}

impl ProgramState {
    /// すべての状態（問い合わせへの返答に並べる順）。
    const ALL: [ProgramState; 5] = [
        ProgramState::Idle,
        ProgramState::Working,
        ProgramState::Done,
        ProgramState::Blocked,
        ProgramState::Error,
    ];

    fn value(self) -> rex::State {
        match self {
            ProgramState::Idle => rex::State::Idle,
            ProgramState::Working => rex::State::Working,
            ProgramState::Done => rex::State::Done,
            ProgramState::Blocked => rex::State::Blocked,
            ProgramState::Error => rex::State::Error,
        }
    }

    /// 報告での名前。
    pub fn name(self) -> &'static str {
        self.value().name()
    }
}

/// `blocked` の理由の種類。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProgramKind {
    /// 何かをする許可。
    Permission,
    /// 答えを打つ。
    Question,
    /// ログイン・トークン・資格情報。
    Auth,
}

impl ProgramKind {
    /// すべての種類（問い合わせへの返答に並べる順）。
    const ALL: [ProgramKind; 3] = [
        ProgramKind::Permission,
        ProgramKind::Question,
        ProgramKind::Auth,
    ];

    fn value(self) -> rex::Kind {
        match self {
            ProgramKind::Permission => rex::Kind::Permission,
            ProgramKind::Question => rex::Kind::Question,
            ProgramKind::Auth => rex::Kind::Auth,
        }
    }

    /// 報告での名前。
    pub fn name(self) -> &'static str {
        self.value().name()
    }

    fn parse(s: &str) -> Option<ProgramKind> {
        Some(match rex::Kind::try_from(s.as_bytes()).ok()? {
            rex::Kind::Permission => ProgramKind::Permission,
            rex::Kind::Question => ProgramKind::Question,
            rex::Kind::Auth => ProgramKind::Auth,
        })
    }
}

/// プログラムの状態の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    data: &'a [u8],
    terminator: Terminator,
}

/// 読んだ報告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report<'a> {
    /// 問い合わせ（`?`）。
    Query,
    /// 記録を置き換える。
    Set {
        /// 記録の id。空は根の記録。
        id: &'a str,
        /// 新しい中身。
        status: Status<'a>,
    },
    /// `state=clear`。`id` とその下の記録を消す。`None` はすべて。
    Clear {
        /// 記録の id。
        id: Option<&'a str>,
    },
}

/// 報告から読んだ記録の中身。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status<'a> {
    /// 状態。
    pub state: ProgramState,
    /// `blocked` の理由（`blocked` のときだけ）。
    pub kind: Option<ProgramKind>,
    /// 進み具合 0〜100（`working` と `blocked` のときだけ）。
    pub progress: Option<u8>,
    /// プログラムの識別子（報告にあれば）。
    pub app: Option<&'a str>,
    /// 短い名札（base64 を戻したもの）。
    pub title: Option<String>,
    /// 1 行の説明（base64 を戻したもの）。
    pub msg: Option<String>,
}

impl<'a> Command<'a> {
    /// OSC の番号（Ps）。7501。
    pub const NUMBER: u32 = rex::OperatingSystemCommand::ProgramStatus as u32;

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        Self::NUMBER
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`7501;state=idle` など）。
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

    /// 報告を読む。捨てる報告は `None`。
    ///
    /// - Ps の後に `;` が無い・本文が UTF-8 でない・列全体が [`MAX_SEQUENCE_BYTES`] を超える。
    /// - キーが [`MAX_KEY_BYTES`] を超える（値に使えない字を含む対は、先に読み飛ばす）。
    /// - `id` の値に使えない字がある・使う `id`（最後のもの）の文法か長さが規格に合わない。
    /// - `state` が無い・知らない値。
    /// - `title`・`msg` が長すぎる・base64 として読めない・UTF-8 でない・制御文字を含む。`app` が長すぎる。
    ///
    /// 同じキーは最後のものを使う。`title`・`msg` は base64 を戻して確かめるので、それだけ確保する。
    pub fn report(self) -> Option<Report<'a>> {
        let sep = self.data.iter().position(|&b| b == b';')?;
        if self.data.len() + FRAMING > MAX_SEQUENCE_BYTES {
            return None;
        }
        let body = std::str::from_utf8(&self.data[sep + 1..]).ok()?;
        if body.trim().as_bytes() == [QUERY] {
            return Some(Report::Query);
        }
        let pairs = Pairs::new(body)?;
        // 不正な id は、根の記録へ落とさず、報告ごと無視する。
        let id = match pairs.get(Key::Id) {
            Some(id) if valid_id(id) => Some(id),
            Some(_) => return None,
            None => None,
        };
        let state = rex::State::try_from(pairs.get(Key::State)?.as_bytes()).ok()?;
        let state = match state {
            rex::State::Clear => {
                // 他の対も、上限と文字列は確かめる。
                pairs.status(ProgramState::Idle)?;
                return Some(Report::Clear { id });
            }
            rex::State::Idle => ProgramState::Idle,
            rex::State::Working => ProgramState::Working,
            rex::State::Done => ProgramState::Done,
            rex::State::Blocked => ProgramState::Blocked,
            rex::State::Error => ProgramState::Error,
        };
        Some(Report::Set {
            id: id.unwrap_or_default(),
            status: pairs.status(state)?,
        })
    }
}

/// 本文の `キー=値` の並び。対を集めずに、使うたびに本文を読み直す。
#[derive(Clone, Copy)]
struct Pairs<'a> {
    body: &'a str,
}

/// 対 1 つを読んだ結果。
enum Pair<'a> {
    /// 使う対。
    Use(&'a str, &'a str),
    /// 読み飛ばす対（`=` が無い・キーが英小文字でない・値に使えない字がある）。
    Skip,
    /// 報告ごと捨てる（`id` の値に使えない字がある・キーが長すぎる）。
    Drop,
}

fn pair(raw: &str) -> Pair<'_> {
    let Some((k, v)) = raw.split_once(char::from(KEY_VALUE_SEPARATOR)) else {
        return Pair::Skip;
    };
    let (k, v) = (k.trim(), v.trim());
    if k.is_empty() || !k.bytes().all(|b| b.is_ascii_lowercase()) {
        return Pair::Skip;
    }
    // 値の確かめは、キーの長さより先（値の壊れた長いキーは読み飛ばすだけ）
    if !v.bytes().all(is_value_byte) {
        return if k.as_bytes() == Key::Id.name().as_bytes() {
            Pair::Drop
        } else {
            Pair::Skip
        };
    }
    if k.len() > MAX_KEY_BYTES {
        return Pair::Drop;
    }
    Pair::Use(k, v)
}

impl<'a> Pairs<'a> {
    /// 報告ごと捨てる対があれば `None`。
    fn new(body: &'a str) -> Option<Pairs<'a>> {
        let pairs = Pairs { body };
        if pairs.iter().any(|p| matches!(p, Pair::Drop)) {
            return None;
        }
        Some(pairs)
    }

    fn iter(self) -> impl Iterator<Item = Pair<'a>> {
        self.body.split(char::from(KEY_SEPARATOR)).map(pair)
    }

    /// キーの最後の値。
    fn get(self, key: Key) -> Option<&'a str> {
        self.iter()
            .filter_map(|p| match p {
                Pair::Use(k, v) if k == key.name() => Some(v),
                _ => None,
            })
            .last()
    }

    /// 対から記録の中身を作る。上限を超えたものや壊れた文字列があれば `None`（何も適用しない）。
    fn status(self, state: ProgramState) -> Option<Status<'a>> {
        let decode = |key: Key, enc: usize, dec: usize| match self.get(key) {
            None => Some(None),
            Some(v) => text(v, enc, dec).map(Some),
        };
        let msg = decode(
            Key::Message,
            MAX_MESSAGE_ENCODED_BYTES,
            MAX_MESSAGE_DECODED_BYTES,
        )?;
        let title = decode(Key::Title, MAX_TITLE_ENCODED_BYTES, MAX_TITLE_DECODED_BYTES)?;
        let app = self.get(Key::App);
        if app.is_some_and(|a| a.len() > MAX_APP_BYTES) {
            return None;
        }
        let running = matches!(state, ProgramState::Working | ProgramState::Blocked);
        let kind = self
            .get(Key::Kind)
            .and_then(ProgramKind::parse)
            .filter(|_| state == ProgramState::Blocked);
        let progress = self
            .get(Key::Progress)
            .filter(|_| running)
            .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|v| v.parse::<u8>().ok())
            .filter(|&p| u32::from(p) <= MAX_PROGRESS);
        let app = app.filter(|a| !a.is_empty() && a.bytes().all(is_segment_byte));
        Some(Status {
            state,
            kind,
            progress,
            app,
            title,
            msg,
        })
    }
}

/// id の文法と上限を確かめる。
fn valid_id(id: &str) -> bool {
    if id.len() > MAX_ID_BYTES {
        return false;
    }
    let mut depth = 0;
    for seg in id.split(char::from(ID_SEGMENT_SEPARATOR)) {
        depth += 1;
        if depth > MAX_ID_DEPTH
            || seg.is_empty()
            || seg.len() > MAX_ID_SEGMENT_BYTES
            || !seg.bytes().all(is_segment_byte)
        {
            return false;
        }
    }
    true
}

/// base64 の値を、制御文字（C0・DEL・C1）を含まない 1 行の文字列に戻す。詰め物は省いてもよい
/// （`=` を 4 の倍数の長さまで足してから、厳密に戻す）。
fn text(value: &str, max_encoded: usize, max_decoded: usize) -> Option<String> {
    if value.len() > max_encoded {
        return None;
    }
    let mut padded = value.as_bytes().to_vec();
    while !padded.len().is_multiple_of(4) {
        padded.push(b'=');
    }
    let bytes = base64::decode(&padded)?;
    if bytes.len() > max_decoded {
        return None;
    }
    let s = String::from_utf8(bytes).ok()?;
    if s.chars().any(char::is_control) {
        return None;
    }
    Some(s)
}

/// 問い合わせへの返答（`ESC ] 7501 ; ? : states=… : kinds=… 終わり`）を `out` の後ろに書く。
pub(in crate::terminal) fn write_query_reply(out: &mut Vec<u8>, terminator: Terminator) {
    osc::write_start(out);
    out.extend_from_slice(Command::NUMBER.to_string().as_bytes());
    out.push(b';');
    out.push(QUERY);
    let list = |out: &mut Vec<u8>, key: ReplyKey, names: &mut dyn Iterator<Item = &str>| {
        out.push(KEY_SEPARATOR);
        out.extend_from_slice(key.name().as_bytes());
        out.push(KEY_VALUE_SEPARATOR);
        for (i, name) in names.enumerate() {
            if i > 0 {
                out.push(LIST_SEPARATOR);
            }
            out.extend_from_slice(name.as_bytes());
        }
    };
    list(
        out,
        ReplyKey::States,
        &mut ProgramState::ALL.iter().map(|s| s.name()),
    );
    list(
        out,
        ReplyKey::Kinds,
        &mut ProgramKind::ALL.iter().map(|k| k.name()),
    );
    terminator.write(out);
}

/// OSC の中身をプログラムの状態の命令にする。Ps（最初の `;` の前）がちょうど 7501 でなければ `None`
/// （`07501` のような先頭が `0` の 2 桁以上のものも `None`）。中身が読めない形でも `Some` を返す
/// （読めないことは [`Command::report`] が表す）。
#[inline]
pub(in crate::terminal) fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    match rex::OperatingSystemCommand::try_from(osc::number(osc::split(data).0)?) {
        Ok(rex::OperatingSystemCommand::ProgramStatus) => Some(Command {
            data,
            terminator: Terminator::from_bell(bell_terminated),
        }),
        _ => None,
    }
}

// ---- 記録とイベント ----

/// 記録の中身。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramStatus {
    /// 状態。
    pub state: ProgramState,
    /// `blocked` の理由（`blocked` のときだけ）。
    pub kind: Option<ProgramKind>,
    /// 進み具合 0〜100（`working` と `blocked` のときだけ。無ければ分からない）。
    pub progress: Option<u8>,
    /// プログラムの識別子。報告に無ければ、いちばん近い親の記録のものを使う。
    pub app: Option<String>,
    /// 短い名札。
    pub title: Option<String>,
    /// 1 行の説明。
    pub msg: Option<String>,
}

/// 記録が変わったこと。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramStatusChange {
    /// 記録の id（根の記録は空）。
    pub id: String,
    /// 新しい中身。`None` は記録が消えた。`app` は、変わった時点で親から引き継いだものを入れてある。
    pub status: Option<ProgramStatus>,
}

impl ProgramStatus {
    /// 報告から読んだ記録の中身から。
    pub(in crate::terminal) fn from_report(status: Status<'_>) -> ProgramStatus {
        ProgramStatus {
            state: status.state,
            kind: status.kind,
            progress: status.progress,
            app: status.app.map(str::to_string),
            title: status.title,
            msg: status.msg,
        }
    }
}

/// 記録の入れ物。更新が古い順に並べる。
#[derive(Debug, Default)]
pub(in crate::terminal) struct Records {
    list: Vec<(String, ProgramStatus)>,
}

fn is_descendant(id: &str, of: &str) -> bool {
    id.len() > of.len() && id.starts_with(of) && id.as_bytes()[of.len()] == ID_SEGMENT_SEPARATOR
}

impl Records {
    /// 親をたどって、`app` の無い記録に引き継ぐ。
    fn resolve(&self, id: &str, mut status: ProgramStatus) -> ProgramStatus {
        if status.app.is_none() {
            let mut cur = id;
            while let Some((parent, _)) = cur.rsplit_once(char::from(ID_SEGMENT_SEPARATOR)) {
                cur = parent;
                if let Some(app) = self.find(cur).and_then(|s| s.app.clone()) {
                    status.app = Some(app);
                    return status;
                }
            }
            if !id.is_empty() {
                status.app = self.find("").and_then(|s| s.app.clone());
            }
        }
        status
    }

    fn find(&self, id: &str) -> Option<&ProgramStatus> {
        self.list.iter().find(|(i, _)| i == id).map(|(_, s)| s)
    }

    /// 記録を置き換える。消えた記録（上限で追い出したもの）があれば、あとに続ける。
    pub(in crate::terminal) fn set(
        &mut self,
        id: String,
        status: ProgramStatus,
    ) -> Vec<ProgramStatusChange> {
        self.list.retain(|(i, _)| *i != id);
        let mut changes = Vec::new();
        if self.list.len() >= MAX_RECORDS {
            let (old, _) = self.list.remove(0);
            changes.push(ProgramStatusChange {
                id: old,
                status: None,
            });
        }
        self.list.push((id.clone(), status.clone()));
        let resolved = self.resolve(&id, status);
        changes.insert(
            0,
            ProgramStatusChange {
                id,
                status: Some(resolved),
            },
        );
        changes
    }

    /// `id` とその下の記録を消す。`None` は全部。
    pub(in crate::terminal) fn clear(&mut self, id: Option<&str>) -> Vec<ProgramStatusChange> {
        self.remove_where(|i, _| match id {
            None => true,
            Some(id) => i == id || is_descendant(i, id),
        })
    }

    pub(in crate::terminal) fn remove_where(
        &mut self,
        mut f: impl FnMut(&str, &ProgramStatus) -> bool,
    ) -> Vec<ProgramStatusChange> {
        let mut gone = Vec::new();
        self.list.retain(|(i, s)| {
            if f(i, s) {
                gone.push(ProgramStatusChange {
                    id: i.clone(),
                    status: None,
                });
                false
            } else {
                true
            }
        });
        gone
    }

    /// 持っている記録を、更新が古い順に。`app` は親から引き継いだもの。
    pub(in crate::terminal) fn all(&self) -> Vec<(String, ProgramStatus)> {
        self.list
            .iter()
            .map(|(i, s)| (i.clone(), self.resolve(i, s.clone())))
            .collect()
    }
}

/// 消えた・変わった記録を、イベントにして出口に入れる。
pub(in crate::terminal) fn push_changes(outbox: &mut Outbox, changes: Vec<ProgramStatusChange>) {
    for c in changes {
        outbox.push_event(Event::ProgramStatus(Box::new(c)));
    }
}

/// 動いている・待っている状態の記録を消す（新しいシェルのプロンプト、呼ぶ側のキー入力）。
pub(in crate::terminal) fn drop_running(records: &mut Records, outbox: &mut Outbox) {
    use ProgramState::*;
    let gone = records.remove_where(|_, s| matches!(s.state, Idle | Working | Blocked));
    push_changes(outbox, gone);
}

/// 終わった状態の記録を消す。
pub(in crate::terminal) fn drop_finished(records: &mut Records, outbox: &mut Outbox) {
    use ProgramState::*;
    let gone = records.remove_where(|_, s| matches!(s.state, Done | Error));
    push_changes(outbox, gone);
}

/// OSC 7501。問い合わせには返事を出す。
pub(in crate::terminal) fn osc(records: &mut Records, mut sink: Sink<'_>, command: Command<'_>) {
    let changes = match command.report() {
        Some(Report::Query) => {
            let terminator = command.terminator();
            sink.reply_with(|out| write_query_reply(out, terminator));
            return;
        }
        Some(Report::Set { id, status }) => {
            records.set(id.to_string(), ProgramStatus::from_report(status))
        }
        Some(Report::Clear { id }) => records.clear(id),
        None => return,
    };
    push_changes(sink.outbox, changes);
}

// ---- 呼ぶ側の API ----

impl Terminal {
    /// いま持っているプログラムの状態の記録（OSC 7501）。更新が古い順で、id は根の記録が空。
    /// `app` は、報告に無ければ親の記録から引き継いだもの。
    pub fn program_status(&self) -> Vec<(String, ProgramStatus)> {
        self.state.program_status.all()
    }

    /// 動いている・待っている状態の記録（working・blocked・idle）を消す。プロセスが終わったときに呼ぶ
    /// （シェルのプロンプトは OSC 133 の `A` で、ターミナルが自分で気づく）。
    pub fn program_status_drop_running(&mut self) {
        self.state.drop_running_program_status();
    }

    /// キーを押したことを知らせる。終わった・失敗した状態の記録（done・error）を消す
    /// （窓がフォーカスを得たときは [`Terminal::set_focus`] が同じことをする）。
    pub fn program_status_key_pressed(&mut self) {
        self.state.drop_finished_program_status();
    }
}

#[cfg(test)]
mod tests {
    //! プログラムの状態の命令のテスト。期待値はリテラルで書く。

    use super::*;
    use crate::terminal::decode::testing::{decode_all_splits, typed_osc};

    fn report(data: &[u8]) -> Option<Report<'_>> {
        from_osc(data, true).expect("OSC 7501").report()
    }

    fn status(state: ProgramState) -> Status<'static> {
        Status {
            state,
            kind: None,
            progress: None,
            app: None,
            title: None,
            msg: None,
        }
    }

    #[test]
    fn number_must_be_exactly_7501() {
        assert!(from_osc(b"7501;?", true).is_some());
        assert!(from_osc(b"7501", true).is_some());
        for data in [&b"07501;?"[..], b"750;?", b"75011;?", b""] {
            assert_eq!(from_osc(data, true), None, "{data:?}");
        }
        let c = from_osc(b"7501;state=idle", false).unwrap();
        assert_eq!(c.number(), 7501);
        assert_eq!(c.text(), b"state=idle");
        assert_eq!(c.data(), b"7501;state=idle");
        assert_eq!(c.terminator(), Terminator::St);
    }

    #[test]
    fn query() {
        assert_eq!(report(b"7501;?"), Some(Report::Query));
        assert_eq!(report(b"7501; ? "), Some(Report::Query));
        assert_eq!(report(b"7501"), None);
        assert_eq!(report(b"7501;??"), None);
    }

    #[test]
    fn states_and_fields() {
        assert_eq!(
            report(b"7501;state=idle"),
            Some(Report::Set {
                id: "",
                status: status(ProgramState::Idle)
            })
        );
        assert_eq!(
            report(
                b"7501;id=a/b:state=blocked:kind=auth:progress=100:app=x.y:title=dA:msg=bWVzc2FnZQ"
            ),
            Some(Report::Set {
                id: "a/b",
                status: Status {
                    state: ProgramState::Blocked,
                    kind: Some(ProgramKind::Auth),
                    progress: Some(100),
                    app: Some("x.y"),
                    title: Some("t".into()),
                    msg: Some("message".into()),
                }
            })
        );
        // kind は blocked のときだけ、progress は working・blocked のときだけ使う
        assert_eq!(
            report(b"7501;state=working:kind=auth:progress=5"),
            Some(Report::Set {
                id: "",
                status: Status {
                    progress: Some(5),
                    ..status(ProgramState::Working)
                }
            })
        );
        assert_eq!(
            report(b"7501;state=done:kind=auth:progress=5"),
            Some(Report::Set {
                id: "",
                status: status(ProgramState::Done)
            })
        );
        // 使えない progress・kind・app は無いものとして扱う
        assert_eq!(
            report(b"7501;state=blocked:kind=nope:progress=101:app="),
            Some(Report::Set {
                id: "",
                status: status(ProgramState::Blocked)
            })
        );
        assert_eq!(
            report(b"7501;state=error:progress=+5"),
            Some(Report::Set {
                id: "",
                status: status(ProgramState::Error)
            })
        );
        assert_eq!(
            report(b"7501;id=a:state=clear"),
            Some(Report::Clear { id: Some("a") })
        );
        assert_eq!(
            report(b"7501;state=clear"),
            Some(Report::Clear { id: None })
        );
    }

    #[test]
    fn dropped_reports() {
        for bad in [
            &b"7501;"[..],
            b"7501;id=a",
            b"7501;state=nope",
            b"7501;state=Idle",
            b"7501;state=idle:id=a//b",
            b"7501;state=idle:id=/a",
            b"7501;state=idle:id=a/",
            b"7501;state=idle:app=abcdefghijklmnopqrstuvwxyzabcdefg",
            b"7501;state=idle:title=a.b",
            b"7501;state=idle:msg=Y",
            b"7501;state=idle:msg=Cg",
            b"7501;state=idle:msg=/w",
            b"7501;state=clear:msg=Cg",
            b"7501;state=idle\xff",
        ] {
            assert_eq!(report(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn pair_rules() {
        // `id` の値に使えない字がある対は、後ろに正しい `id` があっても報告ごと捨てる
        assert_eq!(report(b"7501;id=a!b:id=c:state=done"), None);
        // 値に使えない字のある `title` は読み飛ばす（報告は捨てない）
        assert_eq!(
            report(b"7501;state=idle:title=!"),
            Some(Report::Set {
                id: "",
                status: status(ProgramState::Idle)
            })
        );
        // `id` の字は使えるが文法が壊れているものは、後ろの正しい `id` が勝つ
        assert_eq!(
            report(b"7501;id=a//b:id=d:state=error"),
            Some(Report::Set {
                id: "d",
                status: status(ProgramState::Error)
            })
        );
        // 17 バイト以上のキーでも、値に使えない字があれば読み飛ばすだけ
        assert_eq!(
            report(b"7501;abcdefghijklmnopq=!:state=idle:id=e"),
            Some(Report::Set {
                id: "e",
                status: status(ProgramState::Idle)
            })
        );
        assert_eq!(report(b"7501;abcdefghijklmnopq=1:state=idle"), None);
        // 16 バイトのキーは知らないキーとして読み飛ばす
        assert!(report(b"7501;abcdefghijklmnop=1:state=idle").is_some());
        // 同じキーは最後が勝つ・空白は除く・`=` の無い対や英小文字でないキーは読み飛ばす
        assert_eq!(
            report(b"7501;state=done: state = idle :x:Kind=auth:=1"),
            Some(Report::Set {
                id: "",
                status: status(ProgramState::Idle)
            })
        );
    }

    #[test]
    fn title_padding() {
        let title = |data: &[u8]| match report(data) {
            Some(Report::Set { status, .. }) => status.title,
            other => panic!("{data:?} {other:?}"),
        };
        assert_eq!(title(b"7501;state=done:title=YQ"), Some("a".into()));
        assert_eq!(title(b"7501;state=done:title=YQ=="), Some("a".into()));
        assert_eq!(title(b"7501;state=done:title=YQ="), Some("a".into()));
        assert_eq!(title(b"7501;state=done:title="), Some("".into()));
        // 長さを 4 で割った余りが 1 の値は読めない
        assert_eq!(report(b"7501;state=done:title=Y"), None);
        assert_eq!(report(b"7501;state=done:title=YWJjZ"), None);
    }

    #[test]
    fn limits() {
        // title は base64 で 256 バイト・戻して 192 バイトまで
        let ok = format!("7501;state=done:title={}", "YWJj".repeat(64));
        assert!(report(ok.as_bytes()).is_some());
        let long = format!("7501;state=done:title={}", "YWJj".repeat(64) + "YQ");
        assert_eq!(report(long.as_bytes()), None);
        // id は 128 バイト・部分 32 バイト・深さ 8 まで
        let seg = "a".repeat(32);
        let ok = format!("7501;state=done:id={seg}/{seg}/{seg}/{}", "a".repeat(29));
        assert!(report(ok.as_bytes()).is_some());
        let long = format!("7501;state=done:id={seg}/{seg}/{seg}/{}", "a".repeat(30));
        assert_eq!(report(long.as_bytes()), None);
        assert_eq!(
            report(format!("7501;state=done:id={}", "a".repeat(33)).as_bytes()),
            None
        );
        assert!(report(b"7501;state=done:id=a/b/c/d/e/f/g/h").is_some());
        assert_eq!(report(b"7501;state=done:id=a/b/c/d/e/f/g/h/i"), None);
        // 列全体（`ESC ]` と ST を含む）は 4096 バイトまで
        let pad = |n: usize| format!("7501;state=done:{}", "x".repeat(n));
        let fits = 4096 - 4 - pad(0).len();
        assert!(report(pad(fits).as_bytes()).is_some());
        assert_eq!(report(pad(fits + 1).as_bytes()), None);
    }

    #[test]
    fn names() {
        assert_eq!(ProgramState::Blocked.name(), "blocked");
        assert_eq!(ProgramKind::Permission.name(), "permission");
    }

    #[test]
    fn query_reply_bytes() {
        let mut out = Vec::new();
        write_query_reply(&mut out, Terminator::Bel);
        assert_eq!(
            out,
            b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x07"
        );
        out.clear();
        write_query_reply(&mut out, Terminator::St);
        assert_eq!(
            out,
            b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
        );
    }

    /// プログラムの状態の OSC が型付きの命令になり、先頭にゼロのある番号は未解釈のまま届く。
    #[test]
    fn program_status_osc_is_typed() {
        let kinds = typed_osc(&decode_all_splits(b"\x1b]7501;?\x07\x1b]07501;?\x07"));
        let s = |v: &str| v.to_string();
        assert_eq!(
            kinds,
            vec![
                ("status", b"7501;?".to_vec(), true, s("Some(Query)")),
                ("raw", b"07501;?".to_vec(), true, s("")),
            ]
        );
    }
}
