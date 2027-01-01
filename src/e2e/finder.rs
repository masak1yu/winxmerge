use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};
use slint::platform::Key;

use super::harness::App;
use crate::app::TEST_FINDER_STATUS;
use crate::finder_extension::Status;

const HINT: &str = "Turn on the Finder extension to compare from the right-click menu";

fn launch(name: &str, status: Status, args: &[&str]) -> App {
    TEST_FINDER_STATUS.set(status);
    App::launch(name, &[("l.txt", "a\n"), ("r.txt", "b\n")], args)
}

fn visible(app: &App, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(&app.window, label).any(|e| e.size().height > 0.0)
}

/// Timer は 1 回の呼び出しで 1 回しか動かないことがあるので、小刻みに進める。
fn advance(duration: Duration) {
    for _ in 0..duration.as_millis() / 100 {
        mock_elapsed_time(Duration::from_millis(100));
    }
}

/// 状態を見直す間隔（2 秒）を進め、返事も受け取る。
fn wait_for_refresh() {
    advance(Duration::from_millis(2400));
}

#[test]
fn the_hint_goes_away_once_the_extension_is_turned_on() {
    // What: 拡張が無効なら帯が出る。設定で有効にすると、操作しなくても消える。
    let app = launch("finder-off", Status::Disabled, &[]);
    assert!(visible(&app, HINT));
    wait_for_refresh();
    assert!(visible(&app, HINT), "無効の間は出たまま");
    TEST_FINDER_STATUS.set(Status::Enabled);
    wait_for_refresh();
    assert!(!visible(&app, HINT));
}

#[test]
fn no_hint_when_the_extension_is_on() {
    // What: 拡張が有効なら帯は出ず、後で無効になっても急に出ることはない。
    let app = launch("finder-on", Status::Enabled, &[]);
    assert!(!visible(&app, HINT));
    TEST_FINDER_STATUS.set(Status::Disabled);
    wait_for_refresh();
    assert!(!visible(&app, HINT));
}

#[test]
fn no_hint_for_a_build_without_the_extension() {
    // What: 拡張の無いビルドでは帯を出さない。
    let app = launch("finder-missing", Status::Missing, &[]);
    assert!(!visible(&app, HINT));
    assert_eq!(app.window.get_finder_extension(), 0);
}

#[test]
fn no_hint_when_opened_with_files() {
    // What: git difftool のようにファイルを指定して開いたときは、無効でも帯を出さない。
    let app = launch("finder-files", Status::Disabled, &["l.txt", "r.txt"]);
    assert!(!visible(&app, HINT));
    assert_eq!(app.window.get_finder_extension(), 2);
}

#[test]
fn closing_the_hint_lasts_until_the_next_start() {
    // What: ✕ は今回だけ消す。「今後表示しない」は起動し直しても消えたまま。
    let mut app = launch("finder-dismiss", Status::Disabled, &[]);
    app.click_id("FinderHint::dismiss-button");
    assert!(!visible(&app, HINT));
    app.restart(&[]);
    assert!(visible(&app, HINT));
    app.click_label("Don't show again");
    assert!(!visible(&app, HINT));
    app.restart(&[]);
    assert!(!visible(&app, HINT));
}

#[test]
fn the_help_dialog_follows_the_current_state() {
    // What: Help のダイアログは、帯を消した後でも今の状態を示し、変わると表示も変わる。
    let app = launch("finder-dialog", Status::Disabled, &["l.txt", "r.txt"]);
    app.window.invoke_open_finder_dialog();
    app.settle();
    let status = || {
        app.elements("FinderDialog::status")[0]
            .accessible_label()
            .unwrap()
    };
    assert_eq!(status(), "The Finder extension is off");
    TEST_FINDER_STATUS.set(Status::Enabled);
    wait_for_refresh();
    assert_eq!(status(), "The Finder extension is on");
    app.press(&[], Key::Escape);
    assert!(!app.window.get_show_finder_dialog());
}

#[test]
fn the_hint_waits_for_the_first_registration() {
    // What: 入れた直後の最初の起動でも、macOS への登録が済んで無効と分かれば帯が出る。
    let app = launch("finder-first", Status::Unregistered, &[]);
    wait_for_refresh();
    assert!(!visible(&app, HINT), "登録前は案内しても有効にできない");
    TEST_FINDER_STATUS.set(Status::Disabled);
    wait_for_refresh();
    assert!(visible(&app, HINT));
}

#[test]
fn waiting_for_registration_still_respects_opened_files() {
    // What: 登録を待った場合でも、ファイルを指定して開いたときは帯を出さない。
    let app = launch(
        "finder-first-files",
        Status::Unregistered,
        &["l.txt", "r.txt"],
    );
    TEST_FINDER_STATUS.set(Status::Disabled);
    wait_for_refresh();
    assert!(!visible(&app, HINT));
    assert_eq!(
        app.window.get_finder_extension(),
        2,
        "Help からは確認できる"
    );
}

#[test]
fn nothing_is_checked_while_nothing_is_shown() {
    // What: 有効で帯もダイアログも出ていなければ、その後は状態を見直さない。
    let app = launch("finder-idle", Status::Enabled, &[]);
    TEST_FINDER_STATUS.set(Status::Disabled);
    advance(Duration::from_secs(70));
    assert_eq!(app.window.get_finder_extension(), 1);
}

#[test]
fn a_failed_check_keeps_the_last_state() {
    // What: 一度状態が分かった後に調べ損ねても、帯も状態も変わらない。
    let app = launch("finder-failed", Status::Disabled, &[]);
    TEST_FINDER_STATUS.set(Status::Unregistered);
    wait_for_refresh();
    assert!(visible(&app, HINT));
    assert_eq!(app.window.get_finder_extension(), 2);
    TEST_FINDER_STATUS.set(Status::Disabled);
    wait_for_refresh();
    assert!(visible(&app, HINT));
}

#[test]
fn waiting_for_registration_gives_up() {
    // What: 登録待ちは約 1 分で終わり、後で無効と分かっても帯は出ない。Help では今の状態が分かる。
    let app = launch("finder-give-up", Status::Unregistered, &[]);
    advance(Duration::from_secs(70));
    TEST_FINDER_STATUS.set(Status::Disabled);
    advance(Duration::from_secs(70));
    assert!(!visible(&app, HINT));
    assert_eq!(app.window.get_finder_extension(), 3);
    app.window.invoke_open_finder_dialog();
    app.settle();
    assert_eq!(app.window.get_finder_extension(), 2);
    assert!(!visible(&app, HINT));
}

#[test]
fn the_dialog_for_an_unregistered_extension_has_no_settings_button() {
    // What: 未登録のダイアログは移動を案内し、「設定を開く」を出さない。
    let app = launch("finder-unregistered", Status::Unregistered, &[]);
    app.window.invoke_open_finder_dialog();
    app.settle();
    assert_eq!(
        app.elements("FinderDialog::status")[0]
            .accessible_label()
            .unwrap(),
        "The Finder extension is not registered yet"
    );
    assert!(!visible(&app, "Open Settings"));
}

#[test]
fn a_closed_hint_stays_closed_after_checking_again() {
    // What: ✕ で消した帯は、ダイアログを開いて見直しても戻らない。
    let app = launch("finder-closed", Status::Disabled, &[]);
    app.click_id("FinderHint::dismiss-button");
    app.window.invoke_open_finder_dialog();
    wait_for_refresh();
    assert_eq!(app.window.get_finder_extension(), 2);
    assert!(!visible(&app, HINT));
}

#[test]
fn checks_slow_down_after_five_minutes() {
    // What: 約 5 分変わらなければ、見直しは 60 秒間隔になる。
    let app = launch("finder-slow", Status::Disabled, &[]);
    advance(Duration::from_secs(320));
    TEST_FINDER_STATUS.set(Status::Enabled);
    advance(Duration::from_secs(10));
    assert!(visible(&app, HINT));
    advance(Duration::from_secs(55));
    assert!(!visible(&app, HINT));
}

#[test]
fn opening_the_dialog_checks_at_once_and_speeds_up_again() {
    // What: 間隔が延びた後でも、ダイアログを開くとすぐ見直し、短い間隔に戻る。
    let app = launch("finder-speed-up", Status::Disabled, &[]);
    advance(Duration::from_secs(320));
    TEST_FINDER_STATUS.set(Status::Enabled);
    app.window.invoke_open_finder_dialog();
    app.settle();
    assert_eq!(app.window.get_finder_extension(), 1);
    TEST_FINDER_STATUS.set(Status::Disabled);
    wait_for_refresh();
    assert_eq!(app.window.get_finder_extension(), 2);
}

#[test]
fn opening_the_settings_speeds_up_checks_again() {
    // What: 間隔が延びた後でも、帯の「設定を開く」を押せば、有効にした数秒後に帯が消える。
    let app = launch("finder-settings", Status::Disabled, &[]);
    advance(Duration::from_secs(320));
    app.click_label("Open Settings");
    TEST_FINDER_STATUS.set(Status::Enabled);
    wait_for_refresh();
    assert!(!visible(&app, HINT));
}
