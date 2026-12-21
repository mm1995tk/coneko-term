//! 次の書き込みに持ち越す処理。分けて届いた入力を読む構文解析の状態はコーデック（`Decoder`）が持ち、
//! ここは命令を実行したあとに残った仕事だけを持つ。

use super::State;
use crate::screen::{Feed, SizedBlock};
use std::collections::VecDeque;

#[cfg(test)]
mod image_feed_tests;

/// 1 つのシーケンスがする仕事のうち、まだしていない分。字をたくさん書くシーケンス（REP・OSC 66）と、
/// 行をたくさん送る画像の配置は、その場ではせずにここへ置き、書き込みの繰り返しが 1 歩ずつ進める。
/// 残りがある間は、新しいバイトを読まない（だから、どこで区切っても最後の画面は同じになる）。
#[derive(Debug)]
pub(super) enum Pending {
    /// REP。`ch` をあと `left` 回書く。
    Repeat { ch: char, left: usize },
    /// OSC 66 のふつうの字。`text` の `at` バイト目から先を書く。
    Plain { text: String, at: usize },
    /// OSC 66 の大きさを変えた字。左から順に書く。
    Blocks(VecDeque<SizedBlock>),
    /// 画像の配置のあとの行送り。IND をあと何回するか。
    Feed(Feed),
}

impl State {
    /// 持ち越しがあれば 1 歩ぶん進めて真を返す（REP とふつうの字は 1 字、大きさを変えた字は四角 1 つ、
    /// 行送りはカーソルを下げるか範囲の高さまで送る）。無ければ偽。
    ///
    /// 真を返すのは「持ち越しを取り出したとき」で、字を書いたかは問わない。OSC 66 の字が空のとき
    /// （`ESC ] 66 ; ; BEL`）は何も書かずに 1 歩と数える。ここで偽を返すと、同じ歩みで 1 バイト読んで
    /// しまい、予算で区切れる位置が変わる。
    pub(super) fn resume_step(&mut self) -> bool {
        let Some(pending) = self.pending.take() else {
            return false;
        };
        match pending {
            Pending::Repeat { ch, left } => {
                self.text_writer().repeat(ch);
                if left > 1 {
                    self.pending = Some(Pending::Repeat { ch, left: left - 1 });
                }
            }
            Pending::Plain { text, at } => {
                if let Some(c) = text[at..].chars().next() {
                    self.text_writer().put(c);
                    let at = at + c.len_utf8();
                    if at < text.len() {
                        self.pending = Some(Pending::Plain { text, at });
                    }
                }
            }
            Pending::Blocks(mut blocks) => {
                if let Some(block) = blocks.pop_front() {
                    self.screen.print_sized(block);
                }
                if blocks.is_empty() {
                    self.last_char.forget();
                } else {
                    self.pending = Some(Pending::Blocks(blocks));
                }
            }
            Pending::Feed(mut feed) => {
                self.screen.feed_step(&mut feed);
                if !feed.is_done() {
                    self.pending = Some(Pending::Feed(feed));
                }
            }
        }
        true
    }
}
