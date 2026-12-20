//! kitty のドラッグとドロップ（kitty の文書「Drag and drop protocol」、
//! <https://sw.kovidgoyal.net/kitty/dnd-protocol/>）の値。
//!
//! 列は `OSC 72 ; メタデータ ; ペイロード ST`（[`super::OperatingSystemCommand::DragAndDrop`]）。メタデータは
//! `キー=値` を `:` で区切った並び。数は 10 進の 32 ビットの整数。バイナリのデータは base64（詰め物は省いて
//! よい）、MIME の種類の並びは空白で区切る。
//!
//! 同じキーが出来事（`t`）ごとに違う意味を持つ（`o` は操作・申し出る操作・不透明度、`x`・`y`・`X`・`Y` は
//! 位置・番号・大きさなど）。どれをどう読むかはコーデックが決め、ここではキーの字と、仕様が数や語を決めた値を持つ。
//! 集合で決まる値は型（[`OfferEvent`] など）、1 つだけの値は定数（[`START_DRAG_X`]・[`CANCEL_DRAG_Y`] など）にする。
//!
//! 誤りは `名前:説明` の形（区切りは [`ERROR_SEPARATOR`]）。名前のうち POSIX の名前（`EPERM`・`EINVAL` など）は、
//! 仕様が例として挙げるだけなので持たない。この仕様が決めた [`ERROR_UNKNOWN`] だけを持つ。
//!
//! 機械の ID は、OS の機械の識別子を HMAC-SHA-256（鍵は [`MACHINE_ID_HMAC_KEY`]）にかけて 16 進で書き、前に版
//! （[`MACHINE_ID_VERSION`] と [`MACHINE_ID_VERSION_SEPARATOR`]）を付けたもの。知らない版なら別の機械として扱う。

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

/// 誤りの名前と説明の区切り（`名前:説明`。説明は省いてよい）。
pub const ERROR_SEPARATOR: u8 = b':';

/// 分からない誤りの名前。POSIX の名前ではなく、この仕様が決めた語。URI の一覧の項目が扱えない種類のときにも使う。
pub const ERROR_UNKNOWN: &str = "EUNKNOWN";

/// ドラッグを始められたときに、端末が `t=E` のペイロードに書く語。
pub const STATUS_OK: &str = "OK";

/// `t=E` の `y` に書くと、ドラッグ全体をいつでもやめることになる値。
pub const CANCEL_DRAG_Y: i32 = -1;

/// ドロップの位置の `x`・`y` に書くと、ドラッグが窓から出たことになる値（MIME の種類の並びは空にする）。
pub const LEFT_WINDOW: i32 = -1;

/// `t=a` の `x` に書くと、ペイロードが機械の ID だけのパケットになる値。
pub const ACCEPT_MACHINE_ID_X: i32 = 1;

/// ディレクトリの項目と、遠くの機械へのドラッグの項目の `X` で、ふつうのファイルを表す値。
/// 0 と [`ENTRY_SYMLINK`] のほかの値はディレクトリのハンドル（どの値にするかは端末が決める）。
pub const ENTRY_FILE: i32 = 0;

/// 項目の `X` で、シンボリックリンクを表す値。
pub const ENTRY_SYMLINK: i32 = 1;

/// ディレクトリの中身の一覧のペイロードで、項目どうしの区切り（NUL）。
pub const ENTRY_SEPARATOR: u8 = 0;

/// 機械の ID の版。
pub const MACHINE_ID_VERSION: &str = "1";

/// 機械の ID の版と本体の区切り。
pub const MACHINE_ID_VERSION_SEPARATOR: u8 = b':';

/// 機械の ID を作る HMAC-SHA-256 の鍵（ASCII）。
pub const MACHINE_ID_HMAC_KEY: &[u8] = b"tty-dnd-protocol-machine-id";

number_enum! {
    /// ドラッグの申し出の出来事（`t=e`）の `x`。端末からプログラムへ送る。
    #[non_exhaustive]
    pub enum OfferEvent {
        /// 1。ドラッグが受け取られた。`y` は、受け取った側が欲しがっていそうな MIME の種類の番号（0 始まり）。
        Accepted = 1,
        /// 2。しそうな操作が変わった。新しい操作は `o`（[`DropOperation`]）。
        ActionChanged = 2,
        /// 3。ドロップされた。データの頼みが続く。
        Dropped = 3,
        /// 4。ドラッグが終わった。`y` は [`FinishOutcome`]。
        Finished = 4,
        /// 5。データの頼み。`y` は MIME の種類の番号（0 始まり）。
        DataRequest = 5,
    }
}

number_enum! {
    /// `t=e:x=4`（ドラッグが終わった）の `y`。
    pub enum FinishOutcome {
        /// 0。ふつうに終わった。
        Completed = 0,
        /// 1。使う人がやめた。
        Canceled = 1,
    }
}

number_enum! {
    /// `t=o` の `x`。ドラッグを申し出られるようにするか。
    pub enum OfferSwitch {
        /// 1。ドラッグを申し出られるようにする（ペイロードは機械の ID）。
        Enable = 1,
        /// 2。申し出るのをやめる（終わるときにも送る）。
        Disable = 2,
    }
}

/// 端末が `t=r` で返すデータの `X` に書くと、送り元がプログラムとは別の機械であることを表す値
/// （`text/uri-list` のデータに付ける）。
pub const REMOTE_SOURCE_X: i32 = 1;

/// ファイルの一覧の MIME の種類。遠くの機械からのドロップで、項目を 1 つずつ頼める（`t=r` の `y`）のはこの種類だけ。
pub const URI_LIST_MIME: &str = "text/uri-list";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::check_numbers;
    use crate::test_support::scan_bytes;

    #[test]
    fn bytes_match_the_fixed_lists() {
        scan_bytes(b"tmioxyXY", |b| {
            MetadataKey::from_byte(b).map(MetadataKey::byte)
        });
        scan_bytes(b"aAmMrRopPeEkq", |b| {
            EventType::from_byte(b).map(EventType::byte)
        });
    }

    #[test]
    fn numbers_match_the_fixed_lists() {
        check_numbers::<More>(&[0, 1]);
        check_numbers::<DropOperation>(&[0, 1, 2]);
        check_numbers::<OfferedOperations>(&[1, 2, 3]);
        check_numbers::<ImageFormat>(&[0, 24, 32, 100]);
        check_numbers::<OfferEvent>(&[1, 2, 3, 4, 5]);
        check_numbers::<FinishOutcome>(&[0, 1]);
        check_numbers::<OfferSwitch>(&[1, 2]);
    }

    #[test]
    fn spec_constants() {
        assert_eq!(METADATA_END, b';');
        assert_eq!(KEY_SEPARATOR, b':');
        assert_eq!(KEY_VALUE_SEPARATOR, b'=');
        assert_eq!(MIME_SEPARATOR, b' ');
        assert_eq!(OPACITY_SCALE, 1024);
        assert_eq!(START_DRAG_X, -1);
        assert_eq!(MAX_CHUNK_ENCODED_BYTES, 4096);
        assert_eq!(MIN_PRESENT_CAPACITY, 67108864);
        assert_eq!(ERROR_SEPARATOR, b':');
        assert_eq!(ERROR_UNKNOWN, "EUNKNOWN");
        assert_eq!(STATUS_OK, "OK");
        assert_eq!(CANCEL_DRAG_Y, -1);
        assert_eq!(LEFT_WINDOW, -1);
        assert_eq!(ACCEPT_MACHINE_ID_X, 1);
        assert_eq!(ENTRY_FILE, 0);
        assert_eq!(ENTRY_SYMLINK, 1);
        assert_eq!(ENTRY_SEPARATOR, 0x00);
        assert_eq!(REMOTE_SOURCE_X, 1);
        assert_eq!(URI_LIST_MIME, "text/uri-list");
        assert_eq!(MACHINE_ID_VERSION, "1");
        assert_eq!(MACHINE_ID_VERSION_SEPARATOR, b':');
        assert_eq!(MACHINE_ID_HMAC_KEY, b"tty-dnd-protocol-machine-id");
    }
}
