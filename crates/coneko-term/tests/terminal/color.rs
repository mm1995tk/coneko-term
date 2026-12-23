//! 色の OSC（4・10・11・12・104・110〜112 と、kitty の color control の OSC 21）と、色の積み重ね
//! （`CSI # P`・`CSI # Q`・`CSI # R`・OSC 30001・30101）のテスト。最後に、それらが既定に戻す 256 色の既定の色
//! （[`Theme::palette`]）を、xterm の `256colres.pl` の式から本体とは別に書いた期待値と比べる。

use coneko_term::color::{ColorChanges, Colors, Rgb, Theme};
use coneko_term::{Event, Terminal};
fn w(t: &mut Terminal, s: &str) {
    t.write(s.as_bytes());
}

fn out(t: &mut Terminal) -> String {
    String::from_utf8(t.take_output()).unwrap()
}

fn term() -> Terminal {
    Terminal::new(3, 10)
}

#[test]
fn spec_example_query_and_unknown() {
    let mut t = term();
    w(
        &mut t,
        "\x1b]21;foreground=red;foreground=?;cursor=?;nonsense=?\x1b\\",
    );
    // cursor の既定は白（動的ではない）。
    assert_eq!(
        out(&mut t),
        "\x1b]21;foreground=rgb:ff/00/00;cursor=rgb:ff/ff/ff;unknown=bm9uc2Vuc2U\x1b\\"
    );
}

#[test]
fn undefined_color_answers_empty() {
    let mut t = term();
    w(
        &mut t,
        "\x1b]21;selection_background=?;cursor_text=?;transparent_background_color3=?\x07",
    );
    assert_eq!(
        out(&mut t),
        "\x1b]21;selection_background=;cursor_text=;transparent_background_color3=\x07"
    );
}

#[test]
fn set_then_reset_and_dynamic() {
    let mut t = term();
    w(
        &mut t,
        "\x1b]21;selection_foreground=#102030;7=rgb:1/2/3\x07",
    );
    assert_eq!(t.colors().selection_foreground, Some([0x10, 0x20, 0x30]));
    assert_eq!(t.colors().palette[7], [0x11, 0x22, 0x33]);
    assert!(t.take_color_changes().any());
    assert!(!t.take_color_changes().any());
    // 空の値は動的。キーだけを送ると既定に戻る。
    w(&mut t, "\x1b]21;selection_foreground=;7\x07");
    assert_eq!(t.colors().selection_foreground, None);
    assert_eq!(t.colors().palette[7], [0xd3, 0xd7, 0xcf]);
    // 動的にできない色への空の値は無視する。
    w(&mut t, "\x1b]21;background=\x07");
    assert_eq!(t.colors().background, [0, 0, 0]);
    assert!(out(&mut t).is_empty());
}

#[test]
fn bad_values_and_keys_are_dropped() {
    let mut t = term();
    w(
        &mut t,
        "\x1b]21;foreground=nonsense;256=#fff;-1=?;background=rgb:1/2\x07",
    );
    assert_eq!(t.colors(), &Colors::from_theme(&Theme::default()));
    // 範囲外の番号と知らないキーは unknown で返す。
    assert_eq!(out(&mut t), "\x1b]21;unknown=MjU2;unknown=LTE\x07");
}

#[test]
fn all_keys_round_trip() {
    let mut t = term();
    let keys = [
        "foreground",
        "background",
        "selection_background",
        "selection_foreground",
        "cursor",
        "cursor_text",
        "visual_bell",
        "transparent_background_color1",
        "transparent_background_color7",
        "0",
        "255",
    ];
    for k in keys {
        w(&mut t, &format!("\x1b]21;{k}=#0a0b0c\x07"));
        w(&mut t, &format!("\x1b]21;{k}=?\x07"));
        assert_eq!(out(&mut t), format!("\x1b]21;{k}=rgb:0a/0b/0c\x07"));
    }
}

#[test]
fn osc_4_10_11_12_share_the_table() {
    let mut t = term();
    w(&mut t, "\x1b]21;1=#112233;foreground=#445566\x07");
    w(&mut t, "\x1b]4;1;?\x07\x1b]10;?\x07");
    assert_eq!(
        out(&mut t),
        "\x1b]4;1;rgb:1111/2222/3333\x07\x1b]10;rgb:4444/5555/6666\x07"
    );
    w(
        &mut t,
        "\x1b]4;2;rgb:ff/00/00\x07\x1b]11;#010203\x07\x1b]12;#040506\x07",
    );
    w(&mut t, "\x1b]21;2=?;background=?;cursor=?\x07");
    assert_eq!(
        out(&mut t),
        "\x1b]21;2=rgb:ff/00/00;background=rgb:01/02/03;cursor=rgb:04/05/06\x07"
    );
    // 104・110・111・112 で戻す。
    w(&mut t, "\x1b]104;2\x07\x1b]110\x07\x1b]111\x07\x1b]112\x07");
    w(&mut t, "\x1b]104;1\x07");
    w(&mut t, "\x1b]11;#010203\x07\x1b]111;\x07");
    assert_eq!(t.colors(), &Colors::from_theme(&Theme::default()));
}

#[test]
fn push_pop_report() {
    let mut t = term();
    w(&mut t, "\x1b[#R");
    assert_eq!(out(&mut t), "\x1b[0;0#Q");
    w(&mut t, "\x1b]21;foreground=#010101\x07\x1b[#P");
    w(&mut t, "\x1b]21;foreground=#020202\x07\x1b[#P");
    w(&mut t, "\x1b]21;foreground=#030303\x07\x1b[#R");
    assert_eq!(out(&mut t), "\x1b[2;2#Q");
    w(&mut t, "\x1b[#Q");
    assert_eq!(t.colors().foreground, [2, 2, 2]);
    w(&mut t, "\x1b[#Q");
    assert_eq!(t.colors().foreground, [1, 1, 1]);
    // 空の積み重ねからの pop は何もしない。
    w(&mut t, "\x1b[#Q");
    assert_eq!(t.colors().foreground, [1, 1, 1]);
    w(&mut t, "\x1b[#R");
    assert_eq!(out(&mut t), "\x1b[0;0#Q");
}

#[test]
fn push_pop_numbered_slots() {
    let mut t = term();
    w(&mut t, "\x1b]21;5=#0000aa\x07\x1b[3#P\x1b]21;5=#0000bb\x07");
    w(&mut t, "\x1b[3#Q");
    assert_eq!(t.colors().palette[5], [0, 0, 0xaa]);
    // 段の指定は段を残す。
    w(&mut t, "\x1b]21;5=#0000cc\x07\x1b[3#Q");
    assert_eq!(t.colors().palette[5], [0, 0, 0xaa]);
}

#[test]
fn stack_is_bounded_and_osc_30001() {
    let mut t = term();
    for i in 0..12u8 {
        w(
            &mut t,
            &format!("\x1b]21;foreground=#{i:02x}0000\x07\x1b]30001\x07"),
        );
    }
    w(&mut t, "\x1b[#R");
    assert_eq!(out(&mut t), "\x1b[10;10#Q");
    w(&mut t, "\x1b]30101\x07");
    assert_eq!(t.colors().foreground, [11, 0, 0]);
}

#[test]
fn ris_restores_colors_and_clears_stack() {
    let mut t = term();
    w(&mut t, "\x1b]21;foreground=red\x07\x1b[#P\x1bc");
    assert_eq!(t.colors(), &Colors::from_theme(&Theme::default()));
    w(&mut t, "\x1b[#R");
    assert_eq!(out(&mut t), "\x1b[0;0#Q");
}

#[test]
fn set_theme_resets_colors() {
    let mut t = term();
    w(&mut t, "\x1b]21;foreground=red\x07");
    t.take_color_changes().any();
    t.set_theme(Theme {
        foreground: [1, 2, 3],
        ..Theme::default()
    });
    assert!(t.take_color_changes().any());
    assert_eq!(t.colors().foreground, [1, 2, 3]);
}

// 以下は、色の OSC を型付きの命令に移す前の動作を固定するテスト（#174）。

/// 既定の色の表から 1 か所だけ変えたもの。
fn defaults_with(f: impl FnOnce(&mut Colors)) -> Colors {
    let mut c = Colors::from_theme(&Theme::default());
    f(&mut c);
    c
}

#[test]
fn osc_4_answers_each_query_in_order() {
    let mut t = term();
    w(&mut t, "\x1b]4;1;?;2;#ff0000;2;?\x07");
    assert_eq!(
        out(&mut t),
        "\x1b]4;1;rgb:cccc/0000/0000\x07\x1b]4;2;rgb:ffff/0000/0000\x07"
    );
    // 読めない番号は組ごと飛ばし、最後の余りは読み捨てる
    w(&mut t, "\x1b]4;x;red;300;?;3;?;5\x1b\\");
    assert_eq!(out(&mut t), "\x1b]4;3;rgb:c4c4/a0a0/0000\x1b\\");
    assert_eq!(
        t.colors().palette[5],
        Colors::from_theme(&Theme::default()).palette[5]
    );
}

#[test]
fn osc_10_to_12_continue_to_the_next_number_and_stop_at_12() {
    let mut t = term();
    w(&mut t, "\x1b]10;?;#010203;?;?\x07");
    assert_eq!(
        out(&mut t),
        "\x1b]10;rgb:ffff/ffff/ffff\x07\x1b]12;rgb:ffff/ffff/ffff\x07"
    );
    assert_eq!(t.colors().background, [1, 2, 3]);
    w(&mut t, "\x1b]12;#040506;?\x1b\\\x1b]11;?\x1b\\");
    assert_eq!(out(&mut t), "\x1b]11;rgb:0101/0202/0303\x1b\\");
    assert_eq!(t.colors().cursor, [4, 5, 6]);
}

#[test]
fn osc_colors_without_separator_do_nothing() {
    let mut t = term();
    w(&mut t, "\x1b]10;#010203\x07\x1b]4;1;#010203\x07");
    t.take_color_changes().any();
    let before = t.colors().clone();
    w(
        &mut t,
        "\x1b]4\x07\x1b]10\x07\x1b]11\x07\x1b]12\x07\x1b]21\x07",
    );
    w(&mut t, "\x1b]4;\x07\x1b]10;\x07\x1b]21;\x07\x1b]21;;;\x07");
    assert_eq!(t.colors(), &before);
    assert!(!t.take_color_changes().any());
    assert!(out(&mut t).is_empty());
}

#[test]
fn osc_104_without_numbers_resets_the_whole_palette() {
    let mut t = term();
    for reset in ["\x1b]104\x07", "\x1b]104;\x07"] {
        w(
            &mut t,
            "\x1b]4;1;#010203;200;#040506\x07\x1b]10;#070809\x07",
        );
        w(&mut t, reset);
        assert_eq!(t.colors(), &defaults_with(|c| c.foreground = [7, 8, 9]));
    }
}

#[test]
fn osc_104_with_unreadable_numbers_changes_nothing() {
    let mut t = term();
    w(&mut t, "\x1b]4;1;#010203\x07");
    t.take_color_changes().any();
    w(&mut t, "\x1b]104;;\x07\x1b]104;x\x07\x1b]104;256\x07");
    assert_eq!(t.colors(), &defaults_with(|c| c.palette[1] = [1, 2, 3]));
    assert!(!t.take_color_changes().any());
}

#[test]
fn osc_104_resets_each_number() {
    let mut t = term();
    w(&mut t, "\x1b]4;1;#010203;2;#010203;3;#010203\x07");
    w(&mut t, "\x1b]104;1;+2\x07");
    assert_eq!(t.colors(), &defaults_with(|c| c.palette[3] = [1, 2, 3]));
}

#[test]
fn osc_110_to_112_reset_whatever_follows() {
    let mut t = term();
    for reset in ["110", "110;", "110;x"] {
        w(&mut t, "\x1b]10;#010203\x07");
        w(&mut t, &format!("\x1b]{reset}\x07"));
        assert_eq!(
            t.colors(),
            &Colors::from_theme(&Theme::default()),
            "{reset}"
        );
    }
    w(
        &mut t,
        "\x1b]11;#010203\x07\x1b]12;#010203\x07\x1b]111\x07\x1b]112;x\x07",
    );
    assert_eq!(t.colors(), &Colors::from_theme(&Theme::default()));
}

#[test]
fn numbers_may_have_a_plus_sign() {
    let mut t = term();
    w(&mut t, "\x1b]4;+1;#010203;+1;?\x07");
    assert_eq!(out(&mut t), "\x1b]4;1;rgb:0101/0202/0303\x07");
    w(
        &mut t,
        "\x1b]21;transparent_background_color+2=#040506;transparent_background_color+2=?;+3=?\x07",
    );
    assert_eq!(t.colors().transparent[1], Some([4, 5, 6]));
    assert_eq!(
        out(&mut t),
        "\x1b]21;transparent_background_color+2=rgb:04/05/06;unknown=KzM\x07"
    );
}

#[test]
fn osc_21_answers_with_the_color_before_a_later_change() {
    let mut t = term();
    w(
        &mut t,
        "\x1b]21;foreground=?;foreground=red;007=?;cursor;visual_bell=\x1b\\",
    );
    assert_eq!(
        out(&mut t),
        "\x1b]21;foreground=rgb:ff/ff/ff;007=rgb:d3/d7/cf\x1b\\"
    );
    assert_eq!(t.colors().foreground, [255, 0, 0]);
}

#[test]
fn osc_21_unknown_key_with_broken_utf8_is_encoded_after_replacement() {
    let mut t = term();
    t.write(b"\x1b]21;a\xffb=?;x\xe3=1\x07");
    // 壊れたバイトは U+FFFD（EF BF BD）にしてから base64 にする
    assert_eq!(out(&mut t), "\x1b]21;unknown=Ye+/vWI;unknown=eO+/vQ\x07");
}

#[test]
fn registered_color_osc_goes_to_the_host() {
    let mut t = term();
    t.register_osc(4);
    t.register_osc(21);
    t.register_osc(104);
    w(
        &mut t,
        "\x1b]4;1;?\x07\x1b]21;foreground=red\x07\x1b]104\x07\x1b]0004;2;#010203\x07",
    );
    assert!(out(&mut t).is_empty());
    assert_eq!(t.colors(), &Colors::from_theme(&Theme::default()));
    assert_eq!(
        t.take_events(),
        vec![
            Event::Osc {
                ident: 4,
                data: b"1;?".to_vec()
            },
            Event::Osc {
                ident: 21,
                data: b"foreground=red".to_vec()
            },
            Event::Osc {
                ident: 104,
                data: vec![]
            },
            Event::Osc {
                ident: 4,
                data: b"2;#010203".to_vec()
            },
        ]
    );
    // 登録していなければ、0 の付いた番号は色として扱わない
    t.unregister_osc(4);
    w(&mut t, "\x1b]0004;2;#010203\x07\x1b]04;2;?\x07");
    assert_eq!(t.colors(), &Colors::from_theme(&Theme::default()));
    assert!(out(&mut t).is_empty());
}

#[test]
fn osc_4_replies_are_dropped_one_by_one_when_the_budget_runs_out() {
    let mut t = term();
    // 返事の合計（26 バイト × 3000）は予算の上限（64 KiB）を超えるが、1 つずつなら入る
    let mut input = String::from("\x1b]4");
    for _ in 0..3000 {
        input.push_str(";1;?");
    }
    input.push('\x07');
    w(&mut t, &input);
    let reply = "\x1b]4;1;rgb:cccc/0000/0000\x07";
    let o = out(&mut t);
    assert!(!o.is_empty());
    assert!(o.len() < reply.len() * 3000);
    assert_eq!(o, reply.repeat(o.len() / reply.len()));
}

// 以下は、色の状態を 1 つの型（`ColorState`）にまとめる前の動作を固定するテスト（#146）。

#[test]
fn reset_with_theme_colors_does_not_report_a_change() {
    let mut t = term();
    w(&mut t, "\x1bc");
    assert!(!t.take_color_changes().any());
    t.reset();
    assert!(!t.take_color_changes().any());
}

#[test]
fn terminal_reset_restores_colors_and_clears_stack() {
    let mut t = term();
    w(&mut t, "\x1b]21;foreground=red\x07\x1b[#P");
    t.take_color_changes().any();
    t.reset();
    assert!(t.take_color_changes().any());
    assert_eq!(t.colors(), &Colors::from_theme(&Theme::default()));
    w(&mut t, "\x1b[#R");
    assert_eq!(out(&mut t), "\x1b[0;0#Q");
}

#[test]
fn change_and_restore_in_one_osc_does_not_report_a_change() {
    let mut t = term();
    // キーだけは既定（テーマの色）に戻す
    w(&mut t, "\x1b]21;foreground=red;foreground\x07");
    assert_eq!(t.colors(), &Colors::from_theme(&Theme::default()));
    assert!(!t.take_color_changes().any());
    // 空の値は動的（`None`）に戻す
    w(
        &mut t,
        "\x1b]21;selection_foreground=#102030;selection_foreground=\x07",
    );
    assert_eq!(t.colors().selection_foreground, None);
    assert!(!t.take_color_changes().any());
}

#[test]
fn pop_of_the_same_colors_does_not_report_a_change() {
    let mut t = term();
    w(&mut t, "\x1b]21;foreground=red\x07\x1b[#P");
    t.take_color_changes().any();
    w(&mut t, "\x1b[#Q");
    assert_eq!(t.colors().foreground, [0xff, 0, 0]);
    assert!(!t.take_color_changes().any());
}

#[test]
fn set_theme_reports_a_change_even_with_the_same_theme() {
    let mut t = term();
    t.set_theme(Theme::default());
    assert!(t.take_color_changes().any());
}

#[test]
fn set_theme_keeps_the_stack() {
    let mut t = term();
    w(&mut t, "\x1b]21;foreground=red\x07\x1b[#P");
    t.set_theme(Theme {
        foreground: [1, 2, 3],
        ..Theme::default()
    });
    assert_eq!(t.colors().foreground, [1, 2, 3]);
    t.take_color_changes().any();
    w(&mut t, "\x1b[#Q");
    assert_eq!(t.colors().foreground, [0xff, 0, 0]);
    assert!(t.take_color_changes().any());
}

/// 256 色すべてを OSC 4 で問い合わせ、返事の色を番号の順に並べる。
fn query_whole_palette(t: &mut Terminal) -> Vec<Rgb> {
    let mut q = String::from("\x1b]4");
    for i in 0..256 {
        q.push_str(&format!(";{i};?"));
    }
    q.push('\x07');
    w(t, &q);
    let reply = out(t);
    let mut found = Vec::new();
    for (i, part) in reply.split('\x07').filter(|p| !p.is_empty()).enumerate() {
        let rest = part
            .strip_prefix(&format!("\x1b]4;{i};rgb:"))
            .unwrap_or_else(|| panic!("{i} 番の返事が違う: {part:?}"));
        let c: Vec<u8> = rest
            .split('/')
            .map(|h| u8::from_str_radix(&h[..2], 16).unwrap())
            .collect();
        found.push([c[0], c[1], c[2]]);
    }
    assert_eq!(found.len(), 256);
    found
}

#[test]
fn osc_4_replies_and_the_palette_agree_after_set_and_reset() {
    let mut t = term();
    let theme = Theme {
        ansi: [[0x10, 0x20, 0x30]; 16],
        ..Theme::default()
    };
    t.set_theme(theme.clone());
    assert_eq!(
        t.take_color_changes(),
        ColorChanges {
            colors: true,
            palette: true
        }
    );
    assert_eq!(query_whole_palette(&mut t), t.colors().palette.to_vec());
    assert_eq!(t.colors().palette, theme.palette_table());

    // OSC 4 で境目の色を変える。256 色の表の印だけが立つ
    w(
        &mut t,
        "\x1b]4;15;#010203;16;#040506;231;#070809;232;#0a0b0c;255;#0d0e0f\x07",
    );
    assert_eq!(
        t.take_color_changes(),
        ColorChanges {
            colors: false,
            palette: true
        }
    );
    let mut expected = theme.palette_table();
    expected[15] = [1, 2, 3];
    expected[16] = [4, 5, 6];
    expected[231] = [7, 8, 9];
    expected[232] = [10, 11, 12];
    expected[255] = [13, 14, 15];
    assert_eq!(t.colors().palette, expected);
    assert_eq!(query_whole_palette(&mut t), expected.to_vec());

    // OSC 104 で 1 つだけ戻し、続けて全部戻す
    w(&mut t, "\x1b]104;232\x07");
    expected[232] = theme.palette(232);
    assert_eq!(t.colors().palette, expected);
    assert_eq!(query_whole_palette(&mut t), expected.to_vec());
    w(&mut t, "\x1b]104\x07");
    assert_eq!(t.colors().palette, theme.palette_table());
    assert_eq!(query_whole_palette(&mut t), theme.palette_table().to_vec());
    assert_eq!(
        t.take_color_changes(),
        ColorChanges {
            colors: false,
            palette: true
        }
    );
}

#[test]
fn osc_10_alone_does_not_report_a_palette_change() {
    let mut t = term();
    w(&mut t, "\x1b]10;#010203\x07");
    assert_eq!(
        t.take_color_changes(),
        ColorChanges {
            colors: true,
            palette: false
        }
    );
    // 同じ値を書いても印は立たない
    w(&mut t, "\x1b]10;#010203\x07\x1b]4;3;#c4a000\x07");
    assert_eq!(t.take_color_changes(), ColorChanges::default());
    // 古い API は、どちらかが変わったかを返して両方の印を消す
    w(&mut t, "\x1b]4;3;#010203\x07");
    assert!(t.take_color_changes().any());
    assert_eq!(t.take_color_changes(), ColorChanges::default());
}

// ---- OSC 4・10・11・12 の問い合わせと設定 ----

#[test]
fn osc_color_queries_use_theme() {
    let mut t = term();
    t.set_theme(Theme {
        foreground: [0x11, 0x22, 0x33],
        background: [0xaa, 0xbb, 0xcc],
        cursor: [0x01, 0x80, 0xff],
        ..Theme::default()
    });
    w(&mut t, "\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b]12;?\x1b\\");
    assert_eq!(
        out(&mut t),
        "\x1b]10;rgb:1111/2222/3333\x1b\\\x1b]11;rgb:aaaa/bbbb/cccc\x1b\\\
         \x1b]12;rgb:0101/8080/ffff\x1b\\"
    );
}

#[test]
fn osc_4_palette_queries() {
    let mut t = term();
    w(&mut t, "\x1b]4;1;?;16;?;196;?;255;?\x07");
    assert_eq!(
        out(&mut t),
        "\x1b]4;1;rgb:cccc/0000/0000\x07\x1b]4;16;rgb:0000/0000/0000\x07\
         \x1b]4;196;rgb:ffff/0000/0000\x07\x1b]4;255;rgb:eeee/eeee/eeee\x07"
    );
}

#[test]
fn osc_color_set_changes_colors_not_theme() {
    let mut t = term();
    w(&mut t, "\x1b]10;rgb:ff/00/00\x07\x1b]4;1;#ff0000\x07");
    assert!(out(&mut t).is_empty());
    assert_eq!(t.theme(), &Theme::default());
    assert_eq!(t.colors().foreground, [0xff, 0x00, 0x00]);
    assert_eq!(t.colors().palette[1], [0xff, 0x00, 0x00]);
}

// ---- 色の積み重ねの CSI と OSC の形 ----

#[test]
fn colour_stack_csi_forms() {
    let mut t = term();
    // 2 つ目のパラメーターは見ない。印や中間バイトの違うものは扱わない。
    t.write(b"\x1b]10;#010101\x07\x1b[0;3#P\x1b[?#P\x1b[!#P\x1b[#R");
    assert_eq!(t.take_output(), b"\x1b[1;1#Q");
    t.write(b"\x1b]10;#020202\x07\x1b[?#Q\x1b[#Q");
    assert_eq!(t.colors().foreground, [1, 1, 1]);
    t.write(b"\x1b[5#R");
    assert_eq!(t.take_output(), b"\x1b[0;0#Q");
}

#[test]
fn colour_stack_osc_forms() {
    let mut t = term();
    // BEL でも ST でも積み、戻す。
    t.write(b"\x1b]10;#010101\x07\x1b]30001\x1b\\\x1b]30001\x07\x1b[#R");
    assert_eq!(t.take_output(), b"\x1b[2;2#Q");
    t.write(b"\x1b]10;#020202\x07\x1b]30101\x1b\\");
    assert_eq!(t.colors().foreground, [1, 1, 1]);
    // `;` の付いたもの・先頭に 0 の付いたものは扱わない。
    t.write(b"\x1b]30001;x\x07\x1b]030001\x07\x1b]30101;\x07\x1b[#R");
    assert_eq!(t.take_output(), b"\x1b[1;1#Q");
    assert!(t.take_events().is_empty());
}

#[test]
fn colour_stack_osc_goes_to_the_host_when_registered() {
    let mut t = term();
    t.write(b"\x1b]10;#010101\x07\x1b[#P\x1b]10;#020202\x07");
    t.register_osc(30001);
    t.register_osc(30101);
    t.write(b"\x1b]30001\x07\x1b]30101\x1b\\\x1b]030001\x07");
    // 積まれず、戻らない。
    assert_eq!(t.colors().foreground, [2, 2, 2]);
    t.write(b"\x1b[#R");
    assert_eq!(t.take_output(), b"\x1b[1;1#Q");
    assert_eq!(
        t.take_events(),
        vec![
            Event::Osc {
                ident: 30001,
                data: vec![]
            },
            Event::Osc {
                ident: 30101,
                data: vec![]
            },
            Event::Osc {
                ident: 30001,
                data: vec![]
            },
        ]
    );
    // CSI の形は登録に関わらず積む。
    t.write(b"\x1b[#P\x1b[#R");
    assert_eq!(t.take_output(), b"\x1b[2;2#Q");
}

// ---- 256 色の既定の色 ----

/// xterm の式で計算した `index` 番の色。16〜231 は 6x6x6 の立方体（段は 0 なら 0、それ以外は
/// 55 + 40 × 段）、232〜255 は 24 段階の灰色（8 + 10 × 段）。
fn xterm_color(ansi: &[Rgb; 16], index: usize) -> Rgb {
    if index < 16 {
        return ansi[index];
    }
    if index >= 232 {
        let v = (8 + 10 * (index - 232)) as u8;
        return [v, v, v];
    }
    let n = index - 16;
    let level = |step: usize| if step == 0 { 0 } else { (55 + 40 * step) as u8 };
    [level(n / 36), level(n / 6 % 6), level(n % 6)]
}

#[test]
fn all_256_defaults_follow_the_xterm_formula() {
    let theme = Theme::default();
    let table = theme.palette_table();
    for (i, c) in table.iter().enumerate() {
        assert_eq!(*c, xterm_color(&theme.ansi, i), "{i} 番");
        assert_eq!(*c, theme.palette(i as u8), "{i} 番");
    }
}

#[test]
fn boundaries_of_the_cube_and_the_grays() {
    let theme = Theme::default();
    let t = theme.palette_table();
    assert_eq!(t[15], [0xee, 0xee, 0xec]);
    assert_eq!(t[16], [0, 0, 0]);
    assert_eq!(t[17], [0, 0, 95]);
    assert_eq!(t[196], [255, 0, 0]);
    assert_eq!(t[231], [255, 255, 255]);
    assert_eq!(t[232], [8, 8, 8]);
    assert_eq!(t[255], [238, 238, 238]);
}

#[test]
fn the_theme_overrides_only_the_first_16() {
    let mut ansi = [[0; 3]; 16];
    for (i, c) in ansi.iter_mut().enumerate() {
        *c = [i as u8, 0x80, 0xff - i as u8];
    }
    let theme = Theme {
        ansi,
        ..Theme::default()
    };
    let table = theme.palette_table();
    assert_eq!(table[..16], ansi);
    assert_eq!(table[16..], Theme::default().palette_table()[16..]);
}
