//! 消去（ED・EL・ECH）の実行。
//!
//! 消す範囲と操作の順序は [`erase_plan`] が決める（画面の大きさとカーソルの位置だけを見る）。ここは計画を
//! 画面に当てる。値の解釈はコーデックで済んでいるので、命令のパラメーターは読まない。

use super::erase_plan;
use crate::screen::Screen;
use crate::terminal::work_meter::WorkMeter;
use crate::work;
use coneko_term_codec::command::screen::erase;

/// ED・EL・ECH。追加のカーソルを消した数を、仕事量（`work`）に数える。
pub(in crate::terminal) fn erase(
    screen: &mut Screen,
    work: &mut WorkMeter,
    command: erase::Command<'_>,
) {
    match command.function {
        erase::Function::InPage(range) => {
            let plan = erase_plan::in_page(range, plan_cursor(screen), plan_size(screen));
            run(screen, work, plan);
        }
        erase::Function::InLine(range) => {
            let plan = erase_plan::in_line(range, plan_cursor(screen), plan_size(screen));
            run(screen, work, plan);
        }
        erase::Function::Characters(n) => {
            let c = screen.cursor();
            screen.erase_cells(c.y, c.x, c.x.saturating_add(n as usize));
        }
    }
}

fn plan_cursor(screen: &Screen) -> erase_plan::Cursor {
    let c = screen.cursor();
    erase_plan::Cursor { x: c.x, y: c.y }
}

fn plan_size(screen: &Screen) -> erase_plan::Size {
    erase_plan::Size {
        rows: screen.rows(),
        cols: screen.cols(),
    }
}

/// 消す計画を反映する。追加のカーソルを消すときは、消す数を仕事量に数える。
fn run(screen: &mut Screen, work: &mut WorkMeter, plan: erase_plan::Plan) {
    if plan.clear_extra_cursors {
        work.charge(work::cells(screen.extra_cursors.len()));
        screen.extra_cursors.clear();
    }
    erase_plan::apply(&plan, screen);
}
