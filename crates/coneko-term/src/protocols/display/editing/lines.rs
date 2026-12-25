//! 行送り（IND・NEL・RI と LF・VT・FF）・挿入と削除（ICH・DCH・IL・DL・DECIC・DECDC）・スクロール（SU・SD・SL・SR・
//! DECSTBM と kitty の unscroll）・DECALN の命令の読み取りと書き出し、その実行。
//!
//! 読み取りは、構文だけで決まること（機能・数と範囲の省略値）を読む。値の定義は `terminal-control-functions` の
//! ECMA-48・DEC・kitty のものを使う。行送りの命令は、モードを参照せずに読む。
//!
//! 実行はどれも画面だけを書く。モードは値（LNM・DECOM が立っているか）で受け取る。行の移動とスクロール範囲の
//! 端でのスクロール、挿入と削除の範囲（スクロール範囲・画面の端・空いた所を埋める属性）、戻せる行の数は画面が
//! 決める。LF・VT・FF で行頭へも動くか（改行のモード LNM）と、スクロールの範囲（原点モードでの読み替えと、画面の
//! 大きさに合わせた丸め）は、実行で決める。

use super::cursor::home_cursor;
use crate::terminal::screen::Screen;
use crate::vt::parser::Params;
use crate::vt::sequence::{count, first_param, param, single_intermediate, write_csi};
use terminal_control_functions::ecma48::{self, ControlSequence, CsiKey, C0, C1};
use terminal_control_functions::{dec, kitty};

/// 行送りの命令。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexCommand {
    /// IND（INDEX、`ESC D`）。1 行下へ。下端ならスクロール。
    Index,
    /// NEL（NEXT LINE、`ESC E`）。行頭へ動かして、1 行下へ。下端ならスクロール。
    NextLine,
    /// RI（REVERSE LINE FEED、`ESC M`）。1 行上へ。上端なら逆向きにスクロール。
    ReverseIndex,
    /// LF・VT・FF。端末は IND と同じに行を送り、改行のモード（LNM）なら行頭へも動かす。
    LineFeed(Control),
}

/// [`IndexCommand::LineFeed`] の元の制御文字。端末の扱いはどれも同じ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// LF（0x0A）。
    Lf,
    /// VT（0x0B）。
    Vt,
    /// FF（0x0C）。
    Ff,
}

/// ESC シーケンスを行送りの命令にする。そうでなければ `None`。
#[inline]
pub(crate) fn index_from_esc(intermediates: &[u8], final_byte: u8) -> Option<IndexCommand> {
    if !intermediates.is_empty() {
        return None;
    }
    if dec::C1::from_esc_final(final_byte) == Some(dec::C1::Ind) {
        return Some(IndexCommand::Index);
    }
    match C1::from_esc_final(final_byte)? {
        C1::Nel => Some(IndexCommand::NextLine),
        C1::Ri => Some(IndexCommand::ReverseIndex),
        _ => None,
    }
}

/// C0 の制御を行送りの命令にする（LF・VT・FF）。ほかの制御なら `None`。
#[inline]
pub(crate) fn index_from_control(byte: u8) -> Option<IndexCommand> {
    match C0::try_from(byte).ok()? {
        C0::Lf => Some(IndexCommand::LineFeed(Control::Lf)),
        C0::Vt => Some(IndexCommand::LineFeed(Control::Vt)),
        C0::Ff => Some(IndexCommand::LineFeed(Control::Ff)),
        _ => None,
    }
}

/// CR LF。
pub(crate) fn write_line_break(out: &mut Vec<u8>) {
    out.extend_from_slice(&[u8::from(C0::Cr), u8::from(C0::Lf)]);
}

/// LF。
pub(crate) fn write_line_feed(out: &mut Vec<u8>) {
    out.push(u8::from(C0::Lf));
}

/// DCH（`CSI n P`）。
pub(crate) fn write_delete_characters(out: &mut Vec<u8>, n: u32) {
    write_csi(out, ControlSequence::Dch.key(), [u64::from(n)]);
}

/// 挿入・削除の命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditCommand<'a> {
    /// 何をするか。値の解釈はここで済んでいる。
    pub function: EditFunction,
    /// 元のパラメーター。省略と明示の `0`、余分なパラメーターなどの書き方の違いを、構文に戻せるように残す。
    ///
    /// 値の解釈は [`EditCommand::function`] で済んでいるので、端末は読み直さない。
    pub params: &'a Params,
}

/// 挿入と削除の操作。数はどれも省略値（省略か 0 なら 1）を当てた後の値で、1 以上。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditFunction {
    /// ICH（INSERT CHARACTER、`CSI Pn @`）。今の位置に空白を挿入し、右の字を右へ送る。
    InsertCharacters(u32),
    /// DCH（DELETE CHARACTER、`CSI Pn P`）。今の位置から字を削除し、右の字を左へ詰める。
    DeleteCharacters(u32),
    /// IL（INSERT LINE、`CSI Pn L`）。今の行に空行を挿入し、下の行を下へ送る。
    InsertLines(u32),
    /// DL（DELETE LINE、`CSI Pn M`）。今の行から行を削除し、下の行を上へ詰める。
    DeleteLines(u32),
    /// DECIC（`CSI Pn ' }`）。スクロール範囲の全部の行で、今の列に空の列を挿入し、右の列を右へ送る。
    InsertColumns(u32),
    /// DECDC（`CSI Pn ' ~`）。スクロール範囲の全部の行で、今の列から列を削除し、右の列を左へ詰める。
    DeleteColumns(u32),
}

impl EditFunction {
    /// この操作のキー（中間バイト・終端バイト）。
    #[cfg(test)]
    pub(crate) const fn key(self) -> CsiKey {
        match self {
            EditFunction::InsertCharacters(_) => ControlSequence::Ich.key(),
            EditFunction::DeleteCharacters(_) => ControlSequence::Dch.key(),
            EditFunction::InsertLines(_) => ControlSequence::Il.key(),
            EditFunction::DeleteLines(_) => ControlSequence::Dl.key(),
            EditFunction::InsertColumns(_) => dec::ControlSequence::Decic.key(),
            EditFunction::DeleteColumns(_) => dec::ControlSequence::Decdc.key(),
        }
    }
}

/// CSI を挿入・削除の命令にする。そうでなければ `None`。
///
/// 私用の印の無いものだけを受ける。数は最初のパラメーターの最初の値で、無いか 0 なら 1。
/// サブパラメーターの 2 つ目以降と、2 つ目以降のパラメーターは読み捨てる。
#[inline]
pub(crate) fn edit_from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<EditCommand<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let function = if let Some(f) = ControlSequence::from_key(key) {
        match f {
            ControlSequence::Ich => EditFunction::InsertCharacters(count(params)),
            ControlSequence::Dch => EditFunction::DeleteCharacters(count(params)),
            ControlSequence::Il => EditFunction::InsertLines(count(params)),
            ControlSequence::Dl => EditFunction::DeleteLines(count(params)),
            _ => return None,
        }
    } else {
        match dec::ControlSequence::from_key(key)? {
            dec::ControlSequence::Decic => EditFunction::InsertColumns(count(params)),
            dec::ControlSequence::Decdc => EditFunction::DeleteColumns(count(params)),
            _ => return None,
        }
    };
    Some(EditCommand { function, params })
}

/// スクロールの命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollCommand<'a> {
    /// 何をするか。
    pub function: ScrollFunction,
    /// 書かれたままのパラメーター（元の構文に戻すため）。
    pub params: &'a Params,
}

/// スクロールの操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollFunction {
    /// SU（SCROLL UP、`CSI Pn S`）。Pn 行だけ上へスクロールする。数は省略か 0 なら 1。
    Up(u32),
    /// SD（SCROLL DOWN、`CSI Pn T`）。Pn 行だけ下へスクロールする。数は省略か 0 なら 1。
    Down(u32),
    /// SL（SCROLL LEFT、`CSI Pn SP @`）。Pn 列だけ左へスクロールする。数は省略か 0 なら 1。
    Left(u32),
    /// SR（SCROLL RIGHT、`CSI Pn SP A`）。Pn 列だけ右へスクロールする。数は省略か 0 なら 1。
    Right(u32),
    /// DECSTBM（`CSI Pt;Pb r`）。スクロールの範囲を決める。
    SetRegion(Region),
    /// unscroll（`CSI Pn + T`）。Pn 行だけ下へスクロールし、空いた行にスクロールバックの行を戻す。
    /// 数は省略か 0 なら 1。
    Unscroll(u32),
}

/// DECSTBM が決める範囲。行は 1 から数える（原点モードでの読み替えの前）。
///
/// 範囲として成り立つか（上が下より前か）と、画面の大きさに合わせた丸めは、端末が決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    /// 上の行。省略か 0 なら 1。
    pub top: u32,
    /// 下の行。省略か 0 なら `None`（画面の最後の行）。
    pub bottom: Option<u32>,
}

impl ScrollFunction {
    /// この操作のキー（印・中間バイト・終端バイト）。
    #[cfg(test)]
    pub(crate) const fn key(self) -> CsiKey {
        match self {
            ScrollFunction::Up(_) => ecma48::ControlSequence::Su.key(),
            ScrollFunction::Down(_) => ecma48::ControlSequence::Sd.key(),
            ScrollFunction::Left(_) => ecma48::ControlSequence::Sl.key(),
            ScrollFunction::Right(_) => ecma48::ControlSequence::Sr.key(),
            ScrollFunction::SetRegion(_) => dec::ControlSequence::Decstbm.key(),
            ScrollFunction::Unscroll(_) => kitty::ControlSequence::Unscroll.key(),
        }
    }
}

/// CSI をスクロールの命令にする。そうでなければ `None`。
///
/// パラメーターが 2 つ以上の SU・SD・unscroll（`CSI 1;2 S`・`CSI 1;2 + T`）は `None`（端末は何もしない）。
/// SL・SR は最初のパラメーターを数にし、DECSTBM は最初の 2 つのパラメーターの最初の値を上と下にして、ほかは読み捨てる。
#[inline]
pub(crate) fn scroll_from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<ScrollCommand<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let function = if let Some(f) = ecma48::ControlSequence::from_key(key) {
        match f {
            ecma48::ControlSequence::Su if params.len() <= 1 => ScrollFunction::Up(count(params)),
            ecma48::ControlSequence::Sd if params.len() <= 1 => ScrollFunction::Down(count(params)),
            ecma48::ControlSequence::Sl => ScrollFunction::Left(count(params)),
            ecma48::ControlSequence::Sr => ScrollFunction::Right(count(params)),
            _ => return None,
        }
    } else if dec::ControlSequence::from_key(key) == Some(dec::ControlSequence::Decstbm) {
        let value = |index| param(params, index).filter(|&v| v != 0);
        ScrollFunction::SetRegion(Region {
            top: value(0).unwrap_or(1),
            bottom: value(1),
        })
    } else if kitty::ControlSequence::from_key(key) == Some(kitty::ControlSequence::Unscroll)
        && params.len() <= 1
    {
        ScrollFunction::Unscroll(first_param(params).max(1))
    } else {
        return None;
    };
    Some(ScrollCommand { function, params })
}

/// DECSTBM（`CSI 上 ; 下 r`）。行は 1 から数える。
pub(crate) fn write_scroll_region(out: &mut Vec<u8>, top: u32, bottom: u32) {
    write_csi(
        out,
        dec::ControlSequence::Decstbm.key(),
        [u64::from(top), u64::from(bottom)],
    );
}

/// IND・NEL・RI と LF・VT・FF。LF・VT・FF で行頭へも動くかは、改行のモード（LNM、`linefeed_newline`）で決める。
pub(super) fn index(screen: &mut Screen, linefeed_newline: bool, command: IndexCommand) {
    match command {
        IndexCommand::Index => screen.index(),
        IndexCommand::NextLine => {
            screen.carriage_return();
            screen.index();
        }
        IndexCommand::ReverseIndex => screen.reverse_index(),
        IndexCommand::LineFeed(_) => {
            screen.index();
            if linefeed_newline {
                screen.carriage_return();
            }
        }
    }
}

/// ICH・DCH・IL・DL・DECIC・DECDC。
pub(super) fn edit(screen: &mut Screen, command: EditCommand<'_>) {
    match command.function {
        EditFunction::InsertCharacters(n) => screen.insert_cells(n as usize),
        EditFunction::DeleteCharacters(n) => screen.delete_cells(n as usize),
        EditFunction::InsertLines(n) => screen.insert_lines(n as usize),
        EditFunction::DeleteLines(n) => screen.delete_lines(n as usize),
        EditFunction::InsertColumns(n) => screen.insert_columns(n as usize),
        EditFunction::DeleteColumns(n) => screen.delete_columns(n as usize),
    }
}

/// SU・SD・SL・SR・DECSTBM と kitty の unscroll。スクロールの範囲は、ここで画面の大きさに合わせて決める。`origin` は
/// 原点モード（DECOM）が立っているか（範囲を決めた後のカーソルの左上）。
pub(super) fn scroll(screen: &mut Screen, origin: bool, command: ScrollCommand<'_>) {
    match command.function {
        ScrollFunction::Up(n) => screen.scroll_up_discard(n as usize),
        ScrollFunction::Down(n) => screen.scroll_down(n as usize),
        ScrollFunction::Left(n) => screen.scroll_left(n as usize),
        ScrollFunction::Right(n) => screen.scroll_right(n as usize),
        ScrollFunction::SetRegion(region) => set_scroll_region(screen, origin, region),
        ScrollFunction::Unscroll(n) => screen.unscroll(n as usize),
    }
}

fn set_scroll_region(screen: &mut Screen, origin: bool, region: Region) {
    let rows = screen.rows();
    let top = region.top as usize;
    let bottom = region.bottom.map_or(rows, |b| b as usize).min(rows);
    if top == 1 && bottom == rows {
        screen.reset_scroll_region();
        home_cursor(screen, origin);
    } else if top >= 1 && screen.set_scroll_region(top - 1, bottom - 1) {
        home_cursor(screen, origin);
    }
}

/// DECALN（SCREEN ALIGNMENT PATTERN、`ESC # 8`）。画面を `E` で埋める（画面の位置合わせの試験）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlignmentTest;

/// ESC シーケンスを DECALN にする。そうでなければ `None`。
#[inline]
pub(crate) fn alignment_test_from_esc(
    intermediates: &[u8],
    final_byte: u8,
) -> Option<AlignmentTest> {
    match intermediates {
        &[dec::HashFinal::INTERMEDIATE] => match dec::HashFinal::try_from(final_byte).ok()? {
            dec::HashFinal::Decaln => Some(AlignmentTest),
        },
        _ => None,
    }
}

/// DECALN の実行。
pub(super) fn alignment_test(screen: &mut Screen, _: AlignmentTest) {
    screen.fill_with('E');
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::{read_csi, read_each, Sequence};
    use crate::vt::sequence::bytes;

    /// 読んだ挿入・削除の命令と引数。
    fn edits(bytes: &[u8]) -> Vec<Option<(EditFunction, Vec<Vec<u32>>)>> {
        read_csi(bytes, |p, i, m, a| {
            edit_from_csi(p, i, m, a).map(|c| (c.function, c.params.to_groups()))
        })
    }

    /// 読んだスクロールの命令と引数。スクロールの命令でなければ `None`。
    fn scrolls(bytes: &[u8]) -> Vec<Option<(ScrollFunction, Vec<Vec<u32>>)>> {
        read_csi(bytes, |p, i, m, a| {
            scroll_from_csi(p, i, m, a).map(|c| (c.function, c.params.to_groups()))
        })
    }

    /// 回数の書き方を変えながら挿入・削除の命令を続けて送る。省略と 0 は 1 回、
    /// 複数の値があれば先頭を回数として扱い、元の引数は命令ごとにそのまま残す。
    #[test]
    fn count_commands_route_by_final_byte() {
        use EditFunction as E;
        assert_eq!(
            edits(b"\x1b[@\x1b[0P\x1b[;L\x1b[0;9M\x1b['}\x1b[3;9'~"),
            [
                Some((E::InsertCharacters(1), vec![])),
                Some((E::DeleteCharacters(1), vec![vec![0]])),
                Some((E::InsertLines(1), vec![vec![0], vec![0]])),
                Some((E::DeleteLines(1), vec![vec![0], vec![9]])),
                Some((E::InsertColumns(1), vec![])),
                Some((E::DeleteColumns(3), vec![vec![3], vec![9]])),
            ]
        );
    }

    /// ESC 命令と制御文字を混ぜ、行送りの命令が入力順に届くかを見る。
    #[test]
    fn index_commands() {
        use IndexCommand as I;
        let got = read_each(b"\x1bD\x1bE\x1bM\x0a\x0b\x0c", |s| match s {
            Sequence::Esc {
                intermediates,
                final_byte,
            } => index_from_esc(intermediates, final_byte),
            Sequence::Execute(byte) => index_from_control(byte),
            other => panic!("{other:?}"),
        });
        assert_eq!(
            got,
            [
                Some(I::Index),
                Some(I::NextLine),
                Some(I::ReverseIndex),
                Some(I::LineFeed(Control::Lf)),
                Some(I::LineFeed(Control::Vt)),
                Some(I::LineFeed(Control::Ff)),
            ]
        );
    }

    /// DECALN（`ESC # 8`）だけを読む。同じ `#` の別の終端バイトと、`#` の無い `ESC 8`（DECRC）は受けない。
    #[test]
    fn alignment_test_is_read() {
        let got = read_each(b"\x1b#8\x1b#3\x1b8", |s| match s {
            Sequence::Esc {
                intermediates,
                final_byte,
            } => alignment_test_from_esc(intermediates, final_byte),
            other => panic!("{other:?}"),
        });
        assert_eq!(got, [Some(AlignmentTest), None, None]);
    }

    /// 改行の書き出しで CR と LF を区別する。
    #[test]
    fn line_breaks_are_written() {
        assert_eq!(bytes(write_line_break), b"\r\n");
        assert_eq!(bytes(write_line_feed), b"\n");
    }

    #[test]
    fn scroll_region_values() {
        type Case<'a> = (&'a [&'a [u32]], u32, Option<u32>);
        let cases: &[Case<'_>] = &[
            (&[], 1, None),
            (&[&[0], &[0]], 1, None),
            (&[&[3]], 3, None),
            (&[&[0], &[4]], 1, Some(4)),
            (&[&[2], &[5]], 2, Some(5)),
            (&[&[5], &[2]], 5, Some(2)),
            (&[&[2], &[0]], 2, None),
            (&[&[2], &[u32::MAX]], 2, Some(u32::MAX)),
            (&[&[2], &[5], &[7]], 2, Some(5)),
            (&[&[2, 9], &[5, 9]], 2, Some(5)),
        ];
        for &(groups, top, bottom) in cases {
            let params = Params::from_groups(groups);
            let cmd = scroll_from_csi(&params, b"", None, b'r').unwrap();
            assert_eq!(
                cmd.function,
                ScrollFunction::SetRegion(Region { top, bottom }),
                "{groups:?}"
            );
            assert_eq!(cmd.params, &params);
        }
    }

    /// 中間バイト + を含む T を通常の下スクロールと区別し、不正な引数や印がある場合は生の CSI に残す。
    #[test]
    fn unscroll_commands() {
        use ScrollFunction::Unscroll;
        assert_eq!(
            scrolls(b"\x1b[+T\x1b[0+T\x1b[5:1+T\x1b[1;2+T\x1b[1$T\x1b[?1+T"),
            [
                Some((Unscroll(1), vec![])),
                Some((Unscroll(1), vec![vec![0]])),
                Some((Unscroll(5), vec![vec![5, 1]])),
                None,
                None,
                None,
            ]
        );
    }

    /// 空欄も一つの引数に数える。
    /// 複数の引数を持つ SU・SD・unscroll を誤って実行可能な命令にしない。
    #[test]
    fn scroll_with_more_than_one_param_stays_raw() {
        assert_eq!(
            scrolls(b"\x1b[2;9S\x1b[1;2T\x1b[;S\x1b[5;T\x1b[1;2+T"),
            [None, None, None, None, None]
        );
    }

    /// 回数の書き方を変えながら SU・SD・SL・SR を続けて送る。
    /// 先頭の値を回数として扱い、元の引数は命令ごとにそのまま残す。
    #[test]
    fn scroll_counts_route_by_final_byte() {
        use ScrollFunction as S;
        assert_eq!(
            scrolls(b"\x1b[5:7S\x1b[3T\x1b[ @\x1b[2;9 A"),
            [
                Some((S::Up(5), vec![vec![5, 7]])),
                Some((S::Down(3), vec![vec![3]])),
                Some((S::Left(1), vec![])),
                Some((S::Right(2), vec![vec![2], vec![9]])),
            ]
        );
    }

    /// 空欄を含む領域指定で、命令が自分の引数をそのまま受け取る。
    #[test]
    fn region_keeps_its_parameters() {
        let region = ScrollFunction::SetRegion(Region {
            top: 1,
            bottom: Some(4),
        });
        assert_eq!(
            scrolls(b"\x1b[;4r"),
            [Some((region, vec![vec![0], vec![4]]))]
        );
    }

    /// スクロール領域を DECSTBM で書き出す。
    #[test]
    fn scroll_region_is_written() {
        assert_eq!(bytes(|o| write_scroll_region(o, 2, 5)), b"\x1b[2;5r");
    }
}
