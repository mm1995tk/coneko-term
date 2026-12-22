//! シェルとの連携とプログラムの状態の報告。
//!
//! - [`prompt`] は、シェル連携のプロンプトの印（OSC 133）。
//! - [`program_status`] は、プログラムの状態の報告の命令（OSC 7501）と、問い合わせの返答の書き出し。

pub mod program_status;
pub mod prompt;
