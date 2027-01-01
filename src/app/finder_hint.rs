use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use super::*;
use crate::finder_extension::{self, Status};

const INTERVAL: Duration = Duration::from_secs(2);
/// `INTERVAL` で見直し続けても変わらないときの間隔。
const SLOW_INTERVAL: Duration = Duration::from_secs(60);
/// `INTERVAL` で見直す回数（約 5 分）。
const FAST_TRIES: u32 = 150;
/// 登録を待つ回数（約 1 分）。一時的な場所から開いた場合など、登録されないこともある。
const REGISTRATION_TRIES: u32 = 30;
/// 返事を受け取りに行く間隔。
const POLL: Duration = Duration::from_millis(100);

#[cfg(test)]
thread_local! {
    /// テストで拡張の状態を差し替える。
    pub static TEST_FINDER_STATUS: Cell<Status> = const { Cell::new(Status::Missing) };
}

/// 状態の確認を依頼する。
///
/// Why not UI スレッドで直接調べる: pluginkit の応答が遅いと画面が固まる。
fn request_status() -> Receiver<Status> {
    let (tx, rx) = channel();
    #[cfg(test)]
    let _ = tx.send(TEST_FINDER_STATUS.get());
    #[cfg(not(test))]
    std::thread::spawn(move || {
        // 閉じられた後なら受け手がいないだけなので、失敗は無視する
        let _ = tx.send(finder_extension::status());
    });
    rx
}

/// 拡張の状態を見直して、帯とダイアログに反映する。
///
/// 見直すのは、登録を待つ間と、帯かダイアログが出ている間だけ。
/// macOS に状態の変化を知らせる仕組みが無いため、見に行くしかない。
pub struct FinderWatch {
    window: slint::Weak<MainWindow>,
    /// 返事待ちの間は受け取りに、それ以外は次の確認までの待ちに使う。
    timer: slint::Timer,
    pending: RefCell<Option<Receiver<Status>>>,
    show_hint: Cell<bool>,
    /// 有効か無効かが一度でも分かったか。
    known: Cell<bool>,
    registration_tries: Cell<u32>,
    fast_tries: Cell<u32>,
}

/// 拡張が無効なら、`show_hint` のときだけ帯で知らせる。
///
/// 戻り値を手放すと見直しが止まる。
pub fn start_finder_hint(window: &MainWindow, show_hint: bool) -> Rc<FinderWatch> {
    let watch = Rc::new(FinderWatch {
        window: window.as_weak(),
        timer: slint::Timer::default(),
        pending: RefCell::new(None),
        show_hint: Cell::new(show_hint),
        known: Cell::new(false),
        registration_tries: Cell::new(REGISTRATION_TRIES),
        fast_tries: Cell::new(FAST_TRIES),
    });
    watch.check();
    watch
}

impl FinderWatch {
    /// すぐ確認し、短い間隔の見直しに戻す。
    pub fn recheck(self: &Rc<Self>) {
        self.fast_tries.set(FAST_TRIES);
        self.check();
    }

    fn check(self: &Rc<Self>) {
        // Why not 毎回依頼する: pluginkit が固まると、スレッドが増え続ける
        if self.pending.borrow().is_some() {
            return;
        }
        *self.pending.borrow_mut() = Some(request_status());
        let weak = Rc::downgrade(self);
        self.timer.start(slint::TimerMode::Repeated, POLL, move || {
            if let Some(watch) = weak.upgrade() {
                watch.receive();
            }
        });
    }

    fn receive(self: &Rc<Self>) {
        let received = self.pending.borrow().as_ref().map(Receiver::try_recv);
        let now = match received {
            Some(Ok(now)) => now,
            Some(Err(TryRecvError::Empty)) => return,
            Some(Err(TryRecvError::Disconnected)) | None => Status::Unregistered,
        };
        self.pending.borrow_mut().take();
        self.timer.stop();
        let Some(window) = self.window.upgrade() else {
            return;
        };
        self.apply(&window, now);
        self.schedule(&window);
    }

    fn apply(&self, window: &MainWindow, now: Status) {
        match now {
            // 一度分かった後の「未登録」は、取得の失敗とみなす
            Status::Unregistered if self.known.get() => return,
            Status::Unregistered => {
                if self.registration_tries.get() == 0 {
                    // 待ちきれなかった後に分かっても、帯は急に出さない
                    self.show_hint.set(false);
                }
            }
            Status::Missing => {
                self.registration_tries.set(0);
                self.show_hint.set(false);
            }
            Status::Enabled | Status::Disabled => {
                // Why not 毎回決める: 閉じた帯が復活し、有効から無効にしたときにも急に出る
                if !self.known.replace(true) {
                    window.set_show_finder_hint(self.show_hint.get() && now == Status::Disabled);
                }
            }
        }
        window.set_finder_extension(now as i32);
        if now != Status::Disabled {
            window.set_show_finder_hint(false);
        }
    }

    fn registering(&self) -> bool {
        !self.known.get() && self.registration_tries.get() > 0
    }

    fn needed(&self, window: &MainWindow) -> bool {
        self.registering() || window.get_show_finder_hint() || window.get_show_finder_dialog()
    }

    fn schedule(self: &Rc<Self>, window: &MainWindow) {
        if !self.needed(window) {
            return;
        }
        let interval = if self.fast_tries.get() > 0 {
            INTERVAL
        } else {
            SLOW_INTERVAL
        };
        let weak = Rc::downgrade(self);
        self.timer
            .start(slint::TimerMode::SingleShot, interval, move || {
                let Some(watch) = weak.upgrade() else {
                    return;
                };
                let Some(window) = watch.window.upgrade() else {
                    return;
                };
                // 待つ間に帯やダイアログが閉じられていれば、見直さない
                if !watch.needed(&window) {
                    return;
                }
                if watch.registering() {
                    let tries = watch.registration_tries.get();
                    watch.registration_tries.set(tries - 1);
                }
                let tries = watch.fast_tries.get();
                watch.fast_tries.set(tries.saturating_sub(1));
                watch.check();
            });
    }
}

pub fn open_finder_settings() {
    // テストで本物の設定画面を開かない
    if !cfg!(test) {
        finder_extension::open_settings();
    }
}
