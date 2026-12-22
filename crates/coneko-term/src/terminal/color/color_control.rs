//! 色の表（OSC 4・10・11・12・104・110〜112 と kitty の OSC 21 で読み書きする色）と、色の積み重ね
//! （XTPUSHCOLORS・XTPOPCOLORS・XTREPORTCOLORS・OSC 30001・OSC 30101）。
//!
//! OSC の中身の読み方と返答のバイト列は、コーデック（`coneko_term_codec::command::colour`）が受け持つ。
//!
//! 色の表（[`Colors`]）は 1 つで、OSC 4・10・11・12 と OSC 21 のどちらで書いても、もう一方から読める。
//! 既定の色は [`Theme`] が持つ。

use super::theme::{Rgb, Theme};
use crate::terminal::state::Sink;
use crate::terminal::Terminal;
use coneko_term_codec::command::colour::{self, ControlReply, Query, Request, Target};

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

/// 前に取り出してから変わった色。[`Terminal::take_color_changes`] が返す。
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
pub(in crate::terminal) struct ColorState {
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
    pub(in crate::terminal) fn theme(&self) -> &Theme {
        &self.theme
    }

    /// いまの色。
    pub(in crate::terminal) fn colors(&self) -> &Colors {
        &self.colors
    }

    /// 前に呼んでから変わった色。呼ぶと印を消す。
    pub(in crate::terminal) fn take_changed(&mut self) -> ColorChanges {
        std::mem::take(&mut self.changed)
    }

    /// テーマを変え、いまの色をテーマの色に作り直す。色が同じでも変更の印を立てる。積み重ねは消さない。
    pub(in crate::terminal) fn set_theme(&mut self, theme: Theme) {
        self.colors = Colors::from_theme(&theme);
        self.theme = theme;
        self.changed = ColorChanges {
            colors: true,
            palette: true,
        };
    }

    /// いまの色を積む（XTPUSHCOLORS）。`n` は [`ColorStack::push`] と同じ。
    pub(in crate::terminal) fn push(&mut self, n: usize) {
        self.stack.push(&self.colors, n);
    }

    /// 積んだ色に戻す（XTPOPCOLORS）。`n` は [`ColorStack::pop`] と同じ。
    pub(in crate::terminal) fn pop(&mut self, n: usize) {
        if let Some(c) = self.stack.pop(n) {
            self.replace(c);
        }
    }

    /// XTREPORTCOLORS の `(いまの段, 入っている数)`。
    pub(in crate::terminal) fn stack_report(&self) -> (usize, usize) {
        self.stack.report()
    }

    /// RIS と [`Terminal::reset`]。積み重ねを空にし、色をテーマの色に戻す。
    pub(in crate::terminal) fn reset(&mut self) {
        self.stack.clear();
        self.replace(Colors::from_theme(&self.theme));
    }

    /// 色の OSC 1 つ分の書きかけを作る。いまの色とテーマの写しで、この型を借りない。
    pub(in crate::terminal) fn edit(&self) -> ColorEdit {
        ColorEdit {
            colors: self.colors.clone(),
            theme: self.theme.clone(),
            defaults: None,
        }
    }

    /// 書きかけを確定する。
    pub(in crate::terminal) fn commit(&mut self, edit: ColorEdit) {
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
pub(in crate::terminal) struct ColorEdit {
    colors: Colors,
    theme: Theme,
    /// 既定の色。既定に戻すときだけ作る（256 色の表を作るので）。
    defaults: Option<Colors>,
}

impl ColorEdit {
    /// 色を読む。`None` は動的（または未設定）。
    pub(in crate::terminal) fn get(&self, target: Target) -> Option<Rgb> {
        self.colors.get(target)
    }

    /// 色を決める。`None` は動的。動的にできない色への `None` は無視する。
    pub(in crate::terminal) fn set(&mut self, target: Target, v: Option<Rgb>) {
        self.colors.set(target, v);
    }

    /// 色を既定（テーマの色、テーマに無い色は動的）に戻す。
    pub(in crate::terminal) fn reset(&mut self, target: Target) {
        let v = self.defaults().get(target);
        self.colors.set(target, v);
    }

    /// 256 色の表を全部既定に戻す。
    pub(in crate::terminal) fn reset_palette(&mut self) {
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

/// 色の OSC（4・10〜12・104・110〜112・21）。色の変化は、全部を当てた後に 1 回だけ反映する。
pub(in crate::terminal) fn colour(
    colours: &mut ColorState,
    mut sink: Sink<'_>,
    command: colour::Command<'_>,
) {
    let terminator = command.terminator();
    let mut colors = colours.edit();
    let mut control = Vec::new();
    let mut control_reply = ControlReply::new(&mut control);
    for request in command.requests() {
        match request {
            Request::Set { target, colour } => colors.set(target, Some(colour)),
            Request::Dynamic { target } => colors.set(target, None),
            Request::Reset { target } => colors.reset(target),
            Request::ResetPalette => colors.reset_palette(),
            // xterm は、問い合わせ 1 つごとに返答 1 つ（返答の残り枠も 1 つずつ判定する）
            Request::Query(Query::Xterm(target)) => {
                if let Some(c) = colors.get(target.into()) {
                    let mut reply = Vec::new();
                    colour::write_query_reply(&mut reply, target, c, terminator);
                    sink.reply_bytes(&reply);
                }
            }
            Request::Query(Query::Control { target, key }) => {
                control_reply.colour(key, colors.get(target));
            }
            Request::Unknown { key } => control_reply.unknown(key),
        }
    }
    if control_reply.finish(terminator) {
        sink.reply_bytes(&control);
    }
    colours.commit(colors);
}

// ---- 呼ぶ側の API ----

impl Terminal {
    /// いまの色（プログラムが OSC 4・10・11・12・21 で変えたものを含む）。描画はこれを使う。
    pub fn colors(&self) -> &Colors {
        self.state.colours.colors()
    }

    /// 前に呼んでから変わった色（256 色の表か、それ以外か）。呼ぶと両方の印を消す。
    /// プログラムが OSC 4・10・11・12・21 などで変えたとき、テーマを変えたとき（両方）、
    /// 積み重ねから戻したとき、RIS で戻したときに立つ。前と同じ値を書いただけなら立たない。
    pub fn take_color_changes(&mut self) -> ColorChanges {
        self.state.colours.take_changed()
    }

    /// 色の既定になるテーマ。
    pub fn theme(&self) -> &Theme {
        self.state.colours.theme()
    }

    /// 色の問い合わせに返すテーマを変える。
    pub fn set_theme(&mut self, theme: Theme) {
        self.state.colours.set_theme(theme);
    }
}

#[cfg(test)]
mod tests {
    //! 色の積み上げの OSC の仕事量の検査。仕事量は公開しないため、ここで確かめる。
    //! 色の OSC のほかの動きは `tests/terminal/color.rs` にある。

    use crate::terminal::*;

    fn term() -> Terminal {
        Terminal::new(3, 10)
    }

    /// OSC の形の色の積み上げは、ほかの OSC と同じく、中身（番号だけ）の長さで仕事量を数える。
    #[test]
    fn colour_stack_osc_work_counts_its_number_like_other_oscs() {
        let spent = |input: &[u8]| {
            let mut t = term();
            assert_eq!(t.write_budgeted(input, u64::MAX), input.len());
            t.work_spent()
        };
        // 39999 は型の無い OSC（何もしない）。中身の長さは同じ 5
        assert_eq!(spent(b"\x1b]30001\x07"), spent(b"\x1b]39999\x07"));
        assert_eq!(spent(b"\x1b]30101\x1b\\"), spent(b"\x1b]39999\x1b\\"));
    }
}

#[cfg(test)]
mod color_state_tests {
    //! 色の状態（`ColorState`）の動き。端末や画面を作らずに確かめる。

    use super::super::color_control::{ColorChanges, ColorState, Colors};
    use super::super::theme::Theme;
    use coneko_term_codec::command::colour::Target;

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
        // 確定しなければ変わらない
        drop(e);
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
