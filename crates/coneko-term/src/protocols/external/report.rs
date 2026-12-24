//! 端末への問い合わせ（DA・DSR・DECRQM）の読み取りと返答の書き出し、返答に入れる値の決め方。
//!
//! 値の定義は `terminal-control-functions` の `ecma48` と `dec` のものを使う。返答に入れる値（名乗る属性、
//! カーソルの位置）をここで決めて [`Reply`] に入れて返す（[`apply`]）。返答の残り枠に
//! 通して PTY へ書くのは入出力の係（`crate::driver`）。色の積み上げ（`CSI #` の 3 つ、OSC 30001・30101）は
//! [`crate::protocols::external::color::stack`] が受け持つ。
//!
//! モード（`crate::protocols::modes`）は使わない。カーソルの位置に要る原点モード（DECOM）は値で受け取る。
//! DECRQM は、問い合わせたモード（[`ModeQuery`]）を [`Output::ModeAsked`] で返し、入出力の係がモードの状態
//! （`terminal-control-functions` の `dec::ModeStatus`）を調べて [`ModeQuery::reply`] で返答にする。

pub use terminal_control_functions::dec::ModeStatus;
pub use terminal_control_functions::ecma48::DeviceStatus;

use crate::terminal::screen::Screen;

use crate::vt::parser::Params;
use crate::vt::sequence::{first_param, single_intermediate, write_csi};
use terminal_control_functions::dec::{self, PrivateDeviceStatus};
use terminal_control_functions::ecma48::{self, CsiKey};

/// 問い合わせ 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何を問い合わせたか。
    pub query: Query,
    /// 書かれたままのパラメーター（元の構文に戻すため。値は [`Command::query`] に読んである）。
    pub params: &'a Params,
}

/// 問い合わせの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    /// DA（`CSI c`・`CSI 0 c`）。
    PrimaryDeviceAttributes,
    /// Secondary DA（`CSI > c`・`CSI > 0 c`）。
    SecondaryDeviceAttributes,
    /// DSR の状態の要求（`CSI 5 n`）。
    DeviceStatus,
    /// カーソルの位置の要求（`CSI 6 n` と `CSI ? 6 n`）。
    CursorPosition(PositionForm),
    /// DECRQM（`CSI Pa $ p`・`CSI ? Pd $ p`）。
    Mode(ModeQuery),
}

/// カーソルの位置の報告の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PositionForm {
    /// CPR（`CSI 行;列 R`）。DSR 6 への返答。
    Cpr,
    /// DECXCPR（`CSI ? 行;列 R`）。`CSI ? 6 n` への返答。
    Decxcpr,
}

/// DECRQM で問い合わせたモードの名前空間。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeKind {
    /// ANSI のモード（`CSI Pa $ p`）。
    Ansi,
    /// DEC の私用のモード（`CSI ? Pd $ p`）。
    Private,
}

/// DECRQM で問い合わせたモード。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeQuery {
    /// 名前空間。
    pub kind: ModeKind,
    /// 書かれたままの番号（知らない番号も返答でそのまま返す）。
    pub number: u32,
}

impl ModeQuery {
    /// このモードの状態 `status` を入れた返答（DECRPM）。
    pub(crate) fn reply(self, status: ModeStatus) -> Reply<'static> {
        Reply::Mode {
            query: self,
            status,
        }
    }
}

impl Query {
    /// 問い合わせのキー（印・中間バイト・終端バイト）。
    #[cfg(test)]
    pub const fn key(self) -> CsiKey {
        match self {
            Query::PrimaryDeviceAttributes => ecma48::ControlSequence::Da.key(),
            Query::SecondaryDeviceAttributes => dec::ControlSequence::SecondaryDa.key(),
            Query::DeviceStatus | Query::CursorPosition(PositionForm::Cpr) => {
                ecma48::ControlSequence::Dsr.key()
            }
            Query::CursorPosition(PositionForm::Decxcpr) => dec::ControlSequence::PrivateDsr.key(),
            Query::Mode(ModeQuery {
                kind: ModeKind::Ansi,
                ..
            }) => dec::ControlSequence::DecrqmAnsi.key(),
            Query::Mode(ModeQuery {
                kind: ModeKind::Private,
                ..
            }) => dec::ControlSequence::DecrqmPrivate.key(),
        }
    }
}

/// CSI を問い合わせにする。問い合わせでなければ `None`。
///
/// 値は最初のパラメーター（サブパラメーターの先頭、無ければ 0）で決める。DA・Secondary DA は 0、
/// DSR は 5 か 6、`CSI ? n` は 6 のときだけ。DECRQM は番号によらない。中間バイトが 2 つ以上なら `None`。
#[inline]
pub(crate) fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    // パラメーターは、キーが問い合わせに当たったときだけ読む（SGR などの多い CSI で読まないため）
    let first = || first_param(params);
    let query = if let Some(function) = ecma48::ControlSequence::from_key(key) {
        match function {
            ecma48::ControlSequence::Da if first() == 0 => Query::PrimaryDeviceAttributes,
            ecma48::ControlSequence::Dsr => match DeviceStatus::try_from(first()).ok()? {
                DeviceStatus::StatusRequest => Query::DeviceStatus,
                DeviceStatus::PositionRequest => Query::CursorPosition(PositionForm::Cpr),
                DeviceStatus::Ready => return None,
            },
            _ => return None,
        }
    } else {
        match dec::ControlSequence::from_key(key)? {
            dec::ControlSequence::SecondaryDa if first() == 0 => Query::SecondaryDeviceAttributes,
            dec::ControlSequence::PrivateDsr => {
                match PrivateDeviceStatus::try_from(first()).ok()? {
                    PrivateDeviceStatus::ExtendedPositionRequest => {
                        Query::CursorPosition(PositionForm::Decxcpr)
                    }
                }
            }
            dec::ControlSequence::DecrqmAnsi => Query::Mode(ModeQuery {
                kind: ModeKind::Ansi,
                number: first(),
            }),
            dec::ControlSequence::DecrqmPrivate => Query::Mode(ModeQuery {
                kind: ModeKind::Private,
                number: first(),
            }),
            _ => return None,
        }
    };
    Some(Command { query, params })
}

/// 問い合わせへの返答。値は実行（`apply`）が決めて入れる（DECRQM のモードの状態だけは入出力の係が調べる）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply<'a> {
    /// Primary DA の返答（`CSI ? Ps;… c`）。名乗る属性を並べる。
    PrimaryDeviceAttributes(&'a [u32]),
    /// Secondary DA の返答（`CSI > Pp;Pv;Pc c`）。
    SecondaryDeviceAttributes {
        /// 端末の種類（Pp）。
        terminal_type: u32,
        /// 版（Pv）。
        version: u32,
        /// ROM の番号（Pc）。
        rom: u32,
    },
    /// DSR（`CSI Ps n`）。
    DeviceStatus(DeviceStatus),
    /// カーソルの位置（`CSI 行;列 R`・`CSI ? 行;列 R`）。行と列は 1 始まり。
    CursorPosition {
        /// 報告の形。
        form: PositionForm,
        /// 行（1 始まり）。
        row: usize,
        /// 列（1 始まり）。
        column: usize,
    },
    /// DECRPM（`CSI Pa;Ps $ y`・`CSI ? Pd;Ps $ y`）。
    Mode {
        /// 問い合わせたモード。
        query: ModeQuery,
        /// モードの状態。
        status: ModeStatus,
    },
}

impl Reply<'_> {
    /// 返答のバイト列を `out` の後ろに書く。
    pub fn write(self, out: &mut Vec<u8>) {
        match self {
            Reply::PrimaryDeviceAttributes(attributes) => {
                let key = dec::ControlSequence::PrimaryDaReport.key();
                write_csi(out, key, attributes.iter().map(|&a| u64::from(a)));
            }
            Reply::SecondaryDeviceAttributes {
                terminal_type,
                version,
                rom,
            } => write_csi(
                out,
                dec::ControlSequence::SecondaryDa.key(),
                [terminal_type.into(), version.into(), rom.into()],
            ),
            Reply::DeviceStatus(status) => write_csi(
                out,
                ecma48::ControlSequence::Dsr.key(),
                [u32::from(status).into()],
            ),
            Reply::CursorPosition { form, row, column } => {
                let key = match form {
                    PositionForm::Cpr => ecma48::ControlSequence::Cpr.key(),
                    PositionForm::Decxcpr => dec::ControlSequence::Decxcpr.key(),
                };
                write_csi(out, key, [row as u64, column as u64]);
            }
            Reply::Mode { query, status } => {
                let key = match query.kind {
                    ModeKind::Ansi => dec::ControlSequence::DecrpmAnsi.key(),
                    ModeKind::Private => dec::ControlSequence::DecrpmPrivate.key(),
                };
                write_csi(out, key, [query.number.into(), u32::from(status).into()]);
            }
        }
    }
}

/// Primary DA で名乗る属性。VT100 に Advanced Video Option を付けたもの（1 と 2）。
const PRIMARY_DEVICE_ATTRIBUTES: &[u32] = &[1, 2];

/// Secondary DA で名乗る値。端末の種類 0（VT100）、版 276（xterm の版に合わせる）、ROM 0。
const SECONDARY_DEVICE_ATTRIBUTES: Reply<'static> = Reply::SecondaryDeviceAttributes {
    terminal_type: 0,
    version: 276,
    rom: 0,
};

/// 問い合わせ 1 つの結果（[`apply`]）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Output {
    /// そのまま書ける返答。
    Reply(Reply<'static>),
    /// DECRQM でモードを問い合わせた。返答に入れるモードの状態は入出力の係が調べ、[`ModeQuery::reply`] で返答にする。
    ModeAsked(ModeQuery),
}

/// DA・DSR・DECRQM。問い合わせへの返答か、問い合わせたモードを返す。画面は読むだけ。`origin` は原点モード
/// （DECOM）が有効か（カーソルの位置の報告に使う）。
pub(crate) fn apply(screen: &Screen, origin: bool, command: Command<'_>) -> Output {
    Output::Reply(match command.query {
        Query::PrimaryDeviceAttributes => Reply::PrimaryDeviceAttributes(PRIMARY_DEVICE_ATTRIBUTES),
        Query::SecondaryDeviceAttributes => SECONDARY_DEVICE_ATTRIBUTES,
        Query::DeviceStatus => Reply::DeviceStatus(DeviceStatus::Ready),
        Query::CursorPosition(form) => cursor_position(screen, origin, form),
        Query::Mode(query) => return Output::ModeAsked(query),
    })
}

/// CPR・DECXCPR に入れる位置。原点モード（`origin`）では、スクロール範囲の上端から数える。
fn cursor_position(screen: &Screen, origin: bool, form: PositionForm) -> Reply<'static> {
    let c = screen.cursor();
    let top = if origin { screen.scroll_region().0 } else { 0 };
    Reply::CursorPosition {
        form,
        row: c.y.saturating_sub(top) + 1,
        column: c.x + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::Query;
    use super::{ModeKind, ModeQuery, PositionForm};
    use crate::vt::parser::read_csi;

    /// 読んだ問い合わせと引数。問い合わせでなければ `None`。
    fn read(bytes: &[u8]) -> Vec<Option<(Query, Vec<Vec<u32>>)>> {
        read_csi(bytes, |p, i, m, a| {
            super::from_csi(p, i, m, a).map(|c| (c.query, c.params.to_groups()))
        })
    }

    fn written(reply: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let mut out = b"x".to_vec();
        reply(&mut out);
        // 前に書いてあるものは残す
        assert_eq!(out[0], b'x');
        out.split_off(1)
    }

    #[test]
    fn report_replies() {
        use super::{DeviceStatus, ModeStatus, Reply};
        let cases: [(Reply, &[u8]); 9] = [
            (Reply::PrimaryDeviceAttributes(&[1, 2]), b"\x1b[?1;2c"),
            (Reply::PrimaryDeviceAttributes(&[]), b"\x1b[?c"),
            (
                Reply::SecondaryDeviceAttributes {
                    terminal_type: 0,
                    version: 276,
                    rom: 0,
                },
                b"\x1b[>0;276;0c",
            ),
            (Reply::DeviceStatus(DeviceStatus::Ready), b"\x1b[0n"),
            (
                Reply::CursorPosition {
                    form: PositionForm::Cpr,
                    row: 3,
                    column: 40,
                },
                b"\x1b[3;40R",
            ),
            (
                Reply::CursorPosition {
                    form: PositionForm::Decxcpr,
                    row: 1,
                    column: 1,
                },
                b"\x1b[?1;1R",
            ),
            (
                Reply::Mode {
                    query: ModeQuery {
                        kind: ModeKind::Ansi,
                        number: 0,
                    },
                    status: ModeStatus::NotRecognized,
                },
                b"\x1b[0;0$y",
            ),
            (
                Reply::Mode {
                    query: ModeQuery {
                        kind: ModeKind::Private,
                        number: 2004,
                    },
                    status: ModeStatus::Set,
                },
                b"\x1b[?2004;1$y",
            ),
            (
                Reply::Mode {
                    query: ModeQuery {
                        kind: ModeKind::Private,
                        number: u32::MAX,
                    },
                    status: ModeStatus::Reset,
                },
                b"\x1b[?4294967295;2$y",
            ),
        ];
        for (reply, expected) in cases {
            assert_eq!(written(|out| reply.write(out)), expected, "{reply:?}");
        }
    }

    /// 問い合わせはモードを使わない。DECRQM は問い合わせたモードを返し、状態を入れた返答は入出力の係が作る。
    /// カーソルの位置は、渡された原点モードの値でスクロール範囲の上端から数える。
    #[test]
    fn apply_returns_mode_queries_and_uses_the_origin_flag() {
        use super::{apply, Command, ModeStatus, Output, Reply};
        use crate::terminal::screen::Screen;
        use crate::vt::parser::Params;
        let params = Params::default();
        let command = |query| Command {
            query,
            params: &params,
        };
        let mut screen = Screen::new(5, 10);
        screen.set_scroll_region(2, 4);
        screen.set_cursor(0, 3);
        let query = ModeQuery {
            kind: ModeKind::Private,
            number: 2004,
        };
        assert_eq!(
            apply(&screen, false, command(Query::Mode(query))),
            Output::ModeAsked(query)
        );
        assert_eq!(
            query.reply(ModeStatus::Set),
            Reply::Mode {
                query,
                status: ModeStatus::Set,
            }
        );
        let position = |origin| match apply(
            &screen,
            origin,
            command(Query::CursorPosition(PositionForm::Cpr)),
        ) {
            Output::Reply(Reply::CursorPosition { row, .. }) => row,
            other => panic!("{other:?}"),
        };
        assert_eq!(position(false), 4);
        assert_eq!(position(true), 2);
    }

    fn report(query: Query, params: Vec<Vec<u32>>) -> Option<(Query, Vec<Vec<u32>>)> {
        Some((query, params))
    }

    /// 終端が同じ c でも、印 > の有無で端末属性の一次・二次問い合わせを区別し、元の引数も保持する。
    #[test]
    fn device_attributes_queries() {
        assert_eq!(
            read(b"\x1b[c\x1b[0c\x1b[0;5c\x1b[>c\x1b[>0c"),
            [
                report(Query::PrimaryDeviceAttributes, vec![]),
                report(Query::PrimaryDeviceAttributes, vec![vec![0]]),
                report(Query::PrimaryDeviceAttributes, vec![vec![0], vec![5]]),
                report(Query::SecondaryDeviceAttributes, vec![]),
                report(Query::SecondaryDeviceAttributes, vec![vec![0]]),
            ]
        );
    }

    /// n で終わる問い合わせを、数値と印の組み合わせで端末状態・通常のカーソル位置・拡張カーソル位置に振り分ける。
    #[test]
    fn device_status_queries() {
        assert_eq!(
            read(b"\x1b[5n\x1b[6n\x1b[6:1n\x1b[?6n"),
            [
                report(Query::DeviceStatus, vec![vec![5]]),
                report(Query::CursorPosition(PositionForm::Cpr), vec![vec![6]]),
                report(Query::CursorPosition(PositionForm::Cpr), vec![vec![6, 1]]),
                report(Query::CursorPosition(PositionForm::Decxcpr), vec![vec![6]]),
            ]
        );
    }

    /// モード問い合わせの印と番号が欠けると、呼び出し側が別のモードに返答してしまう。
    /// 省略と最大値も含めて確認する。
    #[test]
    fn mode_queries_keep_the_number() {
        let mode = |kind, number| Query::Mode(ModeQuery { kind, number });
        assert_eq!(
            read(b"\x1b[$p\x1b[4$p\x1b[?2004$p\x1b[?4294967295$p"),
            [
                report(mode(ModeKind::Ansi, 0), vec![]),
                report(mode(ModeKind::Ansi, 4), vec![vec![4]]),
                report(mode(ModeKind::Private, 2004), vec![vec![2004]]),
                report(mode(ModeKind::Private, u32::MAX), vec![vec![u32::MAX]]),
            ]
        );
    }

    /// 終端だけが問い合わせと一致しても、引数や印が未対応なら返答を促す命令にしない。
    #[test]
    fn other_queries_stay_raw() {
        for input in [
            &b"\x1b[1c"[..],
            b"\x1b[>1c",
            b"\x1b[?c",
            b"\x1b[0n",
            b"\x1b[7n",
            b"\x1b[?5n",
            b"\x1b[>6n",
            b"\x1b[?1!$p",
            b"\x1b[1$$p",
            b"\x1b[>1$p",
        ] {
            assert_eq!(read(input), [None], "{input:?}");
        }
    }
}
