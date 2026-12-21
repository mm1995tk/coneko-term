//! kitty の Program Status Protocol（OSC 7501、改訂 0.4）。プログラムが「いま何をしているか」
//! （idle・working・done・blocked・error）を端末へ伝える。
//!
//! 報告の読み方（上限・文法の確かめ）と問い合わせへの返答のバイト列は、コーデック
//! （`coneko_term_codec::command::shell::program_status`）が持つ。ここでは、記録（id ごとに 1 つ）を持ち、記録が変わったら [`ProgramStatusChange`] を
//! [`Event`] として出すところまで受け持つ。何をどう見せるか（タブの印、通知など）は
//! 呼ぶ側が決める。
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

use crate::terminal::outbox::Outbox;
use crate::terminal::state::Sink;
use crate::terminal::Event;
use crate::terminal::Terminal;
use coneko_term_codec::command::shell::program_status::{self as codec, ID_SEGMENT_SEPARATOR};
pub use coneko_term_codec::command::shell::program_status::{ProgramKind, ProgramState};

/// 端末ごとの記録の数の上限（規格の上限。規格の下限は 64）。あふれたら、最後に変わったのが一番古い記録を消す。
pub(in crate::terminal) use coneko_term_codec::command::shell::program_status::MAX_RECORDS;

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
    /// コーデックが読んだ記録の中身から。
    pub(in crate::terminal) fn from_report(status: codec::Status<'_>) -> ProgramStatus {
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
pub(in crate::terminal) fn osc(
    records: &mut Records,
    mut sink: Sink<'_>,
    command: codec::Command<'_>,
) {
    use codec::Report;
    let changes = match command.report() {
        Some(Report::Query) => {
            let terminator = command.terminator();
            sink.reply_with(|out| codec::write_query_reply(out, terminator));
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
