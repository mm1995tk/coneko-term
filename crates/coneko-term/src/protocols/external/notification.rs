//! 通知: kitty の desktop notifications（OSC 99）の命令の読み取りと返答の書き出し、通知の組み立て。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/desktop-notifications/>
//!
//! キー・値・区切りの定義は `terminal-specs` の `kitty::notification` のものを使う。
//!
//! 1 つの OSC（通知の塊 1 つ）を読んで値にすること（`Command::chunk`）と、base64 を戻した後の中身を読むこと
//! （`buttons`）と、PTY へ返す返事（`Reply`）を書くことに加えて、読んだ塊を組み立てて、外へ知らせるもの
//! （`Output`）を返すところまでを行う（`apply`）。それをイベント（[`crate::Event::Notification`] など）にすることと、
//! 呼ぶ側の答え（[`crate::Terminal::notification_activated`] など）を出口に入れることは入出力の係（`crate::driver`）が
//! する。OS の通知を出すことと、アイコンの画像（`p=icon`）の読み込みはしない。
//!
//! - `d=0` で分けて送られた通知は、`d=1`（既定）の塊が来たところで 1 つにそろえる。題名（`p=title`）
//!   と本文（`p=body`）とボタン（`p=buttons`）は別々に溜める。`i` が同じ塊は同じ通知。`i` が無い塊は
//!   すべて同じ 1 つの通知として扱う。`i` 以外の鍵は、後の塊に書いてあれば上書きする。
//! - `e`（base64 か）は塊ごと。同じ種類で続けて届いた `e=1` の塊は、つなげてから戻す（どこで分けてもよい）。
//!   `e` の無い塊は、同じ種類の前の塊と同じに読む（最初の塊なら、そのままの字）。
//! - 題名も本文も空の通知は捨てる。
//! - `i` に使えるのは `[a-zA-Z0-9_+.-]` だけ。それ以外を含む塊は捨てる（`i` は PTY への返事に
//!   そのまま入るので、制御文字を通さないため。塊を読むときに確かめる）。
//! - 知らない `p`、読めない値、大きすぎる通知は捨てる。

use terminal_specs::spec::kitty::notification::{
    is_identifier_byte, write_activated, write_alive_reply, write_closed, write_support_reply,
    Action, Closed, MetadataKey, Occasion, Support, ACTION_DISABLE, BUTTON_SEPARATOR,
    LIST_SEPARATOR, MIN_TIMEOUT,
};
use terminal_specs::spec::kitty::{metadata_pairs, OperatingSystemCommand as KittyOsc};

use crate::support::{base64, decimal};
use crate::vt::osc;
use crate::vt::osc::Terminator;
/// `p` の値（[`Chunk::payload_type`]）。
use terminal_specs::spec::kitty::notification::PayloadType;
use terminal_specs::WriteSequence;

/// 通知を押したときの動き（`a`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actions {
    /// 押されたらウィンドウを前に出す（`focus`）。
    pub focus: bool,
    /// 押されたことをアプリケーションへ知らせる（`report`）。
    pub report: bool,
}

impl Actions {
    /// `a` の値（`,` 区切り。既定から順に当てる。知らない値は読み飛ばす）。
    fn parse(v: &str) -> Actions {
        let mut a = Actions::default();
        for t in v.split(LIST_SEPARATOR as char) {
            let (on, name) = match t.strip_prefix(ACTION_DISABLE as char) {
                Some(name) => (false, name),
                None => (true, t),
            };
            match Action::try_from(name.as_bytes()) {
                Ok(Action::Focus) => a.focus = on,
                Ok(Action::Report) => a.report = on,
                Err(_) => {}
            }
        }
        a
    }
}

impl Default for Actions {
    fn default() -> Self {
        Actions {
            focus: true,
            report: false,
        }
    }
}

/// いつ通知を出すか（`o`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    /// いつでも（`always`、既定）。
    #[default]
    Always,
    /// ウィンドウがフォーカスされていないとき（`unfocused`）。
    Unfocused,
    /// ウィンドウが見えていないとき（`invisible`）。
    Invisible,
}

impl When {
    fn parse(v: &str) -> Option<When> {
        Some(match Occasion::try_from(v.as_bytes()).ok()? {
            Occasion::Always => When::Always,
            Occasion::Unfocused => When::Unfocused,
            Occasion::Invisible => When::Invisible,
        })
    }
}

/// `p=?` への返事に書く、対応していることの一覧。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotificationSupport {
    /// 対応する `a` の値（`focus`、`report`）。
    pub actions: Vec<String>,
    /// 対応する `o` の値。
    pub when: Vec<String>,
    /// 対応する `p` の値。
    pub payloads: Vec<String>,
    /// 対応する `u` の値。
    pub urgencies: Vec<u8>,
    /// `c=1`（閉じたことの報告）に対応するか。
    pub close_report: bool,
    /// `w`（消えるまでの時間）に対応するか。
    pub timeout: bool,
    /// 対応する `s`（音）の値。
    pub sounds: Vec<String>,
    /// 対応する `t`（種類）の値。
    pub types: Vec<String>,
}

/// 通知の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Command<'a> {
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の番号（Ps）。99。
    pub const NUMBER: u32 = KittyOsc::Notification as u32;

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        Self::NUMBER
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`99;i=1;Hello` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        osc::split(self.data).1.unwrap_or_default()
    }

    /// OSC の終わり。
    #[cfg(test)]
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 中身を塊 1 つとして読む。次のときは `None`（塊ごと捨てる）。
    ///
    /// - Ps の後に `;` が無い。
    /// - メタデータが UTF-8 でない。
    /// - `i` に使えない字（英字・数字と `_` `+` `.` `-` 以外）がある（`i` は返答にそのまま入るので）。
    /// - `p` が知らない値。
    pub fn chunk(self) -> Option<Chunk<'a>> {
        chunk(osc::split(self.data).1?)
    }
}

/// 通知の塊 1 つ（`メタデータ ; ペイロード`）。同じキーが何度もあれば、後のものを読む（`t`・`n` は全部）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Chunk<'a> {
    meta: &'a str,
    /// `i`（無ければ空）。字は確かめてある。
    pub id: &'a str,
    /// `d`。最後の塊か（既定は真）。
    pub done: bool,
    /// `p`。ペイロードの種類（既定は題名）。
    pub payload_type: PayloadType,
    /// `e`。ペイロードが base64 か。書いていなければ `None`。
    pub base64: Option<bool>,
    /// `a`。
    pub actions: Option<Actions>,
    /// `o`。知らない値は読み飛ばす（前の `o` が残る）。
    pub when: Option<When>,
    /// `u`（0〜2）。範囲の外は読み飛ばす。
    pub urgency: Option<u8>,
    /// `c`。
    pub report_close: Option<bool>,
    /// `w`（-1 以上）。範囲の外は読み飛ばす。
    pub timeout: Option<i32>,
    /// `f`（base64 のまま。[`crate::support::base64::decode_chunked`] で戻す。戻せなければ、値が無いものとして扱う）。
    pub app_name: Option<&'a str>,
    /// `s`（base64 のまま。`f` と同じ）。
    pub sound: Option<&'a str>,
    /// `g`。空でなく、字が確かめてあるものだけ。
    pub icon_cache_id: Option<&'a str>,
    /// ペイロード（`e` に従って、base64 か、そのままの字）。
    pub payload: &'a [u8],
}

impl<'a> Chunk<'a> {
    /// `t`（通知の種類）を、書いてある順に、base64 のまま 1 つずつ。
    pub fn types(&self) -> impl Iterator<Item = &'a str> {
        values(self.meta, MetadataKey::Type)
    }

    /// `n`（アイコンの名前）を、書いてある順に、base64 のまま 1 つずつ。
    pub fn icon_names(&self) -> impl Iterator<Item = &'a str> {
        values(self.meta, MetadataKey::IconName)
    }
}

/// メタデータを `キー=値` に分ける。`=` の無いものは読み飛ばす。
fn pairs(meta: &str) -> impl Iterator<Item = (&str, &str)> {
    metadata_pairs(meta).filter_map(|(key, value)| Some((key, value?)))
}

fn key(k: &str) -> Option<MetadataKey> {
    match k.as_bytes() {
        [b] => MetadataKey::try_from(*b).ok(),
        _ => None,
    }
}

fn values(meta: &str, wanted: MetadataKey) -> impl Iterator<Item = &str> {
    pairs(meta).filter_map(move |(k, v)| (key(k) == Some(wanted)).then_some(v))
}

/// 識別子（`i`・`g`）に使える字だけか（空は真）。
fn is_valid_id(id: &str) -> bool {
    id.bytes().all(is_identifier_byte)
}

fn chunk(rest: &[u8]) -> Option<Chunk<'_>> {
    let (meta, payload) = osc::split(rest);
    let payload = payload.unwrap_or_default();
    let meta = std::str::from_utf8(meta).ok()?;
    let mut c = Chunk {
        meta,
        id: "",
        done: true,
        payload_type: PayloadType::Title,
        base64: None,
        actions: None,
        when: None,
        urgency: None,
        report_close: None,
        timeout: None,
        app_name: None,
        sound: None,
        icon_cache_id: None,
        payload,
    };
    let flag = |v: &str| match v {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    };
    for (k, v) in pairs(meta) {
        let Some(k) = key(k) else { continue };
        match k {
            MetadataKey::Identifier => {
                if !is_valid_id(v) {
                    return None;
                }
                c.id = v;
            }
            MetadataKey::Done => c.done = flag(v).unwrap_or(c.done),
            MetadataKey::PayloadType => {
                c.payload_type = PayloadType::try_from(v.as_bytes()).ok()?
            }
            MetadataKey::Encoding => c.base64 = flag(v).or(c.base64),
            MetadataKey::Actions => c.actions = Some(Actions::parse(v)),
            MetadataKey::Occasion => c.when = When::parse(v).or(c.when),
            MetadataKey::Urgency => {
                c.urgency = match v {
                    "0" => Some(0),
                    "1" => Some(1),
                    "2" => Some(2),
                    _ => c.urgency,
                }
            }
            MetadataKey::CloseReport => c.report_close = flag(v).or(c.report_close),
            MetadataKey::Timeout => {
                let timeout = decimal::signed(v).and_then(|w| i32::try_from(w).ok());
                c.timeout = timeout.filter(|&w| w >= MIN_TIMEOUT).or(c.timeout);
            }
            MetadataKey::ApplicationName => c.app_name = Some(v),
            MetadataKey::Sound => c.sound = Some(v),
            MetadataKey::IconCacheId if is_valid_id(v) && !v.is_empty() => {
                c.icon_cache_id = Some(v)
            }
            // `t`・`n` は [`Chunk::types`]・[`Chunk::icon_names`] で読む
            MetadataKey::IconCacheId | MetadataKey::IconName | MetadataKey::Type => {}
        }
    }
    Some(c)
}

/// `p=buttons` のペイロードを（base64 なら戻した後の字で）ボタンの名前に分ける。空なら何も返さない。
fn buttons(text: &str) -> impl Iterator<Item = &str> {
    (!text.is_empty())
        .then(|| text.split(BUTTON_SEPARATOR))
        .into_iter()
        .flatten()
}

// ---- PTY へ送る返答 ----

/// 返答に書く識別子。`i` の無い（空の）ものは `None`。
fn reply_id(id: &str) -> Option<&str> {
    (!id.is_empty()).then_some(id)
}

/// 一覧の値に書ける字だけを残す（呼ぶ側の渡した値で、返答に制御文字などが入らないように）。空になったものは除く。
fn clean(names: &[String]) -> Vec<String> {
    names
        .iter()
        .map(|name| {
            name.chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.' | '?'))
                .collect::<String>()
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// `p=?` への返事を書く。
fn write_query_reply(out: &mut impl Extend<u8>, id: &str, s: &NotificationSupport) {
    let support = Support {
        actions: &clean(&s.actions),
        close_report: s.close_report,
        occasions: &clean(&s.when),
        payload_types: &clean(&s.payloads),
        sounds: &clean(&s.sounds),
        urgencies: &s.urgencies,
        timeout: s.timeout,
        others: &[(MetadataKey::Type, &clean(&s.types))],
    };
    write_support_reply(out, reply_id(id), &support, Terminator::St);
}

/// OSC の中身を通知の命令にする。Ps（最初の `;` の前）がちょうど `99` でなければ `None`（`099` などは扱わない）。
/// 中身が読めない形でも `Some` を返す（[`Command::chunk`] が `None`）。
#[inline]
pub(crate) fn from_osc(data: &[u8], terminator: Terminator) -> Option<Command<'_>> {
    let number = osc::number(osc::split(data).0)?;
    match KittyOsc::try_from(number) {
        Ok(KittyOsc::Notification) => Some(Command { data, terminator }),
        _ => None,
    }
}

// ---- 塊の組み立てとイベント ----

/// 1 つの通知の中身の大きさの上限（バイト）。超えた通知は捨てる。
const MAX_PAYLOAD: usize = 256 * 1024;
/// 1 つの通知の種類（`t`）とアイコンの名前（`n`）の、数の合計の上限。超えた通知は捨てる。
const MAX_META_ITEMS: usize = 64;
/// 1 つの通知の種類とアイコンの名前の、大きさの合計の上限（バイト）。超えた通知は捨てる。
const MAX_META_BYTES: usize = 4096;
/// 同時に組み立て中にできる通知の数。超えたら古いものから捨てる。
const MAX_PENDING: usize = 16;

/// 組み立て終わった通知。仕様のキーを読んだ形で持つ。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notification {
    /// `i`。無ければ空。
    pub id: String,
    /// 題名（`p=title`）。題名が無い通知では、本文が入る。
    pub title: String,
    /// 本文（`p=body`）。題名が無い通知では空。
    pub body: String,
    /// 緊急度（`u`）。0 低、1 普通、2 高。指定が無ければ `None`。
    pub urgency: Option<u8>,
    /// 押されたときの動き（`a`）。
    pub actions: Actions,
    /// いつ出すか（`o`）。
    pub when: When,
    /// 閉じられたときに知らせるか（`c=1`）。
    pub report_close: bool,
    /// アプリケーションの名前（`f`）。
    pub app_name: Option<String>,
    /// 通知の種類（`t`。複数）。
    pub types: Vec<String>,
    /// 消えるまでの時間（ミリ秒、`w`）。`-1` は OS の既定、`0` は消えない。指定が無ければ `None`。
    pub timeout: Option<i32>,
    /// 音（`s`）。
    pub sound: Option<String>,
    /// アイコンの名前（`n`。複数）。
    pub icon_names: Vec<String>,
    /// アイコンの画像を指す ID（`g`）。画像そのものは読まない。
    pub icon_cache_id: Option<String>,
    /// ボタンの文字（`p=buttons`。U+2028 で区切る）。
    pub buttons: Vec<String>,
}

/// OSC 99 のうち、外へ知らせるもの。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Output {
    Notification(Box<Notification>),
    Close(String),
    Query(String),
    Alive(String),
}

/// 題名・本文・ボタンのどれに溜めるか。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    Body,
    Buttons,
}

/// 題名・本文・ボタンのどれか 1 つの、届いた分。
#[derive(Debug, Default)]
struct Text {
    /// 読み終えたバイト列。
    bytes: Vec<u8>,
    /// 続けて届いた base64。次にそのままの字が来るか、通知がそろったところで戻す。
    encoded: Vec<u8>,
    /// 前の塊が base64 だったか。
    base64: bool,
}

impl Text {
    /// 塊を 1 つ足す。溜めた base64 が戻せなければ `None`。
    fn push(&mut self, base64: Option<bool>, payload: &[u8]) -> Option<()> {
        self.base64 = base64.unwrap_or(self.base64);
        if self.base64 {
            self.encoded.extend_from_slice(payload);
        } else {
            self.flush()?;
            self.bytes.extend_from_slice(payload);
        }
        Some(())
    }

    /// 溜めた base64 を戻して、読み終えたものに足す。戻せなければ `None`。
    fn flush(&mut self) -> Option<()> {
        self.bytes
            .extend(base64::decode_chunked(&std::mem::take(&mut self.encoded))?);
        Some(())
    }

    fn finish(mut self) -> Option<String> {
        self.flush()?;
        Some(String::from_utf8_lossy(&self.bytes).into_owned())
    }
}

/// 組み立て中の通知。
#[derive(Debug, Default)]
struct Pending {
    id: String,
    title: Text,
    body: Text,
    buttons: Text,
    /// 届いた中身の大きさの合計（base64 は戻す前）。
    size: usize,
    n: Notification,
    /// 大きすぎるか、中身が読めない。そろっても通知にしない。
    dropped: bool,
}

/// 組み立て中の通知の置き場。
#[derive(Debug, Default)]
pub(crate) struct Notifications {
    pending: Vec<Pending>,
}

impl Notifications {
    /// 組み立て中のものを捨てる。
    pub(crate) fn clear(&mut self) {
        self.pending.clear();
    }

    /// `id` の組み立て中の通知の位置。無ければ作る（上限を超えるときは古いものを捨てる）。
    fn pending_for(&mut self, id: &str) -> usize {
        if let Some(i) = self.pending.iter().position(|p| p.id == id) {
            return i;
        }
        if self.pending.len() >= MAX_PENDING {
            self.pending.remove(0);
        }
        self.pending.push(Pending {
            id: id.to_string(),
            ..Default::default()
        });
        self.pending.len() - 1
    }
}

/// OSC 99 を 1 つ処理する。外へ知らせるもの（そろった通知と、閉じる・問い合わせの頼み）があれば返す。
pub(crate) fn apply(notifications: &mut Notifications, command: Command<'_>) -> Option<Output> {
    let chunk = command.chunk()?;
    let part = match chunk.payload_type {
        PayloadType::Title => Some(Part::Title),
        PayloadType::Body => Some(Part::Body),
        PayloadType::Buttons => Some(Part::Buttons),
        // `i` の無い `p=close` は何もしない（仕様）。
        PayloadType::Close => {
            return (!chunk.id.is_empty()).then(|| Output::Close(chunk.id.to_string()))
        }
        PayloadType::Query => return Some(Output::Query(chunk.id.to_string())),
        PayloadType::Alive => return Some(Output::Alive(chunk.id.to_string())),
        // アイコンの画像は読まない。鍵と、最後の塊かどうかは、ほかの塊と同じに扱う。
        PayloadType::Icon => None,
    };
    let idx = notifications.pending_for(chunk.id);
    let p = &mut notifications.pending[idx];
    if let Some(part) = part {
        p.append(part, chunk.base64, chunk.payload);
    }
    p.merge_meta(&chunk);
    if !chunk.done {
        return None;
    }
    notifications.pending.remove(idx).finish()
}

/// メタデータの値（base64）を戻して字にする。戻せなければ `None`。
fn decode_text(b64: &str) -> Option<String> {
    base64::decode_chunked(b64.as_bytes()).map(|b| String::from_utf8_lossy(&b).into_owned())
}

impl Pending {
    /// 題名・本文・ボタンのどれかに中身を足す。大きさの上限を超えるか、base64 が戻せなければ、捨てる印をつける。
    fn append(&mut self, part: Part, base64: Option<bool>, payload: &[u8]) {
        if self.dropped {
            return;
        }
        let text = match part {
            Part::Title => &mut self.title,
            Part::Body => &mut self.body,
            Part::Buttons => &mut self.buttons,
        };
        self.size += payload.len();
        if self.size > MAX_PAYLOAD || text.push(base64, payload).is_none() {
            self.dropped = true;
            (self.title, self.body, self.buttons) = Default::default();
        }
    }

    /// 塊の鍵を通知に反映する（後の塊の鍵が上書き）。
    fn merge_meta(&mut self, chunk: &Chunk<'_>) {
        let n = &mut self.n;
        if let Some(a) = chunk.actions {
            n.actions = a;
        }
        if let Some(w) = chunk.when {
            n.when = w;
        }
        if chunk.urgency.is_some() {
            n.urgency = chunk.urgency;
        }
        if let Some(c) = chunk.report_close {
            n.report_close = c;
        }
        if chunk.timeout.is_some() {
            n.timeout = chunk.timeout;
        }
        // 戻せない値は、無いものとして扱う（前の塊の値を残す）
        if let Some(f) = chunk.app_name.and_then(decode_text) {
            n.app_name = Some(f);
        }
        if let Some(s) = chunk.sound.and_then(decode_text) {
            n.sound = Some(s);
        }
        if let Some(g) = chunk.icon_cache_id {
            n.icon_cache_id = Some(g.to_string());
        }
        n.types.extend(chunk.types().filter_map(decode_text));
        n.icon_names
            .extend(chunk.icon_names().filter_map(decode_text));
        let items = n.types.len() + n.icon_names.len();
        let bytes: usize = n.types.iter().chain(&n.icon_names).map(String::len).sum();
        if items > MAX_META_ITEMS || bytes > MAX_META_BYTES {
            self.dropped = true;
            self.n.types.clear();
            self.n.icon_names.clear();
        }
    }

    fn finish(self) -> Option<Output> {
        if self.dropped {
            return None;
        }
        let mut n = self.n;
        n.id = self.id;
        n.title = self.title.finish()?;
        n.body = self.body.finish()?;
        let buttons = self.buttons.finish()?;
        n.buttons = self::buttons(&buttons).map(str::to_string).collect();
        // 題名が無ければ、本文を題名にする（仕様）
        if n.title.is_empty() {
            n.title = std::mem::take(&mut n.body);
        }
        if n.title.is_empty() {
            return None;
        }
        Some(Output::Notification(Box::new(n)))
    }
}

// ---- PTY へ送る返事（呼ぶ側の答えから） ----

/// 呼ぶ側の答えから作る、PTY へ送る返事 1 つ。入出力の係が [`Reply::write`] で出口に書く。`id` に使えない字があれば、
/// 何も書かない。
#[derive(Clone, Copy, Debug)]
pub(crate) enum Reply<'a> {
    /// 通知が押された。`button` はボタンを押したときの番号（1 始まり）。`i=` の無い通知には、仕様どおり
    /// `i=0` で返す。
    Activated {
        /// 通知の `i`。
        id: &'a str,
        /// 押したボタンの番号。
        button: Option<u32>,
    },
    /// 通知が閉じられた（`c=1` の通知にだけ送る）。
    Closed {
        /// 通知の `i`。
        id: &'a str,
    },
    /// `p=?` への返事。
    Query {
        /// 問い合わせの `i`。
        id: &'a str,
        /// 対応していること。
        support: &'a NotificationSupport,
    },
    /// `p=alive` への返事。
    Alive {
        /// 問い合わせの `i`。
        id: &'a str,
        /// まだ生きている通知の `i`。
        ids: &'a [String],
    },
}

impl WriteSequence for Reply<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        let (Reply::Activated { id, .. }
        | Reply::Closed { id }
        | Reply::Query { id, .. }
        | Reply::Alive { id, .. }) = *self;
        if !is_valid_id(id) {
            return;
        }
        match *self {
            Reply::Activated { id, button } => {
                write_activated(out, reply_id(id), button, Terminator::St);
            }
            Reply::Closed { id } => {
                write_closed(out, reply_id(id), Closed::Reported, Terminator::St);
            }
            Reply::Query { id, support } => write_query_reply(out, id, support),
            Reply::Alive { id, ids } => {
                let alive = ids.iter().map(String::as_str).filter(|id| is_valid_id(id));
                write_alive_reply(out, reply_id(id), alive, Terminator::St);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! 通知の命令の読み取りと返答のバイト列（期待値はバイトのリテラルで書き、テストする側のコードから作らない）。
    //! 端末に書いたときの塊の組み立てとイベントは `tests/terminal/notification.rs` にある。

    use super::*;
    use crate::vt::parser::read_osc;

    fn chunk_of(data: &[u8]) -> Option<Chunk<'_>> {
        from_osc(data, Terminator::St).expect("99").chunk()
    }

    fn one_chunk(data: &[u8]) -> Chunk<'_> {
        chunk_of(data).expect("読める塊")
    }

    #[test]
    fn numbers() {
        let c = from_osc(b"99;;hi", Terminator::Bel).unwrap();
        assert_eq!(c.number(), 99);
        assert_eq!(Command::NUMBER, 99);
        assert_eq!(c.text(), b";hi");
        assert_eq!(c.data(), b"99;;hi");
        assert_eq!(c.terminator(), Terminator::Bel);
        for other in [&b"099;;hi"[..], b"98;;", b"", b"9"] {
            assert_eq!(from_osc(other, Terminator::St), None, "{other:?}");
        }
        // `;` が無ければ読まない（`99;` は空の塊）
        assert_eq!(from_osc(b"99", Terminator::St).unwrap().chunk(), None);
        assert!(from_osc(b"99;", Terminator::St).unwrap().chunk().is_some());
    }

    #[test]
    fn defaults() {
        let c = one_chunk(b"99;;Hello; world");
        assert_eq!(c.id, "");
        assert!(c.done);
        assert_eq!(c.payload_type, PayloadType::Title);
        assert_eq!(c.base64, None);
        assert_eq!(c.actions, None);
        assert_eq!(c.when, None);
        assert_eq!(c.urgency, None);
        assert_eq!(c.report_close, None);
        assert_eq!(c.timeout, None);
        assert_eq!(c.app_name, None);
        assert_eq!(c.sound, None);
        assert_eq!(c.icon_cache_id, None);
        assert_eq!(c.payload, b"Hello; world");
        assert_eq!(c.types().count(), 0);
    }

    #[test]
    fn keys() {
        let c = one_chunk(
            b"99;i=a.1:d=0:p=body:e=1:a=-focus,report:o=invisible:u=2:c=1:w=-1:f=YXBw:s=c25k:g=img:t=dA==:n=bg==:t=dTI=;x",
        );
        assert_eq!(c.id, "a.1");
        assert!(!c.done);
        assert_eq!(c.payload_type, PayloadType::Body);
        assert_eq!(c.base64, Some(true));
        assert_eq!(
            c.actions,
            Some(Actions {
                focus: false,
                report: true
            })
        );
        assert_eq!(c.when, Some(When::Invisible));
        assert_eq!(c.urgency, Some(2));
        assert_eq!(c.report_close, Some(true));
        assert_eq!(c.timeout, Some(-1));
        assert_eq!(c.app_name, Some("YXBw"));
        assert_eq!(c.sound, Some("c25k"));
        assert_eq!(c.icon_cache_id, Some("img"));
        assert_eq!(c.types().collect::<Vec<_>>(), ["dA==", "dTI="]);
        assert_eq!(c.icon_names().collect::<Vec<_>>(), ["bg=="]);
    }

    #[test]
    fn values_out_of_range_are_skipped() {
        let c = one_chunk(b"99;d=0:d=2:e=1:e=x:o=unfocused:o=bogus:u=1:u=3:u=02:c=1:c=9:w=5:w=-2:w=+7:g=ok:g=:g=b\\d:a=focus,zzz;");
        assert!(!c.done);
        assert_eq!(c.base64, Some(true));
        assert_eq!(c.when, Some(When::Unfocused));
        assert_eq!(c.urgency, Some(1));
        assert_eq!(c.report_close, Some(true));
        assert_eq!(c.timeout, Some(5));
        assert_eq!(c.icon_cache_id, Some("ok"));
        assert_eq!(c.actions, Some(Actions::default()));
        // 後の `a` が勝ち、既定から当て直す
        assert_eq!(
            one_chunk(b"99;a=report:a=-focus;").actions,
            Some(Actions {
                focus: false,
                report: false
            })
        );
        // 長いキー・`=` の無いものは読み飛ばす
        assert_eq!(one_chunk(b"99;ii=x:i:zz;").id, "");
    }

    #[test]
    fn payload_types() {
        for (name, t) in [
            (&b"title"[..], PayloadType::Title),
            (b"body", PayloadType::Body),
            (b"close", PayloadType::Close),
            (b"?", PayloadType::Query),
            (b"alive", PayloadType::Alive),
            (b"icon", PayloadType::Icon),
            (b"buttons", PayloadType::Buttons),
        ] {
            let data = [&b"99;p="[..], name, b";"].concat();
            assert_eq!(one_chunk(&data).payload_type, t);
        }
    }

    #[test]
    fn rejected_chunks() {
        assert_eq!(chunk_of(b"99;p=bogus;x"), None);
        assert_eq!(chunk_of(b"99;i=a b;x"), None);
        assert_eq!(chunk_of(b"99;i=ok:i=\x1b;x"), None);
        assert_eq!(chunk_of(b"99;i=\xff;x"), None);
    }

    #[test]
    fn buttons_split() {
        assert_eq!(buttons("").count(), 0);
        assert_eq!(buttons("Yes").collect::<Vec<_>>(), ["Yes"]);
        assert_eq!(
            buttons("Yes\u{2028}No\u{2028}").collect::<Vec<_>>(),
            ["Yes", "No", ""]
        );
    }

    fn out(reply: Reply<'_>) -> Vec<u8> {
        let mut out = Vec::new();
        reply.write(&mut out);
        out
    }

    #[test]
    fn reply_bytes() {
        let activated = |id, button| out(Reply::Activated { id, button });
        assert_eq!(activated("1", None), b"\x1b]99;i=1;\x1b\\");
        assert_eq!(activated("1", Some(2)), b"\x1b]99;i=1;2\x1b\\");
        assert_eq!(activated("", None), b"\x1b]99;i=0;\x1b\\");
        assert_eq!(activated("bad\x1b", None), b"");
        let closed = |id| out(Reply::Closed { id });
        assert_eq!(closed("1"), b"\x1b]99;i=1:p=close;\x1b\\");
        assert_eq!(closed(""), b"\x1b]99;i=0:p=close;\x1b\\");
        assert_eq!(closed("a:b"), b"");
        let alive = |id, ids: &[&str]| {
            let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
            out(Reply::Alive { id, ids: &ids })
        };
        assert_eq!(
            alive("9", &["a", "b c", "d"]),
            b"\x1b]99;i=9:p=alive;a,d\x1b\\"
        );
        assert_eq!(alive("", &[]), b"\x1b]99;p=alive;\x1b\\");
        assert_eq!(alive(";", &[]), b"");
    }

    #[test]
    fn query_reply_bytes() {
        assert_eq!(
            out(Reply::Query {
                id: "",
                support: &NotificationSupport::default()
            }),
            b"\x1b]99;p=?;o=always:p=title\x1b\\"
        );
        let s = NotificationSupport {
            actions: vec!["focus".into(), "report".into()],
            when: vec!["always".into(), "unfocused".into()],
            payloads: vec!["title".into(), "?".into(), "x;y".into()],
            urgencies: vec![0, 1, 2],
            close_report: true,
            timeout: true,
            sounds: vec!["system".into()],
            types: vec![";".into()],
        };
        assert_eq!(
            out(Reply::Query { id: "q", support: &s }),
            &b"\x1b]99;i=q:p=?;a=focus,report:c=1:o=always,unfocused:p=title,?,xy:s=system:u=0,1,2:w=1\x1b\\"[..]
        );
        assert_eq!(
            out(Reply::Query {
                id: "\x07",
                support: &s
            }),
            b""
        );
    }

    /// 通知の命令が、番号・本文・終端を保って届く。
    #[test]
    fn notification_osc_is_typed() {
        let kinds = read_osc(b"\x1b]99;i=1;hi\x07", |d, terminator| {
            from_osc(d, terminator).map(|c| (c.data().to_vec(), c.terminator() == Terminator::Bel))
        });
        assert_eq!(kinds, [Some((b"99;i=1;hi".to_vec(), true))]);
    }
}
