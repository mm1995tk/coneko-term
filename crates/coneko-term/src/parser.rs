//! VT のパーサー。PTY から来るバイト列を、文字と制御シーケンスに分ける。
//!
//! [`coneko_term_codec::support::parser`] から、端末本体の公開 API に含める型と定数を再公開する。
//!
//! 端末本体（[`crate::Terminal`]）は、このパーサーを直には使わず、コーデックの型付きの命令の入口
//! （`coneko_term_codec::command::Decoder`）から命令を受け取る。

pub use coneko_term_codec::support::parser::{
    Params, ParamsIter, Parser, Perform, DEFAULT_MAX_STRING_LEN, MAX_INTERMEDIATES, MAX_PARAMS,
};
