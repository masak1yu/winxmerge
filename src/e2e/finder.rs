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

/// 状態を見直す間隔（2 秒）を進める。
fn wait_for_refresh() {
    mock_elapsed_time(Duration::from_millis(2100));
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
