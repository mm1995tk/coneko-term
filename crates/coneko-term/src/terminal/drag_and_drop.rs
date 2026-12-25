//! kitty の drag and drop protocol（OSC 72）で、プログラムが言ったまま続く状態: ドロップを受け付けているか
//! （[`DropAcceptance`]）と、ドラッグを始められるか（[`DragOffering`]）。どちらも、取り消されるか RIS まで残る。
//!
//! パケットの読み書き、ドラッグとドロップの途中の状態（窓の上のドラッグ・答え待ちの頼み・溜めている申し出など）と、
//! この状態との組み合わせはプロトコル（`crate::protocols::external::dnd`）。

/// プログラムが言ったまま続く drag and drop の状態。受ける側と始める側は、互いを読まない。
#[derive(Debug, Default)]
pub(crate) struct DragAndDrop {
    /// ドロップを受ける側（`t=a`・`t=A`）。
    pub(crate) drops: DropAcceptance,
    /// ドラッグを始める側（`t=o:x=1`・`t=o:x=2`）。
    pub(crate) drags: DragOffering,
}

impl DragAndDrop {
    /// 全部忘れる（RIS）。
    pub(crate) fn reset(&mut self) {
        *self = DragAndDrop::default();
    }
}

/// ドロップの受け付け。
#[derive(Debug, Default)]
pub(crate) struct DropAcceptance {
    /// プログラムがドロップを受け付けているか（`t=a` のあと、`t=A` の前）。
    accepting: bool,
    /// 受け付けると言った MIME の種類。
    mimes: Vec<String>,
    /// `t=a:x=1` で渡された機械の ID。
    machine_id: Option<String>,
    /// `t=a` の `i`（多重化装置のため、送るものに入れる。無ければ 0）。受け付けをやめたら忘れる。
    id: u32,
}

impl DropAcceptance {
    /// 機械の ID だけのパケット（`t=a:x=1`）の `i` を覚える。0（無い）なら前のままにする。
    pub(crate) fn note_id(&mut self, id: u32) {
        if id != 0 {
            self.id = id;
        }
    }

    /// `t=a:x=1` の機械の ID を覚える。
    pub(crate) fn set_machine_id(&mut self, machine_id: String) {
        self.machine_id = Some(machine_id);
    }

    /// `t=a`: `mimes` のドロップを受け付ける。`id` は、このパケットの `i`（無ければ 0）。
    pub(crate) fn accept(&mut self, mimes: Vec<String>, id: u32) {
        self.accepting = true;
        self.mimes = mimes;
        self.id = id;
    }

    /// `t=A`: 受け付けをやめ、機械の ID と `i` を忘れる。受け付けていたかを返す。
    pub(crate) fn stop(&mut self) -> bool {
        self.machine_id = None;
        self.id = 0;
        let was = std::mem::take(&mut self.accepting);
        if was {
            self.mimes.clear();
        }
        was
    }

    pub(crate) fn accepting(&self) -> bool {
        self.accepting
    }

    pub(crate) fn mimes(&self) -> &[String] {
        &self.mimes
    }

    pub(crate) fn machine_id(&self) -> Option<&str> {
        self.machine_id.as_deref()
    }

    pub(crate) fn id(&self) -> u32 {
        self.id
    }
}

/// ドラッグの申し出の有効・無効。
#[derive(Debug, Default)]
pub(crate) struct DragOffering {
    /// プログラムがドラッグを始められると言っているか（`t=o:x=1` のあと、`t=o:x=2` の前）。
    enabled: bool,
    /// `t=o:x=1` で渡された機械の ID。
    machine_id: Option<String>,
    /// `t=o` の `i`（多重化装置のため、送るものに入れる。無ければ 0）。始めないようにしたら忘れる。
    id: u32,
}

impl DragOffering {
    /// `t=o:x=1`: ドラッグを始められるようにし、機械の ID を覚える（無ければ忘れる）。`id` は、このパケットの
    /// `i`（無ければ 0）。
    pub(crate) fn enable(&mut self, machine_id: Option<String>, id: u32) {
        self.enabled = true;
        self.machine_id = machine_id;
        self.id = id;
    }

    /// 有効化に続く申し出（`t=o`）の `i` を覚える。0（無い）なら前のままにする。
    pub(crate) fn note_id(&mut self, id: u32) {
        if id != 0 {
            self.id = id;
        }
    }

    /// `t=o:x=2`: ドラッグを始めないようにし、機械の ID と `i` を忘れる。始められるようにしていたかを返す。
    pub(crate) fn disable(&mut self) -> bool {
        self.machine_id = None;
        self.id = 0;
        std::mem::take(&mut self.enabled)
    }

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn machine_id(&self) -> Option<&str> {
        self.machine_id.as_deref()
    }

    pub(crate) fn id(&self) -> u32 {
        self.id
    }
}
