//! 端末への問い合わせ（DA・DSR・DECRQM）と、その返答の書き出し。
//!
//! 値の定義は `terminal-control-functions` の `ecma48` と `dec` のものを使う。返答に入れる値（名乗る属性、
//! カーソルの位置、モードの状態）は端末本体が決めて [`Reply`] に入れる。ここは渡された値を書き出すだけ。

pub use terminal_control_functions::dec::ModeStatus;
pub use terminal_control_functions::ecma48::DeviceStatus;

use crate::codec::support::parser::Params;
use crate::codec::support::sequence::{first_param, single_intermediate, write_csi};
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

/// モードの名前空間（[`crate::codec::command::mode::Kind`] と同じ型）。
pub use crate::codec::command::mode::Kind as ModeKind;

/// DECRQM で問い合わせたモード。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModeQuery {
    /// 名前空間。
    pub kind: ModeKind,
    /// 書かれたままの番号（知らない番号も返答でそのまま返す）。
    pub number: u32,
}

impl Query {
    /// 問い合わせのキー（印・中間バイト・終端バイト）。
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

impl Command<'_> {
    /// 問い合わせのキー（印・中間バイト・終端バイト）。
    pub const fn key(self) -> CsiKey {
        self.query.key()
    }
}

/// CSI を問い合わせにする。問い合わせでなければ `None`。
///
/// 値は最初のパラメーター（サブパラメーターの先頭、無ければ 0）で決める。DA・Secondary DA は 0、
/// DSR は 5 か 6、`CSI ? n` は 6 のときだけ。DECRQM は番号によらない。中間バイトが 2 つ以上なら `None`。
#[inline]
pub fn from_csi<'a>(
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

/// 問い合わせへの返答。値は端末本体が決めて入れる。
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

#[cfg(test)]
mod tests {
    use super::{ModeKind, ModeQuery, PositionForm};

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
}
