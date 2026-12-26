//! 画像（kitty の graphics protocol）の配置・画像・アニメーションの読み出し。

use coneko_term::graphics::PlacedImage;
use wasm_bindgen::prelude::*;

use crate::WasmTerminal;

/// 画像の配置 1 つが使う数（`WasmTerminal::placements` の並び）の数。並びは次のとおり:
///
/// - 0: 左上のセルの行（見えている画面の一番上を 0 とする。スクロールバックの中は負）。
/// - 1: 画像の ID。2: 配置の番号（0 は無い）。3: 左上のセルの列（ほかの配置を基準にした
///   配置では、画面の外になることがある。左なら負）。
/// - 4 から 7: 元の画像の使う部分の左端・上端・幅・高さ（画素。幅と高さが 0 なら端まで）。
/// - 8, 9: 左上のセルの中でのずれ（横・縦、画素）。10, 11: 使うセルの列数・行数。
/// - 12: 重ねる順（`z`）。13: 画素のまま置くなら 1、セルいっぱいに引き伸ばすなら 0。
/// - 14, 15: 画素で決めた描く大きさ（幅・高さ）。0 なら 13 と `cols` x `rows` で決める
///   （Unicode placeholder の配置と、`c` か `r` の片方だけで置いた配置が使う）。
pub const PLACEMENT_STRIDE: usize = 16;

/// 配置を `PLACEMENT_STRIDE` 個ずつの数にする。
fn flatten(placements: Vec<PlacedImage>) -> Vec<f64> {
    let mut out = Vec::with_capacity(placements.len() * PLACEMENT_STRIDE);
    for p in placements {
        let q = &p.placement;
        out.extend_from_slice(&[
            p.row as f64,
            q.image_id as f64,
            q.placement_id as f64,
            p.col as f64,
            q.src_x as f64,
            q.src_y as f64,
            q.src_w as f64,
            q.src_h as f64,
            q.offset_x as f64,
            q.offset_y as f64,
            q.cols as f64,
            q.rows as f64,
            q.z as f64,
            q.native_size as u8 as f64,
            q.dest_size.map_or(0, |d| d.0) as f64,
            q.dest_size.map_or(0, |d| d.1) as f64,
        ]);
    }
    out
}

#[wasm_bindgen]
impl WasmTerminal {
    /// セルの大きさ（画素）を教える。`c`・`r` が無い画像の配置の大きさを決めるのに使う。
    pub fn set_cell_size(&mut self, width: u32, height: u32) {
        self.term.set_cell_size(width, height);
    }

    /// 画像の配置を上の行から順に、`PLACEMENT_STRIDE` 個ずつの数で返す。
    /// 並びは `PLACEMENT_STRIDE` の説明を参照。
    pub fn placements(&self) -> Vec<f64> {
        flatten(self.term.placements())
    }

    /// `placements` のうち、`offset` 行さかのぼった表示の範囲にかかるもの。並びは同じ。
    pub fn visible_placements(&self, offset: usize) -> Vec<f64> {
        flatten(self.term.visible_placements(offset))
    }

    /// 持っている画像の `[ID, 通し番号]` の並び。同じ ID で通し番号が変われば別の画像。
    pub fn image_serials(&self) -> Vec<f64> {
        self.term
            .images()
            .flat_map(|i| [i.id as f64, i.serial as f64])
            .collect()
    }

    /// 画像の情報 `[通し番号, 形式（0 RGB、1 RGBA、2 PNG）, 圧縮されているか, 幅, 高さ, 初めの通し番号]`。
    /// 初めの通し番号は、同じ ID で送り直された画像なら、その初めの画像のもの（`Image::first_serial`）。
    /// 幅と高さが 0 なら分からない。画像が無ければ空。
    pub fn image_info(&self, id: u32) -> Vec<f64> {
        use coneko_term::graphics::ImageFormat;
        match self.term.image(id) {
            None => Vec::new(),
            Some(i) => vec![
                i.serial as f64,
                match i.format {
                    ImageFormat::Rgb => 0.0,
                    ImageFormat::Rgba => 1.0,
                    _ => 2.0,
                },
                i.compressed as u8 as f64,
                i.width as f64,
                i.height as f64,
                i.first_serial as f64,
            ],
        }
    }

    /// 画像のバイト列（base64 を戻したもの。圧縮も PNG もそのまま）。画像が無ければ空。
    pub fn image_data(&self, id: u32) -> Vec<u8> {
        self.term
            .image(id)
            .map(|i| i.data.clone())
            .unwrap_or_default()
    }

    /// 画像のアニメーションの状態 `[コマの数, いまのコマ（1 始まり）, 再生の状態（1 止まっている、
    /// 2 回す・最後で待つ、3 回す）, いまのコマの表示時間（ミリ秒。負は見せずに飛ばす）, 操作の数]`。
    /// 画像が無ければ空。操作の数が 0 なら、コマを足していない（ふつうの画像）。
    pub fn animation_info(&self, id: u32) -> Vec<f64> {
        use coneko_term::graphics::PlayState;
        match self.term.image(id) {
            None => Vec::new(),
            Some(i) => {
                let a = &i.animation;
                vec![
                    a.frame_count() as f64,
                    f64::from(a.current),
                    match a.state {
                        PlayState::Stopped => 1.0,
                        PlayState::Loading => 2.0,
                        PlayState::Running => 3.0,
                    },
                    f64::from(a.current_gap()),
                    a.ops.len() as f64,
                ]
            }
        }
    }

    /// いまのコマの表示時間が過ぎたと知らせる。次のコマへ進んだら `true`。時計は描く側が持つ。
    pub fn animation_step(&mut self, id: u32) -> bool {
        self.term.animation_step(id)
    }

    /// コマを作る `index` 番目（0 始まり）の操作。無ければ空。並びは次のとおり:
    /// - データを置く: `[0, 作るコマ, 下地の種類（0 そのコマ自身、1 別のコマ、2 1 色）, 下地の値
    ///   （コマの番号、または 0xRRGGBBAA）, x, y, 幅, 高さ, 置き換えか, 形式（0 RGB、1 RGBA、2 PNG）,
    ///   圧縮されているか]`
    /// - 四角を重ねる: `[1, 元のコマ, 先のコマ, 元の x, 元の y, 先の x, 先の y, 幅, 高さ, 置き換えか]`
    /// - コマを消す: `[2, 消すコマ]`。後ろのコマの番号は 1 つずつ減る
    pub fn frame_op(&self, id: u32, index: usize) -> Vec<f64> {
        use coneko_term::graphics::{FrameBase, FrameOp, ImageFormat};
        let Some(op) = self.term.image(id).and_then(|i| i.animation.ops.get(index)) else {
            return Vec::new();
        };
        match op {
            FrameOp::Load {
                target,
                base,
                x,
                y,
                width,
                height,
                overwrite,
                format,
                compressed,
                ..
            } => {
                let (kind, value) = match base {
                    FrameBase::Edit => (0, 0),
                    FrameBase::Frame(n) => (1, *n),
                    FrameBase::Color(c) => (2, *c),
                };
                vec![
                    0.0,
                    f64::from(*target),
                    f64::from(kind),
                    f64::from(value),
                    f64::from(*x),
                    f64::from(*y),
                    f64::from(*width),
                    f64::from(*height),
                    f64::from(u8::from(*overwrite)),
                    match format {
                        ImageFormat::Rgb => 0.0,
                        ImageFormat::Rgba => 1.0,
                        _ => 2.0,
                    },
                    f64::from(u8::from(*compressed)),
                ]
            }
            FrameOp::Compose {
                src,
                dst,
                src_x,
                src_y,
                dst_x,
                dst_y,
                width,
                height,
                overwrite,
            } => vec![
                1.0,
                f64::from(*src),
                f64::from(*dst),
                f64::from(*src_x),
                f64::from(*src_y),
                f64::from(*dst_x),
                f64::from(*dst_y),
                f64::from(*width),
                f64::from(*height),
                f64::from(u8::from(*overwrite)),
            ],
            FrameOp::Delete { target } => vec![2.0, f64::from(*target)],
        }
    }

    /// `frame_op` の「データを置く」操作のバイト列（圧縮も PNG もそのまま）。無ければ空。
    pub fn frame_op_data(&self, id: u32, index: usize) -> Vec<u8> {
        use coneko_term::graphics::FrameOp;
        match self.term.image(id).and_then(|i| i.animation.ops.get(index)) {
            Some(FrameOp::Load { data, .. }) => data.clone(),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placements_and_images_are_exported() {
        let mut t = WasmTerminal::new(5, 20, 10);
        t.set_cell_size(10, 20);
        // 1x2 の RGB を、2 列 x 1 行で置く
        t.write(b"\x1b_Ga=T,f=24,s=1,v=2,i=7,c=2,r=1,z=-1;AAAAAAAA\x1b\\");
        let p = t.placements();
        assert_eq!(p.len(), PLACEMENT_STRIDE);
        // 行 0、ID 7、配置の番号 0、列 0、元の部分 (0, 0, 1, 2)、ずれ (0, 0)、2 列 1 行、z -1、引き伸ばし
        assert_eq!(
            p,
            vec![0.0, 7.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 0.0, 0.0, 2.0, 1.0, -1.0, 0.0, 0.0, 0.0]
        );
        let serials = t.image_serials();
        assert_eq!(serials.len(), 2);
        assert_eq!(serials[0], 7.0);
        // 送り直していないので、初めの通し番号は同じ
        assert_eq!(
            t.image_info(7),
            vec![serials[1], 0.0, 0.0, 1.0, 2.0, serials[1]]
        );
        assert_eq!(t.image_data(7), vec![0; 6]);
        assert!(t.image_info(8).is_empty());
        assert!(t.image_data(8).is_empty());
    }

    #[test]
    fn animation_is_exported() {
        let mut t = WasmTerminal::new(5, 20, 10);
        t.write(b"\x1b_Ga=t,f=32,s=1,v=1,i=1;AAAAAA==\x1b\\");
        assert_eq!(t.animation_info(1), vec![1.0, 1.0, 1.0, 0.0, 0.0]);
        assert!(t.animation_info(2).is_empty());
        t.write(b"\x1b_Ga=f,f=32,s=1,v=1,i=1,z=25;/wAA/w==\x1b\\");
        t.write(b"\x1b_Ga=c,i=1,r=1,c=2\x1b\\");
        t.write(b"\x1b_Ga=a,i=1,s=3\x1b\\");
        assert_eq!(t.animation_info(1), vec![2.0, 1.0, 3.0, 0.0, 2.0]);
        assert_eq!(
            t.frame_op(1, 0),
            vec![0.0, 2.0, 2.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0]
        );
        assert_eq!(t.frame_op_data(1, 0), vec![0xff, 0, 0, 0xff]);
        assert_eq!(
            t.frame_op(1, 1),
            vec![1.0, 1.0, 2.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0]
        );
        assert!(t.frame_op_data(1, 1).is_empty());
        assert!(t.frame_op(1, 2).is_empty());
        assert!(t.animation_step(1));
        assert_eq!(t.animation_info(1), vec![2.0, 2.0, 3.0, 25.0, 2.0]);
    }
}
