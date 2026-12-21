//! 画像命令への返信の宛先と、成功・失敗の書き出し。

use super::{ImageKey, Quiet};
use crate::support::sequence::write_decimal;
use terminal_control_functions::ecma48::{C0, C1};
use terminal_control_functions::kitty::graphics::{
    APC_IDENTIFIER, CONTROL_DATA_END, ERROR_SEPARATOR, KEY_SEPARATOR, KEY_VALUE_SEPARATOR, OK,
};

/// 送り手が付けた返事の宛先。読めない値は 0。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Target {
    /// `i`。画像の ID。
    pub id: u32,
    /// `I`。画像の番号。
    pub number: u32,
    /// `p`。配置の ID。0 は返事に書かない。
    pub placement: u32,
    /// `q`。返事の抑え方（[`Quiet`]。1 は成功の返事を、2 以上は失敗の返事も抑える）。
    pub quiet: u32,
}

/// 返事 1 つ。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Response<'a> {
    /// 送り手が付けた宛先。返事をするかは、`id` と `number` が両方 0 でないことと `quiet` で決める。
    pub target: Target,
    /// 書き出す `i=` に使う ID（端末が決めた ID や、番号で引いた画像の ID）。`target.id` が 0 でなければ
    /// `target.id` を書く。
    pub assigned_id: u32,
    /// 成功か、失敗の誤りの符号と説明。
    pub body: Result<(), (&'a str, &'a str)>,
}

impl Response<'_> {
    /// 返事のバイト列を `out` に足す。送り手が `i` も `I` も付けていないか、`q` で抑えたときは何も足さない。
    pub fn write(&self, out: &mut Vec<u8>) {
        let t = self.target;
        if t.id == 0 && t.number == 0 {
            return;
        }
        let quiet = match self.body {
            Ok(()) => t.quiet >= u32::from(Quiet::ReportFailures),
            Err(_) => t.quiet >= u32::from(Quiet::ReportNothing),
        };
        if quiet {
            return;
        }
        let id = if t.id != 0 { t.id } else { self.assigned_id };
        out.extend_from_slice(&[u8::from(C0::Esc), C1::Apc.esc_final(), APC_IDENTIFIER]);
        let mut first = true;
        for (key, value) in [
            (ImageKey::ImageId, id),
            (ImageKey::ImageNumber, t.number),
            (ImageKey::PlacementId, t.placement),
        ] {
            if value == 0 {
                continue;
            }
            if !first {
                out.push(KEY_SEPARATOR);
            }
            first = false;
            out.extend_from_slice(&[u8::from(key), KEY_VALUE_SEPARATOR]);
            write_decimal(out, value.into());
        }
        out.push(CONTROL_DATA_END);
        match self.body {
            Ok(()) => out.extend_from_slice(OK),
            Err((code, message)) => {
                out.extend_from_slice(code.as_bytes());
                out.push(ERROR_SEPARATOR);
                out.extend_from_slice(message.as_bytes());
            }
        }
        out.extend_from_slice(&[u8::from(C0::Esc), C1::St.esc_final()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn response(target: Target, assigned_id: u32, body: Result<(), (&str, &str)>) -> Vec<u8> {
        let mut out = Vec::new();
        Response {
            target,
            assigned_id,
            body,
        }
        .write(&mut out);
        out
    }

    #[test]
    fn responses() {
        let t = |id, number, placement, quiet| Target {
            id,
            number,
            placement,
            quiet,
        };
        assert_eq!(response(t(5, 0, 0, 0), 0, Ok(())), b"\x1b_Gi=5;OK\x1b\\");
        assert_eq!(
            response(t(5, 6, 7, 0), 99, Err(("ENOENT", "image not found"))),
            b"\x1b_Gi=5,I=6,p=7;ENOENT:image not found\x1b\\"
        );
        // `i` も `I` も無ければ、端末が ID を決めても返事をしない
        assert_eq!(response(t(0, 0, 3, 0), 0x8000_0001, Ok(())), b"");
        // 番号で引いた画像の ID を `i=` に書く
        assert_eq!(
            response(t(0, 5, 0, 0), 12, Ok(())),
            b"\x1b_Gi=12,I=5;OK\x1b\\"
        );
        // 番号で引けなかったときは `i=` を書かない
        assert_eq!(
            response(t(0, 5, 0, 0), 0, Err(("ENOENT", "x"))),
            b"\x1b_GI=5;ENOENT:x\x1b\\"
        );
        // q=1 は成功だけ、q=2 以上は失敗も抑える
        assert_eq!(response(t(1, 0, 0, 1), 0, Ok(())), b"");
        assert_eq!(
            response(t(1, 0, 0, 1), 0, Err(("EINVAL", "x"))),
            b"\x1b_Gi=1;EINVAL:x\x1b\\"
        );
        assert_eq!(response(t(1, 0, 0, 2), 0, Err(("EINVAL", "x"))), b"");
        assert_eq!(response(t(1, 0, 0, 9), 0, Err(("EINVAL", "x"))), b"");
        assert_eq!(
            response(t(u32::MAX, 0, 0, 0), 0, Ok(())),
            b"\x1b_Gi=4294967295;OK\x1b\\"
        );
    }
}
