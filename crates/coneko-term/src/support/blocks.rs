//! 伸ばさずに溜めるバイト列（[`Blocks`]）と、それを 1 つの `Vec<u8>` に少しずつまとめる手続き（[`Joining`]）。
//!
//! 1 つの `Vec<u8>` に足し続けると、容量を超えるたびに、それまでの中身を写し直す。ここでは決まった大きさ
//! （[`BLOCK`]）の塊を並べて溜め、塊の容量は先に取るので、足す 1 回の手間は足すバイト数で決まる。
//! 初めの塊だけは、入った量に合わせて [`BLOCK`] まで伸ばす（小さいデータが塊 1 つぶんを取らないように）。

use crate::support::base64::ByteSink;

/// 塊 1 つの大きさ（バイト）。
pub const BLOCK: usize = 64 * 1024;

/// 決まった大きさの塊を並べて溜めるバイト列。
#[derive(Debug, Default)]
pub struct Blocks {
    blocks: Vec<Vec<u8>>,
    len: usize,
}

impl Blocks {
    /// 1 つの `Vec<u8>` にまとめる手続きを始める。塊が 1 つまでなら、ここで済む（容量を中身の長さに縮める写しは
    /// [`BLOCK`] まで）。2 つ以上なら、全体の大きさの容量を先に取り、[`Joining::step`] で 1 塊ずつ写す。
    pub fn join(self) -> Joining {
        let len = self.len;
        let mut blocks = self.blocks;
        let out = if blocks.len() <= 1 {
            let mut only = blocks.pop().unwrap_or_default();
            only.shrink_to_fit();
            only
        } else {
            Vec::with_capacity(len)
        };
        Joining {
            out,
            rest: blocks.into_iter(),
        }
    }
}

impl ByteSink for Blocks {
    fn reserve(&mut self, _n: usize) {}

    fn extend_from_slice(&mut self, mut src: &[u8]) {
        self.len += src.len();
        while !src.is_empty() {
            let first = self.blocks.len() <= 1;
            let block = match self.blocks.last_mut() {
                Some(b) if b.len() < BLOCK => b,
                _ => {
                    // 初めの塊は伸ばしながら使い、2 つ目からは容量を先に取る
                    let cap = if self.blocks.is_empty() { 0 } else { BLOCK };
                    self.blocks.push(Vec::with_capacity(cap));
                    self.blocks.last_mut().expect("pushed")
                }
            };
            let n = (BLOCK - block.len()).min(src.len());
            if first && block.capacity() < block.len() + n {
                // 倍々に伸ばすが、塊の大きさを超えない
                let want = (block.len() * 2).max(block.len() + n).min(BLOCK);
                block.reserve_exact(want - block.len());
            }
            block.extend_from_slice(&src[..n]);
            src = &src[n..];
        }
    }
}

/// [`Blocks`] を 1 つの `Vec<u8>` にまとめている途中。
#[derive(Clone, Debug)]
pub struct Joining {
    out: Vec<u8>,
    rest: std::vec::IntoIter<Vec<u8>>,
}

impl PartialEq for Joining {
    fn eq(&self, other: &Joining) -> bool {
        self.out == other.out && self.rest.as_slice() == other.rest.as_slice()
    }
}

impl Eq for Joining {}

impl Joining {
    /// 終わったか。
    pub fn is_done(&self) -> bool {
        self.rest.len() == 0
    }

    /// 塊を 1 つ写し、写したバイト数を返す（終わっていれば 0）。写した塊はここで捨てる。
    pub fn step(&mut self) -> usize {
        match self.rest.next() {
            Some(block) => {
                self.out.extend_from_slice(&block);
                block.len()
            }
            None => 0,
        }
    }

    /// まとめたバイト列。終わってから呼ぶ。
    pub fn finish(self) -> Vec<u8> {
        debug_assert!(self.is_done());
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(b: Blocks) -> (Vec<u8>, usize) {
        let mut j = b.join();
        let mut steps = 0;
        while !j.is_done() {
            j.step();
            steps += 1;
        }
        (j.finish(), steps)
    }

    #[test]
    fn any_pieces_join_to_the_same_bytes() {
        let data: Vec<u8> = (0..3 * BLOCK + 17).map(|i| (i * 7 % 251) as u8).collect();
        for piece in [1, 3, 1000, BLOCK - 1, BLOCK, BLOCK + 5, data.len()] {
            let mut b = Blocks::default();
            for c in data.chunks(piece) {
                b.extend_from_slice(c);
            }
            assert_eq!(b.len, data.len());
            // 初めの塊のほかは、どれも塊の大きさの容量で、伸びていない
            for (i, block) in b.blocks.iter().enumerate() {
                assert!(block.capacity() <= BLOCK, "piece {piece}, block {i}");
                if i > 0 {
                    assert_eq!(block.capacity(), BLOCK, "piece {piece}, block {i}");
                }
            }
            let (out, steps) = joined(b);
            assert_eq!(out, data, "piece {piece}");
            assert_eq!(out.capacity(), data.len());
            assert_eq!(steps, data.len().div_ceil(BLOCK));
        }
    }

    #[test]
    fn small_data_takes_only_what_it_needs() {
        let mut b = Blocks::default();
        b.extend_from_slice(b"abc");
        assert!(b.blocks[0].capacity() < 64);
        b.extend_from_slice(b"def");
        let (out, steps) = joined(b);
        assert_eq!(out, b"abcdef");
        assert_eq!(out.capacity(), 6);
        assert_eq!(steps, 0);
        let (out, steps) = joined(Blocks::default());
        assert!(out.is_empty());
        assert_eq!(steps, 0);
    }
}
