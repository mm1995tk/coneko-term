//! プログラムの状態の報告（Program Status Protocol、OSC 7501、改訂 0.4）: 報告の読み取りと問い合わせへの返答、
//! 記録とイベント。プログラムが「いま何をしているか」（idle・working・done・blocked・error）を端末へ伝える。
//!
//! キー・値・区切り・上限の定義は `terminal-specs` の `rex` のものを使う。
//!
//! 1 つの報告を読んで、上限と文法を確かめた値にすること（[`Command::report`]）と、問い合わせに
//! 答えること（[`QueryReply`]）に加えて、記録（id ごとに 1 つ）を持ち、記録が変わったら [`ProgramStatusChange`] を
//! 返すところまで受け持つ。変化をイベント（[`crate::Event::ProgramStatus`]）にすることと、返答を出口に入れる
//! ことは入出力の係（`crate::driver`）がする。何をどう見せるか（タブの印、通知など）は呼ぶ側が決める。
//!
//! 記録の寿命:
//!
//! - RIS は全部の記録を消す。DECSTR は消さない。
//! - 新しいシェルのプロンプト（OSC 133 の `A`）が来ると、working・blocked・idle の記録を消す（OSC 133 は
//!   別のプロトコル `prompt` のものなので、つなぐのは入出力の係。入出力の係が [`Records::drop_running`] を呼ぶ）。
//!   プロセスの終了（kitty の `launch --hold` のプログラムの終了）は端末の外のことなので、
//!   呼ぶ側が [`Terminal::program_status_drop_running`](crate::Terminal::program_status_drop_running)
//!   で知らせる。
//! - done・error の記録は、窓がフォーカスを得たとき（[`Terminal::set_focus`](crate::Terminal::set_focus)）
//!   か、キーを押したとき（[`Terminal::program_status_key_pressed`](crate::Terminal::program_status_key_pressed)）に消える。

use terminal_specs::spec::rex::{
    self, is_segment_byte, is_value_byte, Key, KEY_SEPARATOR, KEY_VALUE_SEPARATOR, MAX_APP_BYTES,
    MAX_ID_BYTES, MAX_ID_DEPTH, MAX_ID_SEGMENT_BYTES, MAX_KEY_BYTES, MAX_MESSAGE_DECODED_BYTES,
    MAX_MESSAGE_ENCODED_BYTES, MAX_PROGRESS, MAX_SEQUENCE_BYTES, MAX_TITLE_DECODED_BYTES,
    MAX_TITLE_ENCODED_BYTES, QUERY,
};

pub(crate) use crate::terminal::program_status::{
    ProgramKind, ProgramState, ProgramStatus, ProgramStatusChange, Records,
};

/// `id` の部分どうしの区切り。
use terminal_specs::spec::rex::ID_SEGMENT_SEPARATOR;
use terminal_specs::WriteSequence;

use crate::support::{base64, decimal};
use crate::vt::osc;
use crate::vt::osc::Terminator;

/// OSC の始まり（`ESC ]`）のバイト数。
const OSC_START: usize = 2;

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
        osc::split(self.data).1.unwrap_or_default()
    }

    /// OSC の終わり。
    pub fn terminator(self) -> Terminator {
        self.terminator
    }

    /// 報告を読む。捨てる報告は `None`。
    ///
    /// 仕様の形でない項目（`=` が無い・キーが英小文字でない・値に使えない字がある）と、知らないキーは読み飛ばす。
    /// 同じキーは最後のものを使う。次の報告は、全体を捨てる。
    ///
    /// - 列全体が [`MAX_SEQUENCE_BYTES`] を超える。
    /// - 使わないもの（同じキーが後にもう 1 つあるもの）も含めて、上限を超える項目か、読めない `title`・`msg`
    ///   （base64 でない・UTF-8 でない・制御文字を含む）がある。
    /// - 使う `id` が規格の形でない。根の記録として扱うと、根の記録を書き換えてしまう。
    /// - `state` が無いか、知らない値。
    ///
    /// `title`・`msg` は base64 を戻して確かめるので、それだけ確保する。
    pub fn report(self) -> Option<Report<'a>> {
        let body = osc::split(self.data).1?;
        if OSC_START + self.data.len() + self.terminator.bytes().len() > MAX_SEQUENCE_BYTES {
            return None;
        }
        if body == [QUERY] {
            return Some(Report::Query);
        }
        let mut state = None;
        let mut id = None;
        let mut kind = None;
        let mut progress = None;
        let mut app = None;
        let mut title = None;
        let mut msg = None;
        for item in body.split(|&byte| byte == KEY_SEPARATOR) {
            let mut parts = item.splitn(2, |&byte| byte == KEY_VALUE_SEPARATOR);
            let (Some(key), Some(value)) = (parts.next(), parts.next()) else {
                continue;
            };
            let (key, value) = (key.trim_ascii(), value.trim_ascii());
            if key.is_empty() || !key.iter().all(u8::is_ascii_lowercase) {
                continue;
            }
            let value = value
                .iter()
                .copied()
                .all(is_value_byte)
                .then(|| std::str::from_utf8(value).ok())
                .flatten();
            let Some(value) = value else {
                if key == Key::Id.name().as_bytes() {
                    id = Some(Err(()));
                }
                continue;
            };
            if key.len() > MAX_KEY_BYTES {
                return None;
            }
            match Key::try_from(key) {
                Ok(Key::State) => state = rex::State::try_from(value.as_bytes()).ok(),
                Ok(Key::Id) => {
                    if !id_fits(value) {
                        return None;
                    }
                    id = Some(is_id(value).then_some(value).ok_or(()));
                }
                Ok(Key::Kind) => kind = ProgramKind::parse(value),
                Ok(Key::Progress) => {
                    progress = decimal::unsigned(value)
                        .filter(|&progress| progress <= MAX_PROGRESS)
                        .and_then(|progress| u8::try_from(progress).ok());
                }
                Ok(Key::App) => {
                    if value.len() > MAX_APP_BYTES {
                        return None;
                    }
                    app = is_segment(value).then_some(value);
                }
                Ok(Key::Title) => {
                    title = Some(text(
                        value,
                        MAX_TITLE_ENCODED_BYTES,
                        MAX_TITLE_DECODED_BYTES,
                    )?);
                }
                Ok(Key::Message) => {
                    msg = Some(text(
                        value,
                        MAX_MESSAGE_ENCODED_BYTES,
                        MAX_MESSAGE_DECODED_BYTES,
                    )?);
                }
                Err(_) => {}
            }
        }
        let id = id.transpose().ok()?;
        let state = match state? {
            rex::State::Clear => return Some(Report::Clear { id }),
            rex::State::Idle => ProgramState::Idle,
            rex::State::Working => ProgramState::Working,
            rex::State::Done => ProgramState::Done,
            rex::State::Blocked => ProgramState::Blocked,
            rex::State::Error => ProgramState::Error,
        };
        let blocked = state == ProgramState::Blocked;
        let running = blocked || state == ProgramState::Working;
        Some(Report::Set {
            id: id.unwrap_or_default(),
            status: Status {
                state,
                kind: kind.filter(|_| blocked),
                progress: progress.filter(|_| running),
                app,
                title,
                msg,
            },
        })
    }
}

fn id_fits(id: &str) -> bool {
    let segments = || id.split(char::from(ID_SEGMENT_SEPARATOR));
    id.len() <= MAX_ID_BYTES
        && segments().count() <= MAX_ID_DEPTH
        && segments().all(|segment| segment.len() <= MAX_ID_SEGMENT_BYTES)
}

fn is_id(id: &str) -> bool {
    id.split(char::from(ID_SEGMENT_SEPARATOR)).all(is_segment)
}

fn is_segment(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(is_segment_byte)
}

/// base64 の値を、制御文字（C0・DEL・C1）を含まない 1 行の文字列に戻す。詰め物は省いてもよい。
fn text(value: &str, max_encoded: usize, max_decoded: usize) -> Option<String> {
    if value.len() > max_encoded {
        return None;
    }
    let text = String::from_utf8(base64::decode_unpadded(value.as_bytes())?).ok()?;
    (text.len() <= max_decoded && !text.chars().any(char::is_control)).then_some(text)
}

/// OSC の中身をプログラムの状態の命令にする。Ps（最初の `;` の前）がちょうど 7501 でなければ `None`
/// （`07501` のような先頭が `0` の 2 桁以上のものも `None`）。中身が読めない形でも `Some` を返す
/// （読めないことは [`Command::report`] が表す）。
#[inline]
pub(crate) fn from_osc(data: &[u8], terminator: Terminator) -> Option<Command<'_>> {
    match rex::OperatingSystemCommand::try_from(osc::number(osc::split(data).0)?) {
        Ok(rex::OperatingSystemCommand::ProgramStatus) => Some(Command { data, terminator }),
        _ => None,
    }
}

/// 報告から読んだ記録の中身から。
fn status_of(status: Status<'_>) -> ProgramStatus {
    ProgramStatus {
        state: status.state,
        kind: status.kind,
        progress: status.progress,
        app: status.app.map(str::to_string),
        title: status.title,
        msg: status.msg,
    }
}

/// 問い合わせ（`OSC 7501 ; ?`）への返答。入出力の係が [`QueryReply::write`] で PTY へ書く。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct QueryReply {
    /// 頼みの終わり（返答も同じ終わりで書く）。
    terminator: Terminator,
}

impl WriteSequence for QueryReply {
    fn write(&self, out: &mut impl Extend<u8>) {
        rex::QueryReply {
            states: Some(&ProgramState::ALL.map(ProgramState::value)),
            kinds: Some(&ProgramKind::ALL.map(ProgramKind::value)),
            terminator: self.terminator,
        }
        .write(out);
    }
}

/// OSC 7501 の実行の結果。
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Output {
    /// 問い合わせへの返答を PTY へ返す。
    Reply(QueryReply),
    /// 記録が変わった、または消えた。
    Changes(Vec<ProgramStatusChange>),
}

/// OSC 7501。問い合わせには返答を、記録を変えたときはその変化を返す。読めない報告は何もせず `None`。
pub(crate) fn apply(records: &mut Records, command: Command<'_>) -> Option<Output> {
    Some(match command.report()? {
        Report::Query => Output::Reply(QueryReply {
            terminator: command.terminator(),
        }),
        Report::Set { id, status } => {
            Output::Changes(records.set(id.to_string(), status_of(status)))
        }
        Report::Clear { id } => Output::Changes(records.clear(id)),
    })
}

#[cfg(test)]
mod tests {
    //! プログラムの状態の命令のテスト。期待値はリテラルで書く。

    use super::*;
    use crate::vt::parser::read_osc;

    fn report(data: &[u8]) -> Option<Report<'_>> {
        from_osc(data, Terminator::Bel).expect("OSC 7501").report()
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
        assert!(from_osc(b"7501;?", Terminator::Bel).is_some());
        assert!(from_osc(b"7501", Terminator::Bel).is_some());
        for data in [&b"07501;?"[..], b"750;?", b"75011;?", b""] {
            assert_eq!(from_osc(data, Terminator::Bel), None, "{data:?}");
        }
        let c = from_osc(b"7501;state=idle", Terminator::St).unwrap();
        assert_eq!(c.number(), 7501);
        assert_eq!(c.text(), b"state=idle");
        assert_eq!(c.data(), b"7501;state=idle");
        assert_eq!(c.terminator(), Terminator::St);
    }

    #[test]
    fn query() {
        assert_eq!(report(b"7501;?"), Some(Report::Query));
        assert_eq!(report(b"7501; ? "), None);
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
            // 使わない方の値も確かめる
            b"7501;state=idle:title=Cg:title=YQ",
            b"7501;state=idle:app=abcdefghijklmnopqrstuvwxyzabcdefg:app=a",
            b"7501;state=idle:id=a/b/c/d/e/f/g/h/i:id=a",
        ] {
            assert_eq!(report(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn pair_rules() {
        // 使うのは最後の `id` だけで、それが壊れていれば報告ごと捨てる
        assert_eq!(
            report(b"7501;id=a!b:id=c:state=done"),
            Some(Report::Set {
                id: "c",
                status: status(ProgramState::Done)
            })
        );
        assert_eq!(report(b"7501;id=c:id=a!b:state=done"), None);
        // UTF-8 でないバイトがあっても、読み飛ばすのはその対だけ
        assert_eq!(
            report(b"7501;state=idle:x=\xff"),
            Some(Report::Set {
                id: "",
                status: status(ProgramState::Idle)
            })
        );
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
        assert_eq!(title(b"7501;state=done:title="), Some("".into()));
        // 詰め物は、全部付けるか、全部省く
        assert_eq!(report(b"7501;state=done:title=YQ="), None);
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
        // 列全体（`ESC ]` と終わりを含む）は 4096 バイトまで
        let pad = |n: usize| format!("7501;state=done:{}", "x".repeat(n));
        for (terminator, framing) in [(Terminator::Bel, 3), (Terminator::St, 4)] {
            let fits = 4096 - framing - pad(0).len();
            let accepted = |n: usize| {
                from_osc(pad(n).as_bytes(), terminator)
                    .expect("OSC 7501")
                    .report()
                    .is_some()
            };
            assert!(accepted(fits));
            assert!(!accepted(fits + 1));
        }
    }

    /// プログラムの状態の OSC が型付きの命令になり、先頭にゼロのある番号は未解釈のまま届く。
    #[test]
    fn program_status_osc_is_typed() {
        let kinds = read_osc(b"\x1b]7501;?\x07\x1b]07501;?\x07", |d, terminator| {
            from_osc(d, terminator).map(|c| {
                let value = format!("{:?}", c.report());
                (c.data().to_vec(), c.terminator() == Terminator::Bel, value)
            })
        });
        assert_eq!(
            kinds,
            [
                Some((b"7501;?".to_vec(), true, "Some(Query)".to_string())),
                None,
            ]
        );
    }
}
