//! 行送り（IND・NEL・RI・LF・VT・FF）・タブ位置（HTS・TBC）・挿入と削除（ICH・DCH・IL・DL）・スクロール
//! （SU・SD・DECSTBM・kitty の unscroll）と、BEL・DECALN の実行。
//!
//! どれも画面だけを書く（BEL は出口だけ）。モードは読むだけ。

use super::cursor::home_cursor;
use crate::screen::Screen;
use crate::terminal::outbox::Outbox;
use crate::terminal::{Event, Modes};
use coneko_term_codec::command::screen::{edit, index, scroll, tab};

/// IND・NEL・RI と LF・VT・FF。LF・VT・FF で行頭へも動くかは、改行のモード（LNM）で決める。
pub(in crate::terminal) fn index(screen: &mut Screen, modes: &Modes, command: index::Command) {
    match command {
        index::Command::Index => screen.index(),
        index::Command::NextLine => {
            screen.carriage_return();
            screen.index();
        }
        index::Command::ReverseIndex => screen.reverse_index(),
        index::Command::LineFeed(_) => {
            screen.index();
            if modes.linefeed_newline {
                screen.carriage_return();
            }
        }
    }
}

/// HTS・TBC。タブ位置は画面が持つ。
pub(in crate::terminal) fn tab_stops(screen: &mut Screen, command: tab::Command<'_>) {
    match command {
        tab::Command::Set => screen.set_tab_stop(),
        tab::Command::Clear(clear) => match clear.scope {
            tab::Scope::AtCursor => screen.clear_tab_stop(),
            tab::Scope::All => screen.clear_all_tab_stops(),
            tab::Scope::Other(_) => {}
        },
    }
}

/// ICH・DCH・IL・DL。
pub(in crate::terminal) fn edit(screen: &mut Screen, command: edit::Command<'_>) {
    match command.function {
        edit::Function::InsertCharacters(n) => screen.insert_cells(n as usize),
        edit::Function::DeleteCharacters(n) => screen.delete_cells(n as usize),
        edit::Function::InsertLines(n) => screen.insert_lines(n as usize),
        edit::Function::DeleteLines(n) => screen.delete_lines(n as usize),
    }
}

/// SU・SD・DECSTBM と kitty の unscroll。スクロールの範囲は、ここで画面の大きさに合わせて決める。
pub(in crate::terminal) fn scroll(
    screen: &mut Screen,
    modes: &Modes,
    command: scroll::Command<'_>,
) {
    match command.function {
        scroll::Function::Up(n) => screen.scroll_up_discard(n as usize),
        scroll::Function::Down(n) => screen.scroll_down(n as usize),
        scroll::Function::SetRegion(region) => set_scroll_region(screen, modes, region),
        scroll::Function::Unscroll(n) => screen.unscroll(n as usize),
    }
}

fn set_scroll_region(screen: &mut Screen, modes: &Modes, region: scroll::Region) {
    let rows = screen.rows();
    let top = region.top as usize;
    let bottom = region.bottom.map_or(rows, |b| b as usize).min(rows);
    if top == 1 && bottom == rows {
        screen.reset_scroll_region();
        home_cursor(screen, modes);
    } else if top >= 1 && screen.set_scroll_region(top - 1, bottom - 1) {
        home_cursor(screen, modes);
    }
}

/// BEL。
pub(in crate::terminal) fn bell(outbox: &mut Outbox) {
    outbox.push_event(Event::Bell);
}

/// DECALN。
pub(in crate::terminal) fn alignment_test(screen: &mut Screen) {
    screen.fill_with('E');
}
