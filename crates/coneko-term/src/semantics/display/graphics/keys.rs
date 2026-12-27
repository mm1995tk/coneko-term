//! 画像命令の種類ごとに使えるキーと、その値の読み方。

use crate::support::decimal;
use std::marker::PhantomData;
use terminal_specs::spec::kitty::graphics::{
    control_items, AnimationKey, AnimationState, CompositionKey, CompositionMode, Compression,
    CursorMovement, Delete, DeleteKey, DisplayKey, Format, FrameKey, ImageKey, Medium,
    PlacementKind, TransmissionKey,
};

/// キーの区分の型（[`TransmissionKey`] など）。この crate の外では実装できない。
pub trait Key: Copy + Into<u8> + sealed::Sealed {}

mod sealed {
    pub trait Sealed {}
}

macro_rules! key_category {
    ($($ty:ty),*) => {$(
        impl sealed::Sealed for $ty {}
        impl Key for $ty {}
    )*};
}

key_category!(
    ImageKey,
    TransmissionKey,
    DisplayKey,
    FrameKey,
    CompositionKey,
    AnimationKey,
    DeleteKey
);

/// 値が読めない。数の値のキーでは数として読めないこと（規格に無い数は誤りにせず [`Numbered::Other`]）、
/// 字の値のキー（`t`・`o`）では規格に定義の無い値であることを表す。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidValue;

/// 数の値。規格にある数か、規格に無い数か。規格に無い数をどう扱うかは、命令の実行が決める。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Numbered<T> {
    /// 規格にある数。
    Known(T),
    /// 規格に無い数。
    Other(u32),
}

/// 制御データを、区分 `K` のキーで読む口。中身は制御データのバイト列 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keys<'a, K> {
    control: &'a [u8],
    key: PhantomData<K>,
}

impl<'a, K: Key> Keys<'a, K> {
    pub(super) fn new(control: &'a [u8]) -> Self {
        Keys {
            control,
            key: PhantomData,
        }
    }

    /// 書かれたままの値。無ければ `None`。
    pub fn raw(self, key: K) -> Option<&'a [u8]> {
        last(self.control, key.into())
    }

    /// 0 以上の数（数字だけで書いた、u32 に収まるもの）。無ければ `Ok(None)`。
    pub fn number(self, key: K) -> Result<Option<u32>, InvalidValue> {
        self.raw(key)
            .map(|v| number(v).ok_or(InvalidValue))
            .transpose()
    }

    /// 符号つきの数（数字だけか、その前に `-` を付けて書いた、i32 に収まるもの）。無ければ `Ok(None)`。
    pub fn signed(self, key: K) -> Result<Option<i32>, InvalidValue> {
        self.raw(key)
            .map(|v| signed(v).ok_or(InvalidValue))
            .transpose()
    }

    fn numbered<T: TryFrom<u32>>(self, key: K) -> Result<Option<Numbered<T>>, InvalidValue> {
        Ok(self
            .number(key)?
            .map(|n| T::try_from(n).map_or(Numbered::Other(n), Numbered::Known)))
    }

    /// 無ければ、規格の既定の値。
    fn numbered_or_default<T: TryFrom<u32> + Default>(
        self,
        key: K,
    ) -> Result<Numbered<T>, InvalidValue> {
        Ok(self
            .numbered(key)?
            .unwrap_or_else(|| Numbered::Known(T::default())))
    }

    fn letter<T: TryFrom<u8>>(self, key: K) -> Result<Option<T>, InvalidValue> {
        match self.raw(key) {
            None => Ok(None),
            Some(&[byte]) => T::try_from(byte).map(Some).map_err(|_| InvalidValue),
            Some(_) => Err(InvalidValue),
        }
    }
}

impl Keys<'_, TransmissionKey> {
    /// `t`。送り方。
    pub fn medium(self) -> Result<Medium, InvalidValue> {
        Ok(self.letter(TransmissionKey::Medium)?.unwrap_or_default())
    }

    /// `o`。データの圧縮。
    pub fn compression(self) -> Result<Option<Compression>, InvalidValue> {
        self.letter(TransmissionKey::Compression)
    }

    /// `f`。データの形式。
    pub fn format(self) -> Result<Numbered<Format>, InvalidValue> {
        self.numbered_or_default(TransmissionKey::Format)
    }
}

impl Keys<'_, DisplayKey> {
    /// `C`。カーソルの動かし方。
    pub fn cursor_movement(self) -> Result<Numbered<CursorMovement>, InvalidValue> {
        self.numbered_or_default(DisplayKey::CursorMovement)
    }

    /// `U`。配置の種類。
    pub fn placement_kind(self) -> Result<Numbered<PlacementKind>, InvalidValue> {
        self.numbered_or_default(DisplayKey::PlacementKind)
    }
}

impl Keys<'_, FrameKey> {
    /// `X`。画素の合わせ方。
    pub fn composition_mode(self) -> Result<Numbered<CompositionMode>, InvalidValue> {
        self.numbered_or_default(FrameKey::CompositionMode)
    }
}

impl Keys<'_, CompositionKey> {
    /// `C`。画素の合わせ方。
    pub fn composition_mode(self) -> Result<Numbered<CompositionMode>, InvalidValue> {
        self.numbered_or_default(CompositionKey::CompositionMode)
    }
}

impl Keys<'_, AnimationKey> {
    /// `s`。再生の状態。
    pub fn state(self) -> Result<Option<Numbered<AnimationState>>, InvalidValue> {
        self.numbered(AnimationKey::State)
    }
}

impl Keys<'_, DeleteKey> {
    /// `d`。消すもの。1 字でないか、規格に無い字なら `None`。
    pub fn delete(self) -> Option<Delete> {
        let delete = self.letter(DeleteKey::Target).ok()?;
        Some(delete.unwrap_or_default())
    }

    /// `r`。`d=f` で消すコマの番号（1 始まり）。規格には無く、kitty と同じ読み方。無ければ `Ok(None)`。
    pub fn frame(self) -> Result<Option<u32>, InvalidValue> {
        last(self.control, b'r')
            .map(|v| number(v).ok_or(InvalidValue))
            .transpose()
    }
}

/// キー `key` の最後の値。`key=value` の形でない欄は飛ばす。
#[inline]
pub(super) fn last(control: &[u8], key: u8) -> Option<&[u8]> {
    control_items(control)
        .rev()
        .flatten()
        .find_map(|(k, v)| (k == key).then_some(v))
}

/// キー `key` の数。無いか読めなければ 0（返事の宛先を決めるために、ゆるく読む）。
#[inline]
pub(super) fn lenient(control: &[u8], key: u8) -> u32 {
    last(control, key).and_then(number).unwrap_or(0)
}

pub(super) fn number(v: &[u8]) -> Option<u32> {
    decimal::unsigned(str::from_utf8(v).ok()?)
}

pub(super) fn signed(v: &[u8]) -> Option<i32> {
    i32::try_from(decimal::signed(str::from_utf8(v).ok()?)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantics::display::graphics::command::{cmd, Request};
    use terminal_specs::spec::kitty::graphics::DeleteTarget;

    #[test]
    fn keys_are_read_by_category() {
        // `s` は、送信では幅、アニメーションの操作では再生の状態
        let Request::Transmit { transmission } = cmd(b"Ga=t,s=3").request() else {
            panic!()
        };
        assert_eq!(transmission.number(TransmissionKey::Width), Ok(Some(3)));
        let Request::Animate(animation) = cmd(b"Ga=a,s=3").request() else {
            panic!()
        };
        assert_eq!(
            animation.state(),
            Ok(Some(Numbered::Known(AnimationState::Run)))
        );
        // `c` は、表示では列の数、合成では書き換えるコマ
        let Request::Put { display } = cmd(b"Ga=p,c=4").request() else {
            panic!()
        };
        assert_eq!(display.number(DisplayKey::Columns), Ok(Some(4)));
        let Request::Compose(compose) = cmd(b"Ga=c,c=4").request() else {
            panic!()
        };
        assert_eq!(
            compose.number(CompositionKey::DestinationFrame),
            Ok(Some(4))
        );
    }

    #[test]
    fn numbers() {
        let Request::Put { display } =
            cmd(b"Ga=p,x=4294967295,y=4294967296,w=01234567890,h=,X=+1,Y=1a,c=7,c=8,r=0").request()
        else {
            panic!()
        };
        assert_eq!(display.number(DisplayKey::SourceLeft), Ok(Some(u32::MAX)));
        assert_eq!(display.number(DisplayKey::SourceTop), Err(InvalidValue));
        assert_eq!(
            display.number(DisplayKey::SourceWidth),
            Ok(Some(1_234_567_890))
        );
        assert_eq!(display.number(DisplayKey::SourceHeight), Err(InvalidValue));
        assert_eq!(display.number(DisplayKey::CellOffsetX), Err(InvalidValue));
        assert_eq!(display.number(DisplayKey::CellOffsetY), Err(InvalidValue));
        assert_eq!(display.number(DisplayKey::Columns), Ok(Some(8)));
        assert_eq!(display.number(DisplayKey::Rows), Ok(Some(0)));
        assert_eq!(display.number(DisplayKey::ZIndex), Ok(None));
    }

    #[test]
    fn signed_numbers() {
        let read = |data: &[u8]| {
            let Request::Put { display } = cmd(data).request() else {
                panic!()
            };
            display.signed(DisplayKey::ZIndex)
        };
        assert_eq!(read(b"Ga=p"), Ok(None));
        assert_eq!(read(b"Ga=p,z=-5"), Ok(Some(-5)));
        assert_eq!(read(b"Ga=p,z=2147483647"), Ok(Some(i32::MAX)));
        assert_eq!(read(b"Ga=p,z=-2147483648"), Ok(Some(i32::MIN)));
        assert_eq!(read(b"Ga=p,z=2147483648"), Err(InvalidValue));
        assert_eq!(read(b"Ga=p,z=-2147483649"), Err(InvalidValue));
        assert_eq!(read(b"Ga=p,z=-01234567890"), Ok(Some(-1_234_567_890)));
        assert_eq!(read(b"Ga=p,z=-"), Err(InvalidValue));
        assert_eq!(read(b"Ga=p,z=--1"), Err(InvalidValue));
        assert_eq!(read(b"Ga=p,z=+1"), Err(InvalidValue));
    }

    #[test]
    fn transmission_values() {
        let read = |data: &[u8]| {
            let (Request::Transmit { transmission }
            | Request::Query { transmission }
            | Request::TransmitAndDisplay { transmission, .. }
            | Request::Frame { transmission, .. }) = cmd(data).request()
            else {
                panic!()
            };
            (
                transmission.medium(),
                transmission.format(),
                transmission.compression(),
            )
        };
        assert_eq!(
            read(b"Ga=t"),
            (
                Ok(Medium::Direct),
                Ok(Numbered::Known(Format::Rgba)),
                Ok(None)
            )
        );
        assert_eq!(
            read(b"Ga=T,t=d,f=100,o=z"),
            (
                Ok(Medium::Direct),
                Ok(Numbered::Known(Format::Png)),
                Ok(Some(Compression::Zlib))
            )
        );
        assert_eq!(
            read(b"Ga=q,t=s,f=8"),
            (
                Ok(Medium::SharedMemory),
                Ok(Numbered::Known(Format::Palette)),
                Ok(None)
            )
        );
        assert_eq!(
            read(b"Ga=f,t=x,f=33,o=y"),
            (
                Err(InvalidValue),
                Ok(Numbered::Other(33)),
                Err(InvalidValue)
            )
        );
        assert_eq!(
            read(b"Ga=t,t=dd,f=png,o="),
            (Err(InvalidValue), Err(InvalidValue), Err(InvalidValue))
        );
    }

    #[test]
    fn numbers_outside_the_standard_are_not_errors() {
        let Request::TransmitAndDisplay { display, .. } = cmd(b"Ga=T,C=2,U=2").request() else {
            panic!()
        };
        assert_eq!(display.cursor_movement(), Ok(Numbered::Other(2)));
        assert_eq!(display.placement_kind(), Ok(Numbered::Other(2)));
        let Request::Put { display } = cmd(b"Ga=p,C=1,U=1").request() else {
            panic!()
        };
        assert_eq!(
            display.cursor_movement(),
            Ok(Numbered::Known(CursorMovement::Stay))
        );
        assert_eq!(
            display.placement_kind(),
            Ok(Numbered::Known(PlacementKind::Virtual))
        );
        let Request::Put { display } = cmd(b"Ga=p,C=x,U=-1").request() else {
            panic!()
        };
        assert_eq!(display.cursor_movement(), Err(InvalidValue));
        assert_eq!(display.placement_kind(), Err(InvalidValue));

        let Request::Frame { frame, .. } = cmd(b"Ga=f,X=2").request() else {
            panic!()
        };
        assert_eq!(frame.composition_mode(), Ok(Numbered::Other(2)));
        let Request::Compose(compose) = cmd(b"Ga=c,C=1").request() else {
            panic!()
        };
        assert_eq!(
            compose.composition_mode(),
            Ok(Numbered::Known(CompositionMode::Overwrite))
        );
        let state = |data: &[u8]| {
            let Request::Animate(a) = cmd(data).request() else {
                panic!()
            };
            a.state()
        };
        assert_eq!(state(b"Ga=a,s=0"), Ok(Some(Numbered::Other(0))));
        assert_eq!(state(b"Ga=a,s=7"), Ok(Some(Numbered::Other(7))));
        assert_eq!(
            state(b"Ga=a,s=1"),
            Ok(Some(Numbered::Known(AnimationState::Stop)))
        );
        assert_eq!(state(b"Ga=a,s=on"), Err(InvalidValue));
    }

    #[test]
    fn delete_values() {
        let delete = |data: &[u8]| {
            let Request::Delete(d) = cmd(data).request() else {
                panic!()
            };
            d.delete()
        };
        let d = |target, free| Some(Delete { target, free });
        assert_eq!(delete(b"Ga=d"), d(DeleteTarget::All, false));
        assert_eq!(delete(b"Ga=d,d=a"), d(DeleteTarget::All, false));
        assert_eq!(delete(b"Ga=d,d=I"), d(DeleteTarget::Image, true));
        assert_eq!(delete(b"Ga=d,d=n"), d(DeleteTarget::Number, false));
        assert_eq!(delete(b"Ga=d,d=Q"), d(DeleteTarget::CellZIndex, true));
        assert_eq!(delete(b"Ga=d,d=f"), d(DeleteTarget::Frames, false));
        assert_eq!(delete(b"Ga=d,d=R"), d(DeleteTarget::IdRange, true));
        assert_eq!(delete(b"Ga=d,d=b"), None);
        assert_eq!(delete(b"Ga=d,d=1"), None);
        assert_eq!(delete(b"Ga=d,d=ii"), None);
        assert_eq!(delete(b"Ga=d,d="), None);
    }
}
