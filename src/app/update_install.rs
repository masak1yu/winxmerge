use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{TryRecvError, channel};

use super::*;
use crate::self_update::{self, Blocker, Installer, StagedUpdate};
use crate::update::{CheckError, Package, UpdateStatus};

/// 画面の `update-state` の続き（update_check.rs と同じ並び）。
const DOWNLOADING: i32 = 6;
const READY: i32 = 7;
const INSTALL_FAILED: i32 = 8;

#[cfg(test)]
thread_local! {
    /// テストが実際のアプリを入れ替えないよう、既定は「更新できない」にしておく。
    pub static TEST_INSTALLER: RefCell<Installer> = RefCell::new(Installer {
        bundle: Err(Blocker::Unsupported),
        download: Arc::new(|_| Err("test".to_string())),
        verify: |_, _| Err("test".to_string()),
    });
}

fn installer() -> Installer {
    #[cfg(test)]
    return TEST_INSTALLER.with_borrow(|i| i.clone());
    #[cfg(not(test))]
    Installer::system()
}

/// 見つかった新しい版と、その準備の状況。
#[derive(Default)]
pub struct UpdateProgress {
    found: Option<(Installer, String, Package)>,
    cancel: Arc<AtomicBool>,
    staged: Option<StagedUpdate>,
}

/// 新しい版があれば、アプリ内で更新できるか、できない理由を画面に出す。
pub(super) fn offer_install(
    window: &MainWindow,
    state: &mut AppState,
    result: &Result<UpdateStatus, CheckError>,
) {
    let Ok(UpdateStatus::Available {
        version, package, ..
    }) = result
    else {
        return;
    };
    let installer = installer();
    let blocker = match (&installer.bundle, package) {
        (Err(blocker), _) => *blocker,
        (Ok(_), None) => Blocker::Unsupported,
        (Ok(_), Some(package)) => {
            state.update.found = Some((installer, version.clone(), package.clone()));
            window.set_update_can_install(true);
            return;
        }
    };
    window.set_update_blocker(blocker as i32);
}

/// 別スレッドでダウンロードと照合を行い、終わったら再起動のボタンを出す。
pub fn start_update_install(
    window: &MainWindow,
    timer: &Rc<slint::Timer>,
    state: &Rc<RefCell<AppState>>,
) {
    let Some((installer, version, package)) = state.borrow().update.found.clone() else {
        return;
    };
    let cancel = Arc::new(AtomicBool::new(false));
    state.borrow_mut().update.cancel = cancel.clone();
    window.set_update_progress(0.0);
    window.set_update_detail(SharedString::default());
    window.set_update_state(DOWNLOADING);

    let size = package.size.max(1);
    let received = Arc::new(AtomicU64::new(0));
    let (tx, rx) = channel();
    let thread_received = received.clone();
    std::thread::spawn(move || {
        // 受け手がいなければ結果はここで捨てられ、作業フォルダも消える
        let _ = tx.send(self_update::prepare(
            &installer,
            &version,
            &package,
            &thread_received,
            &cancel,
        ));
    });

    let window_weak = window.as_weak();
    let timer_weak = Rc::downgrade(timer);
    let state = state.clone();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(100),
        move || {
            let Some(window) = window_weak.upgrade() else {
                return;
            };
            window.set_update_progress(received.load(Ordering::Relaxed) as f32 / size as f32);
            let result = match rx.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("the update stopped".to_string()),
            };
            if let Some(timer) = timer_weak.upgrade() {
                timer.stop();
            }
            match result {
                Ok(staged) => {
                    state.borrow_mut().update.staged = Some(staged);
                    window.set_update_state(READY);
                }
                Err(e) => {
                    window.set_update_detail(e.into());
                    window.set_update_state(INSTALL_FAILED);
                }
            }
        },
    );
}

/// 準備を中止し、準備済みの分も捨てる。
pub fn discard_update(state: &mut AppState) {
    state.update.cancel.store(true, Ordering::Relaxed);
    state.update = UpdateProgress::default();
    state.restart_to_update = false;
}

/// 画面を閉じた後に呼ぶ。再起動を選んでいたら入れ替え、そうでなければ準備した分を捨てる。
pub fn finish_update(state: &mut AppState) {
    let restart = std::mem::take(&mut state.restart_to_update);
    let staged = state.update.staged.take();
    discard_update(state);
    let Some(staged) = staged.filter(|_| restart) else {
        return;
    };
    let bundle = staged.bundle().to_path_buf();
    if let Err(e) = staged.install() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("WinXMerge")
            .set_description(format!("The update could not be installed.\n{e}"))
            .show();
    }
    // 失敗しても元の版に戻っているので、どちらでも開き直す
    if let Err(e) = self_update::relaunch_after_exit(&bundle) {
        eprintln!("Failed to restart: {e}");
    }
}
