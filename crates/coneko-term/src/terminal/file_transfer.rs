//! kitty の file transfer protocol（OSC 5113）の、セッションごとの quiet（返事をどこまで省くか）。
//! 命令の読み取り、返事の書き出しと、quiet に従って返事を省くことはプロトコル（`crate::protocols::external::file_transfer`）。

use std::collections::VecDeque;
use terminal_control_functions::kitty::file_transfer::Quiet;

/// quiet を覚えるセッションの数の上限。
pub(crate) const MAX_SESSIONS: usize = 32;

/// 覚えているセッションの quiet。新しい [`MAX_SESSIONS`] 個まで。
#[derive(Debug, Default)]
pub(crate) struct FileTransfer {
    quiet: VecDeque<(String, Quiet)>,
}

impl FileTransfer {
    /// 全部忘れる（RIS）。
    pub(crate) fn clear(&mut self) {
        self.quiet.clear();
    }

    /// セッション `id` の quiet を覚える。覚え直すと置き換わる。上限を超えたら古いものを忘れる。
    pub(crate) fn remember(&mut self, id: &str, quiet: Quiet) {
        self.quiet.retain(|(i, _)| i != id);
        if self.quiet.len() >= MAX_SESSIONS {
            self.quiet.pop_front();
        }
        self.quiet.push_back((id.to_string(), quiet));
    }

    /// セッション `id` の quiet。覚えていなければ既定（省かない）。
    pub(crate) fn quiet_of(&self, id: &str) -> Quiet {
        self.quiet
            .iter()
            .find(|(i, _)| i == id)
            .map_or(Quiet::Verbose, |&(_, q)| q)
    }
}
