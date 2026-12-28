//! kitty graphics protocol（APC `G`）の命令の読み取りと実行、返事の書き出し。
//!
//! キーと値の定義、制御データの分け方、省略時の値は `terminal-specs` の `kitty::graphics` を使う。ここの読み取りは:
//!
//! - APC の本体を、制御データ（`;` の前）とペイロード（`;` の後、base64 のまま）に分ける（[`from_apc`]）。
//! - 動作（`a=`）ごとに、その動作が使うキーの区分の読み口（[`Keys`]）を渡す（[`Command::request`]）。
//!   区分は型で分かれているので、例えば `a=a` の `s`（再生の状態）を送信の `s`（幅）として読めない。
//! - 値を数・符号つきの数・規格の値の型に読む。同じキーが何度あっても最後のものを使い、`key=value` の形で
//!   ない欄は飛ばす。
//! - 命令の読み取りはどれも制御データのバイト列を後ろから走査するだけで、確保しない。
//!
//! 実行では、ペイロードの各塊を [`Base64Decoder`] で逐次復号する。規格に無い数や対応しない値の
//! 扱い・誤りの符号と文言とその順番・分割送信の続き・画像の保持はここで決める（規格の crate の説明のとおり、
//! 誤りの符号は端末が選ぶ）。返事を送るかと、返事に書く ID は [`send`] が決める。
//!
//! 命令 1 つの実行の入口は [`apply`]。画像の表と画面を書き、出力（PTY への返事と、残った行送り）を
//! 返す。出力を出口に書くのは呼ぶ側（ターミナル）。

use std::num::NonZeroU32;

use super::animation::{self, FrameKeys};
use super::keys::{last, lenient, number, signed, Keys, Numbered};
use super::placement::{self, Effect, PlaceKeys};
use crate::support::base64::{Base64Decoder, ByteSink};
use crate::support::blocks::{Blocks, Joining};
use crate::support::work;
use crate::terminal::images::{Image, ImageFormat, Images, AUTO_ID_BASE};
use crate::terminal::screen::{Feed, Screen};
use terminal_specs::spec::kitty::graphics::{
    control_items, split_command, write_feature_reply, Action, AnimationKey, AnimationState,
    CompositionKey, CompositionMode, Compression, ControlValue, CursorMovement, Delete, DeleteKey,
    DisplayKey, Failure, FeatureKey, Format, FrameKey, GeneralKey, ImageKey, Medium, More,
    PlacementKind, Quiet, Reply, TransmissionKey,
};
use terminal_specs::spec::png;
use terminal_specs::WriteSequence;

/// APC `G` の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    control: &'a [u8],
    payload: Option<&'a [u8]>,
}

/// APC の本体（`ESC _` の後から ST の前まで）を、kitty graphics の命令として読む。`G` で始まらなければ `None`。
pub(crate) fn from_apc(data: &[u8]) -> Option<Command<'_>> {
    let (control, payload) = split_command(data)?;
    Some(Command { control, payload })
}

impl<'a> Command<'a> {
    /// 制御データ（`G` の後から `;` の前まで）。
    #[cfg(test)]
    pub fn control(self) -> &'a [u8] {
        self.control
    }

    /// ペイロード（`;` の後。base64 のまま）。`;` が無ければ `None`。
    pub fn payload(self) -> Option<&'a [u8]> {
        self.payload
    }

    /// 分割送信の続きの塊に書いてよいキー（`m`・`q`・`a=f`）と、宛先（`i`・`I`・`p`。続きの塊にも書くアプリがある）
    /// しか無いか。新しい送信は、形式か大きさのキーも持つ。
    fn is_continuation(self) -> bool {
        control_items(self.control).all(|item| {
            matches!(
                item,
                Err([]) | Ok((b'm' | b'q' | b'i' | b'I' | b'p', _)) | Ok((b'a', b"f"))
            )
        })
    }

    /// APC の本体（`G` から ST の前まで）のバイト数。
    pub fn body_len(self) -> usize {
        1 + self.control.len() + self.payload.map_or(0, |p| 1 + p.len())
    }

    /// 続きの塊があるか。規格の値は `m=1` で、kitty と同じく、0 でなければ続きがあるとみなす。数として読めない値は 0。
    pub fn more(self) -> bool {
        lenient(self.control, u8::from(TransmissionKey::More)) != u32::from(More::Last)
    }

    /// 送り手が付けた返事の宛先（`i`・`I`・`p`・`q`）。読めない値は 0。
    pub fn target(self) -> Target {
        Target {
            id: lenient(self.control, u8::from(ImageKey::ImageId)),
            number: lenient(self.control, u8::from(ImageKey::ImageNumber)),
            placement: lenient(self.control, u8::from(ImageKey::PlacementId)),
            quiet: lenient(self.control, u8::from(GeneralKey::Quiet)),
        }
    }

    /// `e`。機能を問い合わせる動作。`e` が無ければ `None`、規格に無い値なら `Some(None)`。
    fn queried_action(self) -> Option<Option<Action>> {
        let value = last(self.control, u8::from(GeneralKey::QueriedAction))?;
        Some(match value {
            &[byte] => Action::try_from(byte).ok(),
            _ => None,
        })
    }

    /// 画像と配置を指すキー（`i`・`I`・`p`）を厳しく読む口。
    pub fn image(self) -> Keys<'a, ImageKey> {
        Keys::new(self.control)
    }

    /// 動作（`a=`）で振り分けた、その動作が使う区分の読み口。
    pub fn request(self) -> Request<'a> {
        let control = self.control;
        let action = match last(control, u8::from(GeneralKey::Action)) {
            None => Some(Action::default()),
            Some(&[byte]) => Action::try_from(byte).ok(),
            Some(_) => None,
        };
        let Some(action) = action else {
            return Request::Unknown;
        };
        match action {
            Action::Transmit => Request::Transmit {
                transmission: Keys::new(control),
            },
            Action::TransmitAndDisplay => Request::TransmitAndDisplay {
                transmission: Keys::new(control),
                display: Keys::new(control),
            },
            Action::Query => Request::Query {
                transmission: Keys::new(control),
            },
            Action::Frame => Request::Frame {
                transmission: Keys::new(control),
                frame: Keys::new(control),
            },
            Action::Put => Request::Put {
                display: Keys::new(control),
            },
            Action::Delete => Request::Delete(Keys::new(control)),
            Action::Animate => Request::Animate(Keys::new(control)),
            Action::Compose => Request::Compose(Keys::new(control)),
        }
    }
}

/// 動作ごとの、その動作が使う区分の読み口（規格の crate の「動作ごとに使う区分」の表のとおり）。
/// 全体の区分（`a`・`q`）と [`ImageKey`] は、[`Command::target`] と [`Command::image`] で読む。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request<'a> {
    /// `a=t`（`a` が無いときも）。データを送るだけ。
    Transmit {
        /// 送信の区分。
        transmission: Keys<'a, TransmissionKey>,
    },
    /// `a=T`。データを送って表示する。
    TransmitAndDisplay {
        /// 送信の区分。
        transmission: Keys<'a, TransmissionKey>,
        /// 表示の区分。
        display: Keys<'a, DisplayKey>,
    },
    /// `a=q`。読み込めるかの問い合わせ。
    Query {
        /// 送信の区分。
        transmission: Keys<'a, TransmissionKey>,
    },
    /// `a=f`。アニメーションのコマのデータを送る。
    Frame {
        /// 送信の区分。
        transmission: Keys<'a, TransmissionKey>,
        /// コマの読み込みの区分。
        frame: Keys<'a, FrameKey>,
    },
    /// `a=p`。送ってある画像を表示する。
    Put {
        /// 表示の区分。
        display: Keys<'a, DisplayKey>,
    },
    /// `a=d`。消す。
    Delete(Keys<'a, DeleteKey>),
    /// `a=a`。アニメーションを操作する。
    Animate(Keys<'a, AnimationKey>),
    /// `a=c`。アニメーションのコマを合成する。
    Compose(Keys<'a, CompositionKey>),
    /// 規格に無い `a=` の値。
    Unknown,
}

/// 送り手が付けた返事の宛先。読めない値は 0。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Target {
    /// `i`。画像の ID。
    pub id: u32,
    /// `I`。画像の番号。
    pub number: u32,
    /// `p`。配置の ID。0 は返事に書かない。
    pub placement: u32,
    /// `q`。返事の抑え方（[`Quiet`]。1 は成功の返事を、2 以上は失敗の返事も抑える）。
    pub quiet: u32,
}

/// 幅・高さの上限（kitty と同じ）。
const MAX_DIMENSION: u32 = 10000;

/// 分割送信の途中（APC `G` の `m=1` の続きを待っている間）。命令の読み取りの続きなので、画像の表
/// （[`Images`]）には入れず、プロトコルの型のまま入出力の係（`crate::driver`）が持つ。RIS で捨てる。
#[derive(Debug, Default)]
pub(crate) struct Upload {
    pending: Option<Pending>,
}

/// 命令 1 つを実行する間の、画像の表と、画面と、分割送信の途中と、画面に頼む仕事（置く・消す）。
pub(super) struct Exec<'a> {
    pub(super) images: &'a mut Images,
    pub(super) screen: &'a mut Screen,
    upload: &'a mut Upload,
    pub(super) effects: Vec<Effect>,
    /// 1 つにまとめている途中の画像のデータ（[`Output::finishing`]）。
    finishing: Option<Box<Finishing>>,
}

/// 分割送信の途中の状態。
#[derive(Debug)]
struct Pending {
    /// 最初の塊の命令。`None` は、読み捨てている（最初の塊でもう返事をした）。
    cmd: Option<ParsedTransmission>,
    /// 届いた塊を、届くたびに base64 から戻して溜める。
    data: Base64Decoder<Blocks>,
}

/// 分割送信の終わりの塊のあとの、画像にする処理の残り。溜めたデータを 1 つにまとめ（[`Finishing::step`]）、
/// 終わったら [`finish_upload`] に渡す。
#[derive(Debug)]
pub(crate) struct Finishing {
    /// 最初の塊の命令。
    cmd: ParsedTransmission,
    /// 画像の ID（[`Exec::check_transmission`] が決めたもの）。
    id: u32,
    data: Joining,
}

impl Finishing {
    /// データの塊を 1 つまとめる。使った仕事量と、終わったかを返す。
    pub(crate) fn step(&mut self) -> (usize, bool) {
        let n = self.data.step();
        (work::cells(n), self.data.is_done())
    }
}

/// 送る命令（最初の塊）を読んだもの。
#[derive(Debug)]
struct ParsedTransmission {
    action: TransmitAction,
    format: ImageFormat,
    compressed: bool,
    width: u32,
    height: u32,
    /// 送り手が付けた返事の宛先（`p` は使わない。[`ParsedTransmission::reply`]）。
    target: Target,
    /// `a=T` の置き方。
    place: PlaceKeys,
    /// `a=f` のキー。
    frame: FrameKeys,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransmitAction {
    Transmit,
    /// `a=T`: 送って置く。
    TransmitPlace,
    Query,
    /// `a=f`: アニメーションのコマ。
    Frame,
}

pub(super) type Fail = (&'static str, &'static str);

pub(super) const EINVAL: &str = "EINVAL";

/// 返事を `out` に入れる。送り手が `i` も `I` も付けていないか、`q` で抑えたときは何も入れない。
///
/// `assigned_id` は、送り手が `i` を付けていないときに `i=` に書く ID（端末が決めた ID や、番号で引いた画像の
/// ID）。無ければ 0。
pub(super) fn send(target: &Target, assigned_id: u32, result: Result<(), Fail>, out: &mut Vec<u8>) {
    let requested_id = NonZeroU32::new(target.id);
    let image_number = NonZeroU32::new(target.number);
    if requested_id.is_none() && image_number.is_none() {
        return;
    }
    // 規格に無い 3 以上は 2 と同じに扱う
    let quiet = Quiet::try_from(target.quiet).unwrap_or(Quiet::ReportNothing);
    if quiet.suppresses(&result) {
        return;
    }
    Reply {
        image_id: requested_id.or(NonZeroU32::new(assigned_id)),
        image_number,
        placement_id: NonZeroU32::new(target.placement),
        result: result.map_err(|(code, message)| Failure { code, message }),
    }
    .write(out);
}

/// 送る命令（`a=t`・`a=T`・`a=q`・`a=f`）の、動作と読み口。
struct Transmission<'a> {
    action: TransmitAction,
    keys: Keys<'a, TransmissionKey>,
    display: Option<Keys<'a, DisplayKey>>,
    frame: Option<Keys<'a, FrameKey>>,
}

impl<'a> Transmission<'a> {
    /// 送る動作（`a=t`・`a=T`・`a=q`・`a=f`）の読み口。ほかの動作なら `None`。
    fn from_request(request: Request<'a>) -> Option<Self> {
        let (action, keys, display, frame) = match request {
            Request::Transmit { transmission } => {
                (TransmitAction::Transmit, transmission, None, None)
            }
            Request::TransmitAndDisplay {
                transmission,
                display,
            } => (
                TransmitAction::TransmitPlace,
                transmission,
                Some(display),
                None,
            ),
            Request::Query { transmission } => (TransmitAction::Query, transmission, None, None),
            Request::Frame {
                transmission,
                frame,
            } => (TransmitAction::Frame, transmission, None, Some(frame)),
            _ => return None,
        };
        Some(Transmission {
            action,
            keys,
            display,
            frame,
        })
    }
}

/// 最初の塊の命令を読む。`Err` は返事に使うので宛先も返す。
fn parse_command(
    image: Keys<'_, ImageKey>,
    target: Target,
    t: Transmission<'_>,
) -> Result<ParsedTransmission, (Target, Fail)> {
    let fail = |m: Fail| (target, m);
    // `i=` と `I=` の両方は誤り。ただし `i=` がターミナルの決める ID の範囲なら受け入れる。
    // `I=` で送った画像の ID はターミナルが決めるので、書き出した画面（`Terminal::serialize`）を
    // 書き戻すときに ID と番号の両方を戻すには、この形しかない。
    if target.id != 0 && target.number != 0 && target.id < AUTO_ID_BASE {
        return Err(fail((EINVAL, "cannot specify both i and I")));
    }
    match t.keys.medium() {
        Ok(Medium::Direct) => {}
        Ok(Medium::File | Medium::TemporaryFile | Medium::SharedMemory) => {
            return Err(fail((
                "EBADF",
                "this transmission medium is not supported, use t=d",
            )))
        }
        Err(_) => return Err(fail((EINVAL, "unknown transmission medium"))),
    }
    let format = match t.keys.format() {
        Ok(Numbered::Known(Format::Rgba)) => ImageFormat::Rgba,
        Ok(Numbered::Known(Format::Rgb)) => ImageFormat::Rgb,
        Ok(Numbered::Known(Format::Png)) => ImageFormat::Png,
        Ok(Numbered::Known(Format::Palette | Format::PaletteAlpha) | Numbered::Other(_))
        | Err(_) => return Err(fail((EINVAL, "unknown format"))),
    };
    let compressed = match t.keys.compression() {
        Ok(None) => false,
        Ok(Some(Compression::Zlib)) => true,
        Err(_) => return Err(fail((EINVAL, "unknown compression"))),
    };
    let size = |key| {
        t.keys
            .number(key)
            .map_err(|_| fail((EINVAL, "invalid size")))
    };
    let width = size(TransmissionKey::Width)?.unwrap_or(0);
    let height = size(TransmissionKey::Height)?.unwrap_or(0);
    let place = match t.display {
        Some(display) => {
            let keys = placement::parse_keys(image, display).map_err(fail)?;
            // ID の無い画像の配置に付けた `p` は、無視する（仕様）。
            if target.id == 0 && target.number == 0 {
                keys.without_placement_id()
            } else {
                keys
            }
        }
        None => PlaceKeys::default(),
    };
    let frame = match t.frame {
        Some(frame) => animation::parse_frame_keys(frame).map_err(fail)?,
        None => FrameKeys::default(),
    };
    Ok(ParsedTransmission {
        action: t.action,
        format,
        compressed,
        width,
        height,
        target,
        place,
        frame,
    })
}

/// 命令 1 つを実行した出力（[`apply`]）。
#[derive(Debug, Default)]
pub(crate) struct Output {
    /// PTY への返事（自動応答）。返事が無ければ空。
    pub(crate) reply: Vec<u8>,
    /// 配置のあとのカーソルの行送りのうち、その場で終わらなかった分。呼ぶ側が 1 歩ずつ送る
    /// （[`Screen::feed_step`]）。
    pub(crate) feed: Option<Feed>,
    /// 分割送信のデータを 1 つにまとめる残り。呼ぶ側が 1 歩ずつ進める（[`Finishing::step`]）。`feed` と両方が
    /// 入ることは無い（置くのは、まとめ終わってから）。
    pub(crate) finishing: Option<Box<Finishing>>,
    /// 画像の側で使った仕事量（[`crate::support::work`]）。画面の分は画面が溜める。
    pub(crate) work: u64,
}

/// 機能の問い合わせ（`a=q` に `e` を付けたもの）に答える。`action` は問い合わせる動作（規格に無ければ `None`）。
fn answer_feature_query(command: Command<'_>, action: Option<Action>, out: &mut Vec<u8>) {
    let target = command.target();
    let failure = match (NonZeroU32::new(target.id), target.number) {
        (Some(id), 0) => {
            let quiet = Quiet::try_from(target.quiet).unwrap_or(Quiet::ReportNothing);
            if !quiet.suppresses(&Ok::<(), ()>(())) {
                // 同じキーは最後のものを使う
                let mut seen = [false; 256];
                let items = control_items(command.control)
                    .rev()
                    .flatten()
                    .filter(|&(key, _)| !std::mem::replace(&mut seen[usize::from(key)], true));
                write_feature_reply(out, id, action, items, |key, value| {
                    supported_value(action?, key, value)
                });
            }
            return;
        }
        (Some(_), _) => "cannot specify both i and I",
        (None, _) => "a query requires an image id",
    };
    // `p` は配置を指すキーではなく、問い合わせるキー
    let target = Target {
        placement: 0,
        ..target
    };
    send(&target, 0, Err((EINVAL, failure)), out);
}

/// 動作 `action` のキー `key` の値 `value` に対応していれば、読んだ値。
///
/// 読み飛ばすだけのキーは、対応していないものとして扱う。
fn supported_value(action: Action, key: FeatureKey, value: &[u8]) -> Option<ControlValue> {
    let unsigned = || number(value);
    let any = || Some(ControlValue::Number(unsigned()?.into()));
    let any_signed = || Some(ControlValue::Number(signed(value)?.into()));
    let only = |known: bool| if known { any() } else { None };
    let letter = |known: fn(u8) -> bool| match value {
        &[byte] if known(byte) => Some(ControlValue::Letter(byte)),
        _ => None,
    };
    let composition = || CompositionMode::try_from(unsigned()?).ok();
    match key {
        FeatureKey::PlacementId => match action {
            Action::TransmitAndDisplay | Action::Put | Action::Delete => any(),
            Action::Transmit
            | Action::Query
            | Action::Frame
            | Action::Animate
            | Action::Compose => None,
        },
        FeatureKey::Transmission(key) => match key {
            TransmissionKey::Format => match Format::try_from(unsigned()?).ok()? {
                Format::Rgb | Format::Rgba | Format::Png => any(),
                Format::Palette | Format::PaletteAlpha => None,
            },
            TransmissionKey::Medium => letter(|b| Medium::try_from(b) == Ok(Medium::Direct)),
            TransmissionKey::Compression => letter(|b| Compression::try_from(b).is_ok()),
            TransmissionKey::Width | TransmissionKey::Height => only(unsigned()? <= MAX_DIMENSION),
            TransmissionKey::FileSize
            | TransmissionKey::FileOffset
            | TransmissionKey::More
            | TransmissionKey::UsageHints => None,
        },
        FeatureKey::Display(key) => match key {
            DisplayKey::SourceLeft
            | DisplayKey::SourceTop
            | DisplayKey::SourceWidth
            | DisplayKey::SourceHeight
            | DisplayKey::CellOffsetX
            | DisplayKey::CellOffsetY
            | DisplayKey::Columns
            | DisplayKey::Rows
            | DisplayKey::ParentImageId
            | DisplayKey::ParentPlacementId => any(),
            DisplayKey::ZIndex | DisplayKey::HorizontalOffset | DisplayKey::VerticalOffset => {
                any_signed()
            }
            DisplayKey::CursorMovement => only(CursorMovement::try_from(unsigned()?).is_ok()),
            DisplayKey::PlacementKind => only(PlacementKind::try_from(unsigned()?).is_ok()),
        },
        FeatureKey::Frame(key) => match key {
            FrameKey::Left
            | FrameKey::Top
            | FrameKey::BaseFrame
            | FrameKey::EditedFrame
            | FrameKey::BackgroundColour => any(),
            FrameKey::Gap => any_signed(),
            FrameKey::CompositionMode => only(composition().is_some()),
        },
        FeatureKey::Composition(key) => match key {
            CompositionKey::DestinationFrame
            | CompositionKey::SourceFrame
            | CompositionKey::DestinationLeft
            | CompositionKey::DestinationTop
            | CompositionKey::Width
            | CompositionKey::Height
            | CompositionKey::SourceLeft
            | CompositionKey::SourceTop => any(),
            CompositionKey::CompositionMode => only(composition().is_some()),
        },
        FeatureKey::Animation(key) => match key {
            AnimationKey::Frame | AnimationKey::CurrentFrame | AnimationKey::Loops => any(),
            AnimationKey::Gap => any_signed(),
            AnimationKey::State => only(AnimationState::try_from(unsigned()?).is_ok()),
        },
        FeatureKey::Delete(key) => match key {
            DeleteKey::Target => letter(|b| Delete::try_from(b).is_ok()),
            DeleteKey::X | DeleteKey::Y => any(),
            DeleteKey::Z => any_signed(),
        },
    }
}

impl Exec<'_> {
    /// APC `G` の命令 1 つを処理する。返事は `out` に入れる。機能の問い合わせか、分割送信の続きの塊か、どの動作かだけを
    /// 決める。
    fn command(&mut self, apc: Command<'_>, out: &mut Vec<u8>) {
        // 機能の問い合わせは、データを読まず、途中の分割送信にも触らない。
        if let (Request::Query { .. }, Some(action)) = (apc.request(), apc.queried_action()) {
            return answer_feature_query(apc, action, out);
        }
        let payload = apc.payload().unwrap_or_default();
        let more = apc.more();
        if let Some(p) = self.upload.pending.take() {
            match apc.request() {
                // 削除が来たら、途中の送信を捨てて（仕様の「Deleting images」）、削除をする。
                Request::Delete(_) => {}
                // 送信ではない命令は、送信を続けたまま実行する（kitty と同じ）。
                Request::Put { .. } | Request::Animate(_) | Request::Compose(_) => {
                    self.upload.pending = Some(p);
                }
                // 断った送信の続きを読み捨てている間に来た、新しい送信。
                _ if p.cmd.is_none() && !apc.is_continuation() => {}
                _ => return self.continue_chunk(p, payload, more, out),
            }
        }
        let target = apc.target();
        let request = apc.request();
        // `i` か `I` が数として読めなければ、どの画像のことか分からないので断る。
        if [ImageKey::ImageId, ImageKey::ImageNumber]
            .into_iter()
            .any(|key| apc.image().number(key).is_err())
        {
            send(&target, 0, Err((EINVAL, "invalid image id or number")), out);
            let transmits = !matches!(
                request,
                Request::Put { .. }
                    | Request::Delete(_)
                    | Request::Animate(_)
                    | Request::Compose(_)
            );
            return self.discard_rest(more && transmits);
        }
        match request {
            Request::Put { display } => self.place_command(apc.image(), display, target, out),
            Request::Delete(keys) => self.delete_command(apc.image(), keys, &target, out),
            Request::Animate(keys) => self.animate_command(keys, target, out),
            Request::Compose(keys) => self.compose_command(keys, target, out),
            request => {
                self.begin_transmission(apc, target, Transmission::from_request(request), more, out)
            }
        }
    }

    /// 分割送信の続きの塊。使うのは m だけ（q は最初の塊のものを使う）。
    fn continue_chunk(&mut self, mut p: Pending, payload: &[u8], more: bool, out: &mut Vec<u8>) {
        self.push_chunk(&mut p, payload, out);
        if more {
            self.upload.pending = Some(p);
        } else if let Some(cmd) = p.cmd {
            let Some((cmd, id, blocks)) = self.check_transmission(cmd, p.data, out) else {
                return;
            };
            let data = blocks.join();
            if data.is_done() {
                self.complete(cmd, id, data.finish(), out);
            } else {
                self.finishing = Some(Box::new(Finishing { cmd, id, data }));
            }
        }
    }

    /// 送る命令の最初の塊。`t` が `None`（知らない動作）か読み取りの誤りなら、続きの塊を読み捨てる。
    fn begin_transmission(
        &mut self,
        apc: Command<'_>,
        target: Target,
        t: Option<Transmission<'_>>,
        more: bool,
        out: &mut Vec<u8>,
    ) {
        let payload = apc.payload().unwrap_or_default();
        let cmd = match t.map(|t| parse_command(apc.image(), target, t)) {
            Some(Ok(c)) => c,
            None => return self.discard_rest(more),
            Some(Err((target, fail))) => {
                send(&target, 0, Err(fail), out);
                return self.discard_rest(more);
            }
        };
        if more {
            let mut p = Pending {
                cmd: Some(cmd),
                data: Base64Decoder::default(),
            };
            self.push_chunk(&mut p, payload, out);
            self.upload.pending = Some(p);
        } else {
            // 1 つの命令で届くデータは、長さが決まっているので、まとめ直さない
            let mut data = Base64Decoder::<Vec<u8>>::default();
            data.push(payload);
            if let Some((cmd, id, data)) = self.check_transmission(cmd, data, out) {
                self.complete(cmd, id, data, out);
            }
        }
    }

    /// 続きの塊があれば、読み捨てる状態にする。新しい送信（[`Command::is_continuation`] でないもの）が来たら終わる。
    fn discard_rest(&mut self, more: bool) {
        if more {
            self.upload.pending = Some(Pending {
                cmd: None,
                data: Base64Decoder::default(),
            });
        }
    }

    /// 塊を足す。溜まった大きさが上限を超えたら、エラーを返して、続きは読み捨てる。
    fn push_chunk(&self, p: &mut Pending, payload: &[u8], out: &mut Vec<u8>) {
        let Some(cmd) = &p.cmd else { return };
        p.data.push(payload);
        if p.data.len() / 4 * 3 > self.images.quota() {
            send(&cmd.reply(), 0, Err(too_big()), out);
            p.cmd = None;
            p.data = Base64Decoder::default();
        }
    }

    /// 届き終えたデータを確かめ、画像の ID を決める。誤りなら返事をして `None`。確かめたものは
    /// [`Exec::complete`] に渡す。
    fn check_transmission<O: ByteSink>(
        &mut self,
        cmd: ParsedTransmission,
        b64: Base64Decoder<O>,
        out: &mut Vec<u8>,
    ) -> Option<(ParsedTransmission, u32, O)> {
        // `i=` が無ければ、送るだけの a=t も、送って置く a=T も、新しい名前の無い画像にする。
        let id = match cmd.action {
            TransmitAction::Frame => 0,
            TransmitAction::Transmit | TransmitAction::TransmitPlace if cmd.target.id == 0 => {
                self.images.fresh_id()
            }
            _ => cmd.target.id,
        };
        match self.check_data(b64) {
            Ok(data) => Some((cmd, id, data)),
            Err(f) => {
                send(&cmd.reply(), id, Err(f), out);
                None
            }
        }
    }

    /// 届いた base64 の長さと形を確かめ、戻したデータを返す。
    fn check_data<O: ByteSink>(&self, b64: Base64Decoder<O>) -> Result<O, Fail> {
        if b64.is_empty() {
            return Err(("ENODATA", "no image data"));
        }
        if b64.len() / 4 * 3 > self.images.quota() {
            return Err(too_big());
        }
        b64.finish().ok_or((EINVAL, "invalid base64 data"))
    }

    /// 戻したデータを画像かコマにして表に入れ、`a=T` なら置き、返事をする。`assigned` は [`Exec::check_transmission`] が
    /// 決めた ID。
    fn complete(
        &mut self,
        cmd: ParsedTransmission,
        assigned: u32,
        data: Vec<u8>,
        out: &mut Vec<u8>,
    ) {
        let reply = cmd.reply();
        if cmd.action == TransmitAction::Frame {
            let frame = cmd.frame;
            let result = match build(cmd, assigned, data) {
                Ok(Some(data)) => self.add_frame(&reply, frame, data),
                Ok(None) => return,
                Err(f) => Err((0, f)),
            };
            match result {
                Ok(id) => send(&reply, id, Ok(()), out),
                Err((id, f)) => send(&reply, id, Err(f), out),
            }
            return;
        }
        let place = cmd.action == TransmitAction::TransmitPlace;
        let place_keys = cmd.place;
        match build(cmd, assigned, data) {
            Ok(image) => {
                if let Some(image) = image {
                    if !self.images.insert(image) {
                        send(&reply, assigned, Err(too_big()), out);
                        return;
                    }
                }
                if place {
                    let Some(image) = self.images.get(assigned) else {
                        return;
                    };
                    let placed = placement::resolve(image, &place_keys, self.images.cell_size())
                        .and_then(|placement| self.put(placement, &place_keys));
                    if let Err(f) = placed {
                        send(&reply, assigned, Err(f), out);
                        return;
                    }
                }
                send(&reply, assigned, Ok(()), out);
            }
            Err(f) => send(&reply, assigned, Err(f), out),
        }
    }
}

/// 検査して画像にする。問い合わせなら `Ok(None)`。
fn build(cmd: ParsedTransmission, id: u32, data: Vec<u8>) -> Result<Option<Image>, Fail> {
    let (mut width, mut height) = (cmd.width, cmd.height);
    match cmd.format {
        ImageFormat::Png => {
            if !cmd.compressed {
                let (w, h) = png::image_size(&data).ok_or((EINVAL, "invalid PNG data"))?;
                (width, height) = (w, h);
            }
        }
        ImageFormat::Rgb | ImageFormat::Rgba => {
            if width == 0 || height == 0 {
                return Err((EINVAL, "width and height (s and v) are required"));
            }
            if !cmd.compressed {
                let bpp: usize = if cmd.format == ImageFormat::Rgb { 3 } else { 4 };
                let expected = (width as usize)
                    .checked_mul(height as usize)
                    .and_then(|n| n.checked_mul(bpp));
                if expected != Some(data.len()) {
                    return Err((
                        EINVAL,
                        "data length does not match width, height and format",
                    ));
                }
            }
        }
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err((EINVAL, "image dimensions too large"));
    }
    if cmd.action == TransmitAction::Query {
        return Ok(None);
    }
    Ok(Some(Image {
        id,
        number: (cmd.target.number != 0).then_some(cmd.target.number),
        format: cmd.format,
        compressed: cmd.compressed,
        width,
        height,
        data,
        serial: 0,
        first_serial: 0,
        animation: Default::default(),
    }))
}

/// APC `G` の命令 1 つを実行する。画像の表を書き、命令が頼んだ仕事（置く・消す）を画面に当て、
/// 返事と残った行送りと、画像の側で使った仕事量を返す。画面の分の仕事量は画面が溜める。
pub(crate) fn apply(
    images: &mut Images,
    upload: &mut Upload,
    screen: &mut Screen,
    command: Command<'_>,
) -> Output {
    execute(images, upload, screen, |exec, reply| {
        exec.command(command, reply)
    })
}

/// まとめ終わった分割送信（[`Finishing`]）を画像にする。出力は [`apply`] と同じで、残りは行送りだけ。
pub(crate) fn finish_upload(
    images: &mut Images,
    upload: &mut Upload,
    screen: &mut Screen,
    rest: Finishing,
) -> Output {
    let Finishing { cmd, id, data } = rest;
    execute(images, upload, screen, |exec, reply| {
        exec.complete(cmd, id, data.finish(), reply)
    })
}

/// `run` を実行し、頼まれた仕事を画面に当てて、出力にする。
fn execute(
    images: &mut Images,
    upload: &mut Upload,
    screen: &mut Screen,
    run: impl FnOnce(&mut Exec<'_>, &mut Vec<u8>),
) -> Output {
    placement::settle(images, screen);
    let mut reply = Vec::new();
    let mut exec = Exec {
        images,
        screen,
        upload,
        effects: Vec::new(),
        finishing: None,
    };
    run(&mut exec, &mut reply);
    let Exec {
        images,
        screen,
        effects,
        finishing,
        ..
    } = exec;
    let feed = placement::apply_effects(images, screen, effects);
    Output {
        reply,
        feed,
        finishing,
        work: images.take_work(),
    }
}

impl ParsedTransmission {
    /// 返事の宛先。`p=` は、`a=T` では置き方の読み取りで厳しく読んだ値、ほかの動作では書かない。
    fn reply(&self) -> Target {
        Target {
            id: self.target.id,
            number: self.target.number,
            quiet: self.target.quiet,
            placement: if self.action == TransmitAction::TransmitPlace {
                self.place.placement_id()
            } else {
                0
            },
        }
    }
}

pub(super) fn too_big() -> Fail {
    ("EFBIG", "image is larger than the storage quota")
}

#[cfg(test)]
pub(super) fn cmd(data: &[u8]) -> Command<'_> {
    from_apc(data).expect("G で始まる")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::semantics::display::graphics::keys::InvalidValue;
    use crate::vt::parser::{read_each, Sequence};

    #[test]
    fn body_length_counts_the_separator() {
        assert_eq!(cmd(b"Ga=p,i=1").body_len(), 8);
        assert_eq!(cmd(b"Ga=t;").body_len(), 5);
        assert_eq!(cmd(b"G").body_len(), 1);
    }

    #[test]
    fn actions() {
        let kind = |data: &[u8]| match cmd(data).request() {
            Request::Transmit { .. } => "t",
            Request::TransmitAndDisplay { .. } => "T",
            Request::Query { .. } => "q",
            Request::Frame { .. } => "f",
            Request::Put { .. } => "p",
            Request::Delete(_) => "d",
            Request::Animate(_) => "a",
            Request::Compose(_) => "c",
            Request::Unknown => "?",
        };
        assert_eq!(kind(b"G"), "t");
        assert_eq!(kind(b"Gi=1;AAAA"), "t");
        assert_eq!(kind(b"Ga=t"), "t");
        assert_eq!(kind(b"Ga=T"), "T");
        assert_eq!(kind(b"Ga=q"), "q");
        assert_eq!(kind(b"Ga=f"), "f");
        assert_eq!(kind(b"Ga=p"), "p");
        assert_eq!(kind(b"Ga=d"), "d");
        assert_eq!(kind(b"Ga=a"), "a");
        assert_eq!(kind(b"Ga=c"), "c");
        // 規格に無い値、2 字以上、空
        assert_eq!(kind(b"Ga=x"), "?");
        assert_eq!(kind(b"Ga=tt"), "?");
        assert_eq!(kind(b"Ga="), "?");
        // 最後の `a` が勝つ
        assert_eq!(kind(b"Ga=p,a=d"), "d");
        // `key=value` の形でない欄は飛ばす
        assert_eq!(kind(b"Ga=p,a,ad,=d"), "p");
    }

    #[test]
    fn target_and_image_keys() {
        let c = cmd(b"Ga=p,i=7,I=8,p=abc,q=2");
        assert_eq!(
            c.target(),
            Target {
                id: 7,
                number: 8,
                placement: 0,
                quiet: 2
            }
        );
        assert_eq!(c.image().number(ImageKey::ImageId), Ok(Some(7)));
        assert_eq!(c.image().number(ImageKey::PlacementId), Err(InvalidValue));
        assert_eq!(cmd(b"G").target(), Target::default());
        assert_eq!(cmd(b"Gi=x,q=-1").target(), Target::default());
    }

    #[test]
    fn more() {
        assert!(cmd(b"Gm=1;AAAA").more());
        assert!(cmd(b"Gm=0,m=1").more());
        assert!(!cmd(b"Gm=1,m=0").more());
        assert!(!cmd(b"G;AAAA").more());
        assert!(cmd(b"Gm=2").more());
        assert!(!cmd(b"Gm=x").more());
        assert!(cmd(b"Gm=01").more());
    }

    /// G で始まる APC が画像命令になる。
    /// 本文中のセミコロンを含め、制御部と画像データの境界を保つ。
    #[test]
    fn kitty_graphics_is_typed() {
        assert_eq!(
            read_each(
                b"\x1b_Ga=q\x1b\\\x1b_Ga=T,f=100;iVBO;Rw==\x1b\\\x1b_G\x1b\\",
                |s| {
                    let Sequence::Apc { data } = s else {
                        panic!("{s:?}")
                    };
                    let c = from_apc(data).expect("画像の命令");
                    (c.control().to_vec(), c.payload().map(<[u8]>::to_vec))
                }
            ),
            [
                (b"a=q".to_vec(), None),
                (b"a=T,f=100".to_vec(), Some(b"iVBO;Rw==".to_vec())),
                (vec![], None),
            ]
        );
    }

    fn response(target: Target, assigned_id: u32, result: Result<(), Fail>) -> Vec<u8> {
        let mut out = Vec::new();
        send(&target, assigned_id, result, &mut out);
        out
    }

    #[test]
    fn responses() {
        let t = |id, number, placement, quiet| Target {
            id,
            number,
            placement,
            quiet,
        };
        assert_eq!(response(t(5, 0, 0, 0), 0, Ok(())), b"\x1b_Gi=5;OK\x1b\\");
        assert_eq!(
            response(t(5, 6, 7, 0), 99, Err(("ENOENT", "image not found"))),
            b"\x1b_Gi=5,I=6,p=7;ENOENT:image not found\x1b\\"
        );
        // `i` も `I` も無ければ、端末が ID を決めても返事をしない
        assert_eq!(response(t(0, 0, 3, 0), 0x8000_0001, Ok(())), b"");
        // 番号で引いた画像の ID を `i=` に書く
        assert_eq!(
            response(t(0, 5, 0, 0), 12, Ok(())),
            b"\x1b_Gi=12,I=5;OK\x1b\\"
        );
        // 番号で引けなかったときは `i=` を書かない
        assert_eq!(
            response(t(0, 5, 0, 0), 0, Err(("ENOENT", "x"))),
            b"\x1b_GI=5;ENOENT:x\x1b\\"
        );
        // q=1 は成功だけ、q=2 以上は失敗も抑える
        assert_eq!(response(t(1, 0, 0, 1), 0, Ok(())), b"");
        assert_eq!(
            response(t(1, 0, 0, 1), 0, Err(("EINVAL", "x"))),
            b"\x1b_Gi=1;EINVAL:x\x1b\\"
        );
        assert_eq!(response(t(1, 0, 0, 2), 0, Err(("EINVAL", "x"))), b"");
        assert_eq!(response(t(1, 0, 0, 9), 0, Err(("EINVAL", "x"))), b"");
        assert_eq!(
            response(t(u32::MAX, 0, 0, 0), 0, Ok(())),
            b"\x1b_Gi=4294967295;OK\x1b\\"
        );
    }
}
