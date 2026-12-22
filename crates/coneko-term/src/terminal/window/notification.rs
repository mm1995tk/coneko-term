//! kitty の desktop notifications（OSC 99）: 命令の読み取りと返答の書き出し、通知の組み立てとイベント。
//!
//! 仕様: <https://sw.kovidgoyal.net/kitty/desktop-notifications/>
//!
//! キー・値・区切りの定義は `terminal-control-functions` の `kitty::notification` のものを使う。
//!
//! 1 つの OSC（通知の塊 1 つ）を読んで値にすること（[`Command::chunk`]）と、base64 を戻した後の中身を読むこと
//! （[`buttons`]）と、PTY へ返す返事のバイト列を書くことに加えて、読んだ塊を組み立ててイベント
//! （[`crate::Event::Notification`] など）にするところまでを行う。OS の通知を出すことと、アイコンの画像
//! （`p=icon`）の読み込みはしない。
//!
//! - `d=0` で分けて送られた通知は、`d=1`（既定）の塊が来たところで 1 つにそろえる。題名（`p=title`）
//!   と本文（`p=body`）とボタン（`p=buttons`）は別々に溜める。`i` が同じ塊は同じ通知。`i` が無い塊は
//!   すべて同じ 1 つの通知として扱う。`i` 以外の鍵は、後の塊に書いてあれば上書きする。
//! - `e=1`（base64）は、そろった後で戻す。
//! - 題名も本文も空の通知は捨てる。
//! - `i` に使えるのは `[a-zA-Z0-9_+.-]` だけ。それ以外を含む塊は捨てる（`i` は PTY への返事に
//!   そのまま入るので、制御文字を通さないため。塊を読むときに確かめる）。
//! - 知らない `p`、読めない値、大きすぎる通知は捨てる。

use std::io::Write as _;

use terminal_control_functions::kitty::notification::{
    is_identifier_byte, Action, MetadataKey, Occasion, ACTION_DISABLE, BUTTON_SEPARATOR,
    KEY_SEPARATOR, KEY_VALUE_SEPARATOR, LIST_SEPARATOR, METADATA_END, MIN_TIMEOUT,
    RESERVED_IDENTIFIER,
};
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;

use crate::support::vt::base64;
use crate::support::vt::osc;
use crate::support::vt::osc::Terminator;
use crate::terminal::outbox::Outbox;
use crate::terminal::Event;
use crate::terminal::Terminal;
/// `p` の値（[`Chunk::payload_type`]）。
use terminal_control_functions::kitty::notification::PayloadType;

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
pub struct Command<'a> {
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
        osc::split(self.data).1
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
        let sep = self.data.iter().position(|&b| b == METADATA_END)?;
        chunk(&self.data[sep + 1..])
    }
}

/// 通知の塊 1 つ（`メタデータ ; ペイロード`）。同じキーが何度もあれば、後のものを読む（`t`・`n` は全部）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk<'a> {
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
    /// `f`（base64 のまま。[`crate::support::vt::base64::decode_chunked`] で戻す。戻せなければ、値が無いものとして扱う）。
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
    meta.split(KEY_SEPARATOR as char)
        .filter_map(|kv| kv.split_once(KEY_VALUE_SEPARATOR as char))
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
                if let Ok(u @ 0..=2) = v.parse::<u8>() {
                    c.urgency = Some(u);
                }
            }
            MetadataKey::CloseReport => c.report_close = flag(v).or(c.report_close),
            MetadataKey::Timeout => {
                if let Ok(w) = v.parse::<i32>() {
                    if w >= MIN_TIMEOUT {
                        c.timeout = Some(w);
                    }
                }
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

/// 返答の始まり（`ESC ] 99 ;`）を書く。
fn write_head(out: &mut Vec<u8>) {
    osc::write_start(out);
    let _ = write!(out, "{}", u32::from(KittyOsc::Notification));
    out.push(METADATA_END);
}

fn write_end(out: &mut Vec<u8>) {
    Terminator::St.write(out);
}

/// `i` の無い通知への返答に使う識別子（仕様: `0`）。字が使えなければ `None`（返答を書かない）。
fn reply_id(id: &str) -> Option<&str> {
    let id = if id.is_empty() {
        RESERVED_IDENTIFIER
    } else {
        id
    };
    is_valid_id(id).then_some(id)
}

/// 通知が押されたことの返答を書く。`button` はボタンを押したときの番号（1 始まり）。`i=` の無い通知には、
/// 仕様どおり `i=0` で返す。`id` に使えない字があれば何も書かない。
pub(in crate::terminal) fn write_activated(out: &mut Vec<u8>, id: &str, button: Option<u32>) {
    let Some(id) = reply_id(id) else { return };
    write_head(out);
    let _ = write!(
        out,
        "{}{}{id}",
        u8::from(MetadataKey::Identifier) as char,
        KEY_VALUE_SEPARATOR as char
    );
    out.push(METADATA_END);
    if let Some(b) = button {
        let _ = write!(out, "{b}");
    }
    write_end(out);
}

/// 通知が閉じられたことの返答（`c=1` の通知にだけ送る）を書く。`id` に使えない字があれば何も書かない。
pub(in crate::terminal) fn write_closed(out: &mut Vec<u8>, id: &str) {
    let Some(id) = reply_id(id) else { return };
    write_head(out);
    let kv = KEY_VALUE_SEPARATOR as char;
    let _ = write!(
        out,
        "{}{kv}{id}{}{}{kv}{}",
        u8::from(MetadataKey::Identifier) as char,
        KEY_SEPARATOR as char,
        u8::from(MetadataKey::PayloadType) as char,
        PayloadType::Close.name()
    );
    out.push(METADATA_END);
    write_end(out);
}

/// 問い合わせ（`p=?`・`p=alive`）への返答の、メタデータ（`[i=…:]p=…`）を書く。
fn write_query_head(out: &mut Vec<u8>, id: &str, payload: PayloadType) {
    write_head(out);
    let kv = KEY_VALUE_SEPARATOR as char;
    if !id.is_empty() {
        let _ = write!(
            out,
            "{}{kv}{id}{}",
            u8::from(MetadataKey::Identifier) as char,
            KEY_SEPARATOR as char
        );
    }
    let _ = write!(
        out,
        "{}{kv}{}",
        u8::from(MetadataKey::PayloadType) as char,
        payload.name()
    );
    out.push(METADATA_END);
}

/// 一覧の値に書ける字だけを残す（呼ぶ側の渡した値で、返答に制御文字などが入らないように）。
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '+' | '.' | '?'))
        .collect()
}

/// `キー=値,値,…`。値が 1 つも残らなければ `None`。
fn list<T: AsRef<str>>(key: MetadataKey, items: &[T]) -> Option<String> {
    let v: Vec<String> = items.iter().map(|s| clean(s.as_ref())).collect();
    let v: Vec<&str> = v
        .iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    (!v.is_empty()).then(|| {
        format!(
            "{}{}{}",
            u8::from(key) as char,
            KEY_VALUE_SEPARATOR as char,
            v.join(&(LIST_SEPARATOR as char).to_string())
        )
    })
}

/// `p=?` への返事を書く。`id` に使えない字があれば何も書かない。
pub(in crate::terminal) fn write_query_reply(out: &mut Vec<u8>, id: &str, s: &NotificationSupport) {
    if !is_valid_id(id) {
        return;
    }
    let kv = KEY_VALUE_SEPARATOR as char;
    let flag = |key: MetadataKey| format!("{}{kv}1", u8::from(key) as char);
    let urgencies: Vec<String> = s.urgencies.iter().map(u8::to_string).collect();
    let parts: Vec<Option<String>> = vec![
        list(MetadataKey::Actions, &s.actions),
        s.close_report.then(|| flag(MetadataKey::CloseReport)),
        list(MetadataKey::Occasion, &s.when).or_else(|| {
            Some(format!(
                "{}{kv}{}",
                u8::from(MetadataKey::Occasion) as char,
                Occasion::Always.name()
            ))
        }),
        list(MetadataKey::PayloadType, &s.payloads),
        list(MetadataKey::Sound, &s.sounds),
        list(MetadataKey::Type, &s.types),
        list(MetadataKey::Urgency, &urgencies),
        s.timeout.then(|| flag(MetadataKey::Timeout)),
    ];
    let body = parts
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(&(KEY_SEPARATOR as char).to_string());
    write_query_head(out, id, PayloadType::Query);
    out.extend_from_slice(body.as_bytes());
    write_end(out);
}

/// `p=alive` への返事を書く。`ids` はまだ生きている通知の `i`（使えない字のあるものは書かない）。`id` に
/// 使えない字があれば何も書かない。
pub(in crate::terminal) fn write_alive_reply<S: AsRef<str>>(
    out: &mut Vec<u8>,
    id: &str,
    ids: &[S],
) {
    if !is_valid_id(id) {
        return;
    }
    write_query_head(out, id, PayloadType::Alive);
    let ids = ids
        .iter()
        .map(AsRef::as_ref)
        .filter(|i| is_valid_id(i))
        .collect::<Vec<_>>();
    out.extend_from_slice(ids.join(&(LIST_SEPARATOR as char).to_string()).as_bytes());
    write_end(out);
}

/// OSC の中身を通知の命令にする。Ps（最初の `;` の前）がちょうど `99` でなければ `None`（`099` などは扱わない）。
/// 中身が読めない形でも `Some` を返す（[`Command::chunk`] が `None`）。
#[inline]
pub(in crate::terminal) fn from_osc(data: &[u8], bell_terminated: bool) -> Option<Command<'_>> {
    let number = osc::number(osc::split(data).0)?;
    match KittyOsc::try_from(number) {
        Ok(KittyOsc::Notification) => Some(Command {
            data,
            terminator: Terminator::from_bell(bell_terminated),
        }),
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
    /// 題名（`p=title`）。
    pub title: String,
    /// 本文（`p=body`）。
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
pub(in crate::terminal) enum Output {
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

/// 組み立て中の通知。
#[derive(Debug, Default)]
struct Pending {
    id: String,
    title: Vec<u8>,
    title_b64: bool,
    body: Vec<u8>,
    body_b64: bool,
    buttons: Vec<u8>,
    buttons_b64: bool,
    n: Notification,
    too_big: bool,
}

/// 組み立て中の通知の置き場。
#[derive(Debug, Default)]
pub(in crate::terminal) struct Notifications {
    pending: Vec<Pending>,
}

impl Notifications {
    /// 組み立て中のものを捨てる。
    pub(in crate::terminal) fn clear(&mut self) {
        self.pending.clear();
    }

    /// OSC 99 を 1 つ処理する。
    pub(in crate::terminal) fn command(&mut self, command: Command<'_>) -> Option<Output> {
        let chunk = command.chunk()?;
        let part = match chunk.payload_type {
            PayloadType::Title => Part::Title,
            PayloadType::Body => Part::Body,
            PayloadType::Buttons => Part::Buttons,
            // `i` の無い `p=close` は何もしない（仕様）。
            PayloadType::Close => {
                return (!chunk.id.is_empty()).then(|| Output::Close(chunk.id.to_string()))
            }
            PayloadType::Query => return Some(Output::Query(chunk.id.to_string())),
            PayloadType::Alive => return Some(Output::Alive(chunk.id.to_string())),
            // アイコンの画像は読まない。
            PayloadType::Icon => return None,
        };
        let idx = self.pending_for(chunk.id);
        let p = &mut self.pending[idx];
        p.append(part, chunk.base64, chunk.payload);
        p.merge_meta(&chunk);
        if !chunk.done {
            return None;
        }
        self.pending.remove(idx).finish()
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

/// メタデータの値（base64）を戻して字にする。戻せなければ `None`。
fn decode_text(b64: &str) -> Option<String> {
    base64::decode_chunked(b64.as_bytes()).map(|b| String::from_utf8_lossy(&b).into_owned())
}

impl Pending {
    /// 題名・本文・ボタンのどれかに中身を足す。大きさの上限を超えたら捨てる印をつける。
    fn append(&mut self, part: Part, base64: Option<bool>, payload: &[u8]) {
        let (buf, flag) = match part {
            Part::Title => (&mut self.title, &mut self.title_b64),
            Part::Body => (&mut self.body, &mut self.body_b64),
            Part::Buttons => (&mut self.buttons, &mut self.buttons_b64),
        };
        if let Some(b) = base64 {
            *flag = b;
        }
        buf.extend_from_slice(payload);
        if self.title.len() + self.body.len() + self.buttons.len() > MAX_PAYLOAD {
            self.too_big = true;
            self.title.clear();
            self.body.clear();
            self.buttons.clear();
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
            self.too_big = true;
            self.n.types.clear();
            self.n.icon_names.clear();
        }
    }

    fn finish(self) -> Option<Output> {
        if self.too_big {
            return None;
        }
        let text = |raw: Vec<u8>, b64: bool| -> Option<String> {
            let bytes = if b64 {
                base64::decode_chunked(&raw)?
            } else {
                raw
            };
            Some(String::from_utf8_lossy(&bytes).into_owned())
        };
        let mut n = self.n;
        n.id = self.id;
        n.title = text(self.title, self.title_b64)?;
        n.body = text(self.body, self.body_b64)?;
        let buttons = text(self.buttons, self.buttons_b64)?;
        n.buttons = self::buttons(&buttons).map(str::to_string).collect();
        if n.title.is_empty() && n.body.is_empty() {
            return None;
        }
        Some(Output::Notification(Box::new(n)))
    }
}

// ---- PTY へ送る返事（呼ぶ側の答えから） ----

/// 通知が押された。`button` はボタンを押したときの番号（1 始まり）。
/// `i=` の無い通知には、仕様どおり `i=0` で返す。
pub(in crate::terminal) fn activated(id: &str, button: Option<u32>) -> Vec<u8> {
    let mut out = Vec::new();
    write_activated(&mut out, id, button);
    out
}

/// 通知が閉じられた（`c=1` の通知にだけ送る）。
pub(in crate::terminal) fn closed(id: &str) -> Vec<u8> {
    let mut out = Vec::new();
    write_closed(&mut out, id);
    out
}

/// `p=?` への返事。
pub(in crate::terminal) fn query_reply(id: &str, s: &NotificationSupport) -> Vec<u8> {
    let mut out = Vec::new();
    write_query_reply(&mut out, id, s);
    out
}

/// `p=alive` への返事。`ids` はまだ生きている通知の `i`。
pub(in crate::terminal) fn alive_reply(id: &str, ids: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    write_alive_reply(&mut out, id, ids);
    out
}

/// OSC 99。そろった通知と、閉じる・問い合わせの頼みをイベントにする。
pub(in crate::terminal) fn osc(
    notifications: &mut Notifications,
    outbox: &mut Outbox,
    command: Command<'_>,
) {
    let ev = match notifications.command(command) {
        Some(Output::Notification(n)) => Event::Notification(n),
        Some(Output::Close(id)) => Event::NotificationClose { id },
        Some(Output::Query(id)) => Event::NotificationQuery { id },
        Some(Output::Alive(id)) => Event::NotificationAlive { id },
        None => return,
    };
    outbox.push_event(ev);
}

// ---- 呼ぶ側の API（通知への答え）----

impl Terminal {
    /// 通知（OSC 99）が押されたことを、アプリケーションへ返す。`button` はボタンの番号（1 始まり）。
    /// 通知の `a` に `report` があるときだけ送ること。`i=` の無い通知には `i=0` で返す（仕様）。
    pub fn notification_activated(&mut self, id: &str, button: Option<u32>) {
        self.queue_output(&activated(id, button));
    }

    /// 通知が閉じられたことを、アプリケーションへ返す。通知の `c=1` のときだけ送ること。
    pub fn notification_closed(&mut self, id: &str) {
        self.queue_output(&closed(id));
    }

    /// `p=?` の問い合わせ（[`Event::NotificationQuery`]）に答える。
    pub fn notification_query_reply(&mut self, id: &str, support: &NotificationSupport) {
        self.queue_output(&query_reply(id, support));
    }

    /// `p=alive` の問い合わせ（[`Event::NotificationAlive`]）に答える。`ids` は生きている通知の `i=`。
    pub fn notification_alive_reply(&mut self, id: &str, ids: &[String]) {
        self.queue_output(&alive_reply(id, ids));
    }
}

#[cfg(test)]
mod tests {
    //! 通知の命令の読み取りと返答のバイト列（期待値はバイトのリテラルで書き、テストする側のコードから作らない）と、
    //! 分けて送られた塊の組み立てとイベント。

    use super::*;
    use crate::terminal::decode::testing::{decode_all_splits, Ev};
    use crate::terminal::{Event, Terminal};

    fn chunk_of(data: &[u8]) -> Option<Chunk<'_>> {
        from_osc(data, false).expect("99").chunk()
    }

    fn one_chunk(data: &[u8]) -> Chunk<'_> {
        chunk_of(data).expect("読める塊")
    }

    #[test]
    fn numbers() {
        let c = from_osc(b"99;;hi", true).unwrap();
        assert_eq!(c.number(), 99);
        assert_eq!(Command::NUMBER, 99);
        assert_eq!(c.text(), b";hi");
        assert_eq!(c.data(), b"99;;hi");
        assert_eq!(c.terminator(), Terminator::Bel);
        for other in [&b"099;;hi"[..], b"98;;", b"", b"9"] {
            assert_eq!(from_osc(other, false), None, "{other:?}");
        }
        // `;` が無ければ読まない（`99;` は空の塊）
        assert_eq!(from_osc(b"99", false).unwrap().chunk(), None);
        assert!(from_osc(b"99;", false).unwrap().chunk().is_some());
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
        let c = one_chunk(b"99;d=0:d=2:e=1:e=x:o=unfocused:o=bogus:u=1:u=3:c=1:c=9:w=5:w=-2:g=ok:g=:g=b\\d:a=focus,zzz;");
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

    fn out(f: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut v = Vec::new();
        f(&mut v);
        v
    }

    #[test]
    fn reply_bytes() {
        assert_eq!(
            out(|o| write_activated(o, "1", None)),
            b"\x1b]99;i=1;\x1b\\"
        );
        assert_eq!(
            out(|o| write_activated(o, "1", Some(2))),
            b"\x1b]99;i=1;2\x1b\\"
        );
        assert_eq!(out(|o| write_activated(o, "", None)), b"\x1b]99;i=0;\x1b\\");
        assert_eq!(out(|o| write_activated(o, "bad\x1b", None)), b"");
        assert_eq!(out(|o| write_closed(o, "1")), b"\x1b]99;i=1:p=close;\x1b\\");
        assert_eq!(out(|o| write_closed(o, "")), b"\x1b]99;i=0:p=close;\x1b\\");
        assert_eq!(out(|o| write_closed(o, "a:b")), b"");
        assert_eq!(
            out(|o| write_alive_reply(o, "9", &["a", "b c", "d"])),
            b"\x1b]99;i=9:p=alive;a,d\x1b\\"
        );
        assert_eq!(
            out(|o| write_alive_reply::<&str>(o, "", &[])),
            b"\x1b]99;p=alive;\x1b\\"
        );
        assert_eq!(out(|o| write_alive_reply::<&str>(o, ";", &[])), b"");
    }

    #[test]
    fn query_reply_bytes() {
        assert_eq!(
            out(|o| write_query_reply(o, "", &NotificationSupport::default())),
            b"\x1b]99;p=?;o=always\x1b\\"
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
            out(|o| write_query_reply(o, "q", &s)),
            &b"\x1b]99;i=q:p=?;a=focus,report:c=1:o=always,unfocused:p=title,?,xy:s=system:u=0,1,2:w=1\x1b\\"[..]
        );
        assert_eq!(out(|o| write_query_reply(o, "\x07", &s)), b"");
    }

    /// 通知の命令が、番号・本文・終端を保って届く。
    #[test]
    fn notification_osc_is_typed() {
        let events = decode_all_splits(b"\x1b]99;i=1;hi\x07");
        let kinds: Vec<(&str, Vec<u8>, bool)> = events
            .iter()
            .map(|e| match e {
                Ev::Notification { data, bell, .. } => ("notification", data.clone(), *bell),
                Ev::Osc(data, bell) => ("raw", data.clone(), *bell),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(kinds, vec![("notification", b"99;i=1;hi".to_vec(), true)]);
    }

    fn events(input: &str) -> (Terminal, Vec<Event>) {
        let mut t = Terminal::new(5, 20);
        t.write(input.as_bytes());
        let ev = t.take_events();
        (t, ev)
    }

    fn one(input: &str) -> Notification {
        match events(input).1.as_slice() {
            [Event::Notification(n)] => (**n).clone(),
            other => panic!("expected one notification, got {other:?}"),
        }
    }

    #[test]
    fn simple_title() {
        let n = one("\x1b]99;;Hello world\x1b\\");
        assert_eq!(n.title, "Hello world");
        assert_eq!(n.body, "");
        assert_eq!(n.id, "");
        assert_eq!(n.actions, Actions::default());
        assert_eq!(n.when, When::Always);
        assert_eq!(n.urgency, None);
    }

    #[test]
    fn title_may_contain_semicolon_and_bel_terminates() {
        assert_eq!(one("\x1b]99;;a;b\x07").title, "a;b");
    }

    #[test]
    fn chunked_title_and_body_make_one_event() {
        // 仕様の例: 題名を d=0 で送り、本文で終わる。
        let (_, ev) = events("\x1b]99;i=1:d=0;Hello\x1b\\\x1b]99;i=1:p=body;This is a body\x1b\\");
        assert_eq!(ev.len(), 1);
        let Event::Notification(n) = &ev[0] else {
            panic!()
        };
        assert_eq!((n.id.as_str(), n.title.as_str()), ("1", "Hello"));
        assert_eq!(n.body, "This is a body");
    }

    #[test]
    fn no_event_until_done() {
        assert!(events("\x1b]99;i=1:d=0;Hel\x1b\\").1.is_empty());
    }

    #[test]
    fn title_chunks_are_concatenated() {
        let n = one("\x1b]99;i=a:d=0;Hel\x1b\\\x1b]99;i=a:d=0;lo \x1b\\\x1b]99;i=a;world\x1b\\");
        assert_eq!(n.title, "Hello world");
    }

    #[test]
    fn chunks_without_id_are_one_notification() {
        let n = one("\x1b]99;d=0;Hel\x1b\\\x1b]99;;lo\x1b\\");
        assert_eq!(n.title, "Hello");
    }

    #[test]
    fn interleaved_ids_stay_separate() {
        let (_, ev) = events("\x1b]99;i=a:d=0;A\x1b\\\x1b]99;i=b;B\x1b\\\x1b]99;i=a;1\x1b\\");
        let titles: Vec<_> = ev
            .iter()
            .map(|e| match e {
                Event::Notification(n) => n.title.clone(),
                _ => panic!(),
            })
            .collect();
        assert_eq!(titles, ["B", "A1"]);
    }

    #[test]
    fn keys_are_read() {
        let n = one(
            "\x1b]99;i=x:u=2:a=-focus,report:o=unfocused:c=1:w=500:s=aW5mbw==:g=ic1:f=a2l0dHk=:t=aW0=:n=Zm9v;hi\x1b\\",
        );
        assert_eq!(n.id, "x");
        assert_eq!(n.urgency, Some(2));
        assert_eq!(
            n.actions,
            Actions {
                focus: false,
                report: true
            }
        );
        assert_eq!(n.when, When::Unfocused);
        assert!(n.report_close);
        assert_eq!(n.timeout, Some(500));
        assert_eq!(n.sound.as_deref(), Some("info"));
        assert_eq!(n.icon_cache_id.as_deref(), Some("ic1"));
        assert_eq!(n.app_name.as_deref(), Some("kitty"));
        assert_eq!(n.types, ["im"]);
        assert_eq!(n.icon_names, ["foo"]);
    }

    #[test]
    fn base64_payload() {
        // "Hello, 世界" in base64.
        let n = one("\x1b]99;e=1;SGVsbG8sIOS4lueVjA==\x1b\\");
        assert_eq!(n.title, "Hello, 世界");
        // 分けて送り、後の塊に e=1 が無くても、そろってから戻す。
        let n = one("\x1b]99;i=q:e=1:d=0;SGVsbG8s\x1b\\\x1b]99;i=q;IOS4lueVjA==\x1b\\");
        assert_eq!(n.title, "Hello, 世界");
    }

    #[test]
    fn padded_chunks_are_decoded() {
        // エンコードしてから分割: 塊ごとに詰め物が付く。
        let n = one("\x1b]99;i=p:e=1:d=0;SGVsbG8=\x1b\\\x1b]99;i=p:e=1;IHdvcmxk\x1b\\");
        assert_eq!(n.title, "Hello world");
        let n = one("\x1b]99;i=p:e=1:d=0;SGVsbG8=\x1b\\\x1b]99;i=p:e=1:d=0;IHdvcmxk\x1b\\\x1b]99;i=p;\x1b\\");
        assert_eq!(n.title, "Hello world");
    }

    #[test]
    fn close_without_id_is_noop() {
        assert!(events("\x1b]99;p=close;\x1b\\").1.is_empty());
    }

    #[test]
    fn query_reply_defaults_when() {
        let mut t = Terminal::new(5, 20);
        t.notification_query_reply("", &NotificationSupport::default());
        assert_eq!(
            String::from_utf8(t.take_output()).unwrap(),
            "\x1b]99;p=?;o=always\x1b\\"
        );
    }

    #[test]
    fn bad_base64_is_dropped() {
        assert!(events("\x1b]99;e=1;!!!\x1b\\").1.is_empty());
    }

    #[test]
    fn buttons_are_read() {
        let n = one("\x1b]99;i=b:d=0;T\x1b\\\x1b]99;i=b:p=buttons;Yes\u{2028}No\x1b\\");
        assert_eq!(n.title, "T");
        assert_eq!(n.buttons, ["Yes", "No"]);
    }

    #[test]
    fn empty_and_invalid_are_dropped() {
        assert!(events("\x1b]99;;\x1b\\").1.is_empty());
        assert!(events("\x1b]99;i=a b;x\x1b\\").1.is_empty());
        assert!(events("\x1b]99;i=\x1b;x\x1b\\").1.is_empty());
        assert!(events("\x1b]99;p=bogus;x\x1b\\").1.is_empty());
        assert!(events("\x1b]99\x1b\\").1.is_empty());
        // 読めない値は無視して通知は出す。
        let n = one("\x1b]99;u=9:o=never:w=-5;x\x1b\\");
        assert_eq!((n.urgency, n.when, n.timeout), (None, When::Always, None));
    }

    #[test]
    fn icon_payload_is_ignored() {
        assert!(events("\x1b]99;p=icon:i=1;AAAA\x1b\\").1.is_empty());
    }

    #[test]
    fn too_many_types_and_icon_names_are_dropped() {
        // d=0 の塊で、種類とアイコンの名前が足され続ける
        let mut input = String::new();
        for _ in 0..MAX_META_ITEMS {
            input.push_str("\x1b]99;i=a:d=0:t=eHl6:n=eHl6;\x1b\\");
        }
        input.push_str("\x1b]99;i=a;hi\x1b\\");
        assert!(events(&input).1.is_empty());
        // 上限までなら通知になる
        assert_eq!(
            events("\x1b]99;i=b:d=0:t=eHl6;\x1b\\\x1b]99;i=b:t=eHl6:n=eHl6;hi\x1b\\")
                .1
                .len(),
            1
        );
        // base64 で 4 文字が 3 バイト
        let long = "cXFx".repeat(MAX_META_BYTES / 3 + 1);
        assert!(events(&format!("\x1b]99;t={long};hi\x1b\\")).1.is_empty());
    }

    #[test]
    fn too_big_is_dropped() {
        let big = "x".repeat(MAX_PAYLOAD + 1);
        assert!(events(&format!("\x1b]99;;{big}\x1b\\")).1.is_empty());
    }

    #[test]
    fn close_query_alive_become_events() {
        let (_, ev) =
            events("\x1b]99;i=7:p=close;\x1b\\\x1b]99;i=8:p=?;\x1b\\\x1b]99;p=alive;\x1b\\");
        assert_eq!(
            ev,
            [
                Event::NotificationClose { id: "7".into() },
                Event::NotificationQuery { id: "8".into() },
                Event::NotificationAlive { id: String::new() },
            ]
        );
    }

    #[test]
    fn registered_osc_99_goes_to_handler() {
        let mut t = Terminal::new(5, 20);
        t.register_osc(99);
        t.write(b"\x1b]99;;hi\x1b\\");
        assert!(matches!(
            t.take_events().as_slice(),
            [Event::Osc { ident: 99, .. }]
        ));
    }

    #[test]
    fn replies() {
        let mut t = Terminal::new(5, 20);
        t.notification_activated("1", None);
        t.notification_activated("1", Some(2));
        t.notification_closed("1");
        t.notification_alive_reply("9", &["a".into(), "b c".into(), "d".into()]);
        t.notification_activated("bad\x1b", None);
        t.notification_activated("", None);
        t.notification_closed("");
        assert_eq!(
            String::from_utf8(t.take_output()).unwrap(),
            "\x1b]99;i=1;\x1b\\\x1b]99;i=1;2\x1b\\\x1b]99;i=1:p=close;\x1b\\\x1b]99;i=9:p=alive;a,d\x1b\\\x1b]99;i=0;\x1b\\\x1b]99;i=0:p=close;\x1b\\"
        );
    }

    #[test]
    fn query_reply_shape() {
        let mut t = Terminal::new(5, 20);
        let s = NotificationSupport {
            actions: vec!["focus".into(), "report".into()],
            when: vec!["always".into(), "unfocused".into(), "invisible".into()],
            payloads: vec!["title".into(), "body".into(), "?".into(), "close".into()],
            urgencies: vec![0, 1, 2],
            close_report: true,
            timeout: false,
            sounds: vec![],
            types: vec![],
        };
        t.notification_query_reply("q", &s);
        assert_eq!(
            String::from_utf8(t.take_output()).unwrap(),
            "\x1b]99;i=q:p=?;a=focus,report:c=1:o=always,unfocused,invisible:p=title,body,?,close:u=0,1,2\x1b\\"
        );
    }

    #[test]
    fn reset_drops_pending() {
        let mut t = Terminal::new(5, 20);
        t.write(b"\x1b]99;i=1:d=0;a\x1b\\\x1bc\x1b]99;i=1;b\x1b\\");
        let ev = t.take_events();
        let [Event::Notification(n)] = ev.as_slice() else {
            panic!()
        };
        assert_eq!(n.title, "b");
    }

    /// 同じ端末に書き足して、そのぶんのイベントを取り出す。
    fn write_events(t: &mut Terminal, input: &str) -> Vec<Event> {
        t.write(input.as_bytes());
        t.take_events()
    }

    // ---- 分けて送る通知の組み立てと、端末が持つ上限 ----

    #[test]
    fn notifications_wait_for_the_last_chunk_and_registration_suppresses_them() {
        let mut t = Terminal::new(5, 20);
        assert!(write_events(&mut t, "\x1b]99;i=1:d=0;a\x1b\\").is_empty());
        assert!(
            write_events(&mut t, "\x1b]99;;\x1b\\").is_empty(),
            "題名も本文も空"
        );
        assert_eq!(write_events(&mut t, "\x1b]99;i=1;b\x1b\\").len(), 1);
        t.register_osc(99);
        assert_eq!(
            write_events(&mut t, "\x1b]99;i=2;c\x1b\\"),
            vec![Event::Osc {
                ident: 99,
                data: b"i=2;c".to_vec()
            }]
        );
    }

    #[test]
    fn notifications_being_assembled_are_capped_at_16() {
        let mut t = Terminal::new(5, 20);
        let mut input = String::new();
        for i in 0..17 {
            input += &format!("\x1b]99;i=n{i}:d=0;t{i}\x1b\\");
        }
        assert!(write_events(&mut t, &input).is_empty());
        let title = |t: &mut Terminal, i: usize| match write_events(
            t,
            &format!("\x1b]99;i=n{i}:p=body;b\x1b\\"),
        )
        .as_slice()
        {
            [Event::Notification(n)] => n.title.clone(),
            other => panic!("{other:?}"),
        };
        // 新しいものは残り、いちばん古いもの（n0）は捨てた
        assert_eq!(title(&mut t, 16), "t16");
        assert_eq!(title(&mut t, 0), "");
    }

    #[test]
    fn notification_payload_is_capped_at_256_kib() {
        let mut t = Terminal::new(5, 20);
        let half = "x".repeat(128 * 1024);
        let ev = write_events(
            &mut t,
            &format!("\x1b]99;i=a:d=0;{half}\x1b\\\x1b]99;i=a:p=body;{half}\x1b\\"),
        );
        assert_eq!(ev.len(), 1, "ちょうど 256 KiB は受ける");
        let ev = write_events(
            &mut t,
            &format!("\x1b]99;i=a:d=0;{half}\x1b\\\x1b]99;i=a:p=body;{half}x\x1b\\"),
        );
        assert!(ev.is_empty(), "1 バイト超えは捨てる");
    }
}
