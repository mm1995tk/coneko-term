//! ドラッグを始める側（Starting drags）の状態と遷移。
//!
//! プログラムからのパケット（`t=o` の有効化・無効化と申し出、`t=p`・`t=P`・`t=e`・`t=E`・`t=k`）と、
//! GUI からの身振り・開始の答え・進み具合の知らせを受け持つ。分けて送られるパケットの組み立てと、
//! `t` ごとの振り分けは共通側（[`super::Dnd`]）がする。
//!
//! プログラムからのパケットは、返事とイベントを [`Output`] で返す。GUI からの答えは、PTY へ出すパケット
//! （[`Outgoing`]）を返す（何もしないときは `None`）。イベントは出さない。どちらも、出口には書かない。

use std::collections::HashMap;

use terminal_control_functions::kitty::dnd::MIN_PRESENT_CAPACITY;

use super::packet::{self, Meta};
use super::send;
use super::{
    clean_text, opacity, parse_machine_id, parse_mimes, DndError, DndEvent, DndLocation,
    DndOperation, DndOperations, DragEntryForm, DragEntryKey, DragImageFormat, DragNotice,
    EventType, OfferSwitch, Outgoing, Output, MAX_DESCRIPTION,
};

/// 先に送るデータの合計の上限（バイト）。仕様が受けることを求める下限（[`MIN_PRESENT_CAPACITY`]）ちょうどにする。
pub(super) const MAX_PRESENT_BYTES: usize = MIN_PRESENT_CAPACITY;
/// ドラッグの画像の合計の上限（バイト）。
const MAX_IMAGE_BYTES: usize = 32 * 1024 * 1024;
/// 画像の数の上限。
const MAX_IMAGES: usize = 16;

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
    image: Option<u32>,
    data_total: usize,
    image_total: usize,
}

impl Builder {
    /// 先に送るデータ（`x >= 0`）を、MIME の番号 `index` の枠につなぐ。合計が上限を超えたら `EFBIG`。
    /// 誤りを返すとき、呼ぶ側はドラッグごと捨てるので、途中まで書き換えていてもよい。
    fn present_data(&mut self, index: usize, bytes: Vec<u8>) -> Result<(), DndError> {
        let slot = self.data.get_mut(index).ok_or(DndError::Einval)?;
        // 空のパケットだけでも、空のデータとして枠を作る。
        slot.get_or_insert_with(Vec::new).extend_from_slice(&bytes);
        self.data_total += bytes.len();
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
        bytes: Vec<u8>,
        ended: bool,
    ) -> Result<(), DndError> {
        self.image_total += bytes.len();
        if self.image_total > MAX_IMAGE_BYTES {
            return Err(DndError::Efbig);
        }
        if n != 0 && n == self.images.len() {
            let img = &mut self.images[n - 1];
            img.data.extend_from_slice(&bytes);
            if ended && !DragSource::image_valid(img) {
                return Err(DndError::Einval);
            }
            return Ok(());
        }
        if n != self.images.len() + 1
            || self
                .images
                .last()
                .is_some_and(|i| !DragSource::image_valid(i))
        {
            return Err(DndError::Einval);
        }
        if self.images.len() >= MAX_IMAGES {
            return Err(DndError::Efbig);
        }
        let width = meta.pixel_x.and_then(|v| u32::try_from(v).ok());
        let height = meta.pixel_y.and_then(|v| u32::try_from(v).ok());
        let (Some(width), Some(height)) = (width, height) else {
            return Err(DndError::Einval);
        };
        let format = DragImageFormat::from_code(meta.y).ok_or(DndError::Einval)?;
        let opacity = opacity(meta.operation).ok_or(DndError::Einval)?;
        let img = DragImage {
            format,
            width,
            height,
            opacity,
            data: bytes,
        };
        if ended && !DragSource::image_valid(&img) {
            return Err(DndError::Einval);
        }
        self.images.push(img);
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
    data: HashMap<u32, Vec<u8>>,
    /// 溜めている途中の `t=k` の項目（`x`・`y`・`Y` ごと）。
    entries: HashMap<(u32, u32, u32), (DragEntryForm, Vec<u8>)>,
    /// 溜めているバイト数の合計。
    buffered: usize,
}

/// ドラッグを始める側の状態。
#[derive(Debug, Default)]
pub(crate) struct DragSource {
    /// プログラムがドラッグを始められると言っているか（`t=o:x=1` のあと、`t=o:x=2` の前）。
    enabled: bool,
    /// `t=o:x=1` で渡された機械の ID。
    machine_id: Option<String>,
    /// `t=o` の `i`（多重化装置のため、送るものに入れる）。
    id: u32,
    /// 身振りを知らせたか（続く申し出を 1 回だけ受ける）。
    gesture: bool,
    drag: Drag,
}

impl DragSource {
    /// 全部捨てる（リセット）。申し出ていたなら、それを知らせるイベントを返す。
    pub(super) fn reset(&mut self) -> Option<DndEvent> {
        let enabled = self.enabled;
        *self = DragSource::default();
        enabled.then_some(DndEvent::DragDisabled)
    }

    /// そろったパケット 1 つ（始める側の `t`）を処理する。`ended` は、最後のパケットのペイロードが
    /// 空だった（データの終わりの印）こと。ほかの `t` は無視する。
    pub(super) fn process(&mut self, meta: &Meta, payload: &[u8], ended: bool) -> Output {
        match meta.event_type() {
            Some(EventType::Offer) => self.offer(meta, payload),
            Some(EventType::PresentData) => self.present(meta, payload, ended),
            Some(EventType::DragImage) => self.drag_command(meta),
            Some(EventType::OfferEvent) => self.drag_data(meta, payload, ended),
            Some(EventType::OfferError) => self.drag_error_from_client(meta, payload),
            Some(EventType::RemoteData) => self.drag_entry(meta, payload, ended),
            _ => Output::default(),
        }
    }

    // ---- プログラムから ----

    /// 始める側の `t=E`（説明なし）。
    fn drag_error_packet(&self, y: Option<i32>, e: DndError) -> Output {
        Output::reply(send::drag_error(y, self.id, e, String::new()))
    }

    /// エラーを返して、ドラッグを捨てる。
    pub(super) fn fail(&mut self, e: DndError) -> Output {
        let out = self.drag_error_packet(None, e);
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

    fn offer(&mut self, meta: &Meta, payload: &[u8]) -> Output {
        if meta.id != 0 {
            self.id = meta.id;
        }
        match meta.offer_switch() {
            Some(OfferSwitch::Enable) => {
                self.enabled = true;
                self.gesture = false;
                self.drag = Drag::Idle;
                self.machine_id = parse_machine_id(payload);
                return Output::event(DndEvent::DragEnabled {
                    machine_id: self.machine_id.clone(),
                });
            }
            Some(OfferSwitch::Disable) => {
                self.gesture = false;
                self.drag = Drag::Idle;
                self.machine_id = None;
                let disabled = std::mem::take(&mut self.enabled);
                return Output::default().with_events(disabled.then_some(DndEvent::DragDisabled));
            }
            None => {}
        }
        // 申し出。身振りの知らせ（`drag_gesture`）のあとの 1 回だけ受ける。
        if !self.enabled || !std::mem::take(&mut self.gesture) || !matches!(self.drag, Drag::Idle) {
            return self.drag_error_packet(None, DndError::Eperm);
        }
        let Some(operations) = meta.offered_operations() else {
            return self.drag_error_packet(None, DndError::Einval);
        };
        let mimes = match parse_mimes(payload) {
            Ok(m) => m,
            Err(e) => return self.drag_error_packet(None, e),
        };
        if mimes.is_empty() {
            return self.drag_error_packet(None, DndError::Einval);
        }
        self.drag = Drag::Building(Builder {
            operations,
            data: vec![None; mimes.len()],
            mimes,
            images: Vec::new(),
            image: None,
            data_total: 0,
            image_total: 0,
        });
        Output::default()
    }

    /// 画像が形式どおりか。生のデータは大きさが幅 × 高さ × 1 画素の大きさに合うこと。
    fn image_valid(img: &DragImage) -> bool {
        match img.format.bytes_per_pixel() {
            Some(n) => u64::from(img.width) * u64::from(img.height) * n == img.data.len() as u64,
            None => img.format != DragImageFormat::Text || std::str::from_utf8(&img.data).is_ok(),
        }
    }

    /// `t=p`: 先に送るデータと画像。データは何度かに分けて来てよく、空のパケットが終わりの印
    /// （kitty の dnd kitten は、データのあとに空のパケットを別に送る）。送られた順につなげる。
    fn present(&mut self, meta: &Meta, payload: &[u8], ended: bool) -> Output {
        let Drag::Building(b) = &mut self.drag else {
            return self.drag_error_packet(None, DndError::Eperm);
        };
        let Some(bytes) = packet::decode(payload) else {
            return self.fail(DndError::Einval);
        };
        let idx = meta.x.unwrap_or(0);
        let result = if idx >= 0 {
            b.present_data(idx as usize, bytes)
        } else {
            b.present_image(idx.unsigned_abs() as usize, meta, bytes, ended)
        };
        match result {
            Ok(()) => Output::default(),
            Err(e) => self.fail(e),
        }
    }

    fn drag_command(&mut self, meta: &Meta) -> Output {
        let idx = meta.x.unwrap_or(0);
        match &mut self.drag {
            Drag::Building(b) if meta.starts_drag() => {
                if !b.images.iter().all(Self::image_valid) {
                    return self.fail(DndError::Einval);
                }
                let image = b.image.or(if b.images.is_empty() { None } else { Some(0) });
                let offer = DragOffer {
                    operations: b.operations,
                    mimes: std::mem::take(&mut b.mimes),
                    data: std::mem::take(&mut b.data),
                    images: std::mem::take(&mut b.images),
                    image,
                    machine_id: self.machine_id.clone(),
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
            Drag::Idle => self.drag_error_packet(None, DndError::Eperm),
            // 始まったあとの `t=P:x=-1`、答えを待つ間の画像の変更: 黙って捨てる。
            _ => Output::default(),
        }
    }

    /// `t=e:y=idx`: 頼んだデータ。何度かに分けて来てよく、空のパケットが終わりの印。
    /// そろってから 1 つの [`DndEvent::DragData`] にする。`y` が無ければ 0。
    fn drag_data(&mut self, meta: &Meta, payload: &[u8], ended: bool) -> Output {
        let Drag::Active(a) = &mut self.drag else {
            // 始まる前の `t=e` は不正（仕様）。
            return self.fail(DndError::Einval);
        };
        let y = meta.y.unwrap_or(0);
        let Some(index) = u32::try_from(y).ok().filter(|&i| (i as usize) < a.mimes) else {
            return self.drag_error_packet(Some(y), DndError::Einval);
        };
        let Some(bytes) = packet::decode(payload) else {
            a.data.remove(&index);
            return Output::event(DndEvent::DragDataError {
                index,
                error: DndError::Einval.code().to_string(),
                description: "invalid base64".to_string(),
            });
        };
        a.buffered += bytes.len();
        if a.buffered > MAX_PRESENT_BYTES {
            return self.fail(DndError::Efbig);
        }
        a.data.entry(index).or_default().extend_from_slice(&bytes);
        if !ended {
            return Output::default();
        }
        let data = a.data.remove(&index).unwrap_or_default();
        a.buffered -= data.len();
        Output::event(DndEvent::DragData { index, data })
    }

    fn drag_error_from_client(&mut self, meta: &Meta, payload: &[u8]) -> Output {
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
                    self.drag_error_packet(Some(y), DndError::Einval)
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
            (Drag::Starting { .. } | Drag::Active(_), Some(_)) => self.fail(DndError::Einval),
        }
    }

    /// `t=k`: 遠くの機械へのドラッグの項目。`t=e` と同じく、空のパケットが終わりの印。
    fn drag_entry(&mut self, meta: &Meta, payload: &[u8], ended: bool) -> Output {
        let Drag::Active(a) = &mut self.drag else {
            return self.fail(DndError::Einval);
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
        let Some(bytes) = packet::decode(payload) else {
            return self.fail(DndError::Einval);
        };
        a.buffered += bytes.len();
        if a.buffered > MAX_PRESENT_BYTES {
            return self.fail(DndError::Efbig);
        }
        let slot = a
            .entries
            .entry((key.index, key.sub_index, key.parent))
            .or_insert((form, Vec::new()));
        slot.1.extend_from_slice(&bytes);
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

    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn machine_id(&self) -> Option<&str> {
        self.machine_id.as_deref()
    }

    /// ドラッグの身振り（`t=o`）。申し出ていないとき・ドラッグの途中のとき・位置が負のときは `None`。
    pub(crate) fn drag_gesture(&mut self, loc: DndLocation) -> Option<Outgoing<'static>> {
        if !self.enabled || !matches!(self.drag, Drag::Idle) || loc.x < 0 || loc.y < 0 {
            return None;
        }
        self.gesture = true;
        Some(send::drag_gesture(loc, self.id))
    }

    /// `DragStart` への答え（成功）。答えを待っていなければ `None`。
    pub(crate) fn drag_started(&mut self) -> Option<Outgoing<'static>> {
        let Drag::Starting { mimes, images } = self.drag else {
            return None;
        };
        self.drag = Drag::Active(ActiveDrag {
            mimes,
            images,
            ..ActiveDrag::default()
        });
        Some(send::drag_started(self.id))
    }

    /// `DragStart` への答え（失敗）、またはドラッグを止める。`t=E` を返して、ドラッグを捨てる。
    /// ドラッグが無ければ `None`。
    pub(crate) fn drag_error(
        &mut self,
        e: DndError,
        description: &str,
    ) -> Option<Outgoing<'static>> {
        if matches!(self.drag, Drag::Idle) {
            return None;
        }
        self.drag = Drag::Idle;
        Some(send::drag_error(
            None,
            self.id,
            e,
            clean_text(description, MAX_DESCRIPTION),
        ))
    }

    fn drag_active(&self) -> bool {
        matches!(self.drag, Drag::Active(_))
    }

    pub(crate) fn drag_accepted(&mut self, index: u32) -> Option<Outgoing<'static>> {
        self.drag_notice(DragNotice::Accepted(index))
    }

    pub(crate) fn drag_action(&mut self, op: Option<DndOperation>) -> Option<Outgoing<'static>> {
        self.drag_notice(DragNotice::ActionChanged(op))
    }

    pub(crate) fn drag_dropped(&mut self) -> Option<Outgoing<'static>> {
        self.drag_notice(DragNotice::Dropped)
    }

    pub(crate) fn drag_finished(&mut self, canceled: bool) -> Option<Outgoing<'static>> {
        let notice = self.drag_notice(DragNotice::Finished { canceled })?;
        self.drag = Drag::Idle;
        Some(notice)
    }

    pub(crate) fn drag_data_request(&mut self, index: u32) -> Option<Outgoing<'static>> {
        let Drag::Active(a) = &self.drag else {
            return None;
        };
        let mimes = a.mimes;
        if (index as usize) >= mimes {
            return None;
        }
        self.drag_notice(DragNotice::DataRequest(index))
    }

    /// ドラッグの申し出の出来事（`t=e`）。ドラッグが始まっていなければ `None`。
    fn drag_notice(&mut self, notice: DragNotice) -> Option<Outgoing<'static>> {
        if !self.drag_active() {
            return None;
        }
        Some(send::drag_notice(notice, self.id))
    }

    /// 遠くの機械へのドラッグで、`text/uri-list` の `index` 番目（1 始まり）の項目を頼む。
    pub(crate) fn drag_entry_request(&mut self, index: u32) -> Option<Outgoing<'static>> {
        if !self.drag_active() || index == 0 {
            return None;
        }
        Some(send::remote_request(index, self.id))
    }
}
