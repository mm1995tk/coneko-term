use super::*;

#[derive(Default)]
struct PerformRec(Vec<Ev>);

impl Perform for PerformRec {
    fn print(&mut self, c: char) {
        self.0.push(Ev::Print(c));
    }
    fn execute(&mut self, byte: u8) {
        self.0.push(Ev::Control(byte));
    }
    fn esc_dispatch(&mut self, inter: &[u8], byte: u8) {
        self.0.push(Ev::Esc(inter.to_vec(), byte));
    }
    fn csi_dispatch(&mut self, params: &Params, inter: &[u8], marker: Option<u8>, action: u8) {
        self.0.push(Ev::Csi {
            params: groups(params),
            inter: inter.to_vec(),
            marker,
            action,
        });
    }
    fn osc_dispatch(&mut self, data: &[u8], bell: bool) {
        self.0.push(Ev::Osc(data.to_vec(), bell));
    }
    fn dcs_dispatch(
        &mut self,
        params: &Params,
        inter: &[u8],
        marker: Option<u8>,
        action: u8,
        data: &[u8],
    ) {
        self.0.push(Ev::Dcs {
            params: groups(params),
            inter: inter.to_vec(),
            marker,
            action,
            data: data.to_vec(),
        });
    }
    fn apc_dispatch(&mut self, data: &[u8]) {
        self.0.push(Ev::Apc(data.to_vec()));
    }
}

/// キーとパラメーターから、パーサーが分けたときの CSI の構文に戻す。
fn csi_syntax(key: CsiKey, params: Vec<Vec<u32>>) -> Ev {
    Ev::Csi {
        params,
        inter: key.intermediate.into_iter().collect(),
        marker: key.private_marker,
        action: key.final_byte,
    }
}

/// 型を割り当てた命令を、パーサーが分けたときの構文に戻す（[`Parser`] の結果と比べるため）。
/// 値は規格定義の crate から作る（バイトのリテラルの期待値は、各機能のテストに書く）。
/// 型を割り当てた命令は、元の構文に戻せる形（元の終端バイト・中身・パラメーター）を持つので、
/// 戻したものはパーサーの結果と 1 対 1 で一致する。
fn syntax(evs: Vec<Ev>) -> Vec<Ev> {
    evs.into_iter()
        .map(|ev| match ev {
            Ev::Charset(charset::Command::Designate(d)) => {
                Ev::Esc(vec![d.set.designator_94()], d.final_byte)
            }
            Ev::Charset(charset::Command::Select(shift)) => match shift {
                LockingShift::Ls0 => Ev::Control(u8::from(C0::Si)),
                LockingShift::Ls1 => Ev::Control(u8::from(C0::So)),
                LockingShift::Ls2 => Ev::Esc(vec![], u8::from(IndependentControl::Ls2)),
                LockingShift::Ls3 => Ev::Esc(vec![], u8::from(IndependentControl::Ls3)),
            },
            Ev::Cursor(cursor::Command::Save) => Ev::Esc(vec![], u8::from(EscFinal::Decsc)),
            Ev::Cursor(cursor::Command::Restore) => Ev::Esc(vec![], u8::from(EscFinal::Decrc)),
            Ev::Cursor(cursor::Command::SaveSco) => {
                csi_syntax(xterm::ControlSequence::Scosc.key(), vec![])
            }
            Ev::Cursor(cursor::Command::RestoreSco) => {
                csi_syntax(xterm::ControlSequence::Scorc.key(), vec![])
            }
            Ev::CursorStyle { params, .. } => {
                csi_syntax(dec::ControlSequence::Decscusr.key(), params)
            }
            Ev::Index(index::Command::Index) => Ev::Esc(vec![], dec::C1::Ind.esc_final()),
            Ev::Index(index::Command::NextLine) => Ev::Esc(vec![], C1::Nel.esc_final()),
            Ev::Index(index::Command::ReverseIndex) => Ev::Esc(vec![], C1::Ri.esc_final()),
            Ev::Index(index::Command::LineFeed(c)) => Ev::Control(match c {
                index::Control::Lf => u8::from(C0::Lf),
                index::Control::Vt => u8::from(C0::Vt),
                index::Control::Ff => u8::from(C0::Ff),
            }),
            Ev::Tab { op: TabOp::Set, .. } => Ev::Esc(vec![], C1::Hts.esc_final()),
            Ev::Tab { params, .. } => csi_syntax(ControlSequence::Tbc.key(), params),
            Ev::Edit { function, params } => csi_syntax(function.key(), params),
            Ev::Repeat { params, .. } => csi_syntax(ControlSequence::Rep.key(), params),
            Ev::Terminal(terminal::Command::Bell) => Ev::Control(u8::from(C0::Bel)),
            Ev::Terminal(terminal::Command::FullReset) => {
                Ev::Esc(vec![], u8::from(IndependentControl::Ris))
            }
            Ev::Terminal(terminal::Command::AlignmentTest) => Ev::Esc(
                vec![dec::HashFinal::INTERMEDIATE],
                u8::from(dec::HashFinal::Decaln),
            ),
            Ev::Cursor(cursor::Command::Backspace) => Ev::Control(u8::from(C0::Bs)),
            Ev::Cursor(cursor::Command::Tab) => Ev::Control(u8::from(C0::Ht)),
            Ev::Cursor(cursor::Command::CarriageReturn) => Ev::Control(u8::from(C0::Cr)),
            Ev::CursorMove {
                function, params, ..
            } => Ev::Csi {
                params,
                inter: vec![],
                marker: None,
                action: function.key().final_byte,
            },
            Ev::Prompt { data, bell, .. } => Ev::Osc(data, bell),
            Ev::Colour { data, bell, .. } => Ev::Osc(data, bell),
            Ev::Clipboard { data, bell, .. } => Ev::Osc(data, bell),
            Ev::Notification { data, bell, .. } => Ev::Osc(data, bell),
            Ev::TypedOsc { data, bell, .. } => Ev::Osc(data, bell),
            Ev::Erase { function, params } => Ev::Csi {
                params,
                inter: vec![],
                marker: None,
                action: match function {
                    Function::InPage(_) => ControlSequence::Ed.key().final_byte,
                    Function::InLine(_) => ControlSequence::El.key().final_byte,
                    Function::Characters(_) => ControlSequence::Ech.key().final_byte,
                },
            },
            Ev::Report { query, params } => csi_syntax(query.key(), params),
            Ev::ColourStackCsi { function, params } => csi_syntax(function.csi_key(), params),
            Ev::ColourStackOsc { function, bell } => {
                let number = function.osc_number().expect("OSC の形のある操作");
                Ev::Osc(number.to_string().into_bytes(), bell)
            }
            Ev::Rendition { params, .. } => csi_syntax(ControlSequence::Sgr.key(), params),
            Ev::Rect { op, params } => csi_syntax(
                match op {
                    RectOp::Change(..) => dec::ControlSequence::Deccara.key(),
                    RectOp::Reverse(..) => dec::ControlSequence::Decrara.key(),
                    RectOp::Extent(_) => dec::ControlSequence::Decsace.key(),
                },
                params,
            ),
            Ev::Mode {
                op: ModeOp::Keypad(k),
                ..
            } => Ev::Esc(
                vec![],
                match k {
                    Keypad::Application => u8::from(EscFinal::Deckpam),
                    Keypad::Numeric => u8::from(EscFinal::Deckpnm),
                },
            ),
            Ev::Mode { op, params } => csi_syntax(
                match op {
                    ModeOp::Set(Kind::Ansi, _) => ControlSequence::Sm.key(),
                    ModeOp::Reset(Kind::Ansi, _) => ControlSequence::Rm.key(),
                    ModeOp::Set(Kind::Private, _) => dec::ControlSequence::Decset.key(),
                    ModeOp::Reset(Kind::Private, _) => dec::ControlSequence::Decrst.key(),
                    ModeOp::Save(_) => xterm::ControlSequence::Xtsave.key(),
                    ModeOp::Restore(_) => xterm::ControlSequence::Xtrestore.key(),
                    ModeOp::Keypad(_) => unreachable!(),
                },
                params,
            ),
            Ev::MultiCursor { params, .. } => {
                csi_syntax(kitty::ControlSequence::MultipleCursors.key(), params)
            }
            Ev::Scroll { function, params } => csi_syntax(function.key(), params),
            Ev::Keyboard { function, params } => csi_syntax(function.key(), params),
            Ev::Graphics(control, payload) => {
                let mut data = vec![b'G'];
                data.extend(control);
                if let Some(payload) = payload {
                    data.push(b';');
                    data.extend(payload);
                }
                Ev::Apc(data)
            }
            ev => ev,
        })
        .collect()
}

/// UTF-8 や制御シーケンスの途中で入力が途切れても、一括で渡したときと同じ命令が同じ順で届く。
#[test]
fn fixed_inputs_are_split_invariant() {
    for input in test_inputs::fixed() {
        decode_all_splits(input);
    }
}

/// 回数の途中や区切り文字の直後で書き込みが途切れても、桁や引数の境界がずれない。
/// 最大値を超える数も含め、分割した結果を一括入力と比較する。
#[test]
fn count_commands_are_split_invariant() {
    for action in ['@', 'P', 'L', 'M', 'X', 'S', 'T', 'b'] {
        for params in [
            "",
            "0",
            ";",
            "3",
            "4294967295",
            "99999999999",
            "2;9",
            "0;9",
            "5:7",
            ";5",
        ] {
            let input = format!("\x1b[{params}{action}");
            decode_all_splits(input.as_bytes());
        }
    }
}

/// 型付き命令から元の構文を再構成し、同じ入力を Parser だけで読んだ結果と比べて情報の欠落を検出する。
#[test]
fn fixed_inputs_match_parser() {
    for input in test_inputs::fixed() {
        let mut parser = Parser::new();
        let mut rec = PerformRec::default();
        parser.advance(&mut rec, input);
        assert_eq!(syntax(decode(input)), rec.0, "Parser と一致: {input:?}");
    }
}

/// 乱数で作った入力を途中で切り、分割による差と Parser との差を調べる。
/// 次の入力に未完成の命令を持ち越す場合も比べる。
#[test]
fn random_inputs_match_parser_and_are_split_invariant() {
    let mut rng = test_inputs::XorShift(0x9E37_79B9_7F4A_7C15);
    let mut decoder = Decoder::new();
    let mut parser = Parser::new();
    let mut rec = Rec::default();
    let mut perform_rec = PerformRec::default();
    for _ in 0..2000 {
        let seed = rng.next();
        let len = (rng.next() % 301) as usize;
        let input = test_inputs::random(seed, len);
        let cut = (rng.next() % (input.len() as u64 + 1)) as usize;

        let whole = decode(&input);
        let mut whole_parser = Parser::new();
        let mut whole_rec = PerformRec::default();
        whole_parser.advance(&mut whole_rec, &input);
        assert_eq!(
            syntax(whole.clone()),
            whole_rec.0,
            "Parser と一致: seed={seed:#x}"
        );

        let mut split = Decoder::new();
        let mut split_rec = Rec::default();
        split.advance(&mut split_rec, &input[..cut]);
        split.advance(&mut split_rec, &input[cut..]);
        assert_eq!(split_rec.0, whole, "{cut} で分割: seed={seed:#x}");

        // 同じ Decoder と Parser を使い続け、前の入力の途中の状態も引き継ぐ。
        decoder.advance(&mut rec, &input[..cut]);
        decoder.advance(&mut rec, &input[cut..]);
        parser.advance(&mut perform_rec, &input);
        assert_eq!(
            syntax(std::mem::take(&mut rec.0)),
            perform_rec.0,
            "状態を引き継ぐ: seed={seed:#x}"
        );
        perform_rec.0.clear();
    }
}
