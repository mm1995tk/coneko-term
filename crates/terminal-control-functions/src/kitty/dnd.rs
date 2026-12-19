//! kitty のドラッグとドロップ（kitty の文書「Drag and drop protocol」、
//! <https://sw.kovidgoyal.net/kitty/dnd-protocol/>）の値。
//!
//! 列は `OSC 72 ; メタデータ ; ペイロード ST`（[`super::OperatingSystemCommand::DragAndDrop`]）。メタデータは
//! `キー=値` を `:` で区切った並び。数は 10 進の 32 ビットの整数。バイナリのデータは base64（詰め物は省いて
//! よい）、MIME の種類の並びは空白で区切る。
//!
//! 同じキーが出来事（`t`）ごとに違う意味を持つ（`o` は操作・申し出る操作・不透明度、`x`・`y`・`X`・`Y` は
//! 位置・番号・大きさなど）。どれをどう読むかはコーデックが決め、ここではキーの字と、意味が閉じた値だけを持つ。
//! 誤りの名前（`EPERM`・`EINVAL` など）は、仕様が POSIX の名前を例として挙げるだけなので持たない。

/// メタデータとペイロードの区切り。
pub const METADATA_END: u8 = b';';

/// メタデータの `キー=値` どうしの区切り。
pub const KEY_SEPARATOR: u8 = b':';

/// メタデータのキーと値の区切り。
pub const KEY_VALUE_SEPARATOR: u8 = b'=';

/// MIME の種類どうしの区切り。
pub const MIME_SEPARATOR: u8 = b' ';

byte_enum! {
    /// メタデータのキー。
    #[non_exhaustive]
    pub enum MetadataKey {
        /// `t`。出来事（[`EventType`]）。省略は `a`。
        EventType = b't',
        /// `m`。続きの塊があるか（[`More`]）。省略は 0。
        More = b'm',
        /// `i`。多重化装置のための識別子（正の整数）。端末はすべての返答に書く。省略は 0。
        Id = b'i',
        /// `o`。ドロップの操作（[`DropOperation`]）、申し出る操作（[`OfferedOperations`]）、字の画像の不透明度
        /// （[`OPACITY_SCALE`] 分の値）。省略は 0。
        Operation = b'o',
        /// `x`。セルの横の位置（左上が原点）。出来事によっては番号。省略は 0。
        X = b'x',
        /// `y`。セルの縦の位置。出来事によっては番号や画像の形式（[`ImageFormat`]）。省略は 0。
        Y = b'y',
        /// `X`。ピクセルの横の位置。出来事によってはディレクトリの番号・画像の幅・字の大きさ。省略は 0。
        PixelX = b'X',
        /// `Y`。ピクセルの縦の位置。出来事によっては親のディレクトリの番号・画像の高さ。省略は 0。
        PixelY = b'Y',
    }
    "キー"
}

byte_enum! {
    /// `t` の値。
    #[non_exhaustive]
    pub enum EventType {
        /// `a`。ドロップを受け付け始める。
        AcceptDrops = b'a',
        /// `A`。ドロップの受け付けをやめる。
        StopAcceptingDrops = b'A',
        /// `m`。ドロップしようとしている位置が動いた（端末からアプリへ）。アプリの答えにも使う。
        DropMove = b'm',
        /// `M`。ドロップした（端末からアプリへ）。
        Dropped = b'M',
        /// `r`。ドロップしたデータを頼む。終わりの知らせにも使う。
        RequestData = b'r',
        /// `R`。データの頼みへの誤り。
        RequestError = b'R',
        /// `o`。ドラッグを申し出られるようにする、またはドラッグする MIME の種類を申し出る。
        Offer = b'o',
        /// `p`。先に送るドラッグのデータ。
        PresentData = b'p',
        /// `P`。ドラッグの画像を変える。`x` が [`START_DRAG_X`] ならドラッグを始める。
        DragImage = b'P',
        /// `e`。ドラッグの申し出の出来事。
        OfferEvent = b'e',
        /// `E`。ドラッグのデータの誤り、またはドラッグの状態の返答。
        OfferError = b'E',
        /// `k`。遠くの機械へのドラッグで、URI の一覧の項目のデータ。
        RemoteData = b'k',
        /// `q`。対応を問い合わせる。
        Query = b'q',
    }
    "出来事"
}

number_enum! {
    /// `m` の値。
    pub enum More {
        /// 0。最後の塊。
        Last = 0,
        /// 1。続きの塊がある。
        Remaining = 1,
    }
    "続きの有無"
}

number_enum! {
    /// ドロップの操作（`o`）。
    pub enum DropOperation {
        /// 0。断った・決めていない・やめた。
        None = 0,
        /// 1。写す。
        Copy = 1,
        /// 2。動かす。
        Move = 2,
    }
    "操作"
}

number_enum! {
    /// ドラッグで申し出る操作（`t=o` の `o`）。
    pub enum OfferedOperations {
        /// 1。写す。
        Copy = 1,
        /// 2。動かす。
        Move = 2,
        /// 3。どちらでも。
        Either = 3,
    }
    "申し出る操作"
}

number_enum! {
    /// ドラッグの画像の形式（`y`）。
    #[non_exhaustive]
    pub enum ImageFormat {
        /// 0。端末が描く字（base64 の UTF-8）。大きさは `X`/`Y` の比、不透明度は `o`。
        Text = 0,
        /// 24。24 ビットの RGB。
        Rgb = 24,
        /// 32。32 ビットの RGBA（sRGB）。
        Rgba = 32,
        /// 100。PNG。
        Png = 100,
    }
    "画像の形式"
}

/// 字の画像の不透明度の分母。不透明度は `o` ÷ 1024 で、0 が透明、1024 が不透明。
pub const OPACITY_SCALE: u32 = 1024;

/// `t=P` の `x` に書くと、ドラッグを始めることになる値。
pub const START_DRAG_X: i32 = -1;

/// 1 つの塊のペイロードのバイト数の上限（base64 にした後）。
pub const MAX_CHUNK_ENCODED_BYTES: usize = 4096;

/// 先に送るドラッグのデータ（`t=p`）で、端末が受けなければならない量の下限。
///
/// 仕様は「64MB」と書き、MB が 10 の 6 乗か 2 の 20 乗かを決めていない。ここでは大きい方の
/// 64 × 1024 × 1024 バイトにした（これだけ受ければ、どちらの読み方でも下限を満たす）。
pub const MIN_PRESENT_CAPACITY: usize = 64 * 1024 * 1024;
