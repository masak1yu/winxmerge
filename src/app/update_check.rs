use std::rc::Rc;
use std::sync::mpsc::{TryRecvError, channel};

use super::*;
use crate::update::{self, CheckError, UpdateStatus};

/// 画面の `update-state` と同じ並び。
const CHECKING: i32 = 0;
const AVAILABLE: i32 = 1;
const UP_TO_DATE: i32 = 2;
const NETWORK_ERROR: i32 = 3;
const RATE_LIMITED: i32 = 4;
const UNEXPECTED: i32 = 5;

#[cfg(test)]
thread_local! {
    /// テストが GitHub に接続しないよう、既定は失敗にしておく。
    pub static TEST_FETCH: std::cell::RefCell<update::Fetch> =
        std::cell::RefCell::new(Arc::new(|| Err(CheckError::Network("test".to_string()))));
}

fn fetcher() -> update::Fetch {
    #[cfg(test)]
    return TEST_FETCH.with_borrow(|f| f.clone());
    #[cfg(not(test))]
    Arc::new(update::fetch_latest)
}

/// 別スレッドで問い合わせ、`timer` で結果を受け取って画面に出す。
///
/// 呼び直すと `timer` の中身が置き換わり、前の問い合わせの結果は捨てられる。
pub fn start_update_check(
    window: &MainWindow,
    timer: &Rc<slint::Timer>,
    #[cfg(target_os = "macos")] state: &Rc<std::cell::RefCell<AppState>>,
) {
    window.set_update_can_install(false);
    window.set_update_blocker(0);
    window.set_update_state(CHECKING);
    window.set_show_update_dialog(true);

    let fetch = fetcher();
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        // 閉じられた後なら受け手がいないだけなので、失敗は無視する
        let _ = tx.send(update::check(env!("CARGO_PKG_VERSION"), || fetch()));
    });

    let window_weak = window.as_weak();
    let timer_weak = Rc::downgrade(timer);
    #[cfg(target_os = "macos")]
    let state = state.clone();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        move || {
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err(CheckError::Unexpected(String::new())),
            };
            if let Some(timer) = timer_weak.upgrade() {
                timer.stop();
            }
            if let Some(window) = window_weak.upgrade() {
                #[cfg(target_os = "macos")]
                offer_install(&window, &mut state.borrow_mut(), &result);
                show_result(&window, result);
            }
        },
    );
}

fn show_result(window: &MainWindow, result: Result<UpdateStatus, CheckError>) {
    let (state, version, detail) = match result {
        Ok(UpdateStatus::Available { version, notes, .. }) => (AVAILABLE, version, notes),
        Ok(UpdateStatus::UpToDate) => (UP_TO_DATE, String::new(), String::new()),
        Err(CheckError::Network(e)) => (NETWORK_ERROR, String::new(), e),
        Err(CheckError::RateLimited) => (RATE_LIMITED, String::new(), String::new()),
        Err(CheckError::Unexpected(e)) => (UNEXPECTED, String::new(), e),
    };
    window.set_update_version(version.into());
    window.set_update_detail(detail.into());
    window.set_update_state(state);
}

pub fn open_releases_page(window: &MainWindow) {
    if let Err(e) = open::that_detached(update::RELEASES_URL) {
        window.set_status_text(SharedString::from(format!(
            "Failed to open {}: {}",
            update::RELEASES_URL,
            e
        )));
    }
}
