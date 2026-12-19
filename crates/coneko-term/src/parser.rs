//! VT のパーサー。PTY から来るバイト列を、文字と制御シーケンスに分ける。
//!
//! 中身はコーデックの crate（`coneko-term-codec` の `parser`）にある。ここでは、今までのパス
//! （`coneko_term::parser::Parser` など）で使えるように、同じ型を名前を並べて再公開する。
//! コーデックのパーサーに名前が増えても、ここには黙って増えない。
//!
//! 端末本体（[`crate::Terminal`]）は、このパーサーを直には使わず、コーデックの型付きの命令の入口
//! （`coneko_term_codec::command::Decoder`）から命令を受け取る。

pub use coneko_term_codec::parser::{
    Params, ParamsIter, Parser, Perform, DEFAULT_MAX_STRING_LEN, MAX_INTERMEDIATES, MAX_PARAMS,
};
