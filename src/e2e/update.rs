use std::sync::Arc;
use std::time::{Duration, Instant};

use slint::platform::Key;

use super::harness::App;
use crate::app::TEST_FETCH;
use crate::update::CheckError;

type Fetch = fn() -> Result<String, CheckError>;

/// Help → Check for Updates を選んだ状態にする。
fn launch_and_check(name: &str, fetch: Fetch) -> App {
    let app = App::launch(name, &[], &[]);
    TEST_FETCH.set(Arc::new(fetch));
    app.window.invoke_check_updates();
    app
}

/// 別スレッドの結果が画面に届くまで待つ。
fn wait_for_result(app: &App) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.window.get_update_state() == 0 {
        assert!(Instant::now() < deadline, "結果が届かない");
        std::thread::sleep(Duration::from_millis(5));
        app.settle();
    }
}

fn message(app: &App) -> String {
    let elements = app.elements("UpdateDialog::message");
    elements[0].accessible_label().unwrap().to_string()
}

fn has_button(app: &App, label: &str) -> bool {
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(&app.window, label)
        .any(|e| e.size().height > 0.0)
}

#[test]
fn newer_version_shows_notes_and_a_link() {
    // What: 新しい版があれば、番号とリリースノートと、ページを開くボタンが出る。
    let app = launch_and_check("upd-new", || {
        Ok(r#"{"tag_name":"v999.1.0","body":"Fixed: a bug"}"#.into())
    });
    assert_eq!(message(&app), "Checking...");
    wait_for_result(&app);
    let current = env!("CARGO_PKG_VERSION");
    assert_eq!(
        message(&app),
        format!("Version 999.1.0 is available (current: {current})")
    );
    assert_eq!(app.window.get_update_detail(), "Fixed: a bug");
    assert!(has_button(&app, "Open release page"));
}

#[test]
fn latest_version_offers_no_link() {
    // What: 最新なら、その旨だけを出す。
    let app = launch_and_check("upd-latest", || {
        Ok(concat!(r#"{"tag_name":"v"#, env!("CARGO_PKG_VERSION"), r#""}"#).into())
    });
    wait_for_result(&app);
    assert!(message(&app).starts_with("You have the latest version"));
    assert!(!has_button(&app, "Open release page"));
}

#[test]
fn failures_say_why_and_still_offer_the_page() {
    // What: 失敗の理由ごとに文言が変わり、どの失敗でもページは開ける。
    let cases: [(Fetch, &str); 3] = [
        (
            || Err(CheckError::Network("offline".into())),
            "Could not connect to GitHub",
        ),
        (
            || Err(CheckError::RateLimited),
            "Too many requests. Please try again later",
        ),
        (
            || Ok("<html>".into()),
            "Could not read the response from GitHub",
        ),
    ];
    let app = launch_and_check("upd-fail", cases[0].0);
    for (fetch, expected) in cases {
        TEST_FETCH.set(Arc::new(fetch));
        app.window.invoke_check_updates();
        wait_for_result(&app);
        assert_eq!(message(&app), expected);
        assert!(has_button(&app, "Open release page"));
    }
}

#[test]
fn closing_while_checking_drops_the_late_result() {
    // What: 確認中に Esc で閉じると、遅れて届いた結果でダイアログが開き直さず、ショートカットも効く。
    let app = launch_and_check("upd-close", || {
        std::thread::sleep(Duration::from_millis(50));
        Ok(r#"{"tag_name":"v999.0.0"}"#.into())
    });
    assert_eq!(message(&app), "Checking...");
    app.press(&[], Key::Escape);
    assert!(!app.window.get_show_update_dialog());
    std::thread::sleep(Duration::from_millis(150));
    app.settle();
    assert!(!app.window.get_show_update_dialog());
    assert_eq!(app.window.get_update_state(), 0);
    let tabs = app.state.borrow().tabs.len();
    app.press(&[Key::Control], 't');
    assert_eq!(app.state.borrow().tabs.len(), tabs + 1);
}

#[test]
fn shortcuts_do_not_reach_the_tab_behind_the_dialog() {
    // What: ダイアログを開いている間は、Ctrl+T などで後ろのタブを操作できない。閉じるボタンで閉じる。
    let app = launch_and_check("upd-modal", || Err(CheckError::RateLimited));
    wait_for_result(&app);
    assert!(has_button(&app, "Close"));
    let tabs = app.state.borrow().tabs.len();
    app.press(&[Key::Control], 't');
    assert_eq!(app.state.borrow().tabs.len(), tabs);
    app.click_id("UpdateDialog::close-button");
    assert!(!app.window.get_show_update_dialog());
}
