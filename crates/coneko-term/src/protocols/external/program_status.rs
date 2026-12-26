//! プログラムの状態の報告（Program Status Protocol、OSC 7501、改訂 0.4）: 報告の読み取りと問い合わせへの返答、
//! 記録とイベント。プログラムが「いま何をしているか」（idle・working・done・blocked・error）を端末へ伝える。
//!
//! キー・値・区切り・上限の定義と、報告を読んで上限と文法を確かめることは、`terminal-specs` の `rex` がする。
//!
//! ここは、報告を読むこと（[`Command::request`]）と、問い合わせに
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

use terminal_specs::spec::rex;
use terminal_specs::WriteSequence;

pub(crate) use crate::terminal::program_status::{
    ProgramKind, ProgramState, ProgramStatus, ProgramStatusChange, Records,
};

use crate::support::{base64, decimal};
use crate::vt::osc;
use crate::vt::osc::Terminator;

/// プログラムの状態の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    data: &'a [u8],
    terminator: Terminator,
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

    /// 本文を読む。本文が無いか、仕様が捨てると決めている報告なら `None`。
    pub fn request(self) -> Option<rex::Request<'a, String>> {
        rex::Request::read(
            osc::split(self.data).1?,
            self.terminator,
            decimal::unsigned,
            |value| String::from_utf8(base64::decode_unpadded(value.as_bytes())?).ok(),
        )
    }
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
    let report = match command.request()? {
        rex::Request::Query => {
            return Some(Output::Reply(QueryReply {
                terminator: command.terminator(),
            }))
        }
        rex::Request::Report(report) => report,
    };
    let state = match report.state {
        rex::State::Clear => return Some(Output::Changes(records.clear(report.id))),
        rex::State::Idle => ProgramState::Idle,
        rex::State::Working => ProgramState::Working,
        rex::State::Done => ProgramState::Done,
        rex::State::Blocked => ProgramState::Blocked,
        rex::State::Error => ProgramState::Error,
    };
    let status = ProgramStatus {
        state,
        kind: report.kind.map(ProgramKind::from_value),
        progress: report.progress,
        app: report.app.map(str::to_string),
        title: report.title,
        msg: report.message,
    };
    let id = report.id.unwrap_or_default().to_string();
    Some(Output::Changes(records.set(id, status)))
}

#[cfg(test)]
mod tests {
    //! プログラムの状態の命令のテスト。期待値はリテラルで書く。

    use super::*;
    use crate::vt::parser::read_osc;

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

    /// `title`・`msg` は、base64 を戻した字になる。詰め物は、全部付けるか、全部省く。
    #[test]
    fn text_is_decoded() {
        let title = |data: &[u8]| match from_osc(data, Terminator::Bel)?.request()? {
            rex::Request::Report(report) => report.title,
            rex::Request::Query => None,
        };
        assert_eq!(title(b"7501;state=done:title=YQ"), Some("a".into()));
        assert_eq!(title(b"7501;state=done:title=YQ=="), Some("a".into()));
        assert_eq!(title(b"7501;state=done:title="), Some("".into()));
        for unreadable in ["YQ=", "Y", "YWJjZ", "/w", "Cg"] {
            let data = format!("7501;state=done:title={unreadable}");
            assert_eq!(title(data.as_bytes()), None, "{unreadable}");
        }
    }

    #[test]
    fn reports_change_the_records() {
        let mut records = Records::default();
        let mut run = |data: &[u8]| {
            apply(
                &mut records,
                from_osc(data, Terminator::Bel).expect("OSC 7501"),
            )
        };
        assert_eq!(
            run(b"7501;id=a/b:state=blocked:kind=auth:progress=100:app=x.y:title=dA:msg=bQ"),
            Some(Output::Changes(vec![ProgramStatusChange {
                id: "a/b".into(),
                status: Some(ProgramStatus {
                    state: ProgramState::Blocked,
                    kind: Some(ProgramKind::Auth),
                    progress: Some(100),
                    app: Some("x.y".into()),
                    title: Some("t".into()),
                    msg: Some("m".into()),
                }),
            }]))
        );
        assert_eq!(run(b"7501;state=nope"), None);
        assert_eq!(
            run(b"7501;state=clear"),
            Some(Output::Changes(vec![ProgramStatusChange {
                id: "a/b".into(),
                status: None,
            }]))
        );
    }

    /// プログラムの状態の OSC が型付きの命令になり、先頭にゼロのある番号は未解釈のまま届く。
    #[test]
    fn program_status_osc_is_typed() {
        let kinds = read_osc(b"\x1b]7501;?\x07\x1b]07501;?\x07", |d, terminator| {
            from_osc(d, terminator).map(|c| {
                let value = format!("{:?}", c.request());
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
