//! TESTING.md 4 章: 3-way マージ。

use slint::platform::Key;

use super::harness::{App, Pane};

// コンフリクト 2 件（行 1, 3）
const BASE: &str = "top\nx\nmid\ny\nend\n";
const LEFT: &str = "top\nXL\nmid\nYL\nend\n";
const RIGHT: &str = "top\nXR\nmid\nYR\nend\n";

// 左だけ・右だけ・左右同じ・コンフリクトの変更が 1 つずつ（行 1, 3, 5, 7）
const MIXED_BASE: &str = "top\nl\nk1\nr\nk2\ns\nk3\nc\nend\n";
const MIXED_LEFT: &str = "top\nL\nk1\nr\nk2\nS\nk3\nCL\nend\n";
const MIXED_RIGHT: &str = "top\nl\nk1\nR\nk2\nS\nk3\nCR\nend\n";

/// 行の status（0=一致 1=左のみ 2=右のみ 3=左右同じ 4=コンフリクト）。
const CONFLICT: i32 = 4;

fn open_with(name: &str, base: &str, left: &str, right: &str) -> App {
    App::launch(
        name,
        &[("b.txt", base), ("l.txt", left), ("r.txt", right)],
        &["b.txt", "l.txt", "r.txt"],
    )
}

fn open(name: &str) -> App {
    open_with(name, BASE, LEFT, RIGHT)
}

fn open_mixed(name: &str) -> App {
    open_with(name, MIXED_BASE, MIXED_LEFT, MIXED_RIGHT)
}

fn statuses(app: &App) -> Vec<i32> {
    app.tab(|t| {
        use slint::Model;
        let model = &t.middle_buffer.as_ref().unwrap().model;
        model.iter().map(|r| r.status).collect()
    })
}

fn current(app: &App) -> i32 {
    app.window.get_current_conflict_index()
}

/// Save Middle はツールバーのポップアップとメニューにしか無い。
fn save_base(app: &App) {
    app.window.invoke_save_base();
}

fn end_and_type(app: &App, text: &str) {
    app.cursor_to_end();
    app.type_text(text);
}

#[test]
fn open_shows_three_panes_with_change_kinds() {
    // What: 3 ファイルを渡すと 3 ペインが並び、変更の種類ごとに status が分かれる。
    let app = open_mixed("3way-status");
    assert_eq!(app.text(Pane::Left), MIXED_LEFT);
    assert_eq!(app.text(Pane::Base), MIXED_BASE);
    assert_eq!(app.text(Pane::Right), MIXED_RIGHT);
    for pane in [Pane::Left, Pane::Base, Pane::Right] {
        assert_eq!(app.rows(pane).len(), 9);
    }
    assert_eq!(statuses(&app), [0, 1, 0, 2, 0, 3, 0, CONFLICT, 0]);
    assert_eq!(app.window.get_conflict_count(), 4);
}

#[test]
fn identical_changes_are_not_conflicts_and_leave_middle_as_is() {
    // What: 左右が同じ内容に変えた行はコンフリクトにならず、中央は採用するまで元のまま。
    // 開いただけで未保存にもならない。
    let app = open_mixed("3way-same-change");
    assert_eq!(statuses(&app)[5], 3);
    assert_eq!(
        app.rows(Pane::Base)[5].accessible_value().as_deref(),
        Some("s")
    );
    assert!(!app.window.get_has_unsaved_changes());
}

#[test]
fn toolbar_left_and_right_buttons_adopt_current_conflict() {
    // What: L / R ボタンで現在のコンフリクトに左・右を採用し、Save Middle で中央だけが書かれる。
    let app = open("3way-adopt");
    app.click_id("MainWindow::tb-copy-r");
    assert_eq!(app.text(Pane::Base), "top\nXL\nmid\ny\nend\n");
    assert_ne!(statuses(&app)[1], CONFLICT);
    app.click_id("MainWindow::tb-next");
    app.click_id("MainWindow::tb-copy-l");
    save_base(&app);
    assert_eq!(app.file("b.txt"), "top\nXL\nmid\nYR\nend\n");
    assert_eq!(app.file("l.txt"), LEFT);
    assert_eq!(app.file("r.txt"), RIGHT);
}

#[test]
fn adopt_and_next_moves_to_next_conflict() {
    // What: 「採用して次へ」は採用した後、次のコンフリクトを現在にする。
    let app = open("3way-adopt-next");
    app.click_id("MainWindow::tb-copy-r-next");
    assert_eq!(current(&app), 1);
    app.click_id("MainWindow::tb-copy-l-next");
    assert_eq!(current(&app), 0);
    assert_eq!(app.text(Pane::Base), "top\nXL\nmid\nYR\nend\n");
}

#[test]
fn toolbar_moves_between_conflicts() {
    // What: 先頭・前・次・末尾ボタンでコンフリクト間を移り、両端では反対側へ回る。
    let app = open("3way-nav");
    assert_eq!(current(&app), 0);
    for (id, expected) in [
        ("MainWindow::tb-next", 1),
        ("MainWindow::tb-next", 0),
        ("MainWindow::tb-prev", 1),
        ("MainWindow::tb-first", 0),
        ("MainWindow::tb-last", 1),
    ] {
        app.click_id(id);
        assert_eq!(current(&app), expected, "{id}");
    }
}

#[test]
fn next_visits_every_difference_not_only_conflicts() {
    // What: 次への移動は、片側だけの変更も含むすべての差分に順に止まる。
    let app = open_mixed("3way-every-diff");
    let mut kinds = vec![];
    for number in 1..=4 {
        let row = app.tab(|t| t.three_way_conflict_positions[current(&app) as usize]);
        kinds.push(statuses(&app)[row]);
        app.click_id("MainWindow::tb-next");
        assert_eq!(app.status(), format!("Difference {} of 4", number % 4 + 1));
    }
    assert_eq!(kinds, [1, 2, 3, CONFLICT]);
}

#[test]
fn keys_move_between_conflicts() {
    // What: 3-way でも F8 で次のコンフリクトへ移る。
    let app = open("3way-f8");
    app.press(&[], Key::F8);
    assert_eq!(current(&app), 1);
}

#[test]
fn f5_recompares_edits_in_any_pane() {
    // What: 3 ペインとも直接編集でき、F5 はディスクでなく編集後の内容で比較し直す。
    let same = "a\nb\nc\n";
    let app = open_with("3way-f5", same, same, same);
    assert_eq!(app.window.get_conflict_count(), 0);
    for (pane, line, text) in [
        (Pane::Left, "a", "L"),
        (Pane::Base, "b", "B"),
        (Pane::Right, "c", "R"),
    ] {
        app.click_line(pane, line);
        end_and_type(&app, text);
    }
    app.write_file("l.txt", "disk\n");
    app.press(&[], Key::F5);
    assert_eq!(app.text(Pane::Left), "aL\nb\nc\n");
    assert_eq!(app.text(Pane::Base), "a\nbB\nc\n");
    assert_eq!(app.text(Pane::Right), "a\nb\ncR\n");
    assert!(app.window.get_conflict_count() > 0);
}

#[test]
fn each_pane_saves_only_its_own_file() {
    // What: Ctrl+S・Save Middle・Ctrl+Shift+S は、それぞれ対応するファイルだけを更新する。
    let app = open("3way-save");

    app.click_line(Pane::Left, "top");
    end_and_type(&app, "L");
    app.press(&[Key::Control], 's');
    assert_eq!(app.file("l.txt"), "topL\nXL\nmid\nYL\nend\n");
    assert_eq!(app.file("b.txt"), BASE);
    assert_eq!(app.file("r.txt"), RIGHT);

    app.click_line(Pane::Base, "mid");
    end_and_type(&app, "B");
    save_base(&app);
    assert_eq!(app.file("b.txt"), "top\nx\nmidB\ny\nend\n");
    assert_eq!(app.file("r.txt"), RIGHT);

    app.click_line(Pane::Right, "end");
    end_and_type(&app, "R");
    app.press(&[Key::Control, Key::Shift], 'S');
    assert_eq!(app.file("r.txt"), "top\nXR\nmid\nYR\nendR\n");
    assert_eq!(app.file("l.txt"), "topL\nXL\nmid\nYL\nend\n");
}

#[test]
fn saving_one_pane_keeps_other_panes_unsaved() {
    // What: 中央と右が未保存のとき、中央を保存した後も右を保存できる。
    let app = open("3way-save-rest");
    app.click_line(Pane::Base, "mid");
    end_and_type(&app, "B");
    app.click_line(Pane::Right, "end");
    end_and_type(&app, "R");
    save_base(&app);
    assert!(app.window.get_has_unsaved_changes());
    app.press(&[Key::Control, Key::Shift], 'S');
    assert_eq!(app.file("r.txt"), "top\nXR\nmid\nYR\nendR\n");
}

#[test]
fn adopt_all_can_be_undone_and_redone() {
    // What: 全採用は全コンフリクトを解決し、Ctrl+Z 1 回で戻り、Ctrl+Shift+Z でやり直せる。
    let app = open("3way-all");
    app.click_id("MainWindow::tb-all-r");
    assert!(!statuses(&app).contains(&CONFLICT));
    assert_eq!(app.text(Pane::Base), LEFT);

    app.press(&[Key::Control], 'z');
    assert_eq!(app.text(Pane::Base), BASE);
    assert_eq!(statuses(&app)[1], CONFLICT);
    app.press(&[Key::Control, Key::Shift], 'Z');
    assert_eq!(app.text(Pane::Base), LEFT);
    app.click_id("MainWindow::tb-undo");
    assert_eq!(
        app.rows(Pane::Base)[1].accessible_value().as_deref(),
        Some("x")
    );

    app.click_id("MainWindow::tb-all-l");
    assert!(!statuses(&app).contains(&CONFLICT));
    save_base(&app);
    assert_eq!(app.file("b.txt"), RIGHT);
}
