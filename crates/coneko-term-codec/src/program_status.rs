//! プログラムの状態の報告の命令（Rex の Program Status Protocol、OSC 7501）と、問い合わせへの返答の書き出し。
//!
//! キー・値・区切り・上限の定義は `terminal-control-functions` の `rex` のものを使う。
//!
//! ここは、1 つの報告を読んで、上限と文法を確かめた値にすること（[`Command::report`]）と、返答のバイト列を
//! 書くことだけをする。記録（id ごとに 1 つ）・記録の数の上限と追い出し・親からの `app` の継承・記録の寿命
//! （プロンプト・フォーカス・キーで消えること）と、イベントは端末本体が持つ。

use terminal_control_functions::rex::{
    self, is_segment_byte, is_value_byte, Key, ReplyKey, KEY_SEPARATOR, KEY_VALUE_SEPARATOR,
    LIST_SEPARATOR, MAX_APP_BYTES, MAX_ID_BYTES, MAX_ID_DEPTH, MAX_ID_SEGMENT_BYTES, MAX_KEY_BYTES,
    MAX_MESSAGE_DECODED_BYTES, MAX_MESSAGE_ENCODED_BYTES, MAX_PROGRESS, MAX_SEQUENCE_BYTES,
    MAX_TITLE_DECODED_BYTES, MAX_TITLE_ENCODED_BYTES, QUERY,
};

pub use crate::osc::Terminator;
use crate::{base64, osc};
/// 記録の数の上限と、`id` の部分どうしの区切り（端末本体の記録が使う）。
pub use terminal_control_functions::rex::{ID_SEGMENT_SEPARATOR, MAX_RECORDS};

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
        Some(match rex::Kind::from_name(s.as_bytes())? {
            rex::Kind::Permission => ProgramKind::Permission,
            rex::Kind::Question => ProgramKind::Question,
            rex::Kind::Auth => ProgramKind::Auth,
            _ => return None,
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
    pub const NUMBER: u32 = rex::OperatingSystemCommand::ProgramStatus.number();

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
        let state = rex::State::from_name(pairs.get(Key::State)?.as_bytes())?;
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
            _ => return None,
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
pub fn write_query_reply(out: &mut Vec<u8>, terminator: Terminator) {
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
pub fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    match rex::OperatingSystemCommand::from_number(osc::number(osc::split(data).0)?) {
        Some(rex::OperatingSystemCommand::ProgramStatus) => Some(Command {
            data,
            terminator: Terminator::from_bell(bell_terminated),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
