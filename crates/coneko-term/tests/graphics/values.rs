//! キーの値の解釈の検査。
//!
//! 配置・コマ・合成・再生の制御のどの命令でも、規格に無い数は kitty と同じに読み、
//! 数でない値は決まった文言の誤りを返すかを確かめる。

use super::*;
use coneko_term::graphics::{FrameOp, PlayState};

/// 規格に無い数（`C=2`・`U=2`・コマの `X=2`・合成の `C=2`・`s=0`・`s=7`）は誤りにせず、kitty と同じに読む。
#[test]
fn numbers_outside_the_standard_are_read_like_kitty() {
    // C=2 は動かす
    let mut t = Terminal::new(5, 20);
    send_big(&mut t, "a=T,i=1,C=2");
    assert_eq!(reply(&mut t), ok("i=1"));
    assert_eq!(t.placements().len(), 1);
    assert_eq!(cursor(&t), (2, 1));
    apc(&mut t, "a=p,i=1,p=4,C=2");
    assert_eq!(reply(&mut t), ok("i=1,p=4"));
    assert_eq!(t.placements().len(), 2);
    assert_eq!(cursor(&t), (4, 2));
    // U=2 は仮の配置
    apc(&mut t, "a=p,i=1,p=5,U=2");
    assert_eq!(reply(&mut t), ok("i=1,p=5"));
    assert_eq!(t.placements().len(), 2);
    assert_eq!(cursor(&t), (4, 2));

    // コマの X=2 はアルファで合成、合成の C=2 は上書き
    let mut t = Terminal::new(5, 20);
    three_frames(&mut t);
    assert_eq!(frame(&mut t, "i=1,X=2", [0; 4]), ok("i=1"));
    apc(&mut t, "a=c,i=1,r=2,c=3,C=2");
    assert_eq!(reply(&mut t), ok("i=1"));
    let ops = &t.image(1).unwrap().animation.ops;
    assert!(matches!(
        ops[2],
        FrameOp::Load {
            overwrite: false,
            ..
        }
    ));
    assert!(matches!(
        ops[3],
        FrameOp::Compose {
            overwrite: true,
            ..
        }
    ));

    // s=0・s=7 は状態を変えない
    apc(&mut t, "a=a,i=1,s=3");
    reply(&mut t);
    for s in [0, 7] {
        apc(&mut t, &format!("a=a,i=1,s={s}"));
        assert_eq!(reply(&mut t), ok("i=1"));
        assert_eq!(t.image(1).unwrap().animation.state, PlayState::Running);
    }
}

/// 数でない値は、どの区分のキーでも、今までと同じ文言の誤り。
#[test]
fn values_that_are_not_numbers_are_errors() {
    let mut t = Terminal::new(5, 20);
    send_big(&mut t, "a=t,i=1");
    reply(&mut t);
    apc(&mut t, "a=p,i=1,p=abc");
    assert_eq!(
        reply(&mut t),
        "\x1b_Gi=1;EINVAL:invalid placement key\x1b\\"
    );
    send_big(&mut t, "a=T,i=2,p=abc");
    assert_eq!(
        reply(&mut t),
        "\x1b_Gi=2;EINVAL:invalid placement key\x1b\\"
    );
    apc(&mut t, "a=p,i=1,C=x");
    assert_eq!(
        reply(&mut t),
        "\x1b_Gi=1;EINVAL:invalid placement key\x1b\\"
    );
    // z は、ほかのキーより先に読む
    apc(&mut t, "a=p,i=1,c=x,z=x");
    assert_eq!(reply(&mut t), "\x1b_Gi=1;EINVAL:invalid z-index\x1b\\");
    assert!(t.placements().is_empty());

    let mut t = Terminal::new(5, 20);
    three_frames(&mut t);
    assert_eq!(
        frame(&mut t, "i=1,X=x", [0; 4]),
        "\x1b_Gi=1;EINVAL:invalid frame key\x1b\\"
    );
    apc(&mut t, "a=c,i=1,r=2,c=3,C=x");
    assert_eq!(
        reply(&mut t),
        "\x1b_Gi=1;EINVAL:invalid composition key\x1b\\"
    );
    apc(&mut t, "a=a,i=1,s=x");
    assert_eq!(
        reply(&mut t),
        "\x1b_Gi=1;EINVAL:invalid animation key\x1b\\"
    );
    assert_eq!(t.image(1).unwrap().animation.ops.len(), 2);
}
