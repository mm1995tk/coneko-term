//! プログラムの状態の報告（OSC 7501）の記録: 状態の値（[`ProgramState`]・[`ProgramKind`]）、記録の中身
//! （[`ProgramStatus`]）、id ごとに 1 つの記録の入れ物（[`Records`]）と、記録を変えたら変化
//! （[`ProgramStatusChange`]）を返すこと。
//!
//! 報告の読み取りと問い合わせへの返答は、プロトコル（`crate::protocols::external::program_status`）がする。
//! 記録の寿命（RIS・新しいシェルのプロンプト・フォーカス）の決め事は、そちらの説明にある。

use terminal_control_functions::rex;
/// `id` の部分どうしの区切り。
use terminal_control_functions::rex::ID_SEGMENT_SEPARATOR;
/// 端末ごとの記録の数の上限（規格の上限。規格の下限 `MIN_RECORDS` より多い）。あふれたら、最後に変わったのが
/// 一番古い記録を消す。
use terminal_control_functions::rex::MAX_RECORDS;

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
    pub(crate) const ALL: [ProgramState; 5] = [
        ProgramState::Idle,
        ProgramState::Working,
        ProgramState::Done,
        ProgramState::Blocked,
        ProgramState::Error,
    ];

    pub(crate) fn value(self) -> rex::State {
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
    pub(crate) const ALL: [ProgramKind; 3] = [
        ProgramKind::Permission,
        ProgramKind::Question,
        ProgramKind::Auth,
    ];

    pub(crate) fn value(self) -> rex::Kind {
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

    pub(crate) fn parse(s: &str) -> Option<ProgramKind> {
        Some(match rex::Kind::try_from(s.as_bytes()).ok()? {
            rex::Kind::Permission => ProgramKind::Permission,
            rex::Kind::Question => ProgramKind::Question,
            rex::Kind::Auth => ProgramKind::Auth,
        })
    }
}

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

/// 記録の入れ物。更新が古い順に並べる。
#[derive(Debug, Default)]
pub(crate) struct Records {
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
    pub(crate) fn set(&mut self, id: String, status: ProgramStatus) -> Vec<ProgramStatusChange> {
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
    pub(crate) fn clear(&mut self, id: Option<&str>) -> Vec<ProgramStatusChange> {
        self.remove_where(|i, _| match id {
            None => true,
            Some(id) => i == id || is_descendant(i, id),
        })
    }

    fn remove_where(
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

    /// 動いている・待っている状態の記録を消す（新しいシェルのプロンプト、プロセスの終了）。消えた記録を返す。
    pub(crate) fn drop_running(&mut self) -> Vec<ProgramStatusChange> {
        use ProgramState::*;
        self.remove_where(|_, s| matches!(s.state, Idle | Working | Blocked))
    }

    /// 終わった状態の記録を消す（フォーカスを得た、キーを押した）。消えた記録を返す。
    pub(crate) fn drop_finished(&mut self) -> Vec<ProgramStatusChange> {
        use ProgramState::*;
        self.remove_where(|_, s| matches!(s.state, Done | Error))
    }

    /// 持っている記録を、更新が古い順に。`app` は親から引き継いだもの。
    pub(crate) fn all(&self) -> Vec<(String, ProgramStatus)> {
        self.list
            .iter()
            .map(|(i, s)| (i.clone(), self.resolve(i, s.clone())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(ProgramState::Blocked.name(), "blocked");
        assert_eq!(ProgramKind::Permission.name(), "permission");
    }
}
