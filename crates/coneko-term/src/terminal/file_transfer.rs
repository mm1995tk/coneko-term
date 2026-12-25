//! kitty の file transfer protocol（OSC 5113）の、セッションの表。どのセッションの答えをまだ送ってよいかと、
//! セッションごとの quiet（返事をどこまで省くか）を覚える。
//! 命令の読み取り、返事の書き出しと、この表に従って返事を省くことはプロトコル（`crate::protocols::external::file_transfer`）。

use std::collections::VecDeque;
use terminal_control_functions::kitty::file_transfer::Quiet;

/// 覚えるセッションの数の上限。
pub(crate) const MAX_SESSIONS: usize = 32;

/// セッションの段階。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// 開いている。
    Open,
    /// プログラムが閉じたか取り消した、または呼ぶ側がセッション全体のエラーで答えた。このあとの答え（書き込みの
    /// エラーや、取り消しへの答え）は送る。
    Ending,
    /// 取り消しに答えた。もう送る答えは無い。
    Closed,
}

#[derive(Debug)]
struct Session {
    id: String,
    quiet: Quiet,
    phase: Phase,
}

/// 覚えているセッション。[`MAX_SESSIONS`] 個まで（古い順）。
#[derive(Debug, Default)]
pub(crate) struct FileTransfer {
    sessions: VecDeque<Session>,
    /// 上限を超えて、開いているセッションを忘れたか。そのあとは、覚えていない `id` も開いているかもしれない。
    overflowed: bool,
}

impl FileTransfer {
    /// 全部忘れる（RIS）。
    pub(crate) fn clear(&mut self) {
        *self = FileTransfer::default();
    }

    /// セッション `id` を開く。同じ `id` があれば置き換わる。
    pub(crate) fn open(&mut self, id: &str, quiet: Quiet) {
        self.sessions.retain(|s| s.id != id);
        self.insert(id, quiet, Phase::Open);
    }

    /// プログラムがセッション `id` を取り消した。覚えていない `id` でも、取り消しへの答えは送れるようにする。
    pub(crate) fn cancel(&mut self, id: &str) {
        match self.get_mut(id) {
            Some(s) => s.phase = Phase::Ending,
            None => self.insert(id, Quiet::Verbose, Phase::Ending),
        }
    }

    /// セッション `id` が終わった（このあとの答えは送る）。
    pub(crate) fn end(&mut self, id: &str) {
        self.step(id, Phase::Open, Phase::Ending);
    }

    /// 呼ぶ側が、終わったセッション `id` の取り消しに答えた。
    pub(crate) fn close(&mut self, id: &str) {
        self.step(id, Phase::Ending, Phase::Closed);
    }

    /// セッション `id` の答えを送ってよければ、その quiet。
    pub(crate) fn quiet_of(&self, id: &str) -> Option<Quiet> {
        match self.sessions.iter().find(|s| s.id == id) {
            Some(s) => (s.phase != Phase::Closed).then_some(s.quiet),
            None => self.overflowed.then_some(Quiet::Verbose),
        }
    }

    fn get_mut(&mut self, id: &str) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }

    fn step(&mut self, id: &str, from: Phase, to: Phase) {
        if let Some(s) = self.get_mut(id).filter(|s| s.phase == from) {
            s.phase = to;
        }
    }

    /// 後ろに足す。上限を超えるなら、終わったセッションの古いもの、無ければ開いている古いものを忘れる。
    fn insert(&mut self, id: &str, quiet: Quiet, phase: Phase) {
        if self.sessions.len() >= MAX_SESSIONS {
            let ended = self.sessions.iter().position(|s| s.phase != Phase::Open);
            self.overflowed |= ended.is_none();
            self.sessions.remove(ended.unwrap_or(0));
        }
        self.sessions.push_back(Session {
            id: id.to_string(),
            quiet,
            phase,
        });
    }
}
