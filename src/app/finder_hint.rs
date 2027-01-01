use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use super::*;
use crate::finder_extension::{self, Status};

const INTERVAL: Duration = Duration::from_secs(2);
/// 登録を待つ回数（約 1 分）。一時的な場所から開いた場合など、登録されないこともある。
const REGISTRATION_TRIES: u32 = 30;

#[cfg(test)]
thread_local! {
    /// テストで拡張の状態を差し替える。
    pub static TEST_FINDER_STATUS: Cell<Status> = const { Cell::new(Status::Missing) };
}

fn status() -> Status {
    #[cfg(test)]
    return TEST_FINDER_STATUS.get();
    #[cfg(not(test))]
    finder_extension::status()
}

/// 拡張が無効なら、`show_hint` のときだけ帯で知らせる。
///
/// `timer` は、登録を待つ間と、帯かダイアログが出ている間だけ状態を見直す。
/// macOS に状態の変化を知らせる仕組みが無いため、見に行くしかない。
pub fn start_finder_hint(window: &MainWindow, timer: &Rc<slint::Timer>, show_hint: bool) {
    let first = refresh_finder_status(window);
    window.set_show_finder_hint(show_hint && first == Status::Disabled);
    if first == Status::Missing {
        return;
    }
    let tries = Cell::new(if first == Status::Unregistered {
        REGISTRATION_TRIES
    } else {
        0
    });
    let window_weak = window.as_weak();
    timer.start(slint::TimerMode::Repeated, INTERVAL, move || {
        let Some(window) = window_weak.upgrade() else {
            return;
        };
        if tries.get() > 0 {
            tries.set(tries.get() - 1);
            let now = refresh_finder_status(&window);
            if now != Status::Unregistered {
                tries.set(0);
                window.set_show_finder_hint(show_hint && now == Status::Disabled);
            }
        } else if window.get_show_finder_hint() || window.get_show_finder_dialog() {
            refresh_finder_status(&window);
        }
    });
}

pub fn refresh_finder_status(window: &MainWindow) -> Status {
    let now = status();
    window.set_finder_extension(now as i32);
    if now != Status::Disabled {
        window.set_show_finder_hint(false);
    }
    now
}

pub fn open_finder_settings() {
    finder_extension::open_settings();
}
