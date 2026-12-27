//! 画像の選び方と置き方: 書き出す画像を、容量の上限の中で選び、画像のデータと行に付いた配置を書く。

use std::collections::{BTreeSet, HashMap, HashSet};

use super::{Out, Target};
use crate::semantics::display::graphics::{restore, virtual_name};
use crate::semantics::display::graphics::{Image, ImageFormat};
use crate::terminal::images::{Images, VirtualPlacement, MAX_VIRTUALS};
use crate::terminal::screen::{
    AutoSide, Buffer, Line, PerScreen, Placement, PlacementName, Screen,
};
use terminal_specs::spec::kitty::graphics::Format;

/// 書き出す画像のデータの合計の上限（字）。base64 にしたあとの字数（書き出しに入る大きさ。元のデータの
/// 約 4/3 倍）で数える。
///
/// 32 MiB にするのは、kisui-terminal がこの書き出しをさらに base64 にして JSON で窓へ送るため。
/// つなぎ直すたびに窓へ流れる量を 50 MiB 前後に抑える。kisui-terminal がターミナルに出す画像は
/// 1 枚 16 MiB まで（base64 で約 21 MiB）なので、その 1 枚は必ず入る。
pub const MAX_IMAGE_BASE64_LEN: usize = 32 * 1024 * 1024;

/// 書き出す画像の ID。書き出す配置が使う画像を、代替画面と主画面の見えている画面の下から上へ、
/// 仮の配置、主画面の scrollback の新しい行から古い行へ、の順に選び、データの合計（base64 にしたあとの
/// 字数）が `base64_limit` を超える画像は飛ばす。
pub(super) fn select(
    screen: &Screen,
    graphics: &Images,
    max_scrollback: usize,
    base64_limit: usize,
) -> HashSet<u32> {
    let PerScreen { main: primary, alt } = screen.buffers();
    let ids = |lines: &[&Line]| -> Vec<u32> {
        lines
            .iter()
            .rev()
            .flat_map(|l| l.placements.iter().map(|p| p.image_id))
            .collect()
    };
    let total = primary.scrollback_len();
    let scrollback: Vec<&Line> = primary
        .all_lines()
        .skip(total - total.min(max_scrollback))
        .take(total.min(max_scrollback))
        .collect();
    let visible: Vec<&Line> = primary.all_lines().skip(total).collect();
    let relatives =
        |b: &Buffer| -> Vec<u32> { b.relatives.iter().map(|r| r.placement.image_id).collect() };
    let mut wanted: Vec<u32> = Vec::new();
    if screen.is_alt_screen() {
        wanted.extend(ids(&alt.lines.iter().collect::<Vec<_>>()));
        wanted.extend(relatives(alt));
    }
    wanted.extend(ids(&visible));
    wanted.extend(relatives(primary));
    wanted.extend(graphics.virtuals().iter().map(|v| v.image_id));
    wanted.extend(ids(&scrollback));

    let mut chosen = HashSet::new();
    let mut base64_len = 0usize;
    for id in wanted {
        if id == 0 || chosen.contains(&id) {
            continue;
        }
        let Some(image) = graphics.get(id) else {
            continue;
        };
        // base64 にしたあとの字数。
        let n = image.data.len().div_ceil(3) * 4;
        if base64_len + n > base64_limit {
            continue;
        }
        base64_len += n;
        chosen.insert(id);
    }
    chosen
}

/// 配置を書き戻したときに、置いた順番と親を元と同じにするための決め事。
#[derive(Default)]
pub(super) struct Plan {
    /// 置いた順番を先に取っておく配置。古い順。
    reserved: Vec<PlacementName>,
    /// 番号の無い配置のうち、名指しするものに付ける番号。
    numbers: HashMap<PlacementName, u32>,
}

/// 画像 `images` の配置の書き方を決める。
///
/// 配置は行と一緒に上から書くので、下の配置のほうが古ければ、書き戻すと置いた順番が入れ替わる。そういう画像の配置は、
/// 順番を先に取っておく。
pub(super) fn plan(
    screen: &Screen,
    graphics: &Images,
    max_scrollback: usize,
    images: &HashSet<u32>,
) -> Plan {
    let written = write_order(screen, graphics, max_scrollback, images);
    let mut last = HashMap::new();
    let swapped: HashSet<u32> = written
        .iter()
        .filter(|(order, name)| {
            let before = last.insert(name.image_id, *order);
            before.is_some_and(|before| before > *order)
        })
        .map(|(_, name)| name.image_id)
        .collect();
    let by_age: BTreeSet<(u64, PlacementName)> = written
        .into_iter()
        .filter(|(_, name)| swapped.contains(&name.image_id))
        .collect();
    // 仮の配置として取っておくので、本物の仮の配置を押し出さない数までにする
    let room = MAX_VIRTUALS.saturating_sub(graphics.virtuals().len());
    let reserved: Vec<PlacementName> = by_age.into_iter().map(|(_, n)| n).take(room).collect();
    let numbers = numbers(screen, graphics, &reserved);
    Plan { reserved, numbers }
}

/// 画像 `images` の配置の、置いた順番と名前。書き出す順。
fn write_order(
    screen: &Screen,
    graphics: &Images,
    max_scrollback: usize,
    images: &HashSet<u32>,
) -> Vec<(u64, PlacementName)> {
    let PerScreen { main, alt } = screen.buffers();
    let virtuals = graphics.virtuals().iter();
    let alt = screen.is_alt_screen().then_some((alt, 0));
    let placed = [(main, max_scrollback)]
        .into_iter()
        .chain(alt)
        .flat_map(|(b, max)| {
            let lines = b.all_lines().skip(b.scrollback_len().saturating_sub(max));
            let relatives = b.relatives_parents_first().into_iter();
            lines
                .flat_map(|l| &l.placements)
                .chain(relatives.map(|r| &r.placement))
        });
    virtuals
        .map(|v| (v.order, virtual_name(v)))
        .chain(placed.map(|p| (p.order, p.name())))
        .filter(|(_, name)| images.contains(&name.image_id))
        .collect()
}

/// 番号の無い配置のうち、`reserved` にあるものと、ほかの配置の親になっているものに付ける番号。使われていない番号を、
/// 名前の順に、大きい方から付ける。
fn numbers(
    screen: &Screen,
    graphics: &Images,
    reserved: &[PlacementName],
) -> HashMap<PlacementName, u32> {
    let buffers = screen.buffers();
    let buffers = [&buffers.main, &buffers.alt];
    let parents = buffers.iter().flat_map(|b| &b.relatives).map(|r| r.parent);
    let unnumbered: BTreeSet<PlacementName> = parents
        .chain(reserved.iter().copied())
        .filter(|name| name.placement_id == 0)
        .collect();
    if unnumbered.is_empty() {
        return HashMap::new();
    }
    let used: HashSet<u32> = buffers
        .iter()
        .flat_map(|b| {
            let anchored = b.all_lines().flat_map(|l| &l.placements);
            anchored.chain(b.relatives.iter().map(|r| &r.placement))
        })
        .map(|p| p.placement_id)
        .chain(graphics.virtuals().iter().map(|v| v.placement_id))
        .collect();
    let free = (1..=u32::MAX).rev().filter(|n| !used.contains(n));
    unnumbered.into_iter().zip(free).collect()
}

impl Out {
    /// 書き出す配置の番号。
    fn placement_id(&self, name: PlacementName) -> u32 {
        let number = self.plan.numbers.get(&name);
        number.copied().unwrap_or(name.placement_id)
    }

    /// 置いた順番を取っておく配置を、古い順に、仮の配置として置く。同じ番号で置き直した配置は順番を引き継ぐので、本物を
    /// どの順に置いても、置いた順番が元と同じになる。
    pub(super) fn reserve_order(&mut self) {
        for name in &self.plan.reserved {
            let placement = restore::Placement {
                image_id: name.image_id,
                placement_id: self.placement_id(*name),
                source: [0; 4],
                offset: [0; 2],
                cells: [1, 1],
                z: 0,
                virtual_placement: true,
                parent: None,
            };
            restore::write_placement(&mut self.buf, &placement);
        }
    }

    /// 順番を取っておいたのに置けなかった配置（カーソルが届かない行に付いたもの）を消す。
    pub(super) fn drop_unplaced(&mut self) {
        for name in &self.plan.reserved {
            if !self.placed.contains(name) {
                let placement_id = self.placement_id(*name);
                restore::write_delete_placement(&mut self.buf, name.image_id, placement_id);
            }
        }
    }

    /// 画像のデータを送る（`a=t`。返事はさせない）。
    pub(super) fn transmit(&mut self, image: &Image) {
        let format = match image.format {
            ImageFormat::Rgb => Format::Rgb,
            ImageFormat::Rgba => Format::Rgba,
            ImageFormat::Png => Format::Png,
        };
        restore::write_image(
            &mut self.buf,
            &restore::Image {
                id: image.id,
                number: image.number,
                format,
                compressed: image.compressed,
                width: image.width,
                height: image.height,
                data: &image.data,
            },
        );
    }

    /// 画面の配置を、いまのカーソルの位置に置く（`a=p`。カーソルは動かさず、返事はさせない）。
    fn place(&mut self, p: &Placement) {
        self.place_with_parent(p, None);
    }

    /// 画面 `buf` の、ほかの配置を基準にした配置を置く。親になる配置を書いた後に呼ぶ。親を書いていない配置は、置けないので
    /// 書かない。
    pub(super) fn place_relatives(&mut self, buf: &Buffer) {
        for r in buf.relatives_parents_first() {
            if !self.images.contains(&r.placement.image_id) || !self.placed.contains(&r.parent) {
                continue;
            }
            let parent = restore::Parent {
                image_id: r.parent.image_id,
                placement_id: self.placement_id(r.parent),
                columns: r.columns,
                rows: r.rows,
            };
            self.place_with_parent(&r.placement, Some(parent));
        }
    }

    fn place_with_parent(&mut self, p: &Placement, parent: Option<restore::Parent>) {
        // 画素のままの配置と、縦横比から決めた側は、書かれる側のセルの大きさでセルの数を決め直す。
        let cells = match p.auto_side {
            _ if p.native_size => [0, 0],
            Some(AutoSide::Cols) => [0, p.rows],
            Some(AutoSide::Rows) => [p.cols, 0],
            None => [p.cols, p.rows],
        };
        let placement_id = self.placement_id(p.name());
        self.placed.insert(p.name());
        restore::write_placement(
            &mut self.buf,
            &restore::Placement {
                image_id: p.image_id,
                placement_id,
                source: [p.src_x, p.src_y, p.src_w, p.src_h],
                offset: [p.offset_x, p.offset_y],
                cells,
                z: p.z,
                virtual_placement: false,
                parent,
            },
        );
    }

    /// 仮の配置（`U=1`）を書く（`a=p`。返事はさせない）。セルの数は、いつも書く。
    pub(super) fn place_virtual(&mut self, v: &VirtualPlacement) {
        let placement_id = self.placement_id(virtual_name(v));
        self.placed.insert(virtual_name(v));
        restore::write_placement(
            &mut self.buf,
            &restore::Placement {
                image_id: v.image_id,
                placement_id,
                source: [v.src_x, v.src_y, v.src_w, v.src_h],
                offset: [v.offset_x, v.offset_y],
                cells: [v.cols, v.rows],
                z: v.z,
                virtual_placement: true,
                parent: None,
            },
        );
    }

    /// 行 `lines` の `from` 行目から `last` 行目までに付いた配置を置く。カーソルは `last` 行目にいること。
    pub(super) fn line_placements(
        &mut self,
        lines: &[&Line],
        from: usize,
        last: usize,
        target: Target,
    ) {
        for (j, line) in lines.iter().enumerate().take(last + 1).skip(from) {
            let ps: Vec<&Placement> = line
                .placements
                .iter()
                .filter(|p| self.images.contains(&p.image_id))
                .collect();
            if ps.is_empty() {
                continue;
            }
            match target {
                Target::Screen => {
                    for p in ps {
                        self.cup(p.col, j);
                        self.place(p);
                    }
                }
                Target::Scrollback { .. } => self.on_row_above(last - j, target, |out| {
                    for p in ps {
                        out.cha(p.col);
                        out.place(p);
                    }
                }),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! 画像の選び方（容量の上限・書き出す範囲）と、画像のデータ・配置の書き出し。
    //!
    //! 書き戻しの検査の道具（`replay` など）は、親（`serialize.rs`）のテストに置く。

    use super::super::tests::*;
    use crate::driver::*;

    /// 両方の画面の配置（画面の別、行、配置）。置いた順番は、書き戻すと変わるので、同じ画像の配置の中での何番目かにする。
    fn all_placements(t: &Terminal) -> Vec<(bool, i64, crate::terminal::screen::Placement)> {
        let buffers = t.screen().buffers();
        let anchored = [&buffers.main, &buffers.alt]
            .into_iter()
            .flat_map(|b| b.all_lines())
            .flat_map(|l| &l.placements);
        let relatives = [&buffers.main, &buffers.alt]
            .into_iter()
            .flat_map(|b| &b.relatives)
            .map(|r| &r.placement);
        let virtuals = t.state.terminal.images.virtuals().iter();
        let orders: Vec<(u32, u64)> = anchored
            .chain(relatives)
            .map(|p| (p.image_id, p.order))
            .chain(virtuals.map(|v| (v.image_id, v.order)))
            .collect();
        let rank = |image: u32, order: u64| {
            let older = orders.iter().filter(|&&(i, o)| i == image && o < order);
            older.count() as u64
        };
        let mut out = Vec::new();
        for (alt, buf) in [(false, &buffers.main), (true, &buffers.alt)] {
            let base = buf.scrollback_len() as i64;
            for (i, line) in buf.lines.iter().enumerate() {
                for pl in &line.placements {
                    let pl = crate::terminal::screen::Placement {
                        order: rank(pl.image_id, pl.order),
                        ..pl.clone()
                    };
                    out.push((alt, i as i64 - base, pl));
                }
            }
        }
        out
    }

    fn same_images(a: &Terminal, b: &Terminal) {
        let key = |t: &Terminal| {
            let mut v: Vec<_> = t
                .images()
                .map(|i| {
                    (
                        i.id,
                        i.number,
                        i.format as u8,
                        i.width,
                        i.height,
                        i.data.clone(),
                    )
                })
                .collect();
            v.sort();
            v
        };
        assert_eq!(key(a), key(b), "images");
        assert_eq!(all_placements(a), all_placements(b), "placements");
        assert_eq!(a.placements(), b.placements(), "placed images");
    }

    #[test]
    fn images_in_the_screen_and_the_scrollback_come_back() {
        let mut t = term();
        // 1 枚目（ID 7、40x40 で base64 が 1 つの APC に入りきらない）を、折り返した行の 1 行目と 2 行目に置く。
        rgb(&mut t, "a=t,i=7", 40, 40, 1);
        w(&mut t, &"a".repeat(30));
        w(
            &mut t,
            "\x1b[1;6H\x1b_Ga=p,i=7,p=1,c=2,r=2,z=-1,x=3,y=4,w=10,h=12,X=2,Y=3,C=1,q=2\x1b\\",
        );
        w(&mut t, "\x1b[2;4H\x1b_Ga=p,i=7,p=2,C=1,q=2\x1b\\");
        // 置いた行を scrollback へ流す。
        w(&mut t, "\x1b[2;11H");
        for i in 0..8 {
            w(&mut t, &format!("\r\nline {i}"));
        }
        // 2 枚目は番号（I=）で送り、ターミナルが ID を決める。見えている画面に置く。
        rgb(&mut t, "a=t,I=3", 2, 2, 2);
        w(
            &mut t,
            "\x1b[3;5H\x1b_Ga=p,I=3,p=5,c=3,r=1,z=4,C=1,q=2\x1b\\",
        );
        // 列の数だけを書いた配置は、書き戻しても縦横比を保つ。
        w(&mut t, "\x1b[4;5H\x1b_Ga=p,I=3,p=7,c=3,z=4,C=1,q=2\x1b\\");
        // 置いていない画像は書き出さない。
        rgb(&mut t, "a=t,i=9", 2, 2, 3);
        w(&mut t, "\x1b[5;1Hprompt$ ");

        assert!(t.placements().iter().any(|p| p.row < 0));
        let auto = t.image_by_number(3).unwrap().id;
        assert!(auto >= crate::semantics::display::graphics::AUTO_ID_BASE);

        let mut b = replay(&t, 100);
        assert_eq!(b.images().count(), 2);
        assert!(b.image(9).is_none());
        t.state.terminal.images.remove(9);
        same_images(&t, &b);
        assert_eq!(b.image_by_number(3).unwrap().id, auto);

        // 書き戻したあとに続く出力も、同じ画面になる。番号で置き直す、ID で消す、ID を決めさせる。
        for x in [&mut t, &mut b] {
            w(
                x,
                "ls\r\nout\r\n\x1b_Ga=p,I=3,p=6,C=1,q=2\x1b\\\x1b_Ga=d,d=i,i=7,p=1,q=2\x1b\\",
            );
            rgb(x, "a=T,I=4", 2, 2, 4);
        }
        same_images(&t, &b);
        assert_eq!(t.screen().cursor(), b.screen().cursor());
    }

    #[test]
    fn images_on_the_alternate_screen_and_unicode_placeholders() {
        let mut t = term();
        rgb(&mut t, "a=t,i=5", 2, 2, 1);
        w(&mut t, "\x1b[2;2H\x1b_Ga=p,i=5,C=1,q=2\x1b\\");
        // 仮の配置と、それを引く placeholder の字。
        rgb(&mut t, "a=t,i=42", 4, 2, 2);
        w(&mut t, "\x1b_Ga=p,i=42,U=1,c=2,r=1,q=2\x1b\\");
        w(
            &mut t,
            "\x1b[4;1H\x1b[38;5;42m\u{10EEEE}\u{0305}\u{0305}\u{10EEEE}\u{0305}\u{030D}\x1b[m",
        );
        // 代替画面にも置く。
        w(&mut t, "\x1b[?1049h");
        rgb(&mut t, "a=t,i=6", 2, 2, 3);
        w(&mut t, "\x1b[3;3H\x1b_Ga=p,i=6,c=4,r=2,C=1,q=2\x1b\\");
        assert_eq!(t.placements().len(), 1);

        let mut b = replay(&t, 100);
        same_images(&t, &b);
        // 代替画面から戻ると、主画面の配置と placeholder の画像が見える。
        for x in [&mut t, &mut b] {
            w(x, "\x1b[?1049l");
        }
        assert_eq!(t.placements().len(), 2);
        same_images(&t, &b);
    }

    /// ほかの配置を基準にした配置を、親を先にして書き戻す。
    #[test]
    fn relative_placements_come_back() {
        let mut t = term();
        rgb(&mut t, "a=t,i=1", 2, 2, 1);
        rgb(&mut t, "a=t,i=2", 2, 2, 2);
        w(&mut t, "\x1b[2;3H\x1b_Ga=p,i=1,p=1,C=1,q=2\x1b\\");
        w(&mut t, "\x1b_Ga=p,i=2,p=1,P=1,Q=1,H=2,V=-1,q=2\x1b\\");
        w(&mut t, "\x1b_Ga=p,i=2,p=2,P=2,Q=1,c=3,z=2,q=2\x1b\\");
        assert_eq!(t.placements().len(), 3);
        let mut b = replay(&t, 100);
        same_images(&t, &b);
        for x in [&mut t, &mut b] {
            w(x, "\x1b[1;1H\x1b_Ga=p,i=1,p=1,C=1,q=2\x1b\\");
        }
        same_images(&t, &b);
    }

    /// 番号の無い配置がいくつもあっても、書き戻した配置は同じ親に付く。
    #[test]
    fn unnumbered_parents_come_back() {
        let mut t = term();
        rgb(&mut t, "a=t,i=1", 2, 2, 1);
        rgb(&mut t, "a=t,i=2", 2, 2, 2);
        w(&mut t, "\x1b[4;3H\x1b_Ga=p,i=1,C=1,q=2\x1b\\");
        w(&mut t, "\x1b[2;1H\x1b_Ga=p,i=1,C=1,q=2\x1b\\");
        w(&mut t, "\x1b_Ga=p,i=2,P=1,H=2,q=2\x1b\\");
        let positions = |t: &Terminal| -> Vec<_> {
            let placed = t.placements();
            let position = |p: &crate::graphics::PlacedImage| (p.row, p.col, p.placement.image_id);
            placed.iter().map(position).collect()
        };
        assert_eq!(positions(&t), [(1, 0, 1), (3, 2, 1), (3, 4, 2)]);
        assert_eq!(positions(&replay(&t, 100)), positions(&t));
    }

    /// 置いた順が画面の上からの順と違っても、書き戻したあとに `Q` を書かずに親を指すと、元と同じ配置が選ばれる。
    #[test]
    fn a_later_relative_placement_picks_the_same_parent() {
        let put = |row: u32, keys: &str| format!("\x1b[{row};3H\x1b_Ga=p,i=1{keys},C=1,q=2\x1b\\");
        let lines = "\r\n".repeat(ROWS);
        for (scene, output) in [
            ("numbered", put(4, ",p=1") + &put(2, ",p=2")),
            ("unnumbered", put(4, "") + &put(3, ",p=2") + &put(2, "")),
            ("moved", put(2, ",p=1") + &put(3, ",p=2") + &put(5, ",p=1")),
            ("virtual", put(4, ",p=1") + &put(1, ",p=2,U=1")),
            (
                "in the scrollback",
                put(4, ",p=1") + &put(2, ",p=2") + "\x1b[6;1H" + &lines,
            ),
            (
                "on the alternate screen",
                "\x1b[?1049h".to_string() + &put(4, ",p=1") + &put(2, ",p=2"),
            ),
        ] {
            let mut t = term();
            rgb(&mut t, "a=t,i=1", 2, 2, 1);
            rgb(&mut t, "a=t,i=2", 2, 2, 2);
            w(&mut t, &output);
            let mut b = replay(&t, 100);
            for x in [&mut t, &mut b] {
                rgb(x, "a=t,i=2", 2, 2, 2);
                w(x, "\x1b_Ga=p,i=2,p=1,P=1,H=2,q=2\x1b\\");
            }
            let positions = |t: &Terminal| -> Vec<_> {
                let placed = t.placements();
                let position =
                    |p: &crate::graphics::PlacedImage| (p.placement.image_id, p.row, p.col);
                placed.iter().map(position).collect()
            };
            assert_eq!(positions(&t), positions(&b), "{scene}");
        }
    }

    /// 画面より長く折り返した行の、カーソルが戻れない所の配置は書けない。順番を取っておいた仮の配置も残さない。
    #[test]
    fn a_placement_out_of_reach_leaves_no_virtual_placement() {
        let mut t = term();
        rgb(&mut t, "a=t,i=1", 2, 2, 1);
        w(&mut t, "\x1b_Ga=p,i=1,p=1,C=1,q=2\x1b\\");
        w(&mut t, &"a".repeat(COLS * (ROWS + 3)));
        for (row, p) in [(5, 3), (4, 2)] {
            w(
                &mut t,
                &format!("\x1b[{row};1H\x1b_Ga=p,i=1,p={p},C=1,q=2\x1b\\"),
            );
        }
        w(&mut t, "\x1b[6;1H");
        w(&mut t, &"\r\n".repeat(ROWS));
        let mut b = term();
        b.write(&t.serialize(100));
        let numbers: Vec<u32> = b
            .placements()
            .iter()
            .map(|p| p.placement.placement_id)
            .collect();
        assert_eq!(numbers, [2, 3]);
        assert!(!b.state.terminal.images.has_virtuals());
    }

    /// 同じ画面は、いつも同じバイト列に書き出す。
    #[test]
    fn the_same_screen_gives_the_same_bytes() {
        let mut t = term();
        rgb(&mut t, "a=t,i=9", 2, 2, 9);
        for i in 1..=5 {
            rgb(&mut t, &format!("a=t,i={i}"), 2, 2, 1);
            w(
                &mut t,
                &format!("\x1b_Ga=p,i={i},C=1,q=2\x1b\\\x1b_Ga=p,i=9,p={i},P={i},H=2,q=2\x1b\\"),
            );
        }
        let bytes = t.serialize(100);
        assert!((0..8).all(|_| t.serialize(100) == bytes));
    }

    #[test]
    fn image_base64_over_the_limit_drops_the_oldest_rows_first() {
        let mut t = term();
        rgb(&mut t, "a=t,i=1", 2, 2, 1);
        w(&mut t, "\x1b_Ga=p,i=1,C=1,q=2\x1b\\");
        for i in 0..8 {
            w(&mut t, &format!("line {i}\r\n"));
        }
        rgb(&mut t, "a=t,i=2", 2, 2, 2);
        w(&mut t, "\x1b_Ga=p,i=2,C=1,q=2\x1b\\");
        // 画像 1 枚ぶん（12 バイト。base64 で 16 字）しか入らない。見えている画面の画像を残す。
        let bytes = t.serialize_with_image_base64_limit(100, 16);
        let mut b = term();
        b.write(&bytes);
        assert!(b.take_output().is_empty());
        assert!(b.image(1).is_none());
        assert!(b.image(2).is_some());
        let placed: Vec<u32> = b
            .placements()
            .iter()
            .map(|p| p.placement.image_id)
            .collect();
        assert_eq!(placed, vec![2]);
    }

    #[test]
    fn images_outside_the_written_scrollback_are_not_sent() {
        let mut t = term();
        rgb(&mut t, "a=t,i=1", 2, 2, 1);
        w(&mut t, "\x1b_Ga=p,i=1,C=1,q=2\x1b\\");
        for i in 0..20 {
            w(&mut t, &format!("line {i}\r\n"));
        }
        let mut b = term();
        b.write(&t.serialize(3));
        assert!(b.take_output().is_empty());
        assert_eq!(b.images().count(), 0);
        assert!(b.placements().is_empty());
    }

    #[test]
    fn a_screen_without_images_serializes_as_before() {
        let mut t = term();
        for i in 0..8 {
            w(&mut t, &format!("\x1b[3{}mline {i}\x1b[m\r\n", i % 8));
        }
        w(&mut t, &"x".repeat(25));
        let bytes = String::from_utf8(t.serialize(100)).unwrap();
        assert_eq!(bytes, EXPECTED_WITHOUT_IMAGES);
        assert!(!bytes.contains("\x1b_G"));
    }

    /// 画像を扱う前の書き出しが返していたバイト列。
    const EXPECTED_WITHOUT_IMAGES: &str = "\u{1b}c\u{1b}[0;38;5;0mline 0\u{1b}[0m\r\n\u{1b}[0;38;5;1mline 1\u{1b}[0m\r\n\u{1b}[0;38;5;2mline 2\u{1b}[0m\r\n\u{1b}[0;38;5;3mline 3\u{1b}[0m\u{1b}[6;1H\n\n\n\n\u{1b}[1;1H\u{1b}[0;38;5;4mline 4\u{1b}[2;1H\u{1b}[0;38;5;5mline 5\u{1b}[3;1H\u{1b}[0;38;5;6mline 6\u{1b}[4;1H\u{1b}[0;38;5;7mline 7\u{1b}[5;1H\u{1b}[0mxxxxxxxxxxxxxxxxxxxxxxxxx\u{1b}[6;6H\u{1b}[?1l\u{1b}[?45l\u{1b}[?66l\u{1b}[?1004l\u{1b}[?2004l\u{1b}[?2026l\u{1b}[?5522l\u{1b}[6;6H\u{1b}[2 q";

    #[test]
    fn images_sent_without_an_id_come_back() {
        // ID も番号も付けずに a=T で出した画像（ターミナルが ID を決める）。
        let mut t = term();
        rgb(&mut t, "a=T", 2, 2, 1);
        w(&mut t, "\r\nls\r\n");
        rgb(&mut t, "a=T", 4, 2, 2);
        w(&mut t, "\r\n$ ");
        assert_eq!(t.images().count(), 2);
        let mut b = replay(&t, 100);
        same_images(&t, &b);
        // 書き戻したあとに出す画像も、同じ ID になる。
        for x in [&mut t, &mut b] {
            rgb(x, "a=T", 2, 2, 3);
        }
        same_images(&t, &b);
    }
}
