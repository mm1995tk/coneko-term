//! データの受け渡し: クリップボード（OSC 52・OSC 5522）・drag and drop（OSC 72）・ファイル転送（OSC 5113）。
//!
//! コーデックの `coneko_term_codec::command::transfer`（`clipboard`・`dnd`・`file_transfer`）に対応する。
//! 1 つの OSC の読み方と、PTY へ出すパケットのバイト列はコーデックが受け持つ。ここは、分けて送られた
//! パケットを組み立ててイベント（[`Event`](super::Event)）にすることと、呼ぶ側の答えを返事にすることを
//! する。OS のクリップボードやドラッグとドロップにつなぐこと、ファイルの読み書き、許すかどうかの判断は
//! 呼ぶ側がする。
//!
//! 状態は端末本体の [`State`](super::state::State) が持つ（`clipboard`・`dnd`・`file_transfer`）。
//!
//! - [`clipboard`] は、書き込みの組み立てと読み取りの頼み、その答え。
//! - [`dnd`] は、ドロップを受ける側とドラッグを始める側の状態と、その API。
//! - [`file_transfer`] は、クライアントの命令のイベント化と、セッションごとの quiet、その答え。
//! - [`unhandled`] は、ホストが処理しない要求への既定の応答（上の 3 つの答えの関数を通す）。

pub(super) mod clipboard;
pub(super) mod dnd;
pub(super) mod file_transfer;
pub(super) mod unhandled;

#[cfg(test)]
mod tests {
    //! 自動の返事が返答の残り枠を使い、呼ぶ側の出力は使わないことの検査。枠を使い切る道具は公開しないため、ここで確かめる。
    //! OSC 72・5113 のほかの読み方は `tests/terminal/dnd_file_transfer.rs` にある。

    use crate::terminal::*;

    const LOC: DndLocation = DndLocation {
        x: 1,
        y: 1,
        pixel_x: 13,
        pixel_y: 25,
    };

    #[test]
    fn automatic_replies_use_the_reply_budget_but_caller_output_does_not() {
        let mut t = Terminal::new(5, 20);
        t.write(b"\x1b]72;t=a;text/plain\x1b\\");
        t.take_events();
        // PTY からの問い合わせへの返事は、予算が無ければ出ない
        t.write(b"\x1b]72;t=q:i=123456789");
        t.exhaust_reply_budget();
        t.write(b"\x1b\\");
        assert!(t.take_output().is_empty());
        // 呼ぶ側の公開のメソッドの出力は、予算に関係なく出る
        assert!(t.drop_move(LOC, &["text/plain".to_string()], DndOperations::default()));
        assert_eq!(
            t.take_output(),
            b"\x1b]72;t=m:x=1:y=1:X=13:Y=25:o=0;text/plain\x1b\\"
        );
        t.file_transfer_canceled("f");
        assert_eq!(
            t.take_output(),
            b"\x1b]5113;ac=status;id=f;st=Q0FOQ0VMRUQ=\x1b\\"
        );
    }
}
