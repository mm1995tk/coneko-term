//! ドラッグを始める側（Starting drags）の、やり取りの途中の状態と遷移。
//!
//! 始められるか・機械の ID・`i` は、取り消すまで続く状態なので、端末の状態が持つ
//! （`crate::terminal::drag_and_drop::DragOffering`）。ここは、それを受け取って読み書きし、身振りと溜めている
//! 申し出・始まったドラッグ（[`DragSource`]）と組み合わせる。
//!
//! プログラムからのパケット（`t=o` の有効化・無効化と申し出、`t=p`・`t=P`・`t=e`・`t=E`・`t=k`）と、
//! GUI からの身振り・開始の答え・進み具合の知らせを受け持つ。分けて送られるパケットの組み立てと、
//! `t` ごとの振り分けは共通側（[`super::Dnd`]）がする。
//!
//! プログラムからのパケットは、返事とイベントを [`Output`] で返す。GUI からの答えは、PTY へ出すパケット
//! （[`Outgoing`]）を返す（何もしないときは `None`）。イベントは出さない。どちらも、出口には書かない。

use std::collections::BTreeMap;

use terminal_specs::spec::kitty::dnd::{
    DropOperation, FinishOutcome, OfferNotice, MIN_PRESENT_CAPACITY,
};

use super::packet::{self, Decoded, Meta, Payload};
use super::send;
use super::{
    clean_text, opacity, parse_machine_id, parse_mimes, DndError, DndEvent, DndLocation,
    DndOperation, DndOperations, DragEntryForm, DragEntryKey, DragImageFormat, EventType,
    OfferSwitch, Outgoing, Output, MAX_DESCRIPTION,
};
use crate::support::utf8::Utf8Check;
use crate::terminal::drag_and_drop::DragOffering;

/// 先に送るデータの合計の上限（バイト）。仕様が受けることを求める下限（[`MIN_PRESENT_CAPACITY`]）ちょうどにする。
pub(super) const MAX_PRESENT_BYTES: usize = MIN_PRESENT_CAPACITY;
/// ドラッグの画像の合計の上限（バイト）。
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
/// 画像の数の上限。
const MAX_IMAGES: usize = 16;
/// 始まっているドラッグで、溜めている途中（終わりの印がまだ来ていない）の `t=k` の項目の数の上限。超える新しい項目が
/// 来たら `EMFILE` でドラッグを失敗にする（仕様: 端末は受ける量に上限を付けてよく、多すぎる資源は `EMFILE`）。
pub(super) const MAX_PENDING_ENTRIES: usize = 64;

/// ドラッグの画像（サムネイル）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragImage {
    /// 形式。
    pub format: DragImageFormat,
    /// 幅（画素）。[`DragImageFormat::Text`] では、文字の大きさの割合の分子（`base_font_size * width / height`）。
    pub width: u32,
    /// 高さ（画素）。[`DragImageFormat::Text`] では、同じ割合の分母。
    pub height: u32,
    /// 背景の不透明度（0 から 1024、`o` 鍵）。[`DragImageFormat::Text`] のときだけ意味がある。
    pub opacity: u32,
    /// 画像のデータ（base64 を戻したあと）。
    pub data: Vec<u8>,
}

/// プログラムが申し出たドラッグ（`t=P:x=-1` でそろったもの）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragOffer {
    /// どのドラッグか。ドラッグのたびに変わる番号で、答えと進み具合の知らせ（`Terminal::drag_started` など）に渡す。
    /// 終わったドラッグへの遅れた知らせを、次のドラッグのものと取り違えないために使う。プログラムには送らない。
    pub drag: u32,
    /// プログラムが許す操作。
    pub operations: DndOperations,
    /// 申し出た MIME の種類（順番が番号になる）。
    pub mimes: Vec<String>,
    /// 先に送られたデータ。`mimes` と同じ並びで、送られていないものは `None`。
    pub data: Vec<Option<Vec<u8>>>,
    /// 画像（先に送られた順）。
    pub images: Vec<DragImage>,
    /// 始めるときに使う画像の番号（0 始まり）。無ければ `None`。
    pub image: Option<u32>,
    /// `t=o:x=1` で渡された、プログラムの機械の ID。
    pub machine_id: Option<String>,
}

/// 始める側の `t=E`（説明なし）。`id` は `t=o` の `i`。
fn drag_error_packet(id: u32, y: Option<i32>, e: DndError) -> Output {
    Output::reply(send::drag_error(y, id, e, String::new()))
}

/// `POSIX の記号名[:説明]`。
fn parse_error(payload: &[u8]) -> (String, String) {
    let (name, description) = packet::error_payload(payload);
    (name, clean_text(&description, MAX_DESCRIPTION))
}

#[derive(Debug)]
struct Builder {
    operations: DndOperations,
    mimes: Vec<String>,
    data: Vec<Option<Vec<u8>>>,
    images: Vec<DragImage>,
    /// `images` と同じ並びの、字の画像（[`DragImageFormat::Text`]）の UTF-8 の確かめの続き。
    text: Vec<Utf8Check>,
    image: Option<u32>,
    data_total: usize,
    image_total: usize,
}

impl Builder {
    /// 先に送るデータ（`x >= 0`）を、MIME の番号 `index` の枠につなぐ。合計が上限を超えたら `EFBIG`。
    /// 誤りを返すとき、呼ぶ側はドラッグごと捨てるので、途中まで書き換えていてもよい。
    fn present_data(&mut self, index: usize, bytes: Vec<u8>) -> Result<(), DndError> {
        let slot = self.data.get_mut(index).ok_or(DndError::Einval)?;
        self.data_total += bytes.len();
        // 空のパケットだけでも、空のデータとして枠を作る。空の枠には、写さずに置く。
        match slot {
            Some(d) if !d.is_empty() => d.extend_from_slice(&bytes),
            _ => *slot = Some(bytes),
        }
        if self.data_total > MAX_PRESENT_BYTES {
            return Err(DndError::Efbig);
        }
        Ok(())
    }

    /// 画像（`x < 0`。`n` は `-x`）。溜めている途中の画像の続きか、次の画像。
    /// 誤りを返すとき、呼ぶ側はドラッグごと捨てるので、途中まで書き換えていてもよい。
    fn present_image(
        &mut self,
        n: usize,
        meta: &Meta,
        decoded: Decoded,
        ended: bool,
    ) -> Result<(), DndError> {
        self.image_total += decoded.bytes.len();
        if self.image_total > MAX_IMAGE_BYTES {
            return Err(DndError::Efbig);
        }
        if n != 0 && n == self.images.len() {
            self.extend_image(decoded);
        } else if n != self.images.len() + 1 || !self.last_image_valid() {
            return Err(DndError::Einval);
        } else if self.images.len() >= MAX_IMAGES {
            return Err(DndError::Efbig);
        } else {
            self.add_image(meta, decoded)?;
        }
        if ended && !self.last_image_valid() {
            return Err(DndError::Einval);
        }
        Ok(())
    }

    /// 最後の画像（あれば）のデータが、形式と大きさに合うか。
    fn last_image_valid(&self) -> bool {
        self.images
            .last()
            .zip(self.text.last())
            .is_none_or(|(i, t)| DragSource::image_valid(i, t))
    }

    /// 最後の画像の、データの続き。
    fn extend_image(&mut self, Decoded { bytes, text }: Decoded) {
        let Some((img, checked)) = self.images.last_mut().zip(self.text.last_mut()) else {
            return;
        };
        if img.format == DragImageFormat::Text {
            match text {
                // 分けて届いたデータは、届くたびに続きから確かめてある
                Some(c) => *checked = c,
                None => checked.push(&bytes),
            }
        }
        if img.data.is_empty() {
            img.data = bytes;
        } else {
            img.data.extend_from_slice(&bytes);
        }
    }

    /// 次の画像。大きさと形式は、最初のパケットのメタデータにある。
    fn add_image(&mut self, meta: &Meta, Decoded { bytes, text }: Decoded) -> Result<(), DndError> {
        let width = meta.pixel_x.and_then(|v| u32::try_from(v).ok());
        let height = meta.pixel_y.and_then(|v| u32::try_from(v).ok());
        let (Some(width), Some(height)) = (width, height) else {
            return Err(DndError::Einval);
        };
        let format = DragImageFormat::from_code(meta.y).ok_or(DndError::Einval)?;
        let opacity = opacity(meta.operation).ok_or(DndError::Einval)?;
        self.images.push(DragImage {
            format,
            width,
            height,
            opacity,
            data: Vec::new(),
        });
        self.text.push(Utf8Check::default());
        self.extend_image(Decoded { bytes, text });
        Ok(())
    }
}

#[derive(Debug, Default)]
enum Drag {
    #[default]
    Idle,
    /// 申し出を受けて、データと画像を溜めている。
    Building(Builder),
    /// `DragStart` を出して、GUI の答えを待っている。
    Starting { mimes: usize, images: usize },
    /// ドラッグが始まっている。
    Active(ActiveDrag),
}

/// 始まっているドラッグ。プログラムから分けて届くデータを、そろうまで溜める。
#[derive(Debug, Default)]
struct ActiveDrag {
    mimes: usize,
    images: usize,
    /// 溜めている途中の `t=e` のデータ（MIME の番号ごと）。
    data: BTreeMap<u32, Vec<u8>>,
    /// 溜めている途中の `t=k` の項目（`x`・`y`・`Y` ごと）。[`MAX_PENDING_ENTRIES`] 個まで。
    entries: BTreeMap<(u32, u32, u32), (DragEntryForm, Vec<u8>)>,
    /// 溜めているバイト数の合計。
    buffered: usize,
}

/// ドラッグを始める側の、やり取りの途中の状態。始められるか・機械の ID・`i` は、続く状態として端末の状態が持つ
/// （[`DragOffering`]）。
#[derive(Debug, Default)]
pub(crate) struct DragSource {
    /// いまか、最後のドラッグの番号（[`DragOffer::drag`]）。途中を捨てても、続きから数える。
    number: u32,
    /// 身振りを知らせたか（続く申し出を 1 回だけ受ける）。
    gesture: bool,
    drag: Drag,
}

impl DragSource {
    /// 身振りと、ドラッグの途中を捨てる。
    fn clear(&mut self) {
        *self = DragSource {
            number: self.number,
            ..DragSource::default()
        };
    }

    /// いまのドラッグの番号。申し出を受けてから、終わるまで。
    pub(crate) fn current(&self) -> Option<u32> {
        (!matches!(self.drag, Drag::Idle)).then_some(self.number)
    }

    /// 途中を全部捨てる（リセット）。申し出ていた（`offering`）なら、それを知らせるイベントを返す。申し出の状態は読むだけ
    /// （RIS で初期に戻すのは端末の状態）。
    pub(super) fn reset(&mut self, offering: &DragOffering) -> Option<DndEvent> {
        self.clear();
        offering.enabled().then_some(DndEvent::DragDisabled)
    }

    /// そろったパケット 1 つ（始める側の `t`）を処理する。`ended` は、最後のパケットのペイロードが
    /// 空だった（データの終わりの印）こと。ほかの `t` は無視する。
    pub(super) fn process(
        &mut self,
        offering: &mut DragOffering,
        meta: &Meta,
        payload: Payload<'_>,
        ended: bool,
    ) -> Output {
        let id = meta.reply_id(offering.id());
        match meta.event_type() {
            Some(EventType::Offer) => self.offer(offering, id, meta, payload.text()),
            Some(EventType::PresentData) => self.present(id, meta, payload, ended),
            Some(EventType::DragImage) => self.drag_command(offering, id, meta),
            Some(EventType::OfferEvent) => self.drag_data(id, meta, payload, ended),
            Some(EventType::OfferError) => self.drag_error_from_client(id, meta, payload.text()),
            Some(EventType::RemoteData) => self.drag_entry(id, meta, payload, ended),
            _ => Output::default(),
        }
    }

    // ---- プログラムから ----

    /// エラーを返して、ドラッグを捨てる。`id` は `t=o` の `i`。
    pub(super) fn fail(&mut self, id: u32, e: DndError) -> Output {
        let out = drag_error_packet(id, None, e);
        out.with_events(self.cancel_drag())
    }

    /// ドラッグを捨てる。始まっていたら、取り消しを知らせるイベントを返す。
    fn cancel_drag(&mut self) -> Option<DndEvent> {
        matches!(
            std::mem::take(&mut self.drag),
            Drag::Starting { .. } | Drag::Active { .. }
        )
        .then_some(DndEvent::DragCanceled)
    }

    fn offer(
        &mut self,
        offering: &mut DragOffering,
        id: u32,
        meta: &Meta,
        payload: &[u8],
    ) -> Output {
        match meta.offer_switch() {
            Some(OfferSwitch::Enable) => {
                self.clear();
                let machine_id = parse_machine_id(payload);
                offering.enable(machine_id.clone(), meta.id);
                return Output::event(DndEvent::DragEnabled { machine_id });
            }
            Some(OfferSwitch::Disable) => {
                self.clear();
                let disabled = offering.disable();
                return Output::default().with_events(disabled.then_some(DndEvent::DragDisabled));
            }
            None => {}
        }
        offering.note_id(meta.id);
        // 申し出。身振りの知らせ（`drag_gesture`）のあとの 1 回だけ受ける。
        if !offering.enabled()
            || !std::mem::take(&mut self.gesture)
            || !matches!(self.drag, Drag::Idle)
        {
            return drag_error_packet(id, None, DndError::Eperm);
        }
        let Some(operations) = meta.offered_operations() else {
            return drag_error_packet(id, None, DndError::Einval);
        };
        let mimes = match parse_mimes(payload) {
            Ok(m) => m,
            Err(e) => return drag_error_packet(id, None, e),
        };
        if mimes.is_empty() {
            return drag_error_packet(id, None, DndError::Einval);
        }
        self.number = self.number.wrapping_add(1);
        self.drag = Drag::Building(Builder {
            operations,
            data: vec![None; mimes.len()],
            mimes,
            images: Vec::new(),
            text: Vec::new(),
            image: None,
            data_total: 0,
            image_total: 0,
        });
        Output::default()
    }

    /// 画像が形式どおりか。生のデータは大きさが幅 × 高さ × 1 画素の大きさに合うこと。字は UTF-8 であること
    /// （溜めるたびに続きから確かめた `text` を読む）。
    fn image_valid(img: &DragImage, text: &Utf8Check) -> bool {
        match img.format.bytes_per_pixel() {
            Some(n) => u64::from(img.width) * u64::from(img.height) * n == img.data.len() as u64,
            None => img.format != DragImageFormat::Text || text.is_valid(),
        }
    }

    /// 分けて送られ始めたパケット `meta` が字のドラッグ画像（`t=p` の `x < 0`）なら、その画像の UTF-8 の確かめの
    /// 続き（新しい画像なら初め）。分けて届くデータを戻すたびに進め、終わりのパケットで [`Decoded`] として返ってくる。
    pub(super) fn image_text_check(&self, meta: &Meta) -> Option<Utf8Check> {
        let Drag::Building(b) = &self.drag else {
            return None;
        };
        if meta.event_type() != Some(EventType::PresentData) {
            return None;
        }
        let n = usize::try_from(meta.x?.checked_neg()?).ok()?;
        if n != 0 && n == b.images.len() {
            return (b.images[n - 1].format == DragImageFormat::Text)
                .then(|| b.text[n - 1].clone());
        }
        (n == b.images.len() + 1
            && DragImageFormat::from_code(meta.y) == Some(DragImageFormat::Text))
        .then(Utf8Check::default)
    }

    /// `t=p`: 先に送るデータと画像。データは何度かに分けて来てよく、空のパケットが終わりの印
    /// （kitty の dnd kitten は、データのあとに空のパケットを別に送る）。送られた順につなげる。
    fn present(&mut self, id: u32, meta: &Meta, payload: Payload<'_>, ended: bool) -> Output {
        let Drag::Building(b) = &mut self.drag else {
            return drag_error_packet(id, None, DndError::Eperm);
        };
        let Some(decoded) = payload.decode_checked() else {
            return self.fail(id, DndError::Einval);
        };
        let idx = meta.x.unwrap_or(0);
        let result = if idx >= 0 {
            b.present_data(idx as usize, decoded.bytes)
        } else {
            b.present_image(idx.unsigned_abs() as usize, meta, decoded, ended)
        };
        match result {
            Ok(()) => Output::default(),
            Err(e) => self.fail(id, e),
        }
    }

    fn drag_command(&mut self, offering: &DragOffering, id: u32, meta: &Meta) -> Output {
        let idx = meta.x.unwrap_or(0);
        match &mut self.drag {
            Drag::Building(b) if meta.starts_drag() => {
                if !b
                    .images
                    .iter()
                    .zip(&b.text)
                    .all(|(i, t)| Self::image_valid(i, t))
                {
                    return self.fail(id, DndError::Einval);
                }
                let image = b.image.or(if b.images.is_empty() { None } else { Some(0) });
                let offer = DragOffer {
                    drag: self.number,
                    operations: b.operations,
                    mimes: std::mem::take(&mut b.mimes),
                    data: std::mem::take(&mut b.data),
                    images: std::mem::take(&mut b.images),
                    image,
                    machine_id: offering.machine_id().map(str::to_string),
                };
                self.drag = Drag::Starting {
                    mimes: offer.mimes.len(),
                    images: offer.images.len(),
                };
                Output::event(DndEvent::DragStart(Box::new(offer)))
            }
            Drag::Building(b) => {
                b.image = u32::try_from(idx)
                    .ok()
                    .filter(|&i| (i as usize) < b.images.len());
                Output::default()
            }
            Drag::Active(a) if !meta.starts_drag() => {
                // 範囲外の番号は、画像を外す。
                let index = u32::try_from(idx).ok().filter(|&i| (i as usize) < a.images);
                Output::event(DndEvent::DragImage { index })
            }
            Drag::Idle => drag_error_packet(id, None, DndError::Eperm),
            // 始まったあとの `t=P:x=-1`、答えを待つ間の画像の変更: 黙って捨てる。
            _ => Output::default(),
        }
    }

    /// `t=e:y=idx`: 頼んだデータ。何度かに分けて来てよく、空のパケットが終わりの印。
    /// そろってから 1 つの [`DndEvent::DragData`] にする。`y` が無ければ 0。
    fn drag_data(&mut self, id: u32, meta: &Meta, payload: Payload<'_>, ended: bool) -> Output {
        let Drag::Active(a) = &mut self.drag else {
            // 始まる前の `t=e` は不正（仕様）。
            return self.fail(id, DndError::Einval);
        };
        let y = meta.y.unwrap_or(0);
        let Some(index) = u32::try_from(y).ok().filter(|&i| (i as usize) < a.mimes) else {
            return drag_error_packet(id, Some(y), DndError::Einval);
        };
        let Some(bytes) = payload.decode() else {
            a.buffered -= a.data.remove(&index).map_or(0, |d| d.len());
            return Output::event(DndEvent::DragDataError {
                index,
                error: DndError::Einval.code().to_string(),
                description: "invalid base64".to_string(),
            });
        };
        a.buffered += bytes.len();
        if a.buffered > MAX_PRESENT_BYTES {
            return self.fail(id, DndError::Efbig);
        }
        match a.data.get_mut(&index) {
            Some(d) if !d.is_empty() => d.extend_from_slice(&bytes),
            _ => {
                a.data.insert(index, bytes);
            }
        }
        if !ended {
            return Output::default();
        }
        let data = a.data.remove(&index).unwrap_or_default();
        a.buffered -= data.len();
        Output::event(DndEvent::DragData { index, data })
    }

    fn drag_error_from_client(&mut self, id: u32, meta: &Meta, payload: &[u8]) -> Output {
        let (error, description) = parse_error(payload);
        match (&mut self.drag, meta.y) {
            (Drag::Idle, _) => Output::default(),
            (Drag::Active(a), Some(y)) if y >= 0 => {
                if (y as usize) < a.mimes {
                    if let Some(d) = a.data.remove(&(y as u32)) {
                        a.buffered -= d.len();
                    }
                    Output::event(DndEvent::DragDataError {
                        index: y as u32,
                        error,
                        description,
                    })
                } else {
                    drag_error_packet(id, Some(y), DndError::Einval)
                }
            }
            (Drag::Building(_), _) => {
                self.drag = Drag::Idle;
                Output::default()
            }
            (Drag::Starting { .. } | Drag::Active(_), Some(_)) if meta.cancels_drag() => {
                self.drag = Drag::Idle;
                Output::event(DndEvent::DragCanceled)
            }
            (Drag::Starting { .. } | Drag::Active(_), None) => {
                self.drag = Drag::Idle;
                Output::event(DndEvent::DragAborted { error, description })
            }
            (Drag::Starting { .. } | Drag::Active(_), Some(_)) => self.fail(id, DndError::Einval),
        }
    }

    /// `t=k`: 遠くの機械へのドラッグの項目。`t=e` と同じく、空のパケットが終わりの印。
    fn drag_entry(&mut self, id: u32, meta: &Meta, payload: Payload<'_>, ended: bool) -> Output {
        let Drag::Active(a) = &mut self.drag else {
            return self.fail(id, DndError::Einval);
        };
        let u = |n: Option<i32>| n.and_then(|n| u32::try_from(n).ok());
        let Some(index) = u(meta.x).filter(|&i| i >= 1) else {
            return Output::default();
        };
        let Some(form) = DragEntryForm::from_code(meta.pixel_x) else {
            return Output::default();
        };
        let key = DragEntryKey {
            index,
            sub_index: u(meta.y).unwrap_or(0),
            parent: u(meta.pixel_y).unwrap_or(0),
        };
        let Some(bytes) = payload.decode() else {
            return self.fail(id, DndError::Einval);
        };
        a.buffered += bytes.len();
        if a.buffered > MAX_PRESENT_BYTES {
            return self.fail(id, DndError::Efbig);
        }
        let k = (key.index, key.sub_index, key.parent);
        match a.entries.get_mut(&k) {
            Some(slot) if slot.1.is_empty() => slot.1 = bytes,
            Some(slot) => slot.1.extend_from_slice(&bytes),
            // 溜めていない項目がそろったなら、溜めずにそのまま出す
            None if ended => {
                a.buffered -= bytes.len();
                return Output::event(DndEvent::DragEntry {
                    key,
                    form,
                    data: bytes,
                });
            }
            None => {
                // 溜めている途中の項目の数は上限まで。もうある項目の続きと、終わりの印は、上限ちょうどでも受ける。
                if a.entries.len() >= MAX_PENDING_ENTRIES {
                    return self.fail(id, DndError::Emfile);
                }
                a.entries.insert(k, (form, bytes));
            }
        }
        if !ended {
            return Output::default();
        }
        let (form, data) = a
            .entries
            .remove(&(key.index, key.sub_index, key.parent))
            .unwrap_or((form, Vec::new()));
        a.buffered -= data.len();
        Output::event(DndEvent::DragEntry { key, form, data })
    }

    // ---- GUI から ----

    /// ドラッグの身振り（`t=o`）。申し出ていないとき・ドラッグの途中のとき・位置が負のときは `None`。
    pub(crate) fn drag_gesture(
        &mut self,
        offering: &DragOffering,
        loc: DndLocation,
    ) -> Option<Outgoing<'static>> {
        if !offering.enabled() || !matches!(self.drag, Drag::Idle) || loc.x < 0 || loc.y < 0 {
            return None;
        }
        self.gesture = true;
        Some(send::drag_gesture(loc, offering.id()))
    }

    /// `DragStart` への答え（成功）。答えを待っていなければ `None`。
    pub(crate) fn drag_started(&mut self, offering: &DragOffering) -> Option<Outgoing<'static>> {
        let Drag::Starting { mimes, images } = self.drag else {
            return None;
        };
        self.drag = Drag::Active(ActiveDrag {
            mimes,
            images,
            ..ActiveDrag::default()
        });
        Some(send::drag_started(offering.id()))
    }

    /// `DragStart` への答え（失敗）、またはドラッグを止める。`t=E` を返して、ドラッグを捨てる。
    /// ドラッグが無ければ `None`。
    pub(crate) fn drag_error(
        &mut self,
        offering: &DragOffering,
        e: DndError,
        description: &str,
    ) -> Option<Outgoing<'static>> {
        if matches!(self.drag, Drag::Idle) {
            return None;
        }
        self.drag = Drag::Idle;
        Some(send::drag_error(
            None,
            offering.id(),
            e,
            clean_text(description, MAX_DESCRIPTION),
        ))
    }

    fn drag_active(&self) -> bool {
        matches!(self.drag, Drag::Active(_))
    }

    pub(crate) fn drag_accepted(
        &mut self,
        offering: &DragOffering,
        index: u32,
    ) -> Option<Outgoing<'static>> {
        self.drag_notice(offering, OfferNotice::Accepted { mime_index: index })
    }

    pub(crate) fn drag_action(
        &mut self,
        offering: &DragOffering,
        op: Option<DndOperation>,
    ) -> Option<Outgoing<'static>> {
        let operation = op.map_or(DropOperation::None, DndOperation::spec);
        self.drag_notice(offering, OfferNotice::ActionChanged(operation))
    }

    pub(crate) fn drag_dropped(&mut self, offering: &DragOffering) -> Option<Outgoing<'static>> {
        self.drag_notice(offering, OfferNotice::Dropped)
    }

    pub(crate) fn drag_finished(
        &mut self,
        offering: &DragOffering,
        canceled: bool,
    ) -> Option<Outgoing<'static>> {
        let outcome = if canceled {
            FinishOutcome::Canceled
        } else {
            FinishOutcome::Completed
        };
        let notice = self.drag_notice(offering, OfferNotice::Finished(outcome))?;
        self.drag = Drag::Idle;
        Some(notice)
    }

    pub(crate) fn drag_data_request(
        &mut self,
        offering: &DragOffering,
        index: u32,
    ) -> Option<Outgoing<'static>> {
        let Drag::Active(a) = &self.drag else {
            return None;
        };
        let mimes = a.mimes;
        if (index as usize) >= mimes {
            return None;
        }
        self.drag_notice(offering, OfferNotice::DataRequest { mime_index: index })
    }

    /// ドラッグの申し出の出来事（`t=e`）。ドラッグが始まっていなければ `None`。
    fn drag_notice(
        &self,
        offering: &DragOffering,
        notice: OfferNotice,
    ) -> Option<Outgoing<'static>> {
        if !self.drag_active() {
            return None;
        }
        Some(send::drag_notice(notice, offering.id()))
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目を頼む。
    pub(crate) fn drag_entry_request(
        &mut self,
        offering: &DragOffering,
        index: u32,
    ) -> Option<Outgoing<'static>> {
        if !self.drag_active() || index == 0 {
            return None;
        }
        Some(send::remote_request(index, offering.id()))
    }
}

#[cfg(test)]
mod tests {
    //! 溜めているバイト数の数え方。端末を通した状態遷移の検査は `tests/dnd/source.rs` にある。

    use super::*;

    /// 途中で壊れたデータが来て捨てた分は、溜めている量から引く（引かないと、続けるうちに上限に達する）。
    #[test]
    fn data_dropped_on_a_decode_error_is_not_counted() {
        let mut s = DragSource {
            drag: Drag::Active(ActiveDrag {
                mimes: 1,
                ..ActiveDrag::default()
            }),
            ..DragSource::default()
        };
        let meta = Meta {
            kind: 'e',
            kind_given: true,
            more: false,
            id: 0,
            operation: None,
            x: None,
            y: Some(0),
            pixel_x: None,
            pixel_y: None,
        };
        for payload in [&b"QUJD"[..], b"!!!!", b"QUJD"] {
            s.drag_data(0, &meta, Payload::Raw(payload), false);
        }
        let Drag::Active(a) = &s.drag else {
            panic!("the drag goes on")
        };
        assert_eq!((a.buffered, a.data[&0].len()), (3, 3));
    }
}
