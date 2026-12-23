//! 色: 色の設定・問い合わせ・既定に戻す命令（xterm の OSC 4・10〜12・104・110〜112、kitty の OSC 21）の
//! 型と読み取り（`from_osc`）と書き出し（`write_colour`、画面の復元に使う）、色の表（[`Colors`]）と色の状態
//! （テーマ・色の積み重ね・変わった印）、色の OSC の実行（`apply`）。
//!
//! 番号とキーの値の定義は `terminal-control-functions` の `xterm` と `kitty::colour` のものを使う。
//! セルに付く色（パレットの番号や RGB）は [`crate::screen`] の字の属性が持つ。ここは、その番号や
//! 既定の色が実際にどの色になるかの表と、その変更・リセット・積み重ねを持つ。
//!
//! 色の表（[`Colors`]）は 1 つで、OSC 4・10・11・12 と OSC 21 のどちらで書いても、もう一方から読める。
//! 既定の色は [`Theme`] が持つ。
//!
//! 実行は、色の状態（`ColorState`）と命令を受け取り、PTY へ返す返事（`Reply`）を出す順に返す。返事を出口に入れること、
//! 呼ぶ側への公開のメソッド（[`crate::Terminal::colors`] など）は入出力の係（`crate::driver`）がする。
//!
//! - `request` は、OSC の中身を設定・問い合わせ・リセットの要求（`Request`）に分ける。
//! - `reply` は、問い合わせへの返答（`Reply`・`write_query_reply`・`ControlReply`）を書き出す。
//! - `spec` は、色の値の書き方（`rgb:`・`#`・`rgbi:`・名前と、`@` の不透明度）を読む（`parse_spec`）。
//! - `stack` は、色の積み重ね（`CSI # P`・`CSI # Q`・`CSI # R`、OSC 30001・30101）の読み書きと実行。
//! - `theme` は、呼ぶ側が与える既定の色（[`Theme`]）。

mod reply;
mod request;
mod spec;
pub(crate) mod stack;
mod theme;

use reply::ControlReply;
pub(crate) use reply::Reply;
use request::{Query, Request};
use spec::parse_spec;
pub use theme::{Rgb, Theme};

use crate::vt::osc::Terminator;
use crate::vt::sequence::write_decimal;
use terminal_control_functions::ecma48::sequence_byte::SEPARATOR;
use terminal_control_functions::kitty::OperatingSystemCommand as KittyOsc;
use terminal_control_functions::xterm::OperatingSystemCommand as XtermOsc;

/// 色の OSC の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Function {
    /// OSC 4。色の番号の色を決める・問い合わせる。
    Palette,
    /// OSC 10・11・12。前景・背景・カーソルの色を決める・問い合わせる。値は最初の色。
    Dynamic(Dynamic),
    /// OSC 104。色の番号の色を既定に戻す。
    ResetPalette,
    /// OSC 110・111・112。前景・背景・カーソルの色を既定に戻す。
    ResetDynamic(Dynamic),
    /// OSC 21（kitty の color control）。
    Control,
}

/// xterm の OSC 10〜12 で決める色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Dynamic {
    /// 前景（OSC 10）。
    Foreground,
    /// 背景（OSC 11）。
    Background,
    /// カーソル（OSC 12）。
    Cursor,
}

impl Dynamic {
    /// 色を決める OSC の番号（10・11・12）。
    pub(crate) fn number(self) -> u32 {
        match self {
            Dynamic::Foreground => u32::from(XtermOsc::ChangeForegroundColour),
            Dynamic::Background => u32::from(XtermOsc::ChangeBackgroundColour),
            Dynamic::Cursor => u32::from(XtermOsc::ChangeCursorColour),
        }
    }

    /// OSC 10〜12 で、続く指定が当たる次の色。カーソルの次は無い（13 以降は扱わない）。
    fn next(self) -> Option<Dynamic> {
        match self {
            Dynamic::Foreground => Some(Dynamic::Background),
            Dynamic::Background => Some(Dynamic::Cursor),
            Dynamic::Cursor => None,
        }
    }
}

/// xterm の問い合わせの返答の形がある色。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum XtermTarget {
    /// 色の番号。返答は `4;番号;色`。
    Palette(u8),
    /// 前景・背景・カーソル。返答は `10;色`・`11;色`・`12;色`。
    Dynamic(Dynamic),
}

/// 書き換える・読む色。
///
/// 端末本体が網羅して `match` できるよう、`#[non_exhaustive]` を付けない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// 色の番号（0〜255）。
    Palette(u8),
    /// 前景。
    Foreground,
    /// 背景。
    Background,
    /// カーソル。
    Cursor,
    /// カーソルの下の字（kitty の `cursor_text`）。
    CursorText,
    /// 選んだ範囲の背景（kitty の `selection_background`）。
    SelectionBackground,
    /// 選んだ範囲の前景（kitty の `selection_foreground`）。
    SelectionForeground,
    /// 目で見るベル（kitty の `visual_bell`）。
    VisualBell,
    /// 透明にする背景の色（kitty の `transparent_background_color1`〜`7`）。値は規格の番号のまま 1〜7。
    TransparentBackground(u8),
}

impl From<Dynamic> for Target {
    fn from(d: Dynamic) -> Target {
        match d {
            Dynamic::Foreground => Target::Foreground,
            Dynamic::Background => Target::Background,
            Dynamic::Cursor => Target::Cursor,
        }
    }
}

impl From<XtermTarget> for Target {
    fn from(t: XtermTarget) -> Target {
        match t {
            XtermTarget::Palette(i) => Target::Palette(i),
            XtermTarget::Dynamic(d) => d.into(),
        }
    }
}

/// 色の OSC の命令 1 つ。パーサーの領域を借りるだけで、確保しない。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Command<'a> {
    function: Function,
    data: &'a [u8],
    terminator: Terminator,
}

impl<'a> Command<'a> {
    /// OSC の種類。
    #[cfg(test)]
    pub fn function(self) -> Function {
        self.function
    }

    /// OSC の番号（Ps）。呼ぶ側の登録の判定に使う。
    pub fn number(self) -> u32 {
        match self.function {
            Function::Palette => u32::from(XtermOsc::ChangeColourNumber),
            Function::Dynamic(d) => d.number(),
            Function::ResetPalette => u32::from(XtermOsc::ResetColourNumber),
            Function::ResetDynamic(Dynamic::Foreground) => {
                u32::from(XtermOsc::ResetForegroundColour)
            }
            Function::ResetDynamic(Dynamic::Background) => {
                u32::from(XtermOsc::ResetBackgroundColour)
            }
            Function::ResetDynamic(Dynamic::Cursor) => u32::from(XtermOsc::ResetCursorColour),
            Function::Control => u32::from(KittyOsc::ColourControl),
        }
    }

    /// OSC の中身全部（`ESC ]` の後から終端の前まで。`4;1;?` など）。
    pub fn data(self) -> &'a [u8] {
        self.data
    }

    /// 最初の `;` の後ろ全部（`;` が無ければ空）。呼ぶ側への通知に渡すもの。
    pub fn text(self) -> &'a [u8] {
        crate::vt::osc::split(self.data).1
    }

    /// OSC の終わり。
    pub fn terminator(self) -> Terminator {
        self.terminator
    }
}

/// OSC の中身を色の命令にする。Ps（最初の `;` の前）がちょうど `4`・`10`・`11`・`12`・`104`・`110`・
/// `111`・`112`・`21` でなければ `None`（`0004` などは扱わない）。
#[inline]
pub(crate) fn from_osc(data: &[u8], terminator: Terminator) -> Option<Command<'_>> {
    let number = crate::vt::osc::number(crate::vt::osc::split(data).0)?;
    let function = match XtermOsc::try_from(number) {
        Ok(XtermOsc::ChangeColourNumber) => Function::Palette,
        Ok(XtermOsc::ChangeForegroundColour) => Function::Dynamic(Dynamic::Foreground),
        Ok(XtermOsc::ChangeBackgroundColour) => Function::Dynamic(Dynamic::Background),
        Ok(XtermOsc::ChangeCursorColour) => Function::Dynamic(Dynamic::Cursor),
        Ok(XtermOsc::ResetColourNumber) => Function::ResetPalette,
        Ok(XtermOsc::ResetForegroundColour) => Function::ResetDynamic(Dynamic::Foreground),
        Ok(XtermOsc::ResetBackgroundColour) => Function::ResetDynamic(Dynamic::Background),
        Ok(XtermOsc::ResetCursorColour) => Function::ResetDynamic(Dynamic::Cursor),
        _ => match KittyOsc::try_from(number) {
            Ok(KittyOsc::ColourControl) => Function::Control,
            _ => return None,
        },
    };
    Some(Command {
        function,
        data,
        terminator,
    })
}

/// 色を決める（`OSC 4 ; 番号 ; rgb:rr/gg/bb ST`・`OSC 10 ; rgb:rr/gg/bb ST` など）。色は 8 ビットずつ書く。
pub(crate) fn write_colour(out: &mut Vec<u8>, target: XtermTarget, colour: Rgb) {
    crate::vt::osc::write_start(out);
    match target {
        XtermTarget::Palette(i) => {
            write_decimal(out, u64::from(u32::from(XtermOsc::ChangeColourNumber)));
            out.push(SEPARATOR);
            write_decimal(out, u64::from(i));
        }
        XtermTarget::Dynamic(d) => write_decimal(out, u64::from(d.number())),
    }
    out.push(SEPARATOR);
    out.extend_from_slice(b"rgb:");
    for (i, c) in colour.into_iter().enumerate() {
        if i > 0 {
            out.push(b'/');
        }
        out.extend_from_slice(&hex2(c));
    }
    Terminator::St.write(out);
}

/// 2 桁の小文字の 16 進。
fn hex2(v: u8) -> [u8; 2] {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    [DIGITS[usize::from(v >> 4)], DIGITS[usize::from(v & 15)]]
}

// ---- 色の表と色の状態 ----

/// いまの色。描画はこれを使う。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colors {
    /// 文字の色（`foreground`、OSC 10）。
    pub foreground: Rgb,
    /// 背景の色（`background`、OSC 11）。
    pub background: Rgb,
    /// カーソルの色（`cursor`、OSC 12）。
    pub cursor: Rgb,
    /// カーソルの下の字の色（`cursor_text`）。`None` は動的（描画の既定に従う）。
    pub cursor_text: Option<Rgb>,
    /// 選択範囲の背景（`selection_background`）。`None` は動的。
    pub selection_background: Option<Rgb>,
    /// 選択範囲の字の色（`selection_foreground`）。`None` は動的。
    pub selection_foreground: Option<Rgb>,
    /// ビジュアルベルの色（`visual_bell`）。`None` は動的。
    pub visual_bell: Option<Rgb>,
    /// `transparent_background_color1` から `7`。`None` は未設定。不透明度は持たない。
    pub transparent: [Option<Rgb>; 7],
    /// 256 色の表。
    pub palette: [Rgb; 256],
}

impl Colors {
    /// テーマの色から作る。
    pub fn from_theme(theme: &Theme) -> Colors {
        Colors {
            foreground: theme.foreground,
            background: theme.background,
            cursor: theme.cursor,
            cursor_text: None,
            selection_background: None,
            selection_foreground: None,
            visual_bell: None,
            transparent: [None; 7],
            palette: theme.palette_table(),
        }
    }

    /// `other` に入れ替えたら、どの色が変わるか。
    fn changes_to(&self, other: &Colors) -> ColorChanges {
        // 色を足したときに比べ忘れないよう、全部の項目を名前で取り出す
        let Colors {
            foreground,
            background,
            cursor,
            cursor_text,
            selection_background,
            selection_foreground,
            visual_bell,
            transparent,
            palette,
        } = self;
        ColorChanges {
            colors: *foreground != other.foreground
                || *background != other.background
                || *cursor != other.cursor
                || *cursor_text != other.cursor_text
                || *selection_background != other.selection_background
                || *selection_foreground != other.selection_foreground
                || *visual_bell != other.visual_bell
                || *transparent != other.transparent,
            palette: *palette != other.palette,
        }
    }
}

/// 前に取り出してから変わった色。[`crate::Terminal::take_color_changes`] が返す。
///
/// 256 色の表は大きく、変わることも稀なので、それ以外の色と分けて知らせる。描画する側は、
/// `palette` が立ったときだけ 256 色の表を読み直せばよい。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColorChanges {
    /// 256 色の表のほかの色（文字・背景・カーソル・カーソルの下の字・選択範囲・ビジュアルベル・
    /// 透明にする背景の色）が変わった。
    pub colors: bool,
    /// 256 色の表（[`Colors::palette`]）が変わった。
    pub palette: bool,
}

impl ColorChanges {
    /// どれかが変わったか。
    pub fn any(self) -> bool {
        self.colors || self.palette
    }

    fn merge(&mut self, other: ColorChanges) {
        self.colors |= other.colors;
        self.palette |= other.palette;
    }
}

impl Colors {
    /// 色を読む。`None` は動的（または未設定）。
    fn get(&self, target: Target) -> Option<Rgb> {
        match target {
            Target::Foreground => Some(self.foreground),
            Target::Background => Some(self.background),
            Target::Cursor => Some(self.cursor),
            Target::Palette(i) => Some(self.palette[usize::from(i)]),
            Target::CursorText => self.cursor_text,
            Target::SelectionBackground => self.selection_background,
            Target::SelectionForeground => self.selection_foreground,
            Target::VisualBell => self.visual_bell,
            Target::TransparentBackground(n) => *transparent(&self.transparent, n)?,
        }
    }

    /// 色を決める。`None`（動的）にできない色への `None` は無視する。
    fn set(&mut self, target: Target, v: Option<Rgb>) {
        match (target, v) {
            (Target::Foreground, Some(c)) => self.foreground = c,
            (Target::Background, Some(c)) => self.background = c,
            (Target::Cursor, Some(c)) => self.cursor = c,
            (Target::Palette(i), Some(c)) => self.palette[usize::from(i)] = c,
            (
                Target::Foreground | Target::Background | Target::Cursor | Target::Palette(_),
                None,
            ) => {}
            (Target::CursorText, v) => self.cursor_text = v,
            (Target::SelectionBackground, v) => self.selection_background = v,
            (Target::SelectionForeground, v) => self.selection_foreground = v,
            (Target::VisualBell, v) => self.visual_bell = v,
            (Target::TransparentBackground(n), v) => {
                if let Some(slot) = transparent_mut(&mut self.transparent, n) {
                    *slot = v;
                }
            }
        }
    }
}

/// 透明にする背景の色の `n` 番目（1〜7）。範囲の外なら `None`。
fn transparent(slots: &[Option<Rgb>; 7], n: u8) -> Option<&Option<Rgb>> {
    slots.get(usize::from(n).checked_sub(1)?)
}

fn transparent_mut(slots: &mut [Option<Rgb>; 7], n: u8) -> Option<&mut Option<Rgb>> {
    slots.get_mut(usize::from(n).checked_sub(1)?)
}

/// 色の状態: テーマ・いまの色・色の積み重ね・変更の印。
///
/// 色を変える規則（変わったときだけ変更の印を立てる、既定の色はテーマから作る、積み重ねの出し入れ）を
/// ここに集める。画面・出口・イベントには触らず、返答のバイト列も作らない。
#[derive(Debug)]
pub(crate) struct ColorState {
    /// 色の既定。
    theme: Theme,
    /// いまの色（OSC 4・10・11・12・21 で変わる。既定は `theme`）。
    colors: Colors,
    /// 色の積み重ね（XTPUSHCOLORS・OSC 30001）。
    stack: ColorStack,
    /// 変わって、呼ぶ側がまだ見ていない色。
    changed: ColorChanges,
}

impl Default for ColorState {
    fn default() -> ColorState {
        let theme = Theme::default();
        ColorState {
            colors: Colors::from_theme(&theme),
            theme,
            stack: ColorStack::default(),
            changed: ColorChanges::default(),
        }
    }
}

impl ColorState {
    /// 色の既定になるテーマ。
    pub(crate) fn theme(&self) -> &Theme {
        &self.theme
    }

    /// いまの色。
    pub(crate) fn colors(&self) -> &Colors {
        &self.colors
    }

    /// 前に呼んでから変わった色。呼ぶと印を消す。
    pub(crate) fn take_changed(&mut self) -> ColorChanges {
        std::mem::take(&mut self.changed)
    }

    /// テーマを変え、いまの色をテーマの色に作り直す。色が同じでも変更の印を立てる。積み重ねは消さない。
    pub(crate) fn set_theme(&mut self, theme: Theme) {
        self.colors = Colors::from_theme(&theme);
        self.theme = theme;
        self.changed = ColorChanges {
            colors: true,
            palette: true,
        };
    }

    /// いまの色を積む（XTPUSHCOLORS）。`n` は [`ColorStack::push`] と同じ。
    fn push(&mut self, n: usize) {
        self.stack.push(&self.colors, n);
    }

    /// 積んだ色に戻す（XTPOPCOLORS）。`n` は [`ColorStack::pop`] と同じ。
    fn pop(&mut self, n: usize) {
        if let Some(c) = self.stack.pop(n) {
            self.replace(c);
        }
    }

    /// XTREPORTCOLORS の `(いまの段, 入っている数)`。
    fn stack_report(&self) -> (usize, usize) {
        self.stack.report()
    }

    /// RIS と [`crate::Terminal::reset`]。積み重ねを空にし、色をテーマの色に戻す。
    pub(crate) fn reset(&mut self) {
        self.stack.clear();
        self.replace(Colors::from_theme(&self.theme));
    }

    /// 色の OSC 1 つ分の書きかけを作る。いまの色とテーマの写しで、この型を借りない。
    fn edit(&self) -> ColorEdit {
        ColorEdit {
            colors: self.colors.clone(),
            theme: self.theme.clone(),
            defaults: None,
        }
    }

    /// 書きかけを確定する。
    fn commit(&mut self, edit: ColorEdit) {
        self.replace(edit.colors);
    }

    /// 色を入れ替える。変わったときだけ、変わった側（256 色の表か、それ以外か）の印を立てる。
    fn replace(&mut self, colors: Colors) {
        let changes = self.colors.changes_to(&colors);
        if changes.any() {
            self.colors = colors;
            self.changed.merge(changes);
        }
    }
}

/// 色の OSC 1 つ分の書きかけ。1 つの OSC の中の問い合わせは、それより前の変更を当てた色で答え、
/// 変更の印は [`ColorState::commit`] で 1 回だけ、最初の色と比べて決める。
struct ColorEdit {
    colors: Colors,
    theme: Theme,
    /// 既定の色。既定に戻すときだけ作る（256 色の表を作るので）。
    defaults: Option<Colors>,
}

impl ColorEdit {
    /// 色を読む。`None` は動的（または未設定）。
    fn get(&self, target: Target) -> Option<Rgb> {
        self.colors.get(target)
    }

    /// 色を決める。`None` は動的。動的にできない色への `None` は無視する。
    fn set(&mut self, target: Target, v: Option<Rgb>) {
        self.colors.set(target, v);
    }

    /// 色を既定（テーマの色、テーマに無い色は動的）に戻す。
    fn reset(&mut self, target: Target) {
        let v = self.defaults().get(target);
        self.colors.set(target, v);
    }

    /// 256 色の表を全部既定に戻す。
    fn reset_palette(&mut self) {
        self.colors.palette = self.defaults().palette;
    }

    fn defaults(&mut self) -> &Colors {
        let theme = &self.theme;
        self.defaults
            .get_or_insert_with(|| Colors::from_theme(theme))
    }
}

/// 積み重ねの段の数。
const SLOTS: usize = 10;

/// 色の積み重ね。`CSI # P` で積み、`CSI # Q` で戻す。
#[derive(Default, Debug)]
struct ColorStack {
    slots: [Option<Box<Colors>>; SLOTS],
    /// 次に積む段。
    top: usize,
}

impl ColorStack {
    /// `n` が 0 なら積み重ねの上に積み（満杯なら一番古いものを捨てる）、1 から 10 ならその段に置く。
    pub fn push(&mut self, current: &Colors, n: usize) {
        match n {
            0 => {
                if self.top >= SLOTS {
                    self.slots.rotate_left(1);
                    self.top = SLOTS - 1;
                }
                self.slots[self.top] = Some(Box::new(current.clone()));
                self.top += 1;
            }
            1..=SLOTS => self.slots[n - 1] = Some(Box::new(current.clone())),
            _ => {}
        }
    }

    /// `n` が 0 なら一番上を取り出し、1 から 10 ならその段の色を返す（段は残す）。
    pub fn pop(&mut self, n: usize) -> Option<Colors> {
        match n {
            0 => {
                if self.top == 0 {
                    return None;
                }
                self.top -= 1;
                self.slots[self.top].take().map(|b| *b)
            }
            1..=SLOTS => self.slots[n - 1].as_deref().cloned(),
            _ => None,
        }
    }

    /// XTREPORTCOLORS の `(いまの段, 入っている数)`。
    pub fn report(&self) -> (usize, usize) {
        (self.top, self.slots.iter().flatten().count())
    }

    pub fn clear(&mut self) {
        *self = ColorStack::default();
    }
}

/// 色の OSC（4・10〜12・104・110〜112・21）を実行する。PTY へ返す返答（[`Reply`]）を、出す順に 1 つずつ出す
/// 反復子を返す。返答はためず、反復子を進めると、次の返答の前までの要求を当てる。色の変化は、全部を当てた後に
/// 1 回だけ反映する（反復子を最後まで進めたとき。途中で捨てても、残りの要求を当ててから反映する）。
///
/// xterm の問い合わせ（OSC 4・10〜12 の `?`）は、問い合わせ 1 つごとに返答 1 つ。返答を入れる側は、返答の
/// 残り枠を返答 1 つずつ判定する。OSC 21 の問い合わせへの返答は、全部をまとめて最後に 1 つ。
pub(crate) fn apply<'s, 'a>(colours: &'s mut ColorState, command: Command<'a>) -> Replies<'s, 'a> {
    Replies {
        edit: Some(colours.edit()),
        colours,
        requests: command.requests(),
        terminator: command.terminator(),
        control: ControlReply::default(),
    }
}

/// [`apply`] の返す、色の OSC 1 つ分の返答の並び。
pub(crate) struct Replies<'s, 'a> {
    colours: &'s mut ColorState,
    /// 書きかけ。全部の要求を当てて確定したら `None`。
    edit: Option<ColorEdit>,
    requests: request::Requests<'a>,
    terminator: Terminator,
    /// OSC 21 の問い合わせへの返答（最後にまとめて出す）。
    control: ControlReply,
}

impl Iterator for Replies<'_, '_> {
    type Item = Reply;

    fn next(&mut self) -> Option<Reply> {
        let colors = self.edit.as_mut()?;
        for request in self.requests.by_ref() {
            match request {
                Request::Set { target, colour } => colors.set(target, Some(colour)),
                Request::Dynamic { target } => colors.set(target, None),
                Request::Reset { target } => colors.reset(target),
                Request::ResetPalette => colors.reset_palette(),
                Request::Query(Query::Xterm(target)) => {
                    if let Some(colour) = colors.get(target.into()) {
                        return Some(Reply::Xterm {
                            target,
                            colour,
                            terminator: self.terminator,
                        });
                    }
                }
                Request::Query(Query::Control { target, key }) => {
                    self.control.colour(key, colors.get(target));
                }
                Request::Unknown { key } => self.control.unknown(key),
            }
        }
        let colors = self.edit.take()?;
        self.colours.commit(colors);
        std::mem::take(&mut self.control)
            .finish(self.terminator)
            .map(Reply::Control)
    }
}

impl Drop for Replies<'_, '_> {
    /// 最後まで進めずに捨てたときも、残りの要求を当てて色を確定する（返答は捨てる）。
    fn drop(&mut self) {
        while self.next().is_some() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vt::parser::read_osc;
    use crate::vt::sequence::bytes;

    #[test]
    fn numbers_and_functions() {
        for (data, function, number) in [
            (&b"4;1;?"[..], Function::Palette, 4),
            (b"10;?", Function::Dynamic(Dynamic::Foreground), 10),
            (b"11;?", Function::Dynamic(Dynamic::Background), 11),
            (b"12;?", Function::Dynamic(Dynamic::Cursor), 12),
            (b"104", Function::ResetPalette, 104),
            (b"110", Function::ResetDynamic(Dynamic::Foreground), 110),
            (b"111;", Function::ResetDynamic(Dynamic::Background), 111),
            (b"112;x", Function::ResetDynamic(Dynamic::Cursor), 112),
            (b"21;foreground=?", Function::Control, 21),
        ] {
            let c = from_osc(data, Terminator::St).expect("色の OSC");
            assert_eq!(c.function(), function, "{data:?}");
            assert_eq!(c.number(), number, "{data:?}");
            assert_eq!(c.data(), data);
            assert_eq!(c.terminator(), Terminator::St);
        }
        assert_eq!(
            from_osc(b"4", Terminator::Bel).unwrap().terminator(),
            Terminator::Bel
        );
    }

    #[test]
    fn other_numbers_are_not_colours() {
        for data in [
            &b"0004;?"[..],
            b"04;1;?",
            b"4?",
            b"40;?",
            b"013;?",
            b"13;?",
            b"113",
            b"021;x",
            b"22;x",
            b"30001",
            b"133;A",
            b";4",
            b"",
        ] {
            assert!(from_osc(data, Terminator::Bel).is_none(), "{data:?}");
        }
    }

    #[test]
    fn text_is_after_the_first_separator() {
        let text = |data: &'static [u8]| from_osc(data, Terminator::Bel).unwrap().text();
        assert_eq!(text(b"4;1;?"), b"1;?");
        assert_eq!(text(b"104;"), b"");
        assert_eq!(text(b"104"), b"");
    }

    /// パレット、既定色、個別の色の OSC を続けて読み、色の要求の種類と終端が各命令に対応するかを見る。
    #[test]
    fn colour_osc_is_typed() {
        use super::{Dynamic, Function, Query, Request, Target, XtermTarget};
        let ev = |function, data: &[u8], bell, requests: Vec<Request<'_>>| {
            Some((function, data.to_vec(), bell, format!("{requests:?}")))
        };
        let read = |bytes: &[u8]| {
            read_osc(bytes, |d, terminator| {
                from_osc(d, terminator).map(|c| {
                    let requests = format!("{:?}", c.requests().collect::<Vec<_>>());
                    (
                        c.function(),
                        c.data().to_vec(),
                        c.terminator() == Terminator::Bel,
                        requests,
                    )
                })
            })
        };
        assert_eq!(
            read(b"\x1b]4;1;?\x07\x1b]10;?;red\x1b\\\x1b]104\x07"),
            [
                ev(
                    Function::Palette,
                    b"4;1;?",
                    true,
                    vec![Request::Query(Query::Xterm(XtermTarget::Palette(1)))]
                ),
                ev(
                    Function::Dynamic(Dynamic::Foreground),
                    b"10;?;red",
                    false,
                    vec![
                        Request::Query(Query::Xterm(XtermTarget::Dynamic(Dynamic::Foreground))),
                        Request::Set {
                            target: Target::Background,
                            colour: [255, 0, 0]
                        },
                    ]
                ),
                ev(
                    Function::ResetPalette,
                    b"104",
                    true,
                    vec![Request::ResetPalette]
                ),
            ]
        );
        assert_eq!(
            read(b"\x1b]21;cursor=?;x\x1b\\"),
            [ev(
                Function::Control,
                b"21;cursor=?;x",
                false,
                vec![
                    Request::Query(Query::Control {
                        target: Target::Cursor,
                        key: b"cursor"
                    }),
                    Request::Unknown { key: b"x" },
                ]
            )]
        );
    }

    /// 色の番号に似ていても、先頭のゼロや不正な区切りがある OSC は色の命令にしない。
    #[test]
    fn other_colour_like_osc_stay_raw() {
        for data in [&b"0004;1;?"[..], b"04;?", b"4?", b"0104", b"13;?"] {
            assert!(from_osc(data, Terminator::Bel).is_none(), "{data:?}");
        }
    }

    /// パレットと前景・背景・カーソルの色を読み戻し、変更先と RGB 値を確認する。
    #[test]
    fn colours() {
        let cases: [(XtermTarget, Target, &[u8]); 4] = [
            (
                XtermTarget::Palette(200),
                Target::Palette(200),
                b"\x1b]4;200;rgb:12/34/ab\x1b\\",
            ),
            (
                XtermTarget::Dynamic(Dynamic::Foreground),
                Target::Foreground,
                b"\x1b]10;rgb:12/34/ab\x1b\\",
            ),
            (
                XtermTarget::Dynamic(Dynamic::Background),
                Target::Background,
                b"\x1b]11;rgb:12/34/ab\x1b\\",
            ),
            (
                XtermTarget::Dynamic(Dynamic::Cursor),
                Target::Cursor,
                b"\x1b]12;rgb:12/34/ab\x1b\\",
            ),
        ];
        for (target, read, want) in cases {
            let b = bytes(|o| super::write_colour(o, target, [0x12, 0x34, 0xab]));
            assert_eq!(b, want, "{target:?}");
            let request = Request::Set {
                target: read,
                colour: [0x12, 0x34, 0xab],
            };
            let read = read_osc(&b, |d, terminator| {
                let c = from_osc(d, terminator).expect("色の命令");
                assert_eq!(c.requests().collect::<Vec<_>>(), [request]);
            });
            assert_eq!(read.len(), 1);
        }
    }

    /// 返答は出す順に 1 つずつ出し、問い合わせはそれより前の変更を当てた色で答える。OSC 21 の返答は最後に 1 つ。
    #[test]
    fn apply_yields_replies_in_order() {
        let mut colours = ColorState::default();
        let command = from_osc(b"10;?;rgb:01/02/03", Terminator::Bel).unwrap();
        let replies: Vec<Vec<u8>> = apply(&mut colours, command)
            .map(|r| bytes(|o| r.write(o)))
            .collect();
        assert_eq!(replies, [b"\x1b]10;rgb:ffff/ffff/ffff\x07".to_vec()]);
        assert_eq!(colours.colors().background, [1, 2, 3]);

        let command = from_osc(
            b"21;background=?;background=#0a0b0c;background=?",
            Terminator::St,
        )
        .unwrap();
        let replies: Vec<Vec<u8>> = apply(&mut colours, command)
            .map(|r| bytes(|o| r.write(o)))
            .collect();
        assert_eq!(
            replies,
            [b"\x1b]21;background=rgb:01/02/03;background=rgb:0a/0b/0c\x1b\\".to_vec()]
        );
    }

    /// 返答を読まずに捨てても、要求は全部当てて色を確定する。
    #[test]
    fn apply_commits_even_when_dropped_early() {
        let mut colours = ColorState::default();
        let command = from_osc(b"4;1;?;1;rgb:01/02/03", Terminator::Bel).unwrap();
        drop(apply(&mut colours, command));
        assert_eq!(colours.colors().palette[1], [1, 2, 3]);
        assert!(colours.take_changed().palette);
    }

    mod color_state {
        //! 色の状態（`ColorState`）の動き。端末や画面を作らずに確かめる。

        use super::super::{ColorChanges, ColorState, Colors, Target, Theme};

        const RED: [u8; 3] = [0xff, 0, 0];

        const NONE: ColorChanges = ColorChanges {
            colors: false,
            palette: false,
        };
        const COLORS: ColorChanges = ColorChanges {
            colors: true,
            palette: false,
        };
        const PALETTE: ColorChanges = ColorChanges {
            colors: false,
            palette: true,
        };
        const BOTH: ColorChanges = ColorChanges {
            colors: true,
            palette: true,
        };

        fn defaults() -> Colors {
            Colors::from_theme(&Theme::default())
        }

        /// 文字の色を `c` にして確定する。
        fn set_foreground(s: &mut ColorState, c: [u8; 3]) {
            let mut e = s.edit();
            e.set(Target::Foreground, Some(c));
            s.commit(e);
        }

        #[test]
        fn default_is_the_default_theme_and_unchanged() {
            let mut s = ColorState::default();
            assert_eq!(s.theme(), &Theme::default());
            assert_eq!(s.colors(), &defaults());
            assert_eq!(s.take_changed(), NONE);
            assert_eq!(s.stack_report(), (0, 0));
        }

        #[test]
        fn commit_reports_a_change_only_when_the_colors_differ() {
            let mut s = ColorState::default();
            set_foreground(&mut s, RED);
            assert_eq!(s.colors().foreground, RED);
            assert_eq!(s.take_changed(), COLORS);
            assert_eq!(s.take_changed(), NONE);
            set_foreground(&mut s, RED);
            assert_eq!(s.take_changed(), NONE);
        }

        #[test]
        fn edit_reads_its_own_changes_and_does_not_touch_the_state_before_commit() {
            let mut s = ColorState::default();
            let mut e = s.edit();
            e.set(Target::Foreground, Some(RED));
            assert_eq!(e.get(Target::Foreground), Some(RED));
            assert_eq!(s.colors(), &defaults());
            // e を確定しないまま捨てても変わらない
            assert_eq!(s.take_changed(), NONE);
        }

        #[test]
        fn edit_resets_to_the_theme_and_to_dynamic() {
            let theme = Theme {
                foreground: [1, 2, 3],
                ..Theme::default()
            };
            let mut s = ColorState::default();
            s.set_theme(theme);
            s.take_changed();
            let mut e = s.edit();
            e.set(Target::Foreground, Some(RED));
            e.set(Target::Palette(7), Some(RED));
            e.set(Target::SelectionBackground, Some(RED));
            e.reset(Target::Foreground);
            e.reset(Target::SelectionBackground);
            assert_eq!(e.get(Target::Foreground), Some([1, 2, 3]));
            assert_eq!(e.get(Target::SelectionBackground), None);
            assert_eq!(e.get(Target::Palette(7)), Some(RED));
            e.reset_palette();
            assert_eq!(e.get(Target::Palette(7)), Some(Theme::default().ansi[7]));
            s.commit(e);
            // 全部が元に戻ったので、変更の印は立たない
            assert_eq!(s.take_changed(), NONE);
        }

        #[test]
        fn edit_ignores_dynamic_for_colors_that_cannot_be_dynamic() {
            let s = ColorState::default();
            let mut e = s.edit();
            e.set(Target::Background, None);
            assert_eq!(e.get(Target::Background), Some(Theme::default().background));
        }

        #[test]
        fn push_and_pop() {
            let mut s = ColorState::default();
            set_foreground(&mut s, RED);
            s.push(0);
            assert_eq!(s.stack_report(), (1, 1));
            set_foreground(&mut s, [1, 1, 1]);
            s.take_changed();
            s.pop(0);
            assert_eq!(s.colors().foreground, RED);
            assert_eq!(s.take_changed(), COLORS);
            assert_eq!(s.stack_report(), (0, 0));
            // 空の積み重ねからは何もしない
            s.pop(0);
            assert_eq!(s.take_changed(), NONE);
        }

        #[test]
        fn pop_of_the_same_colors_does_not_report_a_change() {
            let mut s = ColorState::default();
            s.push(0);
            s.pop(0);
            assert_eq!(s.take_changed(), NONE);
        }

        #[test]
        fn numbered_slot_is_kept_after_pop() {
            let mut s = ColorState::default();
            set_foreground(&mut s, RED);
            s.push(3);
            set_foreground(&mut s, [1, 1, 1]);
            s.pop(3);
            assert_eq!(s.colors().foreground, RED);
            set_foreground(&mut s, [1, 1, 1]);
            s.pop(3);
            assert_eq!(s.colors().foreground, RED);
            assert_eq!(s.stack_report(), (0, 1));
        }

        #[test]
        fn reset_restores_the_theme_and_clears_the_stack() {
            let mut s = ColorState::default();
            set_foreground(&mut s, RED);
            s.push(0);
            s.take_changed();
            s.reset();
            assert_eq!(s.colors(), &defaults());
            assert_eq!(s.take_changed(), COLORS);
            assert_eq!(s.stack_report(), (0, 0));
            // テーマの色のままならリセットしても印は立たない
            s.reset();
            assert_eq!(s.take_changed(), NONE);
        }

        #[test]
        fn reset_uses_the_current_theme() {
            let theme = Theme {
                background: [9, 9, 9],
                ..Theme::default()
            };
            let mut s = ColorState::default();
            s.set_theme(theme.clone());
            set_foreground(&mut s, RED);
            s.reset();
            assert_eq!(s.colors(), &Colors::from_theme(&theme));
        }

        #[test]
        fn set_theme_always_reports_a_change_and_keeps_the_stack() {
            let mut s = ColorState::default();
            s.set_theme(Theme::default());
            assert_eq!(s.take_changed(), BOTH);
            set_foreground(&mut s, RED);
            s.push(0);
            s.set_theme(Theme {
                foreground: [1, 2, 3],
                ..Theme::default()
            });
            assert_eq!(s.colors().foreground, [1, 2, 3]);
            assert_eq!(s.stack_report(), (1, 1));
            s.take_changed();
            s.pop(0);
            assert_eq!(s.colors().foreground, RED);
        }

        /// 256 色の表の 1 つを `c` にして確定する。
        fn set_palette(s: &mut ColorState, i: u8, c: [u8; 3]) {
            let mut e = s.edit();
            e.set(Target::Palette(i), Some(c));
            s.commit(e);
        }

        #[test]
        fn changes_are_split_into_the_palette_and_the_other_colors() {
            let mut s = ColorState::default();
            // 256 色の表だけ
            set_palette(&mut s, 200, RED);
            assert_eq!(s.take_changed(), PALETTE);
            set_palette(&mut s, 200, RED);
            assert_eq!(s.take_changed(), NONE);
            // 256 色の表のほかの色だけ（動的にできる色も）
            let mut e = s.edit();
            e.set(Target::SelectionBackground, Some(RED));
            s.commit(e);
            assert_eq!(s.take_changed(), COLORS);
            // 両方を 1 つの OSC で
            let mut e = s.edit();
            e.set(Target::Background, Some(RED));
            e.set(Target::Palette(3), Some(RED));
            s.commit(e);
            assert_eq!(s.take_changed(), BOTH);
        }

        #[test]
        fn changes_accumulate_until_they_are_taken() {
            let mut s = ColorState::default();
            set_palette(&mut s, 1, RED);
            set_foreground(&mut s, RED);
            assert_eq!(s.take_changed(), BOTH);
            assert_eq!(s.take_changed(), NONE);
        }

        #[test]
        fn reset_palette_and_pop_report_only_the_palette() {
            let mut s = ColorState::default();
            s.push(0);
            set_palette(&mut s, 255, RED);
            s.take_changed();
            // 積み重ねから戻す
            s.pop(0);
            assert_eq!(s.colors(), &defaults());
            assert_eq!(s.take_changed(), PALETTE);
            // 256 色の表を全部既定に戻す（OSC 104）
            set_palette(&mut s, 16, RED);
            s.take_changed();
            let mut e = s.edit();
            e.reset_palette();
            s.commit(e);
            assert_eq!(s.colors(), &defaults());
            assert_eq!(s.take_changed(), PALETTE);
            // RIS
            set_palette(&mut s, 231, RED);
            s.take_changed();
            s.reset();
            assert_eq!(s.take_changed(), PALETTE);
        }
    }
}
