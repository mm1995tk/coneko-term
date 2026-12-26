//! ISO/IEC 646（7 ビットの文字コード）の符号表の位置と、国別の版で決まる字。
//!
//! 文字集合を指定する終端バイトは、ここではなく登録簿（[`crate::registry`]）が割り当てる。

byte_enum! {
    /// 7 ビットの符号表で図形文字を置く 94 個の位置（02/01〜07/14）のバイト。どの字に当たるかは文字集合ごとに違うので、値で名付ける。
    ///
    /// ECMA-35（[`crate::spec::ecma35`]）の 94 文字集合も、この 94 個の位置に字を置く。
    /// 行の後ろの `02/01` などは、符号表での位置の書き方（列/行。列は上位 3 ビット、行は下位 4 ビット）。
    #[allow(missing_docs)] // 名前がそのまま値なので、1 つずつの説明は付けない
    pub enum Byte94 {
        Byte0x21 = 0x21, // 02/01
        Byte0x22 = 0x22, // 02/02
        Byte0x23 = 0x23, // 02/03
        Byte0x24 = 0x24, // 02/04
        Byte0x25 = 0x25, // 02/05
        Byte0x26 = 0x26, // 02/06
        Byte0x27 = 0x27, // 02/07
        Byte0x28 = 0x28, // 02/08
        Byte0x29 = 0x29, // 02/09
        Byte0x2A = 0x2A, // 02/10
        Byte0x2B = 0x2B, // 02/11
        Byte0x2C = 0x2C, // 02/12
        Byte0x2D = 0x2D, // 02/13
        Byte0x2E = 0x2E, // 02/14
        Byte0x2F = 0x2F, // 02/15
        Byte0x30 = 0x30, // 03/00
        Byte0x31 = 0x31, // 03/01
        Byte0x32 = 0x32, // 03/02
        Byte0x33 = 0x33, // 03/03
        Byte0x34 = 0x34, // 03/04
        Byte0x35 = 0x35, // 03/05
        Byte0x36 = 0x36, // 03/06
        Byte0x37 = 0x37, // 03/07
        Byte0x38 = 0x38, // 03/08
        Byte0x39 = 0x39, // 03/09
        Byte0x3A = 0x3A, // 03/10
        Byte0x3B = 0x3B, // 03/11
        Byte0x3C = 0x3C, // 03/12
        Byte0x3D = 0x3D, // 03/13
        Byte0x3E = 0x3E, // 03/14
        Byte0x3F = 0x3F, // 03/15
        Byte0x40 = 0x40, // 04/00
        Byte0x41 = 0x41, // 04/01
        Byte0x42 = 0x42, // 04/02
        Byte0x43 = 0x43, // 04/03
        Byte0x44 = 0x44, // 04/04
        Byte0x45 = 0x45, // 04/05
        Byte0x46 = 0x46, // 04/06
        Byte0x47 = 0x47, // 04/07
        Byte0x48 = 0x48, // 04/08
        Byte0x49 = 0x49, // 04/09
        Byte0x4A = 0x4A, // 04/10
        Byte0x4B = 0x4B, // 04/11
        Byte0x4C = 0x4C, // 04/12
        Byte0x4D = 0x4D, // 04/13
        Byte0x4E = 0x4E, // 04/14
        Byte0x4F = 0x4F, // 04/15
        Byte0x50 = 0x50, // 05/00
        Byte0x51 = 0x51, // 05/01
        Byte0x52 = 0x52, // 05/02
        Byte0x53 = 0x53, // 05/03
        Byte0x54 = 0x54, // 05/04
        Byte0x55 = 0x55, // 05/05
        Byte0x56 = 0x56, // 05/06
        Byte0x57 = 0x57, // 05/07
        Byte0x58 = 0x58, // 05/08
        Byte0x59 = 0x59, // 05/09
        Byte0x5A = 0x5A, // 05/10
        Byte0x5B = 0x5B, // 05/11
        Byte0x5C = 0x5C, // 05/12
        Byte0x5D = 0x5D, // 05/13
        Byte0x5E = 0x5E, // 05/14
        Byte0x5F = 0x5F, // 05/15
        Byte0x60 = 0x60, // 06/00
        Byte0x61 = 0x61, // 06/01
        Byte0x62 = 0x62, // 06/02
        Byte0x63 = 0x63, // 06/03
        Byte0x64 = 0x64, // 06/04
        Byte0x65 = 0x65, // 06/05
        Byte0x66 = 0x66, // 06/06
        Byte0x67 = 0x67, // 06/07
        Byte0x68 = 0x68, // 06/08
        Byte0x69 = 0x69, // 06/09
        Byte0x6A = 0x6A, // 06/10
        Byte0x6B = 0x6B, // 06/11
        Byte0x6C = 0x6C, // 06/12
        Byte0x6D = 0x6D, // 06/13
        Byte0x6E = 0x6E, // 06/14
        Byte0x6F = 0x6F, // 06/15
        Byte0x70 = 0x70, // 07/00
        Byte0x71 = 0x71, // 07/01
        Byte0x72 = 0x72, // 07/02
        Byte0x73 = 0x73, // 07/03
        Byte0x74 = 0x74, // 07/04
        Byte0x75 = 0x75, // 07/05
        Byte0x76 = 0x76, // 07/06
        Byte0x77 = 0x77, // 07/07
        Byte0x78 = 0x78, // 07/08
        Byte0x79 = 0x79, // 07/09
        Byte0x7A = 0x7A, // 07/10
        Byte0x7B = 0x7B, // 07/11
        Byte0x7C = 0x7C, // 07/12
        Byte0x7D = 0x7D, // 07/13
        Byte0x7E = 0x7E, // 07/14
    }
}

/// ASCII（アメリカの版、ANSI X3.4）で `byte` に当たる字を、Unicode の字で返す。
#[inline]
pub const fn ascii(byte: Byte94) -> char {
    byte as u8 as char
}

/// イギリスの版（BS 4730）で `byte` に当たる字を、Unicode の字で返す。ASCII と違うのは 02/03。
///
/// 登録簿の表では 07/14 も上線（`‾`）で ASCII と違うが、VT100 の利用者の手引き（表 3-9）に合わせて `~` を返す。
#[inline]
pub const fn uk(byte: Byte94) -> char {
    match byte {
        Byte94::Byte0x23 => '£',
        Byte94::Byte0x21
        | Byte94::Byte0x22
        | Byte94::Byte0x24
        | Byte94::Byte0x25
        | Byte94::Byte0x26
        | Byte94::Byte0x27
        | Byte94::Byte0x28
        | Byte94::Byte0x29
        | Byte94::Byte0x2A
        | Byte94::Byte0x2B
        | Byte94::Byte0x2C
        | Byte94::Byte0x2D
        | Byte94::Byte0x2E
        | Byte94::Byte0x2F
        | Byte94::Byte0x30
        | Byte94::Byte0x31
        | Byte94::Byte0x32
        | Byte94::Byte0x33
        | Byte94::Byte0x34
        | Byte94::Byte0x35
        | Byte94::Byte0x36
        | Byte94::Byte0x37
        | Byte94::Byte0x38
        | Byte94::Byte0x39
        | Byte94::Byte0x3A
        | Byte94::Byte0x3B
        | Byte94::Byte0x3C
        | Byte94::Byte0x3D
        | Byte94::Byte0x3E
        | Byte94::Byte0x3F
        | Byte94::Byte0x40
        | Byte94::Byte0x41
        | Byte94::Byte0x42
        | Byte94::Byte0x43
        | Byte94::Byte0x44
        | Byte94::Byte0x45
        | Byte94::Byte0x46
        | Byte94::Byte0x47
        | Byte94::Byte0x48
        | Byte94::Byte0x49
        | Byte94::Byte0x4A
        | Byte94::Byte0x4B
        | Byte94::Byte0x4C
        | Byte94::Byte0x4D
        | Byte94::Byte0x4E
        | Byte94::Byte0x4F
        | Byte94::Byte0x50
        | Byte94::Byte0x51
        | Byte94::Byte0x52
        | Byte94::Byte0x53
        | Byte94::Byte0x54
        | Byte94::Byte0x55
        | Byte94::Byte0x56
        | Byte94::Byte0x57
        | Byte94::Byte0x58
        | Byte94::Byte0x59
        | Byte94::Byte0x5A
        | Byte94::Byte0x5B
        | Byte94::Byte0x5C
        | Byte94::Byte0x5D
        | Byte94::Byte0x5E
        | Byte94::Byte0x5F
        | Byte94::Byte0x60
        | Byte94::Byte0x61
        | Byte94::Byte0x62
        | Byte94::Byte0x63
        | Byte94::Byte0x64
        | Byte94::Byte0x65
        | Byte94::Byte0x66
        | Byte94::Byte0x67
        | Byte94::Byte0x68
        | Byte94::Byte0x69
        | Byte94::Byte0x6A
        | Byte94::Byte0x6B
        | Byte94::Byte0x6C
        | Byte94::Byte0x6D
        | Byte94::Byte0x6E
        | Byte94::Byte0x6F
        | Byte94::Byte0x70
        | Byte94::Byte0x71
        | Byte94::Byte0x72
        | Byte94::Byte0x73
        | Byte94::Byte0x74
        | Byte94::Byte0x75
        | Byte94::Byte0x76
        | Byte94::Byte0x77
        | Byte94::Byte0x78
        | Byte94::Byte0x79
        | Byte94::Byte0x7A
        | Byte94::Byte0x7B
        | Byte94::Byte0x7C
        | Byte94::Byte0x7D
        | Byte94::Byte0x7E => ascii(byte),
    }
}
