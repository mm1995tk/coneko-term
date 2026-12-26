//! kitty graphics protocol（APC `G`）の識別子と値。
//!
//! 出典は kitty の文書「Terminal graphics protocol」（<https://sw.kovidgoyal.net/kitty/graphics-protocol/>）の
//! 本文と「Control data reference」の表。kitty 0.51 系の公開文書で確かめた。kitty のリポジトリの未リリースの
//! 文書にある読み出しの動作（`a=r`）は、公開文書に無いので定義していない。
//!
//! 命令は `ESC _ G <制御データ> ; <データ> ESC \`。制御データは `,` で区切った `key=value` の並び。
//! 返事は `ESC _ G <キー> ; <本文> ESC \` で、本文は成功なら [`OK`]、失敗なら `ECODE:message`。
//!
//! # キーの名前空間
//!
//! 同じ字のキーが文脈で違う意味を持つ（例: `c` は表示では列の数、コマの読み込みでは元にするコマ、
//! コマの合成では書き換えるコマ、アニメーションの操作では今のコマ）。そこで、表の区分ごとに型を分ける。
//!
//! | 型 | 表の区分 |
//! |---|---|
//! | [`GeneralKey`] | 全体（`a`・`q`・`e`） |
//! | [`ImageKey`] | 画像と配置の指定（`i`・`I`・`p`。下を参照） |
//! | [`TransmissionKey`] | 画像の送信 |
//! | [`DisplayKey`] | 表示 |
//! | [`FrameKey`] | コマの読み込み（`a=f`） |
//! | [`CompositionKey`] | コマの合成（`a=c`） |
//! | [`AnimationKey`] | アニメーションの操作（`a=a`） |
//! | [`DeleteKey`] | 削除（`a=d`） |
//!
//! `i`・`I`・`p` は表では送信の区分にあるが、本文ではどの動作でも画像と配置を指すのに使う。送信の区分に
//! 置くと、`a=a` で送信の区分の `s`・`v`（幅・高さ）とアニメーションの操作の `s`・`v`（状態・回数）が
//! 重なるので、[`ImageKey`] に分けている。
//!
//! 動作ごとに使う区分は、本文の各動作の説明から読むと次のとおり。どの動作でも、使う区分どうしで字は
//! 重ならない（テストで確かめている）。
//!
//! | 動作 | 使う区分 |
//! |---|---|
//! | `a=t`・`a=q` | 全体・[`ImageKey`]・送信 |
//! | `a=T` | 全体・[`ImageKey`]・送信・表示 |
//! | `a=p` | 全体・[`ImageKey`]・表示 |
//! | `a=f` | 全体・[`ImageKey`]・送信・コマの読み込み |
//! | `a=c` | 全体・[`ImageKey`]・合成 |
//! | `a=a` | 全体・[`ImageKey`]・アニメーションの操作 |
//! | `a=d` | 全体・[`ImageKey`]・削除 |
//!
//! `e` を付けた機能の問い合わせ（`a=q,e=T` など）では、ほかのキーを `e` に書いた動作のものとして読む
//! （本文の「Querying support for protocol features」）。
//!
//! キーを省いたときの値は、値の型の [`Default`]（`a` は `t`、`f` は 32 など）。数のキーは 0。同じキーが何度も
//! 書いてあるとき、知らないキー、読めない値の扱いは本文に無いので、端末の側が決める。返事の誤りの符号（`ENOENT`・`EINVAL` など）も、本文に閉じた一覧が無く
//! 端末が選ぶので持たない。

use core::num::NonZeroU32;

use crate::spec::ecma48::{write_decimal, C1};
use crate::spec::rfc4648::write_base64;
use crate::support::WriteSequence;

/// APC の本体の最初の字。これで始まる APC が kitty graphics の命令と返事。
pub const APC_IDENTIFIER: u8 = b'G';

/// 制御データと、続くデータ（命令では画像のデータ、返事では本文）の区切り。
pub const CONTROL_DATA_END: u8 = b';';

/// 制御データの `key=value` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b',';

/// 制御データのキーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// 返事の本文のうち、成功を表すもの。
pub const OK: &[u8] = b"OK";

/// 失敗の返事の本文（`ECODE:message`）で、誤りの符号と説明を分ける字。
pub const ERROR_SEPARATOR: u8 = b':';

/// [`AnimationKey::Loops`] の値で、無限に繰り返すことを表すもの。0 は無視、n（2 以上）は n − 1 回繰り返す。
pub const INFINITE_LOOPS: u32 = 1;

/// アニメーションを繰り返す回数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loops {
    /// 無限に繰り返す。
    Infinite,

    /// この回数だけ繰り返す。
    Times(NonZeroU32),
}

impl Loops {
    /// [`AnimationKey::Loops`] の値を読む。0 は無視する値なので `None`。
    pub fn from_number(number: u32) -> Option<Self> {
        match number {
            INFINITE_LOOPS => Some(Self::Infinite),
            _ => NonZeroU32::new(number.checked_sub(1)?).map(Self::Times),
        }
    }
}

/// コマの合成（`a=c`）で、画素を写す四角。位置と大きさは画素。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompositionArea {
    /// 重ねる四角の左端。
    pub source_left: u32,

    /// 重ねる四角の上端。
    pub source_top: u32,

    /// 書き換える四角の左端。
    pub destination_left: u32,

    /// 書き換える四角の上端。
    pub destination_top: u32,

    /// 四角の幅。0 は画像の幅。
    pub width: u32,

    /// 四角の高さ。0 は画像の高さ。
    pub height: u32,
}

/// [`CompositionArea`] を合成に使えない理由。どちらも、端末は `EINVAL` を返す。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositionAreaError {
    /// 四角が画像の外に出る。
    OutOfBounds,

    /// 同じコマの中で、2 つの四角が重なる。
    Overlap,
}

impl CompositionArea {
    /// 大きさが `image_width`×`image_height` の画像に当てはめ、省いた幅と高さを埋める。`same_frame` は、重ねるコマと
    /// 書き換えるコマが同じか。
    pub fn resolve(
        self,
        image_width: u32,
        image_height: u32,
        same_frame: bool,
    ) -> Result<Self, CompositionAreaError> {
        let or_whole = |size, whole| if size == 0 { whole } else { size };
        let area = Self {
            width: or_whole(self.width, image_width),
            height: or_whole(self.height, image_height),
            ..self
        };
        let inside = |start: u32, size: u32, whole: u32| {
            start.checked_add(size).is_some_and(|end| end <= whole)
        };
        if !inside(area.source_left, area.width, image_width)
            || !inside(area.source_top, area.height, image_height)
            || !inside(area.destination_left, area.width, image_width)
            || !inside(area.destination_top, area.height, image_height)
        {
            return Err(CompositionAreaError::OutOfBounds);
        }
        let overlaps = |a: u32, b: u32, size: u32| a.abs_diff(b) < size;
        if same_frame
            && overlaps(area.source_left, area.destination_left, area.width)
            && overlaps(area.source_top, area.destination_top, area.height)
        {
            return Err(CompositionAreaError::Overlap);
        }
        Ok(area)
    }
}

/// [`DisplayKey::ZIndex`] の境目（本文の「INT32_MIN/2」）。これより小さい値の画像は、既定でない背景色の
/// セルの下に描く。負の値の画像は字の下に描く。
pub const BELOW_BACKGROUND_Z_INDEX: i32 = -1_073_741_824;

/// 相対の配置を連ねる長さで、端末が必ず受けなければならない長さ。上限はこれ以上で、端末が決める。
pub const MIN_RELATIVE_CHAIN: usize = 8;

/// 相対の配置の親が無いときの、誤りの符号。
pub const PARENT_NOT_FOUND: &str = "ENOPARENT";

/// 相対の配置の親をたどると自分に戻るときの、誤りの符号。
pub const PARENT_CYCLE: &str = "ECYCLE";

/// 相対の配置が、端末の上限より長く連なるときの、誤りの符号。
pub const PARENT_TOO_DEEP: &str = "ETOODEEP";

/// [`TransmissionKey::UsageHints`] のビット。画像を短い間しか使わない（`N=1`、transient）。
pub const USAGE_HINT_TRANSIENT: u32 = 1;

/// Unicode placeholder の字（U+10EEEE）。`U=1` の仮の配置を、この字を書いたセルが引く。
pub const PLACEHOLDER: char = '\u{10EEEE}';

byte_enum! {
    /// 全体の区分のキー。どの動作でも使う。
    pub enum GeneralKey {
        /// `a`。動作（[`Action`]）。既定は `t`。
        Action = b'a',
        /// `q`。返事を抑える（[`Quiet`]）。既定は 0。
        Quiet = b'q',
        /// `e`。機能の問い合わせ（`a=q`）で、対応するキーを知りたい動作（[`Action`]）。kitty 0.50.0 で追加。
        QueriedAction = b'e',
    }
}

byte_enum! {
    /// 画像と配置を指すキー。表では送信の区分にあるが、どの動作でも使うので分けている（モジュールの説明）。
    pub enum ImageKey {
        /// `i`。画像の ID（0〜4294967295）。既定は 0。
        ImageId = b'i',
        /// `I`。画像の番号（0〜4294967295）。ID は端末が決める。既定は 0。
        ImageNumber = b'I',
        /// `p`。配置の ID（0〜4294967295）。既定は 0。kitty 0.19.3 で追加。
        PlacementId = b'p',
    }
}

byte_enum! {
    /// 画像の送信の区分のキー（`a=t`・`a=T`・`a=q`・`a=f`）。
    pub enum TransmissionKey {
        /// `f`。データの形式（[`Format`]）。既定は 32。
        Format = b'f',
        /// `t`。送り方（[`Medium`]）。既定は `d`。
        Medium = b't',
        /// `s`。画像の幅（画素）。既定は 0。
        Width = b's',
        /// `v`。画像の高さ（画素）。既定は 0。
        Height = b'v',
        /// `S`。ファイルから読む大きさ（バイト）。既定は 0。
        FileSize = b'S',
        /// `O`。ファイルから読み始める位置（バイト）。既定は 0。
        FileOffset = b'O',
        /// `o`。データの圧縮（[`Compression`]）。既定は圧縮なし。
        Compression = b'o',
        /// `m`。分割したデータの続きがあるか（[`More`]）。既定は 0。
        More = b'm',
        /// `N`。使い方の手がかり（ビットの集まり。[`USAGE_HINT_TRANSIENT`]）。既定は 0。
        UsageHints = b'N',
    }
}

byte_enum! {
    /// 表示の区分のキー（`a=T`・`a=p`）。
    pub enum DisplayKey {
        /// `x`。画像のうち表示する部分の左端（画素）。既定は 0。
        SourceLeft = b'x',
        /// `y`。画像のうち表示する部分の上端（画素）。既定は 0。
        SourceTop = b'y',
        /// `w`。画像のうち表示する部分の幅（画素）。既定は 0（全部）。
        SourceWidth = b'w',
        /// `h`。画像のうち表示する部分の高さ（画素）。既定は 0（全部）。
        SourceHeight = b'h',
        /// `X`。最初のセルの中で表示を始める横の位置（画素）。既定は 0。
        CellOffsetX = b'X',
        /// `Y`。最初のセルの中で表示を始める縦の位置（画素）。既定は 0。
        CellOffsetY = b'Y',
        /// `c`。表示に使う列の数。既定は 0。
        Columns = b'c',
        /// `r`。表示に使う行の数。既定は 0。
        Rows = b'r',
        /// `C`。カーソルの動かし方（[`CursorMovement`]）。既定は 0。
        CursorMovement = b'C',
        /// `U`。配置の種類（[`PlacementKind`]）。既定は 0。
        PlacementKind = b'U',
        /// `z`。重なりの順（32 ビットの符号つきの数。[`BELOW_BACKGROUND_Z_INDEX`]）。既定は 0。
        ZIndex = b'z',
        /// `P`。相対の配置の親の画像の ID。既定は 0。kitty 0.31.0 で追加。
        ParentImageId = b'P',
        /// `Q`。相対の配置の親の配置の ID。既定は 0。kitty 0.31.0 で追加。
        ParentPlacementId = b'Q',
        /// `H`。相対の配置の横のずれ（セル、32 ビットの符号つきの数）。既定は 0。kitty 0.31.0 で追加。
        HorizontalOffset = b'H',
        /// `V`。相対の配置の縦のずれ（セル、32 ビットの符号つきの数）。既定は 0。kitty 0.31.0 で追加。
        VerticalOffset = b'V',
    }
}

byte_enum! {
    /// コマの読み込みの区分のキー（`a=f`）。
    pub enum FrameKey {
        /// `x`。コマのデータを書く場所の左端（画素）。既定は 0。
        Left = b'x',
        /// `y`。コマのデータを書く場所の上端（画素）。既定は 0。
        Top = b'y',
        /// `c`。新しいコマの元にするコマ（1 始まり）。既定は 0（透明な黒）。
        BaseFrame = b'c',
        /// `r`。書き換えるコマ（1 始まり）。既定は 0（新しいコマを作る）。
        EditedFrame = b'r',
        /// `z`。次のコマまでの間隔（ミリ秒、32 ビットの符号つきの数）。0 は無視、負は間を空けない。既定は 0。
        Gap = b'z',
        /// `X`。画素の合わせ方（[`CompositionMode`]）。既定は 0。
        CompositionMode = b'X',
        /// `Y`。データの無い画素の背景色（32 ビットの RGBA）。既定は 0。
        BackgroundColour = b'Y',
    }
}

byte_enum! {
    /// コマの合成の区分のキー（`a=c`）。
    pub enum CompositionKey {
        /// `c`。書き換えるコマ（1 始まり）。既定は 0。
        DestinationFrame = b'c',
        /// `r`。重ねるデータを持つコマ（1 始まり）。既定は 0。
        SourceFrame = b'r',
        /// `x`。書き換える四角の左端（画素）。既定は 0。
        DestinationLeft = b'x',
        /// `y`。書き換える四角の上端（画素）。既定は 0。
        DestinationTop = b'y',
        /// `w`。四角の幅（画素）。既定は 0（全部）。
        Width = b'w',
        /// `h`。四角の高さ（画素）。既定は 0（全部）。
        Height = b'h',
        /// `X`。重ねる四角の左端（画素）。既定は 0。
        SourceLeft = b'X',
        /// `Y`。重ねる四角の上端（画素）。既定は 0。
        SourceTop = b'Y',
        /// `C`。画素の合わせ方（[`CompositionMode`]）。既定は 0。
        CompositionMode = b'C',
    }
}

byte_enum! {
    /// アニメーションの操作の区分のキー（`a=a`）。
    pub enum AnimationKey {
        /// `s`。再生の状態（[`AnimationState`]）。既定は 0。
        State = b's',
        /// `r`。変えるコマ（1 始まり）。既定は 0。
        Frame = b'r',
        /// `z`。次のコマまでの間隔（ミリ秒、32 ビットの符号つきの数）。0 は無視、負は間を空けない。既定は 0。
        Gap = b'z',
        /// `c`。今のコマにするコマ（1 始まり）。既定は 0。
        CurrentFrame = b'c',
        /// `v`。繰り返す回数（[`INFINITE_LOOPS`]）。既定は 0。
        Loops = b'v',
    }
}

byte_enum! {
    /// 削除の区分のキー（`a=d`）。表の削除の区分は `d` だけで、`x`・`y`・`z` の意味は `d` の値ごとに本文が決める。
    pub enum DeleteKey {
        /// `d`。消すもの（[`Delete`]）。既定は `a`。
        Target = b'd',
        /// `x`。`d=p`・`d=q` ではセルの列、`d=x` では列（どれも 1 始まり）。`d=r` では消す ID の範囲の下限。
        X = b'x',
        /// `y`。`d=p`・`d=q` ではセルの行、`d=y` では行（どれも 1 始まり）。`d=r` では消す ID の範囲の上限。
        Y = b'y',
        /// `z`。`d=q`・`d=z` で合わせる重なりの順（32 ビットの符号つきの数）。
        Z = b'z',
    }
}

byte_enum! {
    /// `a` の値。動作。
    #[derive(Default)]
    pub enum Action {
        /// `t`。データを送るだけ。
        #[default]
        Transmit = b't',
        /// `T`。データを送って表示する。
        TransmitAndDisplay = b'T',
        /// `q`。端末が読み込めるかを問い合わせる（画像は持たない）。
        Query = b'q',
        /// `p`。送ってある画像を表示する。
        Put = b'p',
        /// `d`。消す。
        Delete = b'd',
        /// `f`。アニメーションのコマのデータを送る。
        Frame = b'f',
        /// `a`。アニメーションを操作する。
        Animate = b'a',
        /// `c`。アニメーションのコマを合成する。
        Compose = b'c',
    }
}

number_enum! {
    /// `q` の値。返事を抑える。
    #[derive(Default)]
    pub enum Quiet {
        /// 0。成功も失敗も返事をする。
        #[default]
        ReportAll = 0,
        /// 1。成功（`OK`）の返事をしない。
        ReportFailures = 1,
        /// 2。失敗の返事もしない。
        ReportNothing = 2,
    }
}

impl Quiet {
    /// 結果が `result` の返事を抑えるか。
    pub const fn suppresses<T, E>(self, result: &Result<T, E>) -> bool {
        match self {
            Self::ReportAll => false,
            Self::ReportFailures => result.is_ok(),
            Self::ReportNothing => true,
        }
    }
}

/// APC の本体（`ESC _` の後から ST の前まで）を、制御データと、区切り（[`CONTROL_DATA_END`]）の後のデータに分ける。
/// 区切りが無ければ、全体を制御データとして扱い、データは `None` になる。データは base64 のまま。
///
/// [`APC_IDENTIFIER`] で始まらなければ、kitty graphics の命令ではないので `None`。
pub fn split_command(body: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    let command = body.strip_prefix(&[APC_IDENTIFIER])?;
    let mut parts = command.splitn(2, |&byte| byte == CONTROL_DATA_END);
    Some((parts.next().unwrap_or_default(), parts.next()))
}

/// 制御データの項目を、キーの字と値に分けて、書いてある順に返す。
///
/// `キー=値` の形でない項目（空の項目も含む）は、`Err` にそのまま入れて返す。その扱いは仕様に無いので、呼ぶ側が決める。
/// 制御データが空なら、空の項目が 1 つある。
pub fn control_items(
    control: &[u8],
) -> impl DoubleEndedIterator<Item = Result<(u8, &[u8]), &[u8]>> {
    control
        .split(|&byte| byte == KEY_SEPARATOR)
        .map(|item| match item {
            [key, KEY_VALUE_SEPARATOR, value @ ..] => Ok((*key, value)),
            _ => Err(item),
        })
}

/// 制御データの値。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlValue {
    /// 1 字（[`Action`] など）。
    Letter(u8),

    /// 数。符号のある 32 ビットの整数か、符号の無い 32 ビットの整数に収める。
    Number(i64),
}

/// 命令 1 つ（`ESC _ G キー=値,… ; データ ESC \`）を書く。
///
/// `control` は、キーの字（[`GeneralKey`] など）と値で、渡した順に書く。`data` は base64 にして書く。空なら、区切りごと
/// 書かない。大きいデータは、`m`（[`More`]）を使って呼ぶ側が分ける。
pub fn write_command(
    out: &mut impl Extend<u8>,
    control: impl IntoIterator<Item = (u8, ControlValue)>,
    data: &[u8],
) {
    write_graphics(out, control, |out| {
        if !data.is_empty() {
            out.extend([CONTROL_DATA_END]);
            write_base64(out, data);
        }
    });
}

/// 制御データと、`payload` が書くもの（区切りを含む）を APC で囲む。
fn write_graphics<O: Extend<u8>>(
    out: &mut O,
    control: impl IntoIterator<Item = (u8, ControlValue)>,
    payload: impl FnOnce(&mut O),
) {
    C1::Apc.write(out);
    out.extend([APC_IDENTIFIER]);
    for (i, (key, value)) in control.into_iter().enumerate() {
        if i > 0 {
            out.extend([KEY_SEPARATOR]);
        }
        out.extend([key, KEY_VALUE_SEPARATOR]);
        match value {
            ControlValue::Letter(letter) => out.extend([letter]),
            ControlValue::Number(number) => {
                if number < 0 {
                    out.extend(*b"-");
                }
                write_decimal(out, number.unsigned_abs());
            }
        }
    }
    payload(out);
    C1::St.write(out);
}

/// 命令への返事（`ESC _ G i=…,I=…,p=… ; 本文 ESC \`）。
///
/// 機能の問い合わせ（`a=q` に `e` を付けたもの）への成功の返事は、[`write_feature_reply`] が書く。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reply<'a> {
    /// `i`。画像の ID。命令が番号（`I`）で画像を指したときは、端末が決めた ID。
    pub image_id: Option<NonZeroU32>,

    /// `I`。命令に書かれた画像の番号。
    pub image_number: Option<NonZeroU32>,

    /// `p`。命令に書かれた配置の ID。
    pub placement_id: Option<NonZeroU32>,

    /// 命令の結果。
    pub result: Result<(), Failure<'a>>,
}

/// 失敗の返事の本文（`ECODE:message`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Failure<'a> {
    /// 誤りの符号（`ENOENT` など）。
    pub code: &'a str,

    /// 説明。印字できる ASCII の字と空白だけにする。
    pub message: &'a str,
}

impl WriteSequence for Reply<'_> {
    fn write(&self, out: &mut impl Extend<u8>) {
        let keys = [
            (ImageKey::ImageId, self.image_id),
            (ImageKey::ImageNumber, self.image_number),
            (ImageKey::PlacementId, self.placement_id),
        ];
        let control = keys.into_iter().filter_map(|(key, value)| {
            let value = ControlValue::Number(value?.get().into());
            Some((key.into(), value))
        });
        write_graphics(out, control, |out| {
            out.extend([CONTROL_DATA_END]);
            match self.result {
                Ok(()) => out.extend(OK.iter().copied()),
                Err(Failure { code, message }) => {
                    out.extend(code.bytes());
                    out.extend([ERROR_SEPARATOR]);
                    out.extend(message.bytes());
                }
            }
        });
    }
}

/// 機能の問い合わせ（`a=q` に `e` を付けたもの）で、対応しているかを確かめるキー。`e` に書いた動作のものとして読む。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FeatureKey {
    /// `p`。配置の ID。
    PlacementId,

    /// 画像の送信のキー。[`TransmissionKey::More`] は、問い合わせの対象にならない。
    Transmission(TransmissionKey),

    /// 表示のキー。
    Display(DisplayKey),

    /// コマの読み込みのキー。
    Frame(FrameKey),

    /// コマの合成のキー。
    Composition(CompositionKey),

    /// アニメーションの操作のキー。
    Animation(AnimationKey),

    /// 削除のキー。
    Delete(DeleteKey),
}

impl FeatureKey {
    /// キーの字 `key` を、動作 `action` のキーとして読む。その動作が使わない字と、問い合わせの対象にならないキー
    /// （`a`・`q`・`e`・`i`・`I`・`m`）なら `None`。
    pub fn new(action: Action, key: u8) -> Option<Self> {
        if key == u8::from(ImageKey::PlacementId) {
            return Some(Self::PlacementId);
        }
        let transmission = || {
            TransmissionKey::try_from(key)
                .ok()
                .filter(|&key| key != TransmissionKey::More)
                .map(Self::Transmission)
        };
        let display = || DisplayKey::try_from(key).ok().map(Self::Display);
        match action {
            Action::Transmit | Action::Query => transmission(),
            Action::TransmitAndDisplay => transmission().or_else(display),
            Action::Put => display(),
            Action::Frame => {
                transmission().or_else(|| FrameKey::try_from(key).ok().map(Self::Frame))
            }
            Action::Compose => CompositionKey::try_from(key).ok().map(Self::Composition),
            Action::Animate => AnimationKey::try_from(key).ok().map(Self::Animation),
            Action::Delete => DeleteKey::try_from(key).ok().map(Self::Delete),
        }
    }

    /// キーを省いたときの値。省くことが値の意味を持つ `o`（圧縮なし）では `None`。
    fn default_value(self) -> Option<ControlValue> {
        Some(match self {
            Self::Transmission(TransmissionKey::Compression) => return None,
            Self::Transmission(TransmissionKey::Medium) => {
                ControlValue::Letter(Medium::default().into())
            }
            Self::Transmission(TransmissionKey::Format) => {
                ControlValue::Number(u32::from(Format::default()).into())
            }
            Self::Delete(DeleteKey::Target) => ControlValue::Letter(Delete::default().into()),
            Self::PlacementId
            | Self::Transmission(
                TransmissionKey::Width
                | TransmissionKey::Height
                | TransmissionKey::FileSize
                | TransmissionKey::FileOffset
                | TransmissionKey::More
                | TransmissionKey::UsageHints,
            )
            | Self::Display(_)
            | Self::Frame(_)
            | Self::Composition(_)
            | Self::Animation(_)
            | Self::Delete(DeleteKey::X | DeleteKey::Y | DeleteKey::Z) => ControlValue::Number(0),
        })
    }
}

/// 機能の問い合わせへの返事（`ESC _ G i=…,e=…,キー=値,… ; OK ESC \`）を書く。
///
/// `action` は `e` に書かれた動作で、端末が対応しないなら `None`。そのときは `e` もほかのキーも書かない。`items` は、
/// 問い合わせのキーの字と値。`supported` は、そのキーと値に端末が対応するなら、値を読んで返す。対応するかは端末が決める。
///
/// 問い合わせの対象にならないキーと、省いたときと同じ値のキーは書かない。
pub fn write_feature_reply<'a>(
    out: &mut impl Extend<u8>,
    image_id: NonZeroU32,
    action: Option<Action>,
    items: impl IntoIterator<Item = (u8, &'a [u8])>,
    mut supported: impl FnMut(FeatureKey, &'a [u8]) -> Option<ControlValue>,
) {
    let id = (
        ImageKey::ImageId.into(),
        ControlValue::Number(image_id.get().into()),
    );
    let queried = action.map(|action| {
        (
            GeneralKey::QueriedAction.into(),
            ControlValue::Letter(action.into()),
        )
    });
    let keys = items.into_iter().filter_map(|(byte, value)| {
        let key = FeatureKey::new(action?, byte)?;
        let value = supported(key, value)?;
        (key.default_value() != Some(value)).then_some((byte, value))
    });
    write_graphics(
        out,
        core::iter::once(id).chain(queried).chain(keys),
        |out| {
            out.extend([CONTROL_DATA_END]);
            out.extend(OK.iter().copied());
        },
    );
}

number_enum! {
    /// `f` の値。データの形式。
    #[derive(Default)]
    pub enum Format {
        /// 8。1 画素 1 バイトのパレットの番号。不透明。kitty 0.50.0 で追加。
        Palette = 8,
        /// 16。1 画素 2 バイト（パレットの番号と不透明度）。kitty 0.50.0 で追加。
        PaletteAlpha = 16,
        /// 24。1 画素 3 バイトの RGB。
        Rgb = 24,
        /// 32。1 画素 4 バイトの RGBA。
        #[default]
        Rgba = 32,
        /// 100。PNG。幅と高さは PNG のデータから読む。
        Png = 100,
    }
}

byte_enum! {
    /// `t` の値。送り方。
    #[derive(Default)]
    pub enum Medium {
        /// `d`。命令の中に直接書く。
        #[default]
        Direct = b'd',
        /// `f`。ファイル。
        File = b'f',
        /// `t`。一時ファイル（端末が読んだあと消す）。
        TemporaryFile = b't',
        /// `s`。共有メモリ。
        SharedMemory = b's',
    }
}

byte_enum! {
    /// `o` の値。データの圧縮（base64 にする前にかける）。
    pub enum Compression {
        /// `z`。zlib（RFC 1950）の deflate。
        Zlib = b'z',
    }
}

number_enum! {
    /// `m` の値。分割したデータの続きがあるか。
    #[derive(Default)]
    pub enum More {
        /// 0。最後の塊。
        #[default]
        Last = 0,
        /// 1。続きの塊がある。
        Remaining = 1,
    }
}

number_enum! {
    /// 表示の `C` の値。カーソルの動かし方。
    #[derive(Default)]
    pub enum CursorMovement {
        /// 0。画像の後ろへ動かす。
        #[default]
        Move = 0,
        /// 1。動かさない。kitty 0.20.0 で追加。
        Stay = 1,
    }
}

number_enum! {
    /// `U` の値。配置の種類。
    #[derive(Default)]
    pub enum PlacementKind {
        /// 0。画面に置く。
        #[default]
        Normal = 0,
        /// 1。画面に置かず、Unicode placeholder（[`PLACEHOLDER`]）が引く仮の配置にする。kitty 0.28.0 で追加。
        Virtual = 1,
    }
}

number_enum! {
    /// コマの読み込みの `X` と、コマの合成の `C` の値。画素の合わせ方。
    #[derive(Default)]
    pub enum CompositionMode {
        /// 0。アルファで合成する。
        #[default]
        AlphaBlend = 0,
        /// 1。上書きする。
        Overwrite = 1,
    }
}

number_enum! {
    /// アニメーションの操作の `s` の値。再生の状態。
    pub enum AnimationState {
        /// 1。止める。
        Stop = 1,
        /// 2。動かすが、新しいコマを待つ。
        Loading = 2,
        /// 3。動かす。
        Run = 3,
    }
}

byte_enum! {
    /// `d` の値の種類（小文字）。大文字か小文字か（データも捨てるか）は [`Delete`] が持つ。
    #[derive(Default)]
    pub enum DeleteTarget {
        /// `a`。画面に見えている配置すべて。
        #[default]
        All = b'a',
        /// `i`。`i` の ID の画像（`p` があればその配置）。
        Image = b'i',
        /// `n`。`I` の番号の、いちばん新しい画像（`p` があればその配置）。
        Number = b'n',
        /// `c`。カーソルのセルにかかる配置。
        Cursor = b'c',
        /// `f`。アニメーションのコマ（[`delete_frames`]）。
        Frames = b'f',
        /// `p`。`x`・`y` のセルにかかる配置。
        Cell = b'p',
        /// `q`。`x`・`y` のセルにかかり、重なりの順が `z` の配置。
        CellZIndex = b'q',
        /// `r`。ID が `x` 以上 `y` 以下の画像。
        IdRange = b'r',
        /// `x`。`x` の列にかかる配置。
        Column = b'x',
        /// `y`。`y` の行にかかる配置。
        Row = b'y',
        /// `z`。重なりの順が `z` の配置。
        ZIndex = b'z',
    }
}

/// `d` の値。消すものと、データも捨てるか。小文字は配置だけを消し、大文字はほかから使われていない画像
/// （`d=F` ではコマ）のデータも捨てる。既定は `a`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Delete {
    /// 消すものの種類。
    pub target: DeleteTarget,
    /// データも捨てるか（大文字）。
    pub free: bool,
}

impl From<Delete> for u8 {
    fn from(delete: Delete) -> Self {
        let byte = u8::from(delete.target);
        if delete.free {
            byte.to_ascii_uppercase()
        } else {
            byte
        }
    }
}

impl TryFrom<u8> for Delete {
    type Error = u8;

    fn try_from(byte: u8) -> Result<Self, Self::Error> {
        if !byte.is_ascii_alphabetic() {
            return Err(byte);
        }
        let target = DeleteTarget::try_from(byte.to_ascii_lowercase()).map_err(|_| byte)?;
        Ok(Self {
            target,
            free: byte.is_ascii_uppercase(),
        })
    }
}

/// 命令が指す画像。`i` か `I` のどちらか片方で指す。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageReference {
    /// `i`。画像の ID。
    Id(u32),

    /// `I`。画像の番号。その番号の、いちばん新しい画像を指す。
    Number(u32),
}

/// 画像を指していない命令の誤り。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageReferenceError {
    /// `i` と `I` の両方がある。
    Both,

    /// `i` も `I` も無い。
    Missing,
}

impl ImageReference {
    /// `i` の値 `id` と `I` の値 `number` から読む。0 は、キーが無いのと同じ。
    pub fn new(id: u32, number: u32) -> Result<Self, ImageReferenceError> {
        match (id, number) {
            (0, 0) => Err(ImageReferenceError::Missing),
            (id, 0) => Ok(Self::Id(id)),
            (0, number) => Ok(Self::Number(number)),
            (_, _) => Err(ImageReferenceError::Both),
        }
    }
}

/// アニメーションのコマを消す（`d=f`・`d=F`）。`id` は `i`、`number` は `I` の値（無ければ 0）、`free` は大文字か。
///
/// 仕様は「アニメーションのコマを消す」とだけ書き、どのコマを消すか、コマが残らない画像をどうするかを決めていない。
/// それは、画像と `free` を受け取る `delete` が決める。画像を指していなければ、`delete` を呼ばずに誤りを返す。
pub fn delete_frames<T>(
    id: u32,
    number: u32,
    free: bool,
    delete: impl FnOnce(ImageReference, bool) -> T,
) -> Result<T, ImageReferenceError> {
    ImageReference::new(id, number).map(|image| delete(image, free))
}

/// Unicode placeholder の行・列・画像の ID の上位 8 ビットを表す結合文字（kitty の `rowcolumn-diacritics.txt`）。
/// 並びの位置が番号で、字の小さい順に並んでいる。
pub const ROW_COLUMN_DIACRITICS: [char; 297] = [
    '\u{0305}',
    '\u{030D}',
    '\u{030E}',
    '\u{0310}',
    '\u{0312}',
    '\u{033D}',
    '\u{033E}',
    '\u{033F}',
    '\u{0346}',
    '\u{034A}',
    '\u{034B}',
    '\u{034C}',
    '\u{0350}',
    '\u{0351}',
    '\u{0352}',
    '\u{0357}',
    '\u{035B}',
    '\u{0363}',
    '\u{0364}',
    '\u{0365}',
    '\u{0366}',
    '\u{0367}',
    '\u{0368}',
    '\u{0369}',
    '\u{036A}',
    '\u{036B}',
    '\u{036C}',
    '\u{036D}',
    '\u{036E}',
    '\u{036F}',
    '\u{0483}',
    '\u{0484}',
    '\u{0485}',
    '\u{0486}',
    '\u{0487}',
    '\u{0592}',
    '\u{0593}',
    '\u{0594}',
    '\u{0595}',
    '\u{0597}',
    '\u{0598}',
    '\u{0599}',
    '\u{059C}',
    '\u{059D}',
    '\u{059E}',
    '\u{059F}',
    '\u{05A0}',
    '\u{05A1}',
    '\u{05A8}',
    '\u{05A9}',
    '\u{05AB}',
    '\u{05AC}',
    '\u{05AF}',
    '\u{05C4}',
    '\u{0610}',
    '\u{0611}',
    '\u{0612}',
    '\u{0613}',
    '\u{0614}',
    '\u{0615}',
    '\u{0616}',
    '\u{0617}',
    '\u{0657}',
    '\u{0658}',
    '\u{0659}',
    '\u{065A}',
    '\u{065B}',
    '\u{065D}',
    '\u{065E}',
    '\u{06D6}',
    '\u{06D7}',
    '\u{06D8}',
    '\u{06D9}',
    '\u{06DA}',
    '\u{06DB}',
    '\u{06DC}',
    '\u{06DF}',
    '\u{06E0}',
    '\u{06E1}',
    '\u{06E2}',
    '\u{06E4}',
    '\u{06E7}',
    '\u{06E8}',
    '\u{06EB}',
    '\u{06EC}',
    '\u{0730}',
    '\u{0732}',
    '\u{0733}',
    '\u{0735}',
    '\u{0736}',
    '\u{073A}',
    '\u{073D}',
    '\u{073F}',
    '\u{0740}',
    '\u{0741}',
    '\u{0743}',
    '\u{0745}',
    '\u{0747}',
    '\u{0749}',
    '\u{074A}',
    '\u{07EB}',
    '\u{07EC}',
    '\u{07ED}',
    '\u{07EE}',
    '\u{07EF}',
    '\u{07F0}',
    '\u{07F1}',
    '\u{07F3}',
    '\u{0816}',
    '\u{0817}',
    '\u{0818}',
    '\u{0819}',
    '\u{081B}',
    '\u{081C}',
    '\u{081D}',
    '\u{081E}',
    '\u{081F}',
    '\u{0820}',
    '\u{0821}',
    '\u{0822}',
    '\u{0823}',
    '\u{0825}',
    '\u{0826}',
    '\u{0827}',
    '\u{0829}',
    '\u{082A}',
    '\u{082B}',
    '\u{082C}',
    '\u{082D}',
    '\u{0951}',
    '\u{0953}',
    '\u{0954}',
    '\u{0F82}',
    '\u{0F83}',
    '\u{0F86}',
    '\u{0F87}',
    '\u{135D}',
    '\u{135E}',
    '\u{135F}',
    '\u{17DD}',
    '\u{193A}',
    '\u{1A17}',
    '\u{1A75}',
    '\u{1A76}',
    '\u{1A77}',
    '\u{1A78}',
    '\u{1A79}',
    '\u{1A7A}',
    '\u{1A7B}',
    '\u{1A7C}',
    '\u{1B6B}',
    '\u{1B6D}',
    '\u{1B6E}',
    '\u{1B6F}',
    '\u{1B70}',
    '\u{1B71}',
    '\u{1B72}',
    '\u{1B73}',
    '\u{1CD0}',
    '\u{1CD1}',
    '\u{1CD2}',
    '\u{1CDA}',
    '\u{1CDB}',
    '\u{1CE0}',
    '\u{1DC0}',
    '\u{1DC1}',
    '\u{1DC3}',
    '\u{1DC4}',
    '\u{1DC5}',
    '\u{1DC6}',
    '\u{1DC7}',
    '\u{1DC8}',
    '\u{1DC9}',
    '\u{1DCB}',
    '\u{1DCC}',
    '\u{1DD1}',
    '\u{1DD2}',
    '\u{1DD3}',
    '\u{1DD4}',
    '\u{1DD5}',
    '\u{1DD6}',
    '\u{1DD7}',
    '\u{1DD8}',
    '\u{1DD9}',
    '\u{1DDA}',
    '\u{1DDB}',
    '\u{1DDC}',
    '\u{1DDD}',
    '\u{1DDE}',
    '\u{1DDF}',
    '\u{1DE0}',
    '\u{1DE1}',
    '\u{1DE2}',
    '\u{1DE3}',
    '\u{1DE4}',
    '\u{1DE5}',
    '\u{1DE6}',
    '\u{1DFE}',
    '\u{20D0}',
    '\u{20D1}',
    '\u{20D4}',
    '\u{20D5}',
    '\u{20D6}',
    '\u{20D7}',
    '\u{20DB}',
    '\u{20DC}',
    '\u{20E1}',
    '\u{20E7}',
    '\u{20E9}',
    '\u{20F0}',
    '\u{2CEF}',
    '\u{2CF0}',
    '\u{2CF1}',
    '\u{2DE0}',
    '\u{2DE1}',
    '\u{2DE2}',
    '\u{2DE3}',
    '\u{2DE4}',
    '\u{2DE5}',
    '\u{2DE6}',
    '\u{2DE7}',
    '\u{2DE8}',
    '\u{2DE9}',
    '\u{2DEA}',
    '\u{2DEB}',
    '\u{2DEC}',
    '\u{2DED}',
    '\u{2DEE}',
    '\u{2DEF}',
    '\u{2DF0}',
    '\u{2DF1}',
    '\u{2DF2}',
    '\u{2DF3}',
    '\u{2DF4}',
    '\u{2DF5}',
    '\u{2DF6}',
    '\u{2DF7}',
    '\u{2DF8}',
    '\u{2DF9}',
    '\u{2DFA}',
    '\u{2DFB}',
    '\u{2DFC}',
    '\u{2DFD}',
    '\u{2DFE}',
    '\u{2DFF}',
    '\u{A66F}',
    '\u{A67C}',
    '\u{A67D}',
    '\u{A6F0}',
    '\u{A6F1}',
    '\u{A8E0}',
    '\u{A8E1}',
    '\u{A8E2}',
    '\u{A8E3}',
    '\u{A8E4}',
    '\u{A8E5}',
    '\u{A8E6}',
    '\u{A8E7}',
    '\u{A8E8}',
    '\u{A8E9}',
    '\u{A8EA}',
    '\u{A8EB}',
    '\u{A8EC}',
    '\u{A8ED}',
    '\u{A8EE}',
    '\u{A8EF}',
    '\u{A8F0}',
    '\u{A8F1}',
    '\u{AAB0}',
    '\u{AAB2}',
    '\u{AAB3}',
    '\u{AAB7}',
    '\u{AAB8}',
    '\u{AABE}',
    '\u{AABF}',
    '\u{AAC1}',
    '\u{FE20}',
    '\u{FE21}',
    '\u{FE22}',
    '\u{FE23}',
    '\u{FE24}',
    '\u{FE25}',
    '\u{FE26}',
    '\u{10A0F}',
    '\u{10A38}',
    '\u{1D185}',
    '\u{1D186}',
    '\u{1D187}',
    '\u{1D188}',
    '\u{1D189}',
    '\u{1D1AA}',
    '\u{1D1AB}',
    '\u{1D1AC}',
    '\u{1D1AD}',
    '\u{1D242}',
    '\u{1D243}',
    '\u{1D244}',
];

/// 番号に当たる結合文字。表の外なら `None`。
pub const fn diacritic(number: u32) -> Option<char> {
    if (number as usize) < ROW_COLUMN_DIACRITICS.len() {
        Some(ROW_COLUMN_DIACRITICS[number as usize])
    } else {
        None
    }
}

/// 結合文字に当たる番号。表に無い字なら `None`。
pub const fn diacritic_number(c: char) -> Option<u32> {
    // 表は字の小さい順なので、二分探索で引く。
    let (mut low, mut high) = (0, ROW_COLUMN_DIACRITICS.len());
    while low < high {
        let mid = (low + high) / 2;
        let d = ROW_COLUMN_DIACRITICS[mid] as u32;
        if d == c as u32 {
            return Some(mid as u32);
        }
        if d < c as u32 {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    None
}

/// Unicode placeholder のセル 1 つに書かれている値。省かれた値は `None`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceholderCell {
    /// 前景色が表す、画像の ID の下位の桁（256 色なら 8 ビット、24 ビット色なら 24 ビット）。
    pub foreground: u32,

    /// 下線の色が表す、配置の ID。色が無ければ 0。
    pub underline: u32,

    /// 1 つ目の結合文字が表す、画像の中の行。
    pub row: Option<u32>,

    /// 2 つ目の結合文字が表す、画像の中の列。
    pub column: Option<u32>,

    /// 3 つ目の結合文字が表す、画像の ID の上位 8 ビット。
    pub image_id_high: Option<u32>,
}

/// 省かれた値も決まった Unicode placeholder。値の意味は [`PlaceholderCell`] と同じ。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placeholder {
    /// 画像の ID の下位の桁。
    pub foreground: u32,

    /// 配置の ID。
    pub underline: u32,

    /// 画像の中の行。
    pub row: u32,

    /// 画像の中の列。
    pub column: u32,

    /// 画像の ID の上位 8 ビット。
    pub image_id_high: u32,
}

impl Placeholder {
    /// 画像の ID。
    pub const fn image_id(self) -> u32 {
        self.image_id_high << 24 | self.foreground
    }
}

impl PlaceholderCell {
    /// 省かれた値を、左隣のセルから決める。`left` は、左隣が placeholder のときの、決まった値。
    ///
    /// 仕様の 3 つの規則で決まらない値だけを、その値の `infer_*` で決める。仕様は、そのとき端末がほかの推測を
    /// してもよいとする。
    pub fn resolve(
        self,
        left: Option<Placeholder>,
        infer_row: impl FnOnce() -> u32,
        infer_column: impl FnOnce() -> u32,
        infer_image_id_high: impl FnOnce() -> u32,
    ) -> Placeholder {
        let left =
            left.filter(|l| (l.foreground, l.underline) == (self.foreground, self.underline));
        let (row, column, image_id_high) = match (self.row, self.column, self.image_id_high, left) {
            (None, None, None, Some(l)) => {
                (Some(l.row), l.column.checked_add(1), Some(l.image_id_high))
            }

            (Some(row), None, None, Some(l)) if row == l.row => {
                (Some(row), l.column.checked_add(1), Some(l.image_id_high))
            }
            (Some(row), Some(column), None, Some(l))
                if row == l.row && Some(column) == l.column.checked_add(1) =>
            {
                (Some(row), Some(column), Some(l.image_id_high))
            }
            (row, column, image_id_high, _) => (row, column, image_id_high),
        };
        Placeholder {
            foreground: self.foreground,
            underline: self.underline,
            row: row.unwrap_or_else(infer_row),
            column: column.unwrap_or_else(infer_column),
            image_id_high: image_id_high.unwrap_or_else(infer_image_id_high),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{bytes_of, check_numbers};

    #[test]
    fn commands_are_written() {
        let action = (GeneralKey::Action.into(), ControlValue::Letter(b'p'));
        let z = (DisplayKey::ZIndex.into(), ControlValue::Number(-3));
        for (control, data, expected) in [
            (&[action, z][..], &b""[..], &b"\x1b_Ga=p,z=-3\x1b\\"[..]),
            (&[action], b"a", b"\x1b_Ga=p;YQ==\x1b\\"),
        ] {
            assert_eq!(
                crate::test_support::written(|out| {
                    write_command(out, control.iter().copied(), data)
                }),
                expected
            );
        }
    }

    #[test]
    fn commands_are_split() {
        let empty: &[u8] = b"";
        assert_eq!(split_command(b""), None);
        assert_eq!(split_command(b"Xa=t;AAAA"), None);
        assert_eq!(split_command(b"G"), Some((empty, None)));
        assert_eq!(split_command(b"Ga=p"), Some((&b"a=p"[..], None)));
        assert_eq!(split_command(b"Ga=t;"), Some((&b"a=t"[..], Some(empty))));
        // 分けるのは最初の区切りだけ
        assert_eq!(
            split_command(b"Ga=T;iVBO;RW0="),
            Some((&b"a=T"[..], Some(&b"iVBO;RW0="[..])))
        );
    }

    #[test]
    fn control_data_is_split_into_keys_and_values() {
        let empty: &[u8] = b"";
        assert!(control_items(b"a=T,z=-1,i=,o=a=b").eq([
            Ok((b'a', &b"T"[..])),
            Ok((b'z', b"-1")),
            Ok((b'i', empty)),
            Ok((b'o', b"a=b")),
        ]));
        assert!(control_items(b"a,ab=c,,=d").eq([
            Err(&b"a"[..]),
            Err(b"ab=c"),
            Err(empty),
            Err(b"=d"),
        ]));
        assert!(control_items(b"").eq([Err(empty)]));
    }

    /// 字の集合を作る関数。
    type Group = fn() -> [bool; 256];

    fn set(bytes: &[u8]) -> [bool; 256] {
        let mut s = [false; 256];
        for &b in bytes {
            assert!(!s[b as usize], "duplicate {}", b as char);
            s[b as usize] = true;
        }
        s
    }

    const GENERAL: &[u8] = b"aqe";
    const IMAGE: &[u8] = b"iIp";
    const TRANSMISSION: &[u8] = b"ftsvSOomN";
    const DISPLAY: &[u8] = b"xywhXYcrCUzPQHV";
    const FRAME: &[u8] = b"xycrzXY";
    const COMPOSITION: &[u8] = b"crxywhXYC";
    const ANIMATION: &[u8] = b"srzcv";
    const DELETE: &[u8] = b"dxyz";

    fn general() -> [bool; 256] {
        bytes_of::<GeneralKey>()
    }
    fn image() -> [bool; 256] {
        bytes_of::<ImageKey>()
    }
    fn transmission() -> [bool; 256] {
        bytes_of::<TransmissionKey>()
    }
    fn display() -> [bool; 256] {
        bytes_of::<DisplayKey>()
    }
    fn frame() -> [bool; 256] {
        bytes_of::<FrameKey>()
    }
    fn composition() -> [bool; 256] {
        bytes_of::<CompositionKey>()
    }
    fn animation() -> [bool; 256] {
        bytes_of::<AnimationKey>()
    }
    fn delete() -> [bool; 256] {
        bytes_of::<DeleteKey>()
    }

    #[test]
    fn keys_match_the_fixed_lists() {
        assert_eq!(general(), set(GENERAL));
        assert_eq!(image(), set(IMAGE));
        assert_eq!(transmission(), set(TRANSMISSION));
        assert_eq!(display(), set(DISPLAY));
        assert_eq!(frame(), set(FRAME));
        assert_eq!(composition(), set(COMPOSITION));
        assert_eq!(animation(), set(ANIMATION));
        assert_eq!(delete(), set(DELETE));
    }

    #[test]
    fn keys_used_by_one_action_do_not_overlap() {
        // 動作ごとに使う区分（モジュールの説明の表）。
        let groups: &[(&[u8], &[Group])] = &[
            (b"tq", &[general, image, transmission]),
            (b"T", &[general, image, transmission, display]),
            (b"p", &[general, image, display]),
            (b"f", &[general, image, transmission, frame]),
            (b"c", &[general, image, composition]),
            (b"a", &[general, image, animation]),
            (b"d", &[general, image, delete]),
        ];
        let mut actions = [false; 256];
        for &(names, sets) in groups {
            for &name in names {
                assert!(Action::try_from(name).is_ok());
                actions[name as usize] = true;
            }
            let mut seen = [false; 256];
            for group in sets {
                for (b, &defined) in group().iter().enumerate() {
                    if defined {
                        assert!(!seen[b], "{} in a={:?}", b as u8 as char, names);
                        seen[b] = true;
                    }
                }
            }
        }
        // 8 種の動作がどれも一覧にある。
        assert_eq!(actions, bytes_of::<Action>());
    }

    #[test]
    fn image_keys_are_not_in_other_groups() {
        for &b in IMAGE {
            for group in [
                general,
                transmission,
                display,
                frame,
                composition,
                animation,
                delete,
            ] {
                assert!(!group()[b as usize], "{}", b as char);
            }
        }
    }

    #[test]
    fn same_key_means_different_things_by_context() {
        assert_eq!(DisplayKey::try_from(b'c'), Ok(DisplayKey::Columns));
        assert_eq!(FrameKey::try_from(b'c'), Ok(FrameKey::BaseFrame));
        assert_eq!(
            CompositionKey::try_from(b'c'),
            Ok(CompositionKey::DestinationFrame)
        );
        assert_eq!(AnimationKey::try_from(b'c'), Ok(AnimationKey::CurrentFrame));

        assert_eq!(DisplayKey::try_from(b'r'), Ok(DisplayKey::Rows));
        assert_eq!(FrameKey::try_from(b'r'), Ok(FrameKey::EditedFrame));
        assert_eq!(
            CompositionKey::try_from(b'r'),
            Ok(CompositionKey::SourceFrame)
        );
        assert_eq!(AnimationKey::try_from(b'r'), Ok(AnimationKey::Frame));

        assert_eq!(TransmissionKey::try_from(b's'), Ok(TransmissionKey::Width));
        assert_eq!(AnimationKey::try_from(b's'), Ok(AnimationKey::State));
        assert_eq!(TransmissionKey::try_from(b'v'), Ok(TransmissionKey::Height));
        assert_eq!(AnimationKey::try_from(b'v'), Ok(AnimationKey::Loops));

        assert_eq!(DisplayKey::try_from(b'x'), Ok(DisplayKey::SourceLeft));
        assert_eq!(FrameKey::try_from(b'x'), Ok(FrameKey::Left));
        assert_eq!(
            CompositionKey::try_from(b'x'),
            Ok(CompositionKey::DestinationLeft)
        );
        assert_eq!(DeleteKey::try_from(b'x'), Ok(DeleteKey::X));

        assert_eq!(DisplayKey::try_from(b'X'), Ok(DisplayKey::CellOffsetX));
        assert_eq!(FrameKey::try_from(b'X'), Ok(FrameKey::CompositionMode));
        assert_eq!(
            CompositionKey::try_from(b'X'),
            Ok(CompositionKey::SourceLeft)
        );
        assert_eq!(DisplayKey::try_from(b'Y'), Ok(DisplayKey::CellOffsetY));
        assert_eq!(FrameKey::try_from(b'Y'), Ok(FrameKey::BackgroundColour));

        assert_eq!(DisplayKey::try_from(b'C'), Ok(DisplayKey::CursorMovement));
        assert_eq!(
            CompositionKey::try_from(b'C'),
            Ok(CompositionKey::CompositionMode)
        );

        assert_eq!(DisplayKey::try_from(b'z'), Ok(DisplayKey::ZIndex));
        assert_eq!(FrameKey::try_from(b'z'), Ok(FrameKey::Gap));
        assert_eq!(AnimationKey::try_from(b'z'), Ok(AnimationKey::Gap));
        assert_eq!(DeleteKey::try_from(b'z'), Ok(DeleteKey::Z));

        // `q` は全体の区分の返事の抑え方で、`Q` は表示の区分の親の配置。
        assert_eq!(GeneralKey::try_from(b'q'), Ok(GeneralKey::Quiet));
        assert_eq!(
            DisplayKey::try_from(b'Q'),
            Ok(DisplayKey::ParentPlacementId)
        );
    }

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<Quiet>(&[0, 1, 2]);
        check_numbers::<Format>(&[8, 16, 24, 32, 100]);
        check_numbers::<More>(&[0, 1]);
        check_numbers::<CursorMovement>(&[0, 1]);
        check_numbers::<PlacementKind>(&[0, 1]);
        check_numbers::<CompositionMode>(&[0, 1]);
        check_numbers::<AnimationState>(&[1, 2, 3]);

        assert_eq!(u32::from(Format::Rgb), 24);
        assert_eq!(u32::from(Format::Rgba), 32);
        assert_eq!(u32::from(Format::Png), 100);
        assert_eq!(u32::from(Quiet::ReportFailures), 1);
        assert_eq!(u32::from(Quiet::ReportNothing), 2);
        assert_eq!(u32::from(AnimationState::Stop), 1);
        assert_eq!(u32::from(AnimationState::Loading), 2);
        assert_eq!(u32::from(AnimationState::Run), 3);
        assert_eq!(INFINITE_LOOPS, 1);
        assert_eq!(USAGE_HINT_TRANSIENT, 1);
        assert_eq!(BELOW_BACKGROUND_Z_INDEX, i32::MIN / 2);
    }

    #[test]
    fn letters_match_the_fixed_lists() {
        assert_eq!(bytes_of::<Action>(), set(b"tTqpdfac"));
        assert_eq!(bytes_of::<Medium>(), set(b"dfts"));
        assert_eq!(bytes_of::<Compression>(), set(b"z"));
        assert_eq!(bytes_of::<DeleteTarget>(), set(b"aincfpqrxyz"));
        assert_eq!(bytes_of::<Delete>(), set(b"aAiInNcCfFpPqQrRxXyYzZ"));
        for b in 0..=u8::MAX {
            if let Ok(d) = Delete::try_from(b) {
                assert_eq!(d.free, b.is_ascii_uppercase());
                assert_eq!(u8::from(d.target), b.to_ascii_lowercase());
            }
        }
        assert_eq!(APC_IDENTIFIER, b'G');
        assert_eq!(OK, b"OK");
    }

    #[test]
    fn replies_are_written() {
        let failure = Failure {
            code: "ENOENT",
            message: "image not found",
        };
        for (image_id, image_number, placement_id, result, expected) in [
            (31, 0, 0, Ok(()), &b"\x1b_Gi=31;OK\x1b\\"[..]),
            (99, 13, 0, Ok(()), b"\x1b_Gi=99,I=13;OK\x1b\\"),
            (5, 0, 7, Ok(()), b"\x1b_Gi=5,p=7;OK\x1b\\"),
            (
                0,
                13,
                0,
                Err(failure),
                b"\x1b_GI=13;ENOENT:image not found\x1b\\",
            ),
            (u32::MAX, 0, 0, Ok(()), b"\x1b_Gi=4294967295;OK\x1b\\"),
        ] {
            let reply = Reply {
                image_id: NonZeroU32::new(image_id),
                image_number: NonZeroU32::new(image_number),
                placement_id: NonZeroU32::new(placement_id),
                result,
            };
            assert_eq!(
                crate::test_support::written(|out| reply.write(out)),
                expected,
                "{reply:?}"
            );
        }
    }

    #[test]
    fn feature_replies_list_the_supported_keys() {
        let reply = |action: Option<Action>, control: &[u8], refused: Option<FeatureKey>| {
            crate::test_support::written(|out| {
                write_feature_reply(
                    out,
                    NonZeroU32::new(31).unwrap(),
                    action,
                    control_items(control).flatten(),
                    |key, value| match value {
                        _ if Some(key) == refused => None,
                        [letter] if !letter.is_ascii_digit() => Some(ControlValue::Letter(*letter)),
                        _ => {
                            let number = str::from_utf8(value).ok()?.parse().ok()?;
                            Some(ControlValue::Number(number))
                        }
                    },
                )
            })
        };
        // 仕様の例
        assert_eq!(
            reply(
                Some(Action::TransmitAndDisplay),
                b"a=q,i=31,e=T,U=1,C=1",
                None
            ),
            b"\x1b_Gi=31,e=T,U=1,C=1;OK\x1b\\"
        );
        assert_eq!(
            reply(
                Some(Action::Frame),
                b"a=q,i=31,e=f,r=1,X=1",
                Some(FeatureKey::Frame(FrameKey::CompositionMode))
            ),
            b"\x1b_Gi=31,e=f,r=1;OK\x1b\\"
        );
        // 省いたときと同じ値、その動作が使わないキー、`m`・`q`・`I` は書かない
        assert_eq!(
            reply(
                Some(Action::Transmit),
                b"f=32,t=d,s=0,U=1,m=1,q=1,I=3,o=z,p=2",
                None
            ),
            b"\x1b_Gi=31,e=t,o=z,p=2;OK\x1b\\"
        );
        assert_eq!(
            reply(Some(Action::Delete), b"d=a,z=-1,c=1", None),
            b"\x1b_Gi=31,e=d,z=-1;OK\x1b\\"
        );
        // 対応しない動作
        assert_eq!(reply(None, b"e=T,U=1", None), b"\x1b_Gi=31;OK\x1b\\");
    }

    #[test]
    fn quiet_suppresses_replies() {
        for (quiet, success, failure) in [
            (Quiet::ReportAll, false, false),
            (Quiet::ReportFailures, true, false),
            (Quiet::ReportNothing, true, true),
        ] {
            assert_eq!(quiet.suppresses(&Ok::<(), ()>(())), success, "{quiet:?}");
            assert_eq!(quiet.suppresses(&Err::<(), ()>(())), failure, "{quiet:?}");
        }
    }

    #[test]
    fn same_value_means_different_things_by_context() {
        assert_eq!(Quiet::try_from(1), Ok(Quiet::ReportFailures));
        assert_eq!(More::try_from(1), Ok(More::Remaining));
        assert_eq!(CursorMovement::try_from(1), Ok(CursorMovement::Stay));
        assert_eq!(PlacementKind::try_from(1), Ok(PlacementKind::Virtual));
        assert_eq!(CompositionMode::try_from(1), Ok(CompositionMode::Overwrite));
        assert_eq!(AnimationState::try_from(1), Ok(AnimationState::Stop));

        assert_eq!(Action::try_from(b'c'), Ok(Action::Compose));
        assert_eq!(DeleteTarget::try_from(b'c'), Ok(DeleteTarget::Cursor));
        assert_eq!(Action::try_from(b'f'), Ok(Action::Frame));
        assert_eq!(Medium::try_from(b'f'), Ok(Medium::File));
        assert_eq!(DeleteTarget::try_from(b'f'), Ok(DeleteTarget::Frames));
        assert_eq!(Action::try_from(b't'), Ok(Action::Transmit));
        assert_eq!(Medium::try_from(b't'), Ok(Medium::TemporaryFile));
        // `T` は動作では送って表示するで、`d=` には無い。
        assert_eq!(Action::try_from(b'T'), Ok(Action::TransmitAndDisplay));
        assert_eq!(Delete::try_from(b'T'), Err(b'T'));
    }

    #[test]
    fn placeholder_and_diacritics() {
        assert_eq!(PLACEHOLDER as u32, 0x10EEEE);
        let table = &ROW_COLUMN_DIACRITICS;
        assert_eq!(table.len(), 297);
        // 字の小さい順で、重複が無い（二分探索の前提）。
        assert!(table.windows(2).all(|w| w[0] < w[1]));
        // kitty の `rowcolumn-diacritics.txt` の固定の値。
        let fixed: &[(u32, u32)] = &[
            (0, 0x0305),
            (1, 0x030D),
            (2, 0x030E),
            (99, 0x074A),
            (295, 0x1D243),
            (296, 0x1D244),
        ];
        for &(n, c) in fixed {
            assert_eq!(diacritic(n).map(|c| c as u32), Some(c));
        }
        // 表の全部の字の符号位置の和。表の値が 1 つでも変われば変わる。
        assert_eq!(table.iter().map(|&c| c as u32).sum::<u32>(), 4_545_336);
        for (n, &c) in table.iter().enumerate() {
            assert_eq!(diacritic(n as u32), Some(c));
            assert_eq!(diacritic_number(c), Some(n as u32));
        }
        assert_eq!(diacritic(297), None);
        assert_eq!(diacritic(u32::MAX), None);
        assert_eq!(diacritic_number('a'), None);
        assert_eq!(diacritic_number(PLACEHOLDER), None);
        assert_eq!(diacritic_number('\u{0306}'), None);
    }

    #[test]
    fn placeholder_takes_omitted_values_from_the_left_cell() {
        let cell = |row, column, image_id_high| PlaceholderCell {
            foreground: 42,
            underline: 7,
            row,
            column,
            image_id_high,
        };
        let placeholder = |row, column, image_id_high| Placeholder {
            foreground: 42,
            underline: 7,
            row,
            column,
            image_id_high,
        };
        // 規則で決まらない値だけが 100・101・102 になる
        let resolve = |cell: PlaceholderCell, left| cell.resolve(left, || 100, || 101, || 102);
        let left = placeholder(3, 5, 2);
        let other_foreground = Placeholder {
            foreground: 43,
            ..left
        };
        let other_underline = Placeholder {
            underline: 0,
            ..left
        };
        for (omitted, inferred) in [
            (cell(None, None, None), placeholder(100, 101, 102)),
            (cell(Some(3), None, None), placeholder(3, 101, 102)),
            (cell(Some(3), Some(6), None), placeholder(3, 6, 102)),
        ] {
            assert_eq!(resolve(omitted, Some(left)), placeholder(3, 6, 2));
            // 左隣が placeholder でないか、色が違う
            for left in [None, Some(other_foreground), Some(other_underline)] {
                assert_eq!(resolve(omitted, left), inferred);
            }
        }
        // 行が違う、列が続いていない、値が全部書かれている
        for (given, resolved) in [
            (cell(Some(4), None, None), placeholder(4, 101, 102)),
            (cell(Some(4), Some(6), None), placeholder(4, 6, 102)),
            (cell(Some(3), Some(5), None), placeholder(3, 5, 102)),
            (cell(Some(3), Some(6), Some(9)), placeholder(3, 6, 9)),
        ] {
            assert_eq!(resolve(given, Some(left)), resolved);
        }
    }

    #[test]
    fn loops_count_one_less_than_the_number() {
        assert_eq!(Loops::from_number(0), None);
        assert_eq!(Loops::from_number(1), Some(Loops::Infinite));
        assert_eq!(Loops::from_number(2), NonZeroU32::new(1).map(Loops::Times));
    }

    #[test]
    fn composition_area_stays_in_the_image_and_does_not_overlap() {
        let area =
            |source: (u32, u32), destination: (u32, u32), size: (u32, u32)| CompositionArea {
                source_left: source.0,
                source_top: source.1,
                destination_left: destination.0,
                destination_top: destination.1,
                width: size.0,
                height: size.1,
            };
        let whole = area((0, 0), (0, 0), (0, 0));
        assert_eq!(
            whole.resolve(10, 6, false),
            Ok(area((0, 0), (0, 0), (10, 6)))
        );
        assert_eq!(
            whole.resolve(10, 6, true),
            Err(CompositionAreaError::Overlap)
        );
        // 辺が接するだけなら重ならない
        let touching = area((0, 0), (5, 0), (5, 6));
        assert_eq!(touching.resolve(10, 6, true), Ok(touching));
        for outside in [
            area((6, 0), (0, 0), (5, 1)),
            area((0, 0), (0, 6), (1, 1)),
            area((u32::MAX, 0), (0, 0), (1, 1)),
        ] {
            assert_eq!(
                outside.resolve(10, 6, false),
                Err(CompositionAreaError::OutOfBounds),
                "{outside:?}"
            );
        }
    }

    /// 仕様の例。42 + (2 << 24)。
    #[test]
    fn placeholder_image_id_has_the_high_byte_from_the_third_diacritic() {
        let placeholder = Placeholder {
            foreground: 42,
            underline: 0,
            row: 0,
            column: 0,
            image_id_high: 2,
        };
        assert_eq!(placeholder.image_id(), 33_554_474);
    }
}
