use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use i_slint_backend_testing::ElementHandle;
use slint::platform::Key;

use super::harness::{App, Pane};
use crate::app::{TEST_FETCH, TEST_INSTALLER, discard_update};
use crate::self_update::tests::{APP_NAME, fake_app, fake_release, installer, marker};
use crate::self_update::{Blocker, Installer};
use crate::update::PACKAGE_NAME;

const AVAILABLE: i32 = 1;
const DOWNLOADING: i32 = 6;
const READY: i32 = 7;
const FAILED: i32 = 8;

fn wait_until(app: &App, state: i32) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.window.get_update_state() != state {
        let now = app.window.get_update_state();
        assert!(
            Instant::now() < deadline,
            "状態が {now} のまま: {}",
            app.window.get_update_detail()
        );
        std::thread::sleep(Duration::from_millis(5));
        app.settle();
    }
}

fn has_button(app: &App, label: &str) -> bool {
    ElementHandle::find_by_accessible_label(&app.window, label).any(|e| e.size().height > 0.0)
}

/// 古い版が置かれた状態で起動し、新しい版が見つかった画面まで進める。
fn launch(name: &str, edit: impl FnOnce(&mut Installer)) -> (App, PathBuf) {
    let app = App::launch(
        name,
        &[("l.txt", "a\n"), ("r.txt", "b\n")],
        &["l.txt", "r.txt"],
    );
    let bundle = PathBuf::from(app.path("Apps")).join(APP_NAME);
    fake_app(&bundle, "old");
    let (bytes, package) = fake_release(Path::new(&app.path("")), "new");
    let mut installer = installer(&bundle, bytes);
    edit(&mut installer);
    TEST_INSTALLER.set(installer);
    let response = serde_json::json!({
        "tag_name": "v999.0.0",
        "assets": [{
            "name": PACKAGE_NAME,
            "size": package.size,
            "digest": format!("sha256:{}", package.sha256),
        }],
    })
    .to_string();
    TEST_FETCH.set(Arc::new(move || Ok(response.clone())));
    app.window.invoke_check_updates();
    wait_until(&app, AVAILABLE);
    (app, bundle)
}

/// アプリの隣に何個あるか（作業フォルダや退避が残っていないかを見る）
fn siblings(bundle: &Path) -> usize {
    std::fs::read_dir(bundle.parent().unwrap()).unwrap().count()
}

fn restart_requested(app: &App) -> bool {
    app.state.borrow().restart_to_update
}

#[test]
fn download_then_restart_prepares_the_swap() {
    // What: 更新を押すと準備まで進むが、再起動を押すまで今のアプリは変わらない。
    let (app, bundle) = launch("inst-ok", |_| {});
    app.click_label("Download and update");
    wait_until(&app, READY);
    assert_eq!(app.window.get_update_progress(), 1.0);
    assert_eq!(marker(&bundle), "old");
    assert!(!restart_requested(&app));
    app.click_label("Restart and update");
    assert!(restart_requested(&app));
    assert!(!app.window.get_show_quit_confirm());
}

#[test]
fn unsaved_edits_are_confirmed_and_a_later_normal_quit_does_not_update() {
    // What: 未保存の編集があれば確認が出る。そこで取りやめた後に普通に閉じても、更新はしない。
    let (app, _) = launch("inst-unsaved", |_| {});
    app.click_label("Close");
    app.click_line(Pane::Left, "a");
    app.press(&[], Key::End);
    app.type_text("!");
    app.window.invoke_check_updates();
    wait_until(&app, AVAILABLE);
    app.click_label("Download and update");
    wait_until(&app, READY);
    app.click_label("Restart and update");
    assert!(app.window.get_show_quit_confirm());
    app.window.set_show_quit_confirm(false);
    app.request_close();
    assert!(app.window.get_show_quit_confirm(), "編集はまだ未保存");
    assert!(!restart_requested(&app));
}

#[test]
fn a_failed_download_is_reported_and_nothing_changes() {
    // What: 検証に失敗したら理由を出し、ページを開くボタンを残す。今のアプリは変わらない。
    let (app, bundle) = launch("inst-fail", |i| {
        i.verify = |_, _| Err("bad signature".into())
    });
    app.click_label("Download and update");
    wait_until(&app, FAILED);
    assert_eq!(app.window.get_update_detail(), "bad signature");
    assert!(has_button(&app, "Open release page"));
    assert!(!has_button(&app, "Restart and update"));
    assert_eq!(marker(&bundle), "old");
    assert_eq!(siblings(&bundle), 1);
}

/// いつまでも少しずつ届くダウンロード
struct Endless;

impl Read for Endless {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        std::thread::sleep(Duration::from_millis(5));
        buffer[0] = 0;
        Ok(1)
    }
}

#[test]
fn cancelling_stops_the_download_and_cleans_up() {
    // What: ダウンロード中にキャンセルするとダイアログが閉じ、作業フォルダも消える。
    let (app, bundle) = launch("inst-cancel", |i| {
        i.download = Arc::new(|_| Ok(Box::new(Endless)));
    });
    app.click_label("Download and update");
    assert_eq!(app.window.get_update_state(), DOWNLOADING);
    app.click_label("Cancel");
    assert!(!app.window.get_show_update_dialog());
    let deadline = Instant::now() + Duration::from_secs(5);
    while siblings(&bundle) != 1 {
        assert!(Instant::now() < deadline, "作業フォルダが残っている");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(marker(&bundle), "old");
}

#[test]
fn closing_a_ready_update_throws_it_away() {
    // What: 準備が済んでも、再起動せずに閉じれば何も残らない。
    let (app, bundle) = launch("inst-discard", |_| {});
    app.click_label("Download and update");
    wait_until(&app, READY);
    assert_eq!(siblings(&bundle), 2);
    app.click_label("Close");
    assert_eq!(siblings(&bundle), 1);
    discard_update(&mut app.state.borrow_mut());
    assert_eq!(marker(&bundle), "old");
}

#[test]
fn a_copy_that_cannot_be_updated_says_why() {
    // What: 更新できない置き場所では、更新ボタンの代わりに理由とページを開くボタンが出る。
    let (app, _) = launch("inst-blocked", |_| {});
    for (blocker, reason) in [
        (Blocker::TemporaryLocation, "To update from here, move"),
        (Blocker::NotWritable, "Cannot update from here because"),
        (Blocker::Unsupported, "This copy cannot be updated"),
    ] {
        TEST_INSTALLER.with_borrow_mut(|i| i.bundle = Err(blocker));
        app.window.invoke_check_updates();
        wait_until(&app, AVAILABLE);
        assert!(!has_button(&app, "Download and update"));
        assert!(has_button(&app, "Open release page"));
        let text = app.elements("UpdateDialog::blocker-text")[0].accessible_label();
        assert!(text.unwrap().starts_with(reason));
    }
}
