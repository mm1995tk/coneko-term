//! 変更の前後で、端末の結果が同じかを比べる道具。ふだんは動かない（`#[ignore]`）。
//!
//! ```sh
//! cargo test -p coneko-term before_after_digest -- --ignored --nocapture
//! ```
//!
//! 入力ごとに、`write` で 1 回で書いた結果と、予算つきの書き込み（[`Terminal::write_budgeted`]）で
//! 小さく区切って書いた結果の、ハッシュを 1 行ずつ出す。変更の前の作業コピー（このファイルだけを
//! 足したもの）と変更の後とで回し、出力を `diff` で比べる。
//!
//! ハッシュに入れるもの: `serialize` の結果、PTY への出力、イベントの並び（`Debug`）、画面の
//! `Debug`、予算つきで書いたときの呼び出しの回数と仕事量の合計。内部の状態の `Debug` は、
//! HashMap を含んで順序が揺れるので入れない。ハッシュは FNV-1a（Rust の版によらず同じ値）。

use super::inputs::{self as inputs, Case, Dims};
use crate::terminal::Terminal;

/// 予算つきで書くときの予算。小さくして、シーケンスや書きかけの途中で区切れるようにする。
const BUDGET: u64 = 64;

struct Fnv(u64);

impl Fnv {
    fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // 区切りを入れて、続けて入れた 2 つの列の境目がずれても同じ値にならないようにする
        self.0 ^= bytes.len() as u64;
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

/// 書き終えた端末の状態のハッシュ。
fn digest(term: &mut Terminal, extra: &[u64]) -> u64 {
    let mut h = Fnv::new();
    h.bytes(&term.serialize(usize::MAX));
    h.bytes(&term.take_output());
    h.bytes(format!("{:?}", term.take_events()).as_bytes());
    h.bytes(format!("{:?}", term.screen()).as_bytes());
    h.bytes(format!("{:?}", term.modes()).as_bytes());
    for x in extra {
        h.bytes(&x.to_le_bytes());
    }
    h.0
}

/// `setup` を書いてから `input` を書いた結果のハッシュを、1 回で書いたときと区切って書いたときの 2 つ返す。
fn run(dims: Dims, setup: &[u8], input: &[u8]) -> (u64, u64) {
    let mut whole = dims.terminal();
    whole.write(setup);
    whole.write(input);
    let whole = digest(&mut whole, &[]);

    let mut split = dims.terminal();
    split.write(setup);
    let (mut calls, mut work) = (0u64, 0u64);
    let mut rest = input;
    while !rest.is_empty() || split.write_pending() {
        let end = rest.len().min(BUDGET as usize);
        let n = split.write_budgeted(&rest[..end], BUDGET);
        rest = &rest[n..];
        calls += 1;
        work += split.work_spent();
    }
    let split = digest(&mut split, &[calls, work]);
    (whole, split)
}

struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// 制御のバイトに寄せたランダムな入力。
fn random_input(seed: u64, len: usize) -> Vec<u8> {
    const SPECIAL: &[u8] = b"\x1b\x18\x1a\x07\x9c\x90\x9b\x9d\x98\x9e\x9f[]P_X^\\;:?><= 0123456789mHqGJKrbn()#8@PLMXSTgsuDEcH\xe3\xe1\x85\xf0\xf4\xc0\xff\x7f\x00\n\r\x08\x09\x0e\x0f";
    let mut rng = XorShift(seed);
    (0..len)
        .map(|_| {
            let r = rng.next();
            if r.is_multiple_of(4) {
                (r >> 8) as u8
            } else {
                SPECIAL[(r >> 8) as usize % SPECIAL.len()]
            }
        })
        .collect()
}

fn cases(d: Dims) -> Vec<Case> {
    let mut v = inputs::text_cases(d);
    v.extend(inputs::screen_cases(d));
    v.extend(inputs::list_cases());
    v.extend(inputs::string_cases(64 * 1024));
    v
}

#[test]
#[ignore = "prints digests to compare before and after a change; run by hand"]
fn before_after_digest() {
    let mixed = "x\x1b[1;38:2::1:2:3mé\x1b]0;タイトル\x07\x1bP1$rm\x1b\\\x1b_Ga=q\x1b\\\x1bXjunk\x1b\\日\x1b(0lqk\x1b(B\x1b)0x\x0ex\x0fx\x1b7\x1b[5;5H\x1b8\x1b[6n\x1b[?25$p\x1b]10;?\x07\x1b[3b";
    // 問い合わせと色の積み上げ。原点モードの CPR・DECXCPR・ANSI と DEC の DECRQM・登録していない OSC 30001・30101 を含む。
    let queries = "\x1b[c\x1b[0;5c\x1b[>c\x1b[1c\x1b[5n\x1b[7n\x1b[3;4H\x1b[6n\x1b[?6n\x1b[2;6r\x1b[?6h\x1b[2;3H\x1b[6n\x1b[?6n\x1b[?6l\x1b[r\x1b[4$p\x1b[20$p\x1b[$p\x1b[?1$p\x1b[?2004$p\x1b[?9999$p\x1b[?1!$p\x1b]10;#010101\x07\x1b[#P\x1b[3#P\x1b]30001\x07\x1b[#R\x1b]30101\x1b\\\x1b[#Q\x1b[3#Q\x1b[#R\x1b]30001;x\x07";
    // 属性・矩形・モードの切り替えと保存・復元・追加のカーソル・unscroll。省略・0・複数・コロン区切り・知らない値・印や中間バイトの違いを含む。
    let screen_control = "a\x1b[1;38;5;1;48;2;1;2;3;58:2::4:5:6;4:3mb\x1b[38;9;1;221;222;4:9;21mc\x1b[;m\x1b[>4m\x1b[1\x24md\r\n\x1b[2*x\x1b[1;2;3;4;7;38;5;2\x24r\x1b[0;0;0;0;1\x24t\x1b[1;1;2;2;38;9;1;4:0\x24t\x1b[3*x\x1b[*x\x1b[2;3;1;1;9\x24r\x1b[1;1;1;1\x24r\x1b[?1;25;9999;1003;1006h\x1b[4;20h\x1b[?s\x1b[?1000;25:1l\x1b[4l\x1b[?r\x1b[?1049;7;12s\x1b[?1049h\x1b[?7l\x1b[?1049;7r\x1b[?1049l\x1b[>25l\x1b[?1!h\x1b=\x1b>\x1b=\x1b[>1;2:1:1:2;4:2:2:3:3 q\x1b[>29;0 q\x1b[>30;2:1:2:3 q\x1b[>40;5:9 q\x1b[>30;9 q\x1b[>7;2:1:1 q\x1b[> q\x1b[>100 q\x1b[>101 q\x1b[>0;4 q\x1b[0+T\x1b[2+T\x1b[1;2+T\x1b[3 q";
    // kitty のキーボードのフラグ。省略・0・複数・コロン区切り・知らない mode・知らないビット・中間バイト・画面の切り替え・深さの上限を含む。
    let keyboard = format!(
        "\x1b[>1;2u\x1b[>3:5u\x1b[>;4u\x1b[>65535u\x1b[?u\x1b[<0u\x1b[=5;0u\x1b[=1;4u\x1b[=2:3;2:3u\x1b[=u\x1b[?5u\x1b[>1 u\x1b[>1\x24u\x1b[? u\x1b[?1049h\x1b[>7u\x1b[=8;2u\x1b[?u\x1b[?1049l\x1b[<2;9u\x1b[?u\x1b[<4294967295u{}\x1b[?u\x1bc\x1b[?u",
        "\x1b[>1u".repeat(120)
    );
    // クリップボード（OSC 52・5522）と通知（OSC 99）。分けて送る書き込みと通知・別名・不正な base64・知らない `loc`・
    // 知らない `Pc`・詰め物の無い base64・`;` の無いもの・先頭が `0` の Ps・不正な `i`・知らない `p`・問い合わせを含む。
    let clipboard_notification = "\x1b]52;c;aGk\x07\x1b]52;p;aGk=\x1b\\\x1b]52;q;aGk=\x07\x1b]52;c;?\x07\x1b]52;q;?\x1b\\\x1b]52;x;?\x07\x1b]052;c;?\x07\x1b]52\x07\x1b]52;;?\x07\x1b]5522;type=write:id=w 1\x1b\\\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;aG\x1b\\\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;k=\x1b\\\x1b]5522;type=walias:mime=dGV4dC9wbGFpbg==;VVRGOF9TVFJJTkcJdGV4dC94\x1b\\\x1b]5522;type=wdata\x1b\\\x1b]5522;type=write\x1b\\\x1b]5522;type=wdata:mime=YQ==;!!!!\x1b\\\x1b]5522;type=wdata\x1b\\\x1b]5522;type=write:loc=nope:id=e\x1b\\\x1b]5522;type=read:id=r;Lg==\x1b\\\x1b]5522;type=read:loc=primary;dGV4dC9wbGFpbiBpbWFnZS9wbmc=\x07\x1b]5522;type=read;!!\x1b\\\x1b]5522\x07\x1b]5522;type=bogus\x07\x1b]99;i=n1:d=0:a=report:u=2:t=dA==:f=YXBw;Hel\x1b\\\x1b]99;i=n1:d=0:p=body:e=1;d29y\x1b\\\x1b]99;i=n1:p=buttons;Yes\u{2028}No\x1b\\\x1b]99;;plain title\x07\x1b]99;i=a b;x\x07\x1b]99;p=bogus;x\x07\x1b]99;i=n2:p=close;\x07\x1b]99;p=close;\x07\x1b]99;i=q:p=?;\x07\x1b]99;p=alive;\x07\x1b]99\x07\x1b]99;\x07\x1b]099;;x\x07";
    // 題名とアイコンの名前（OSC 0・1・2）・ポインターの形（OSC 22）・字の大きさ（OSC 66）・プログラムの状態（OSC 7501）。
    // `;` の無いもの・先頭が `0` の Ps・UTF-8 でない字・問い合わせ・知らない名前・範囲のちょうどと外・状態の報告の
    // 対の規則で結果が分かれるもの・`title`・`msg` の詰め物の各形を含む。
    let title_pointer_status = b"\x1b]0;t\xffi\x07\x1b]1;icon\x1b\\\x1b]2;title\x07\x1b]2\x07\x1b]02;x\x07\x1b]2;\x07\x1b]22;pointer\x07\x1b]22;>wait, help ,bogus\x07\x1b]22;?__current__,__default__,__grabbed__,text,bogus, text\x1b\\\x1b]22;<\x07\x1b]22;=\x07\x1b]22;?\x07\x1b]22\x07\x1b]22;\xff\x07\x1b[?1049h\x1b]22;=crosshair\x07\x1b]22;?__current__\x07\x1b[?1049l\x1b]22;?__current__\x07\x1b]66;s=2;ab\x07\x1b]66;w=2:s=2;abc\x1b\\\x1b]66;s=7;a\x07\x1b]66;s=8;a\x07\x1b]66;n=1:d=2:w=1:v=2:h=1;x\x07\x1b]66;n=0:d=2;y\x07\x1b]66;s=2;e\xcc\x81x\x07\x1b]66;s=2;\xcc\x81\x07\x1b]66;s=+2;z\x07\x1b]66;s;a\x07\x1b]66;z=9;q\x07\x1b]66\x07\x1b]66;s=2\x07\x1b]7501;?\x07\x1b]7501;state=working:progress=50:app=x:title=dA:msg=bWVzc2FnZQ\x1b\\\x1b]7501;id=a/b:state=blocked:kind=auth:progress=7\x07\x1b]7501;id=a!b:id=c:state=done\x07\x1b]7501;id=a//b:id=d:state=error\x07\x1b]7501;abcdefghijklmnopq=!:state=idle:id=e\x07\x1b]7501;abcdefghijklmnopq=1:state=idle:id=f\x07\x1b]7501;id=g:state=done:title=YQ==\x07\x1b]7501;id=h:state=done:title=YQ=\x07\x1b]7501;id=i:state=done:title=Y\x07\x1b]7501;id=j:state=done:msg=Cg\x07\x1b]7501;id=k:state=nope\x07\x1b]7501;id=a:state=clear\x07\x1b]7501\x07\x1b]07501;?\x07\x1b]3;x\x07\x1b]9999;x\x07\x1b];x\x07";
    // drag and drop（OSC 72）と file transfer（OSC 5113）。問い合わせ・`;` の無いもの・`72;`・分けて送るもの（途中の
    // 問い合わせと割り込み）・ドロップの前の頼みと終わり・組めない頼み・申し出の切り替え・身振りの前の申し出・始まる前の
    // データ・取り消し・知らない `t`・`x=+5`・`m=01`・`m=2`・負の `i`・2 字の `t`・範囲外の数、file transfer の
    // `q=01`・`q=+1`・`sz=+3`・`sz=03`・`sz=-2`・`ac=status`・不正な base64・UTF-8 でない名前・先頭が `0` の Ps を含む。
    let dnd_file_transfer = "\x1b]72;t=q\x1b\\\x1b]72;t=q:i=7\x07\x1b]72\x1b\\\x1b]72;\x1b\\\x1b]72;t=A\x07\x1b]72;t=a:i=3:m=1;text/pl\x1b\\\x1b]72;t=q\x1b\\\x1b]72;m=0;ain image/png\x1b\\\x1b]72;t=a:x=1;1:abcdef\x1b\\\x1b]72;t=m:o=1\x1b\\\x1b]72;t=r:x=1\x1b\\\x1b]72;t=r:x=0:y=-1:Y=-3\x1b\\\x1b]72;t=r:o=1\x1b\\\x1b]72;t=r:x=+5\x07\x1b]72;t=a:m=01;x/y\x1b\\\x1b]72;t=a:m=2;x/z\x1b\\\x1b]72;t=z:m=1;abc\x1b\\\x1b]72;t=a;text/plain\x1b\\\x1b]72;t=a:i=-1;q/q\x1b\\\x1b]72;t=ab\x1b\\\x1b]72;t=r:x=2147483648\x1b\\\x1b]072;t=q\x07\x1b]72;t=o:x=1:i=9;1:mid\x1b\\\x1b]72;t=o:o=3;text/plain\x1b\\\x1b]72;t=p:x=0;YWJj\x1b\\\x1b]72;t=P:x=-1\x1b\\\x1b]72;t=e:y=0;YQ==\x1b\\\x1b]72;t=E:y=-1\x1b\\\x1b]72;t=k:x=1\x1b\\\x1b]72;t=p:m=1;AAAA\x1b\\\x1b]72;t=E;EIO:bad\x1b\\\x1b]72;t=o:x=2\x1b\\\x1b]72;t=a:m=1;a/b\x1b\\\x1b]72;t=A\x1b\\\x1b]5113;ac=send;id=s;q=01\x1b\\\x1b]5113;ac=send;id=s;q=+1\x07\x1b]5113;ac=send;id=s;pw=c2hhMjU2Ong=;q=1;sz=3\x1b\\\x1b]5113;ac=receive;id=r;sz=03\x1b\\\x1b]5113;ac=file;id=s;fid=f;n=YQ==;sz=+3\x1b\\\x1b]5113;ac=file;id=s;fid=f;n=YQ==;sz=-2;mod=-1;prm=420;ft=symlink;zip=zlib;tt=rsync;pr=d\x1b\\\x1b]5113;ac=file;id=s;fid=f;n=/w==\x1b\\\x1b]5113;ac=data;id=s;fid=f;d=AQID\x1b\\\x1b]5113;ac=data;id=s;fid=f;d=!!!\x1b\\\x1b]5113;ac=end_data;id=s;fid=f\x07\x1b]5113;ac=finish;id=s\x1b\\\x1b]5113;ac=cancel;id=r\x1b\\\x1b]5113;ac=status;id=s\x1b\\\x1b]5113\x1b\\\x1b]5113;\x1b\\\x1b]05113;ac=finish;id=s\x1b\\\x1b]5113;zz=1;ac=finish;id=a b\x1b\\";
    // 挿入・削除・スクロール・余白・タブ・カーソルの形・繰り返し・保存と復元・行送り・リセット・BEL。省略・0・大きい値・
    // 複数・コロン区切り・知らない値・印や中間バイトの違い・原点モードと余白・LNM・復元の後の位置を含む。
    let remaining = "abcdefgh\r\nijklmnop\r\nqrstuvwx\r\nyz012345\x1b[2;3H\x1b[@\x1b[3@\x1b[0@\x1b[1;2@\x1b[P\x1b[2P\x1b[99999999999P\x1b[L\x1b[2L\x1b[0L\x1b[4294967295L\x1b[M\x1b[3M\x1b[0M\x1b[2;3H\x1b[X\x1b[4X\x1b[0X\x1b[4294967295X\x1b[?2@\x1b[$@\x1b[2 @\x1b[?3P\x1b[$P\x1b[?1L\x1b[2 L\x1b[?2M\x1b[2$M\x1b[?2X\x1b[2$X\x1b[S\x1b[2S\x1b[0S\x1b[1;2S\x1b[1:2S\x1b[T\x1b[3T\x1b[0T\x1b[1;2T\x1b[1:2T\x1b[?2S\x1b[?1;2;3S\x1b[2$S\x1b[2 T\x1b[2;3r\x1b[1;2H\x1b[S\x1b[T\x1b[L\x1b[M\x1b[r\x1b[0;0r\x1b[3r\x1b[;4r\x1b[5;2r\x1b[2;99999r\x1b[1;1r\x1b[3;3r\x1b[4294967295;4294967295r\x1b[?2;4r\x1b[2;4 r\x1b[2;3r\x1b[?6h\x1b[1;1H\x1bM\x1bM\x1bD\x1bD\x1bD\x1bE\x1b[2;2H\n\x0b\x0c\x1b[20h\n\x0b\x0c\x1b[20l\n\x1b[?6l\x1b[r\x1b[3g\x1b[g\x1b[0g\x1b[2g\x1b[1g\x1b[4g\x1b[3;1H\x1bH\x1b[1;10H\x1bH\x1b[0g\x1b[3g\t\x1b[I\x1b[5Z\x1b[?3g\x1b[3$g\x1b[1;4g\x1b[3:1g\x1b[1;5H\x1bH\x1b[1;1H\t\t\x1b[0;3g\x1b[1;1H\t\x1b[ gx\x1b[3b\x1b[b\x1b[0b\x1b[99999999b\x1b[2;1;3b\x1b[2:5b\x1b[?2b\x1b[2$b\x1b[2 b\r\n\x1b[2b\x1b[1;1H\x1b[1m \x1b[3b\x1b[2b\x1b[1;1He\u{301}\x1b[2b\x1b[1;1H日\x1b[3b\x1b[2;2H\x1b[ q\x1b[0 q\x1b[1 q\x1b[2 q\x1b[3 q\x1b[4 q\x1b[5 q\x1b[6 q\x1b[7 q\x1b[99 q\x1b[4294967295 q\x1b[1;2 q\x1b[1:2 q\x1b[?2 q\x1b[2!q\x1b[2 !q\x1b[2$q\x1b[>2 q\x1b[2 q\x1b[3;5H\x1b[s\x1b[1;1H\x1b[u\x1b[1s\x1b[1u\x1b[;s\x1b[;u\x1b[?s\x1b[?u\x1b[ s\x1b[ u\x1b[$s\x1b[4;4H\x1b7\x1b[1;1H\x1b[s\x1b8\x1b[u\x1b[?6h\x1b[2;3r\x1b[2;2H\x1b[s\x1b[r\x1b[?6l\x1b[1;1H\x1b[u\x1b#8\x1b#3\x1b#\x1b#D\x1b D\x1bN\x07\x1b[2;2H\x07\n\x1bc\x07\x1bD\x1bM\x1bE\x1bH\x1b#8";
    for dims in [
        Dims {
            rows: 24,
            cols: 80,
            scrollback: 300,
        },
        Dims {
            rows: 10,
            cols: 20,
            scrollback: 50,
        },
    ] {
        let tag = format!("{}x{}", dims.rows, dims.cols);
        for case in cases(dims) {
            let (whole, split) = run(dims, &case.setup, &case.input(16));
            println!("{tag} {:<44} {whole:016x} {split:016x}", case.name);
        }
        let (whole, split) = run(dims, b"", mixed.as_bytes());
        println!("{tag} {:<44} {whole:016x} {split:016x}", "mixed");
        let (whole, split) = run(dims, b"", queries.as_bytes());
        println!("{tag} {:<44} {whole:016x} {split:016x}", "queries");
        let (whole, split) = run(dims, b"", screen_control.as_bytes());
        println!("{tag} {:<44} {whole:016x} {split:016x}", "screen control");
        let (whole, split) = run(dims, b"", keyboard.as_bytes());
        println!("{tag} {:<44} {whole:016x} {split:016x}", "keyboard flags");
        let (whole, split) = run(dims, b"", clipboard_notification.as_bytes());
        println!(
            "{tag} {:<44} {whole:016x} {split:016x}",
            "clipboard and notification"
        );
        let (whole, split) = run(dims, b"", title_pointer_status);
        println!(
            "{tag} {:<44} {whole:016x} {split:016x}",
            "title, pointer, text sizing, program status"
        );
        // 呼ぶ側が登録した番号は、実行せずに転送する
        let mut whole = dims.terminal();
        for ident in [0, 1, 2, 22, 66, 7501] {
            whole.register_osc(ident);
        }
        whole.write(title_pointer_status);
        let registered = digest(&mut whole, &[]);
        println!(
            "{tag} {:<44} {registered:016x}",
            "title, pointer, text sizing, status (fwd)"
        );
        let (whole, split) = run(dims, b"", remaining.as_bytes());
        println!(
            "{tag} {:<44} {whole:016x} {split:016x}",
            "insert, delete, scroll, tab, repeat, style"
        );
        let (whole, split) = run(dims, b"", dnd_file_transfer.as_bytes());
        println!(
            "{tag} {:<44} {whole:016x} {split:016x}",
            "dnd and file transfer"
        );
        for seed in 1..=32u64 {
            let input = random_input(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15), 4096);
            let (whole, split) = run(dims, b"", &input);
            println!(
                "{tag} {:<44} {whole:016x} {split:016x}",
                format!("random {seed}")
            );
        }
    }
}

/// マウスの報告を、報告の種類・書き方・ボタン・起きたこと・修飾キー・位置の全部の組み合わせで書き、
/// 1 行ずつ出す（変更の前と後で `diff` で比べる）。窓から出た報告も、報告の種類と書き方ごとに出す。
///
/// ```sh
/// cargo test -p coneko-term mouse_report_table -- --ignored --nocapture
/// ```
#[test]
#[ignore = "prints every mouse report to compare before and after a change; run by hand"]
fn mouse_report_table() {
    use crate::mouse::{encode, MouseAction, MouseButton, MouseEvent};
    use crate::terminal::{MouseEncoding, MouseProtocol};

    let protocols = [
        ("none", MouseProtocol::None, "\x1b[?1003l"),
        ("x10", MouseProtocol::X10, "\x1b[?9h"),
        ("vt200", MouseProtocol::Vt200, "\x1b[?1000h"),
        ("drag", MouseProtocol::Drag, "\x1b[?1002h"),
        ("any", MouseProtocol::Any, "\x1b[?1003h"),
    ];
    let encodings = [
        ("default", MouseEncoding::Default, "\x1b[?1006l"),
        ("utf8", MouseEncoding::Utf8, "\x1b[?1005h"),
        ("sgr", MouseEncoding::Sgr, "\x1b[?1006h"),
        ("urxvt", MouseEncoding::Urxvt, "\x1b[?1015h"),
        ("sgr-pixels", MouseEncoding::SgrPixels, "\x1b[?1016h"),
    ];
    let buttons = [
        MouseButton::Left,
        MouseButton::Middle,
        MouseButton::Right,
        MouseButton::NoButton,
        MouseButton::Back,
        MouseButton::Forward,
        MouseButton::WheelUp,
        MouseButton::WheelDown,
        MouseButton::WheelLeft,
        MouseButton::WheelRight,
    ];
    let actions = [MouseAction::Press, MouseAction::Release, MouseAction::Move];
    // (列, 行, x, y)
    let positions: [(usize, usize, u32, u32); 6] = [
        (0, 0, 0, 0),
        (222, 222, 1, 2),
        (223, 0, 300, 0),
        (0, 223, 0, 300),
        (4_294_967_295, 9, u32::MAX, 7),
        (5, 4_294_967_295, 12, u32::MAX),
    ];
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    for (pname, protocol, pseq) in protocols {
        for (ename, encoding, eseq) in encodings {
            for button in buttons {
                for action in actions {
                    for mods in 0..8u8 {
                        for (col, row, x, y) in positions {
                            let mut e = MouseEvent::new(button, action, col, row);
                            e.x = x;
                            e.y = y;
                            e.shift = mods & 1 != 0;
                            e.alt = mods & 2 != 0;
                            e.ctrl = mods & 4 != 0;
                            let got = encode(protocol, encoding, &e)
                                .map_or_else(|| "-".to_string(), |b| hex(&b));
                            println!("{pname} {ename} {button:?} {action:?} {mods} {col} {row} {x} {y} {got}");
                        }
                    }
                }
            }
            let mut t = Terminal::new(3, 10);
            t.write(format!("{pseq}{eseq}").as_bytes());
            let reported = t.report_mouse_leave();
            println!("{pname} {ename} leave {reported} {}", hex(&t.take_output()));
        }
    }
}
