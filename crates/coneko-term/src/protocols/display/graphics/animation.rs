//! kitty graphics のアニメーション（`a=f`・`a=a`・`a=c`）の読み取りと実行。
//!
//! コマを作る操作・表示時間・再生の状態と、コマを進めること（[`crate::terminal::images::Animation`]）は
//! 端末の状態の画像の表が持つ。ここは、キーを読んで確かめ、画像の表に操作を足し、再生の状態を変える。

use super::keys::{Keys, Numbered};
use super::protocol::Exec;
use super::protocol::{send, too_big, Fail, Target, EINVAL};
use crate::terminal::images::{
    FrameBase, FrameOp, Image, PlayState, DEFAULT_GAP, MAX_FRAMES, MAX_OPS,
};
use terminal_specs::spec::kitty::graphics::{
    AnimationKey, AnimationState, CompositionKey, CompositionMode, FrameKey, ImageReference,
    ImageReferenceError,
};

/// `a=f` の、画像の送り方以外のキー。
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct FrameKeys {
    x: u32,
    y: u32,
    base: u32,
    edit: u32,
    gap: i32,
    overwrite: bool,
    background: u32,
}

/// コマの読み込みのキーを読む。読む順番（`z` が先）と誤りの文言は、返事を変えないために決まっている。
pub(super) fn parse_frame_keys(keys: Keys<'_, FrameKey>) -> Result<FrameKeys, Fail> {
    const INVALID: Fail = (EINVAL, "invalid frame key");
    let n = |key| keys.number(key).map_err(|_| INVALID);
    let gap = keys
        .signed(FrameKey::Gap)
        .map_err(|_| (EINVAL, "invalid gap"))?
        .unwrap_or(0);
    Ok(FrameKeys {
        x: n(FrameKey::Left)?.unwrap_or(0),
        y: n(FrameKey::Top)?.unwrap_or(0),
        base: n(FrameKey::BaseFrame)?.unwrap_or(0),
        edit: n(FrameKey::EditedFrame)?.unwrap_or(0),
        gap,
        // 規格に無い数（`X=2` など）は、既定（アルファで合成）と同じに扱う。
        overwrite: keys.composition_mode().map_err(|_| INVALID)?
            == Numbered::Known(CompositionMode::Overwrite),
        background: n(FrameKey::BackgroundColour)?.unwrap_or(0),
    })
}

const ENOENT: Fail = ("ENOENT", "image or frame not found");

/// 画像を指していない命令への、誤りの文言。
pub(super) fn reference_error(error: ImageReferenceError) -> &'static str {
    match error {
        ImageReferenceError::Both => "cannot specify both i and I",
        ImageReferenceError::Missing => "image id or number is required",
    }
}

impl Exec<'_> {
    /// `i=` か `I=` で画像を引く。
    fn target_image(&self, reply: &Target) -> Result<u32, Fail> {
        let image = ImageReference::new(reply.id, reply.number)
            .map_err(|e| (EINVAL, reference_error(e)))?;
        self.referenced_image(image).map(|i| i.id).ok_or(ENOENT)
    }

    fn referenced_image(&self, image: ImageReference) -> Option<&Image> {
        match image {
            ImageReference::Id(id) => self.images.get(id),
            ImageReference::Number(number) => self.images.get_by_number(number),
        }
    }

    /// [`Exec::target_image`] が画像を番号で探すなら、その分の仕事量を足す。
    fn charge_target_lookup(&mut self, reply: &Target) {
        if reply.id == 0 && reply.number != 0 {
            self.images.charge_number_lookup();
        }
    }

    /// `a=f` の本体。`data` は検査済みの、コマのデータ（`id` と番号は使わない）。
    pub(super) fn add_frame(
        &mut self,
        reply: &Target,
        k: FrameKeys,
        data: Image,
    ) -> Result<u32, (u32, Fail)> {
        self.charge_target_lookup(reply);
        let id = self.target_image(reply).map_err(|f| (0, f))?;
        let img = self.images.get(id).ok_or((0, ENOENT))?;
        let count = img.animation.frame_count() as u32;
        // 四角が画像からはみ出さないか（画像の大きさが分からないときは確かめない）。
        let fits = |start: u32, len: u32, total: u32| {
            total == 0 || start.checked_add(len).is_some_and(|e| e <= total)
        };
        if !fits(k.x, data.width, img.width) || !fits(k.y, data.height, img.height) {
            return Err((id, (EINVAL, "frame data is outside the image")));
        }
        let (target, base) = if k.edit == 0 {
            if count as usize >= MAX_FRAMES || img.animation.ops.len() >= MAX_OPS {
                return Err((id, ("ENOSPC", "too many frames")));
            }
            let base = if k.base == 0 {
                FrameBase::Color(k.background)
            } else if k.base <= count {
                FrameBase::Frame(k.base)
            } else {
                return Err((id, ENOENT));
            };
            (count + 1, base)
        } else if k.edit <= count {
            if img.animation.ops.len() >= MAX_OPS {
                return Err((id, ("ENOSPC", "too many frames")));
            }
            (k.edit, FrameBase::Edit)
        } else {
            return Err((id, ENOENT));
        };
        let op = FrameOp::Load {
            target,
            base,
            x: k.x,
            y: k.y,
            width: data.width,
            height: data.height,
            overwrite: k.overwrite,
            format: data.format,
            compressed: data.compressed,
            data: data.data,
        };
        if !self.images.push_op(id, op) {
            return Err((id, too_big()));
        }
        if let Some(img) = self.images.image_mut(id) {
            let gaps = &mut img.animation.gaps;
            if target > count {
                gaps.push(if k.gap == 0 { DEFAULT_GAP } else { k.gap });
            } else if k.gap != 0 {
                gaps[target as usize - 1] = k.gap;
            }
        }
        Ok(id)
    }

    /// 画像のコマ `frame`（1 始まり）を 1 つ消す（`d=f`・`d=F`）。後ろのコマの番号は 1 つずつ減る。
    ///
    /// 仕様が決めていない所は kitty に合わせる: 0 は 1 コマ目、コマの数より大きい番号は最後のコマ。コマが 1 つしか無い
    /// 画像は、`free` なら画像ごと捨て、そうでなければ変えない。画像が無ければ何もしない。
    pub(super) fn delete_frame(
        &mut self,
        image: ImageReference,
        frame: u32,
        free: bool,
    ) -> Result<(), Fail> {
        match image {
            ImageReference::Id(_) => {}
            ImageReference::Number(_) => self.images.charge_number_lookup(),
        }
        let Some(img) = self.referenced_image(image) else {
            return Ok(());
        };
        let (id, count) = (img.id, img.animation.frame_count() as u32);
        if count == 1 {
            if free {
                self.images.remove(id);
            }
            return Ok(());
        }
        if img.animation.ops.len() >= MAX_OPS {
            return Err(("ENOSPC", "too many frames"));
        }
        let target = frame.clamp(1, count);
        if !self.images.push_op(id, FrameOp::Delete { target }) {
            return Err(too_big());
        }
        if let Some(img) = self.images.image_mut(id) {
            img.animation.remove_frame(target);
        }
        Ok(())
    }

    /// `a=a`。
    pub(super) fn animate_command(
        &mut self,
        keys: Keys<'_, AnimationKey>,
        reply: Target,
        out: &mut Vec<u8>,
    ) {
        match self.animate(keys, &reply) {
            Ok(id) => send(&reply, id, Ok(()), out),
            Err((id, f)) => send(&reply, id, Err(f), out),
        }
    }

    fn animate(
        &mut self,
        keys: Keys<'_, AnimationKey>,
        reply: &Target,
    ) -> Result<u32, (u32, Fail)> {
        self.charge_target_lookup(reply);
        let id = self.target_image(reply).map_err(|f| (0, f))?;
        let invalid = (id, (EINVAL, "invalid animation key"));
        let n = |key| keys.number(key).map_err(|_| invalid);
        let state = keys.state().map_err(|_| invalid)?;
        let edit = n(AnimationKey::Frame)?.unwrap_or(0);
        let current = n(AnimationKey::CurrentFrame)?.unwrap_or(0);
        let loops = n(AnimationKey::Loops)?.unwrap_or(0);
        let gap = keys
            .signed(AnimationKey::Gap)
            .map_err(|_| (id, (EINVAL, "invalid gap")))?
            .unwrap_or(0);
        let img = self.images.image_mut(id).ok_or((0, ENOENT))?;
        let anim = &mut img.animation;
        let count = anim.frame_count() as u32;
        // 先に全部確かめてから変える。
        if (edit != 0 && gap != 0 && edit > count) || current > count {
            return Err((id, ENOENT));
        }
        if edit != 0 && gap != 0 {
            anim.gaps[edit as usize - 1] = gap;
        }
        if current != 0 {
            anim.current = current;
        }
        if loops != 0 {
            anim.loops = if loops == 1 { 0 } else { loops - 1 };
            anim.played = 0;
        }
        match state {
            Some(Numbered::Known(AnimationState::Stop)) => {
                anim.state = PlayState::Stopped;
                anim.played = 0;
            }
            Some(Numbered::Known(AnimationState::Loading)) => anim.state = PlayState::Loading,
            Some(Numbered::Known(AnimationState::Run)) => anim.state = PlayState::Running,
            // 規格に無い数（`s=0`・`s=7` など）と、無いときは変えない。
            Some(Numbered::Other(_)) | None => {}
        }
        Ok(id)
    }

    /// `a=c`。
    pub(super) fn compose_command(
        &mut self,
        keys: Keys<'_, CompositionKey>,
        reply: Target,
        out: &mut Vec<u8>,
    ) {
        match self.compose(keys, &reply) {
            Ok(id) => send(&reply, id, Ok(()), out),
            Err((id, f)) => send(&reply, id, Err(f), out),
        }
    }

    fn compose(
        &mut self,
        keys: Keys<'_, CompositionKey>,
        reply: &Target,
    ) -> Result<u32, (u32, Fail)> {
        self.charge_target_lookup(reply);
        let id = self.target_image(reply).map_err(|f| (0, f))?;
        let invalid = (id, (EINVAL, "invalid composition key"));
        let n = |key| {
            keys.number(key)
                .map(|v| v.unwrap_or(0))
                .map_err(|_| invalid)
        };
        let (src, dst) = (
            n(CompositionKey::SourceFrame)?,
            n(CompositionKey::DestinationFrame)?,
        );
        let (dst_x, dst_y) = (
            n(CompositionKey::DestinationLeft)?,
            n(CompositionKey::DestinationTop)?,
        );
        let (src_x, src_y) = (
            n(CompositionKey::SourceLeft)?,
            n(CompositionKey::SourceTop)?,
        );
        let (w, h) = (n(CompositionKey::Width)?, n(CompositionKey::Height)?);
        // 規格に無い数（`C=2` など）は、kitty と同じく上書きとして扱う。
        let overwrite = keys.composition_mode().map_err(|_| invalid)?
            != Numbered::Known(CompositionMode::AlphaBlend);
        let img = self.images.get(id).ok_or((0, ENOENT))?;
        let count = img.animation.frame_count() as u32;
        if src == 0 || dst == 0 || src > count || dst > count {
            return Err((id, ENOENT));
        }
        if img.animation.ops.len() >= MAX_OPS {
            return Err((id, ("ENOSPC", "too many frames")));
        }
        let (iw, ih) = (img.width, img.height);
        if iw == 0 || ih == 0 {
            return Err((id, (EINVAL, "the image size is unknown")));
        }
        let (width, height) = (if w == 0 { iw } else { w }, if h == 0 { ih } else { h });
        let inside =
            |start: u32, len: u32, total: u32| start.checked_add(len).is_some_and(|e| e <= total);
        if !inside(src_x, width, iw)
            || !inside(src_y, height, ih)
            || !inside(dst_x, width, iw)
            || !inside(dst_y, height, ih)
        {
            return Err((id, (EINVAL, "rectangle is outside the image")));
        }
        let overlap = |a: u32, b: u32, len: u32| a < b + len && b < a + len;
        if src == dst && overlap(src_x, dst_x, width) && overlap(src_y, dst_y, height) {
            return Err((id, (EINVAL, "source and destination rectangles overlap")));
        }
        let op = FrameOp::Compose {
            src,
            dst,
            src_x,
            src_y,
            dst_x,
            dst_y,
            width,
            height,
            overwrite,
        };
        if !self.images.push_op(id, op) {
            return Err((id, too_big()));
        }
        Ok(id)
    }
}
