//! 端末の外部規格（ECMA-48・DEC・xterm・kitty など）で決まる識別子と値、その読み書きと計算。
//!
//! 規格だけで答えが決まるものを置く。
//!
//! - 識別子と値。
//! - 規格の形の読み取りと書き出し（OSC のデータを項目に分ける、返答を書く）。PTY へ送る値は [`WriteSequence`] を実装する。
//! - 規格が答えを決めている計算（マウスの報告の番号、省かれた値の補い方など）。
//!
//! 規格が端末に任せていることは、使う側が値か関数で渡す。規格より緩く受ける値も、使う側が読む。端末の状態（画面・カーソル・
//! モードの現在値など）と、流れてくるバイト列を列に切り分ける解析は持たない。
//!
//! 守ること:
//! - `no_std` のまま保つ。
//! - ほかの crate に依存しない（開発用・ビルド用の依存も持たない）。
//!
//! # モジュールと出典
//!
//! 値を決めた仕様ごとのモジュールに置く。仕様が参照する登録簿（番号と、それが指すものの一覧）は、仕様と分けて並べる。
//!
//! 仕様（ファイルは `src/spec/`）:
//!
//! | モジュール | 出典 |
//! |---|---|
//! | [`spec::ecma48`] | ECMA-48 第 5 版（1991）: C0・C1 制御文字、独立した制御機能（`ESC Fs`）、使用枠の選択、制御シーケンスとそのパラメーター |
//! | [`spec::ecma35`] | ECMA-35 第 6 版（1994）: G0〜G3、文字集合の指定の中間バイト |
//! | [`spec::iso646`] | ISO/IEC 646: 7 ビットの符号表で図形文字を置く 94 個の位置と、国別の版（ASCII とイギリス）の字 |
//! | [`spec::dec`] | DEC の私用の制御機能（DEC STD 070、VT100・VT510 の手引き） |
//! | [`spec::xterm`] | xterm の「Xterm Control Sequences」（ctlseqs）。引ける文書が ctlseqs だけのもの（AT&T 610・urxvt・SCO・aixterm）も含む |
//! | [`spec::kitty`] | kitty の文書「Terminal protocol extensions」 |
//! | [`spec::contour`] | Contour の文書「VT extensions」 |
//! | [`spec::finalterm`] | FinalTerm のシェル連携（iTerm2 の文書「Proprietary Escape Codes」の「FinalTerm」の節）: OSC 133 |
//! | [`spec::png`] | W3C の PNG の仕様: 画像の幅と高さ |
//! | [`spec::rex`] | Rex の文書「Program Status Protocol」（改訂 0.4）: OSC 7501 |
//! | [`spec::rfc4648`] | RFC 4648: base64 |
//! | [`spec::t416`] | ITU-T T.416（ISO/IEC 8613-6）: SGR 38・48 で使う色の指定 |
//!
//! 登録簿:
//!
//! | モジュール | 出典 |
//! |---|---|
//! | [`registry`] | ISO-IR（符号化文字集合の国際的な登録簿）: 94 文字集合に割り当てられた終端バイト |
//!
//! ECMA-48 の最新の版で削除された値（IND・LNM など）は、使い続けている出典（DEC）のモジュールに置く。
//!
//! 同じバイトや番号でも、型が違えば別の識別子として扱う。例えば `0`（0x30）は [`spec::dec::SPECIAL_GRAPHICS`]、つまり
//! 文字集合の指定の終端バイトで、[`spec::dec::EscFinal`] には無い。`4` は [`spec::ecma48::Mode`] では IRM、
//! [`spec::ecma48::Sgr`] では下線。
//!
//! # `ESC` に続く列の置き場
//!
//! 中間バイトの無い `ESC F` は、そのバイトの範囲で種類が決まる（ECMA-35 13.2.1）。
//! 種類ごとに置く型を分け、出典の違う値を 1 つの型に混ぜない。
//!
//! - Fs（06/00〜07/14、ECMA-48 の独立した制御機能）: [`spec::ecma48::IndependentControl`]。
//! - Fe（04/00〜05/15、C1 制御文字の 7 ビットでの表し方）: C1 の型（[`spec::ecma48::C1`]、ECMA-48 から削除されたものは
//!   [`spec::dec::C1`]）に、`esc_final`・`from_esc_final` で `ESC Fe` との対応を持たせる。
//! - Fp（03/00〜03/15、私用）: 決めた団体のモジュールの型。DEC のものは [`spec::dec::EscFinal`]。
//!
//! 中間バイトのある `ESC I F` は、中間バイトごとの型に置く。文字集合の指定（`(` `)` `*` `+`）は
//! [`spec::ecma35::Designator94`] と、終端バイト（登録されたものは [`registry`]、DEC の私用のものは [`spec::dec::SPECIAL_GRAPHICS`]）、
//! `ESC # F` は [`spec::dec::HashFinal`]。
//!
//! # 制御シーケンス（`CSI`）の置き場
//!
//! 制御機能は、私用の印・中間バイト・終端バイトの組 [`spec::ecma48::CsiKey`] で決まる。端末が送るものも含め、
//! 次の 2 つに分ける。
//!
//! - **受け取る制御機能と、その問い合わせへの返答**（DA・DSR・CPR・DECRPM など）: 出典ごとの
//!   `ControlSequence`（[`spec::ecma48::ControlSequence`]・[`spec::dec::ControlSequence`]・[`spec::xterm::ControlSequence`]・[`spec::kitty::ControlSequence`]）。
//!   `key` と `from_key` を持ち、1 つのキーは 1 つの variant にする。向き（受けるか送るか）は型に持たせない。
//!   出典の違う型どうしでも、キーが重ならないことをテストで確かめる。
//! - **端末の外の入力の報告**（マウス・フォーカス・キー）: 出典ごとの `Report`（[`spec::xterm::Report`]・[`spec::kitty::Report`]）。
//!   受け取る制御機能とキーが重なる（フォーカスの `CSI I` は CHT、マウスの `CSI M` は DL）うえ、
//!   マウスの既定の報告はキーだけでは表せない。端末は送るだけなので `key` だけを持ち、`from_key` は持たない。
//!   キーの重なりのテストの対象にしない。
//!
//! # OSC の番号の置き場
//!
//! OSC（`ESC ] Ps ; Pt ST`）の Ps の番号は、出典ごとの `OperatingSystemCommand`（[`spec::xterm::OperatingSystemCommand`]・
//! [`spec::finalterm::OperatingSystemCommand`]・[`spec::kitty::OperatingSystemCommand`]・[`spec::rex::OperatingSystemCommand`]）に置き、`From` と `TryFrom` で `u32` と変換する。出典の違う型どうしで
//! 番号が重ならないことをテストで確かめる。Pt の中の字の値（OSC 52 の [`spec::xterm::Selection`]、OSC 133 の
//! [`spec::finalterm::PromptMark`]）は、コマンドごとの型にする。
//!
//! # パラメーターの値の置き場
//!
//! パラメーターの値は、機能ごとに別の名前空間にする（[`spec::ecma48::Mode`]・[`spec::ecma48::Sgr`]・
//! [`spec::ecma48::EraseInPage`] など）。同じ名前空間に出典の違う値が入るもの（ANSI のモード、DEC の私用のモード、
//! SGR、ED、DECSCUSR）は、出典ごとに型を分け、出典の違う型どうしで値が重ならないことをテストで確かめる。
//! 値は本体のパーサーと同じ `u32` で受け渡しする。
//!
//! # 大きさの上限と下限
//!
//! 置くのは仕様が決めた数だけにする。仕様が決めた上限は `MAX_*`、仕様が「端末はこれ以上を受けよ」と
//! 決めた下限は `MIN_*` と名前で分ける。端末が選ぶ上限（積み重ねの深さ、溜める数など）は置かない。
//!
//! 定義に無い値は `None`、`TryFrom` では元の入力を `Err` で返す。知らない値の扱いと、規格が決めていない省略時の値は、
//! 端末の側が決める。
#![no_std]

#[cfg(test)]
extern crate std;

#[macro_use]
mod support;

pub mod registry;
pub mod spec;

pub use support::WriteSequence;

#[cfg(test)]
mod test_support {
    use crate::spec::ecma48::CsiKey;
    use std::vec::Vec;

    /// `write` が書き出したバイト列。
    pub(super) fn written(write: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut out = Vec::new();
        write(&mut out);
        out
    }

    // 規格にある番号は往復し、規格にない番号もエラーから元の値を取り出せる。
    pub(super) fn check_numbers<T: TryFrom<u32, Error = u32> + Into<u32>>(expected: &[u32]) {
        check_number_set(
            |n| match T::try_from(n) {
                Ok(value) => {
                    assert_eq!(value.into(), n);
                    true
                }
                Err(value) => {
                    assert_eq!(value, n);
                    false
                }
            },
            expected,
        );
    }

    // 16 ビットの全範囲に加え、上位ビットを切り捨てると既知の値になる入力も確認する。
    pub(super) fn check_number_set(from: fn(u32) -> bool, expected: &[u32]) {
        for n in 0..=65535 {
            assert_eq!(from(n), expected.contains(&n), "{n}");
        }
        assert!(!from(u32::MAX));
        for &e in expected {
            assert!(!from(e + 65536));
            assert!(!from(e + 131072));
            assert!(!from(u32::MAX - 65535 + e));
        }
    }

    // 呼び出し元が固定値で確認したキー以外を受け付けていないことを確かめる。
    pub(super) fn check_csi_keys(accepts: fn(CsiKey) -> bool, expected: &[CsiKey]) {
        for marker in [None, Some(b'<'), Some(b'='), Some(b'>'), Some(b'?')] {
            // 中間バイト無しと、0x20〜0x2F の 16 個。
            for i in 0u8..=16 {
                let intermediate = i.checked_sub(1).map(|d| 0x20 + d);
                for final_byte in 0x40..=0x7E {
                    let key = CsiKey::new(marker, intermediate, final_byte);
                    assert_eq!(accepts(key), expected.contains(&key), "{key:?}");
                }
            }
        }
    }

    /// 全バイトについて、既知の値は往復し、未知の値はエラーから元のバイトを取り出せることを確認する。
    pub(super) fn bytes_of<T: TryFrom<u8, Error = u8> + Into<u8>>() -> [bool; 256] {
        let mut defined = [false; 256];
        for byte in 0..=u8::MAX {
            match T::try_from(byte) {
                Ok(value) => {
                    assert_eq!(value.into(), byte);
                    defined[byte as usize] = true;
                }
                Err(value) => assert_eq!(value, byte),
            }
        }
        defined
    }

    pub(super) fn check_bytes<T: TryFrom<u8, Error = u8> + Into<u8>>(expected: &[u8]) {
        let defined = bytes_of::<T>();
        for byte in 0..=u8::MAX {
            assert_eq!(
                defined[byte as usize],
                expected.contains(&byte),
                "{byte:#04x}"
            );
        }
    }

    /// 名前の往復・重複・紛らわしい変形を調べる。
    pub(super) fn check_names(
        expected: &[&str],
        near_misses: &[&str],
        from: fn(&[u8]) -> Result<&'static str, &[u8]>,
    ) {
        for &word in near_misses {
            assert_eq!(from(word.as_bytes()), Err(word.as_bytes()), "{word}");
        }
        assert_eq!(from(b""), Err(b"".as_slice()));
        assert_eq!(from(b"\xff"), Err(b"\xff".as_slice()));
        for (i, &word) in expected.iter().enumerate() {
            let bytes = word.as_bytes();
            assert!(!bytes.is_empty());
            assert!(bytes.len() < 64);
            assert_eq!(from(bytes), Ok(word));

            for &other in &expected[i + 1..] {
                assert_ne!(word, other);
                assert_ne!(from(bytes), from(other.as_bytes()));
            }

            let mut buffer = [0; 64];
            buffer[..bytes.len()].copy_from_slice(bytes);
            if bytes[0].is_ascii_alphabetic() {
                buffer[0] = if bytes[0].is_ascii_lowercase() {
                    bytes[0].to_ascii_uppercase()
                } else {
                    bytes[0].to_ascii_lowercase()
                };
                assert_eq!(
                    from(&buffer[..bytes.len()]),
                    Err(&buffer[..bytes.len()]),
                    "{word}"
                );
                buffer[0] = bytes[0];
            }
            // 最後の 1 字を落とした語は、それ自体が一覧にあるとき（file transfer の `prm` と `pr`）を除いて読まない。
            let shorter = &bytes[..bytes.len() - 1];
            if !expected.iter().any(|w| w.as_bytes() == shorter) {
                assert_eq!(from(shorter), Err(shorter), "{word}");
            }
            buffer[bytes.len()] = b'x';
            assert_eq!(
                from(&buffer[..bytes.len() + 1]),
                Err(&buffer[..bytes.len() + 1]),
                "{word}"
            );
        }
    }
}
