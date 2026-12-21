//! 窓の題名とアイコンの名前（OSC 0・1・2）の実行。出口にイベントを入れるだけ。

use crate::terminal::outbox::Outbox;
use crate::terminal::Event;
use coneko_term_codec::command::window::title;

/// OSC 0・1・2。
pub(in crate::terminal) fn title(outbox: &mut Outbox, command: title::Command<'_>) {
    let Some(name) = command.title() else {
        return;
    };
    let text = || String::from_utf8_lossy(name).into_owned();
    match command.function() {
        title::Function::IconNameAndWindowTitle => {
            outbox.push_event(Event::IconName(text()));
            outbox.push_event(Event::Title(text()));
        }
        title::Function::IconName => outbox.push_event(Event::IconName(text())),
        title::Function::WindowTitle => outbox.push_event(Event::Title(text())),
    }
}
