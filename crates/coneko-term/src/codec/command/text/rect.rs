//! 矩形の範囲の属性の命令（DECCARA・DECRARA・DECSACE）。
//!
//! 値の定義は `terminal-control-functions` の `dec` のものを使う。範囲を画面のどこに当てるか（原点モード・
//! スクロール範囲・画面の大きさ）と、DECRARA でどの属性を反転するかは端末本体が決める。

use crate::codec::command::text::rendition::{Attributes, ColourRule};
use crate::codec::support::parser::Params;
use crate::codec::support::sequence::{first_param, param, single_intermediate};
use terminal_control_functions::dec::{AttributeChangeExtent, ControlSequence};
use terminal_control_functions::ecma48::CsiKey;

/// 矩形の範囲の属性の命令 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command<'a> {
    /// 何をするか。値の読み取りはここで済んでいる。
    pub function: Function<'a>,
    /// 書かれたままのパラメーター（元の構文に戻すため）。
    pub params: &'a Params,
}

/// 矩形の範囲の属性の操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function<'a> {
    /// DECCARA（`CSI Pt;Pl;Pb;Pr;Ps… $ r`）。範囲に属性を当てる。属性は 5 つ目からを SGR と同じに読む。
    Change {
        /// 範囲。
        area: Area,
        /// 当てる属性。
        attributes: Attributes<'a>,
    },
    /// DECRARA（`CSI Pt;Pl;Pb;Pr;Ps… $ t`）。範囲の属性を反転する。属性は 5 つ目から。色の指定の
    /// `;` 形式で 2 つ目が 5・2 以外のときは、SGR と違ってそれを読み捨てない。
    Reverse {
        /// 範囲。
        area: Area,
        /// 反転する属性。
        attributes: Attributes<'a>,
    },
    /// DECSACE（`CSI Ps * x`）。DECCARA・DECRARA の範囲の形を選ぶ。
    SelectExtent(Extent),
}

/// DECCARA・DECRARA の範囲。1 から数えた、書かれたままの位置（原点モードでの読み替えは端末本体）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// 上の行。省略か 0 なら 1。
    pub top: u32,
    /// 左の列。省略か 0 なら 1。
    pub left: u32,
    /// 下の行。省略か 0 なら `None`（範囲の下端まで）。
    pub bottom: Option<u32>,
    /// 右の列。省略か 0 なら `None`（右端まで）。
    pub right: Option<u32>,
}

/// DECSACE で選ぶ範囲の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// 省略・0・1。始めの位置から終わりの位置まで、行をまたいで続ける。
    Stream,
    /// 2。矩形。
    Rectangle,
}

impl Function<'_> {
    /// この操作のキー（印・中間バイト・終端バイト）。
    pub const fn key(self) -> CsiKey {
        match self {
            Function::Change { .. } => ControlSequence::Deccara.key(),
            Function::Reverse { .. } => ControlSequence::Decrara.key(),
            Function::SelectExtent(_) => ControlSequence::Decsace.key(),
        }
    }
}

/// 範囲の 4 つのパラメーター。
const AREA_PARAMS: usize = 4;

fn area(params: &Params) -> Area {
    let at_least_one = |i| param(params, i).filter(|&v| v != 0).unwrap_or(1);
    let edge = |i| param(params, i).filter(|&v| v != 0);
    Area {
        top: at_least_one(0),
        left: at_least_one(1),
        bottom: edge(2),
        right: edge(3),
    }
}

/// CSI を矩形の範囲の属性の命令にする。そうでなければ `None`。
///
/// 私用の印が無く、中間バイトが 1 つのものだけを受ける。DECSACE の値が定義に無ければ `None`
/// （端末は何もしない）。
#[inline]
pub fn from_csi<'a>(
    params: &'a Params,
    intermediates: &[u8],
    marker: Option<u8>,
    action: u8,
) -> Option<Command<'a>> {
    let key = CsiKey::new(marker, single_intermediate(intermediates)?, action);
    let attributes = |rule| Attributes {
        params,
        skip: AREA_PARAMS,
        rule,
    };
    let function = match ControlSequence::from_key(key)? {
        ControlSequence::Deccara => Function::Change {
            area: area(params),
            attributes: attributes(ColourRule::Sgr),
        },
        ControlSequence::Decrara => Function::Reverse {
            area: area(params),
            attributes: attributes(ColourRule::Decrara),
        },
        ControlSequence::Decsace => Function::SelectExtent(match AttributeChangeExtent::try_from(
            first_param(params),
        )
        .ok()?
        {
            AttributeChangeExtent::Default | AttributeChangeExtent::Stream => Extent::Stream,
            AttributeChangeExtent::Rectangle => Extent::Rectangle,
        }),
        _ => return None,
    };
    Some(Command { function, params })
}
