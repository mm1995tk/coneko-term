//! PNG（W3C の「Portable Network Graphics (PNG) Specification」、<https://www.w3.org/TR/png/>）。
//! kitty graphics protocol の画像の形式の 1 つ。

/// PNG のデータの最初の 8 バイト。
pub const SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";

/// 最初の塊（`IHDR`）の、長さ（13 バイト）と種類。
const IMAGE_HEADER: [u8; 8] = *b"\0\0\0\x0dIHDR";

/// PNG のデータに書かれている幅と高さ（画素）。
///
/// 始まりが PNG の形でないか、幅か高さが仕様の範囲（1 以上、2^31 - 1 以下）に無ければ `None`。
/// `IHDR` の残りと、その後のデータは確かめない。
pub fn image_size(data: &[u8]) -> Option<(u32, u32)> {
    let header = data.strip_prefix(&SIGNATURE)?.strip_prefix(&IMAGE_HEADER)?;
    let (width, header) = header.split_first_chunk()?;
    let (height, _) = header.split_first_chunk()?;
    let valid = |size: &u32| (1..=i32::MAX as u32).contains(size);
    let width = Some(u32::from_be_bytes(*width)).filter(valid)?;
    let height = Some(u32::from_be_bytes(*height)).filter(valid)?;
    Some((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_is_read_from_the_image_header() {
        let start = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";
        let read = |size: &[u8]| image_size(&[start, size].concat());
        assert_eq!(read(&[0, 0, 1, 2, 0, 0, 0, 5]), Some((258, 5)));
        assert_eq!(
            read(&[0x7f, 0xff, 0xff, 0xff, 0, 0, 0, 1, 8]),
            Some((0x7fff_ffff, 1))
        );
        assert_eq!(read(&[0, 0, 0, 0, 0, 0, 0, 5]), None);
        assert_eq!(read(&[0, 0, 0, 1, 0x80, 0, 0, 0]), None);
        assert_eq!(read(&[0, 0, 0, 1, 0, 0, 0]), None);
        assert_eq!(
            image_size(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIDAT\0\0\0\x01\0\0\0\x01"),
            None
        );
        assert_eq!(image_size(b""), None);
    }
}
