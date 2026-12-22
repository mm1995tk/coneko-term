//! 書き込みの区切り方で結果が変わらないことを確かめるテストで共有する入力。

/// 固定のバイト列。字・壊れた UTF-8・C0・ESC・CSI・OSC・DCS・APC・SOS と PM・CAN と SUB での取り消し・それらを混ぜた列。
pub(crate) fn fixed() -> Vec<&'static [u8]> {
    vec![
        // 個別の命令の値は各モジュールで検証する。ここでは境界値を含む入力を途中で切る。
        b"abc",
        b"\x1b]133;E\x07",
        b"\x1b]133;a\x07",
        b"\x1b]133;\x07",
        b"\x1b]133\x07",
        b"\x1b[J\x1b[0J\x1b[1J\x1b[2J\x1b[3J\x1b[22J\x1b[4J",
        b"\x1b[K\x1b[0K\x1b[1K\x1b[2K\x1b[3K\x1b[22K",
        b"\x1bH\x1b[g\x1b[0g\x1b[3g\x1b[1g\x1b[2g\x1b[4g\x1b[5g\x1b[99g\x1b[4294967295g\x1b[3;1g\x1b[0:3g\x1b[;3g",
        b"\x1b[ q\x1b[0 q\x1b[1 q\x1b[2 q\x1b[3 q\x1b[4 q\x1b[5 q\x1b[6 q\x1b[7 q\x1b[99 q\x1b[4294967295 q\x1b[2;9 q\x1b[3:1 q\x1b[;2 q",
        b"\x1b[>u\x1b[>1;2u\x1b[>3:5u\x1b[<u\x1b[<0u\x1b[<7u\x1b[=5u\x1b[=5;0u\x1b[=5;2u\x1b[=5:9;3:1u\x1b[=1;4u\x1b[=u\x1b[?u\x1b[?5u\x1b[>1 u\x1b[u\x1b[>4294967295u",
        b"\x1b[m\x1b[;1m\x1b[38;9;1;4:7;21;4:0;4m",
        b"\x1b[38:2::1:2:3;48;5;300;58;5;9;3m\x1b[91;107;59;39;49;221;222;99m",
        b"\x1b[38:2:4:5:6;48:5:7;38;2;1;2m",
        b"\x1b]133;A\x07",
        b"\x1b]133;B\x1b\\",
        b"\x1b]133;C\x07",
        b"\x1b]133;D\x07",
        b"\x1b]133;D;0\x07\x1b]133;A;aid=1;cl=m\x07",
        b"\x1b]133;Ax\x07",
        b"\x1b[r\x1b[0;0r\x1b[;r\x1b[3r\x1b[;4r\x1b[2;5r\x1b[5;2r\x1b[2;0r\x1b[2;99999999999r\x1b[2;5;7r\x1b[2:9;5:9r",
        b"",
        b"plain ASCII",
        "aé日😀".as_bytes(),
        b"\x80",
        b"\xc0\xaf",
        b"\xe6\x97a",
        b"\xe6\x1b7",
        b"a\r\n\x07\x08b",
        b"\t\x1b[A\x1b[0B\x1b[3e\x1b[C\x1b[2a\x1b[D\x1b[E\x1b[2F\x1b[G\x1b[5`\x1b[d\x1b[H\x1b[3;7H\x1b[;7f\x1b[2:5A\x1b[1;2I\x1b[Z\x1b[?5A\x1b[5$A",
        b"\x1b7",
        b"\x1b(0",
        b"\x1b)0\x0ex\x0fx",
        b"\x1b(C\x1b*A\x1b+0\x1bn\x1bo\x1b8",
        b"\x1b(%5\x1b-A",
        b"\x1b#8",
        b"\x1b !\"Fa",
        b"\x1b[m",
        b"\x1b[1;31m",
        b"\x1b[38:2::255:0:0m",
        b"\x1b[?25h",
        b"\x1b[J\x1b[0J\x1b[;J\x1b[2;5J\x1b[2:1J\x1b[22J\x1b[4J\x1b[?2J",
        b"\x1b[K\x1b[1K\x1b[3K\x1b[22K\x1b[?2K\x1b[2$K",
        b"\x1b[2 q",
        b"\x1b[?1$p",
        b"\x1b[m\x1b[;1m\x1b[38;9;1;4:7;21m\x1b[38:2::1:2:3;48;5;300;58;5;9m\x1b[91;107;59;221;222m\x1b[>4m\x1b[1$m",
        b"\x1b[1;2;3;4;7;38;9;1$r\x1b[0;0;0;0$t\x1b[1;1;1;1;38;9;1$t\x1b[*x\x1b[2*x\x1b[3*x\x1b[1!$t",
        b"\x1b[?1;25:1;9999h\x1b[4;20;25l\x1b[?s\x1b[?1000;1049r\x1b=\x1b>\x1b[>1h\x1b[?1!h\x1b[s\x1b#=",
        b"\x1b[> q\x1b[>1;2:1:2:3;0;4;4:1:1:2:2:9;7:1 q\x1b[>30;2:1:2:3 q\x1b[>7 q\x1b[>100 q\x1b[>101 q",
        b"\x1b[+T\x1b[0+T\x1b[5:1+T\x1b[1;2+T",
        b"\x1b[>1;2u\x1b[>u\x1b[<0u\x1b[<3u\x1b[=5:1;3u\x1b[=1;4u\x1b[=u\x1b[?u\x1b[?5u\x1b[>1 u\x1b[u",
        b"\x1b[1?2;3mA",
        b"\x1b]0;title\x07",
        b"\x1b]8;;https://example.com\x1b\\link",
        b"\x1b]133;A\x07$ \x1b]133;B\x1b\\ls\r\n\x1b]133;C\x07out\x1b]133;D;0\x07",
        b"\x1b]133;A;aid=1\x1b\\\x1b]133;E\x07\x1b]133\x07\x1b]0133;A\x07",
        b"\x1b]4;1;?;2;rgb:ff/00/00\x07\x1b]10;?;#123\x1b\\\x1b]104\x07\x1b]110;x\x07",
        b"\x1b]21;foreground=?;cursor;a\xffb=1;visual_bell=\x1b\\\x1b]0004;?\x07\x1b]4\x07",
        b"\x1b[c\x1b[0;5c\x1b[>c\x1b[1c\x1b[5n\x1b[6:1n\x1b[?6n\x1b[7n\x1b[$p\x1b[?1;2$p\x1b[?1!$p\x1b[1$$p",
        b"\x1b[#P\x1b[3;1#Q\x1b[#R\x1b[?#R\x1b]30001\x07\x1b]30101\x1b\\\x1b]30001;x\x07\x1b]030001\x07",
        b"\x1bD\x1bE\x1bM\x1bH\x1bc\x1b#8\x07\n\x0b\x0c\x1b[@\x1b[3@\x1b[P\x1b[2P\x1b[L\x1b[2L\x1b[M\x1b[2M\x1b[X\x1b[2X\x1b[S\x1b[2S\x1b[1;2S\x1b[T\x1b[2T\x1b[1;2T\x1b[r\x1b[2;5r\x1b[;4r\x1b[0;0r\x1b[g\x1b[3g\x1b[2g\x1b[3;1g\x1b[b\x1b[3b\x1b[99999999999b",
        b"\x1b[0 q\x1b[1 q\x1b[6 q\x1b[7 q\x1b[2;9 q\x1b[s\x1b[u\x1b[1s\x1b[?2@\x1b[$P\x1b[2 M\x1b[>2;4r\x1b[?3g\x1b[?2b\x1b D\x1b#E",
        b"\x1bP1;2$qm\x1b\\",
        b"\x1b_Ga=T,f=100;AAAA\x1b\\",
        b"\x1bXsecret\x1b\\a",
        b"\x1b^pm\x1b\\a",
        b"\x1b[1\x18a",
        b"\x1b]0;abc\x1ad",
        "x\x1b[1;38:2::1:2:3mé\x1b]0;タイトル\x07\x1bP1$rm\x1b\\\x1b_Ga=q\x1b\\\x1bXjunk\x1b\\日\x1b(0y".as_bytes(),
    ]
}

/// 決まった列を出す乱数（種が同じなら、いつも同じ列）。種に 0 を渡すと 0 しか出ないので、0 以外を渡す。
pub(crate) struct XorShift(pub(crate) u64);

impl XorShift {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// 制御のバイトに寄せたランダムな入力。半分のバイトを `SPECIAL` から選ぶ。
pub(crate) fn random(seed: u64, len: usize) -> Vec<u8> {
    const SPECIAL: &[u8] = b"\x1b\x18\x1a\x07\x9c\x90\x9b\x9d\x98\x9e\x9f[]P_X^\\;:?><= 0123456789mHqGJKhlrstxT$*+\xe3\xe1\x85\xf0\xf4\xc0\xff\x7f\x00\n";
    let mut rng = XorShift(seed);
    (0..len)
        .map(|_| {
            let r = rng.next();
            if r.is_multiple_of(2) {
                SPECIAL[(r >> 8) as usize % SPECIAL.len()]
            } else {
                (r >> 8) as u8
            }
        })
        .collect()
}
