//! TESTING.md 10 章: インライン編集と保存。

use slint::platform::Key;

use super::harness::{App, Pane};

/// 左右のファイルを 2-way で開く。
fn open(name: &str, left: &str, right: &str) -> App {
    App::launch(
        name,
        &[("l.txt", left), ("r.txt", right)],
        &["l.txt", "r.txt"],
    )
}

fn save_left(app: &App) {
    app.press(&[Key::Control], 's');
}

/// 画面の行の本文。ゴースト行も含む。
fn screen(app: &App, pane: Pane) -> Vec<String> {
    app.rows(pane)
        .iter()
        .map(|e| e.accessible_value().unwrap_or_default().to_string())
        .collect()
}

fn end_and_type(app: &App, text: &str) {
    app.cursor_to_end();
    app.type_text(text);
}

#[test]
fn enter_in_middle_splits_line_and_adds_ghost() {
    // What: 行の途中の Enter で行が分かれ、反対側にゴースト行が入る。続けて打つと後半の行頭に入る。
    let text = "hello world\nend\n";
    let app = open("split", text, text);
    app.click_line(Pane::Left, "hello world");
    app.cursor_to_start();
    for _ in 0..5 {
        app.press(&[], Key::RightArrow);
    }
    app.press(&[], Key::Return);
    assert_eq!(screen(&app, Pane::Left), ["hello", " world", "end"]);
    assert_eq!(screen(&app, Pane::Right), ["hello world", "", "end"]);
    assert!(app.tab(|t| t.right_buffer.as_ref().unwrap().ghost_rows == [1]));

    app.type_text("+");
    save_left(&app);
    assert_eq!(app.file("l.txt"), "hello\n+ world\nend\n");
    assert_eq!(app.file("r.txt"), text);
}

#[test]
fn typing_into_ghost_row_makes_it_a_saved_line() {
    // What: ゴースト行に打ち込むと通常の行になり、保存される。
    let app = open("ghost-type", "a\nc\n", "a\nb\nc\n");
    app.click_row(Pane::Left, 1);
    app.type_text("x");
    assert!(app.tab(|t| t.left_buffer.as_ref().unwrap().ghost_rows.is_empty()));
    save_left(&app);
    assert_eq!(app.file("l.txt"), "a\nx\nc\n");
}

#[test]
fn backspace_on_empty_line_removes_it() {
    // What: 空行の行頭で Backspace を押すと行が消え、続けて打つと前の行に入る。
    let text = "a\n\nb\n";
    let app = open("bs-empty", text, text);
    app.click_row(Pane::Left, 1);
    app.press(&[], Key::Backspace);
    // 画面の要素でなくペインの本文を見る。描画しないテストでは、消えた行の要素が残る
    assert_eq!(app.text(Pane::Left), "a\nb\n");
    end_and_type(&app, "!");
    save_left(&app);
    assert_eq!(app.file("l.txt"), "a!\nb\n");
}

#[test]
#[ignore = "製品の不具合: Backspace で行を消した後、カーソルが前の行の末尾でなく行頭に来る"]
fn backspace_leaves_cursor_at_end_of_previous_line() {
    // What: 空行を Backspace で消すと、カーソルは前の行の末尾へ移る。
    let text = "a\n\nb\n";
    let app = open("bs-cursor", text, text);
    app.click_row(Pane::Left, 1);
    app.press(&[], Key::Backspace);
    app.type_text("!");
    assert_eq!(app.text(Pane::Left), "a!\nb\n");
}

#[test]
fn last_line_cannot_be_deleted() {
    // What: 最後の 1 行は Backspace を続けても消えず、そのまま打ち込める。
    let app = open("last-line", "x\n", "x\n");
    app.click_row(Pane::Left, 0);
    app.cursor_to_end();
    for _ in 0..3 {
        app.press(&[], Key::Backspace);
    }
    assert_eq!(screen(&app, Pane::Left), [""]);
    app.type_text("y");
    save_left(&app);
    assert_eq!(app.file("l.txt"), "y\n");
}

#[test]
fn up_and_down_move_the_cursor_between_lines() {
    // What: 上下キーで行を移れる。ゴースト行は飛ばす。
    let app = open("up-down", "a\nc\nd\n", "a\nb\nc\nd\n");
    app.click_line(Pane::Left, "a");
    app.press(&[], Key::DownArrow);
    end_and_type(&app, "1");
    app.press(&[], Key::DownArrow);
    end_and_type(&app, "2");
    app.press(&[], Key::UpArrow);
    end_and_type(&app, "3");
    assert_eq!(app.text(Pane::Left), "a\nc13\nd2\n");
}

#[test]
fn f5_recompares_unsaved_edits_instead_of_reloading() {
    // What: 未保存の編集があるときの F5 は、ディスクを読み直さず画面の内容で比較する。
    let app = open("f5-edit", "a\nb\n", "a\nb\n");
    app.click_line(Pane::Left, "a");
    end_and_type(&app, "!");
    app.write_file("l.txt", "disk\n");
    app.press(&[], Key::F5);
    assert_eq!(screen(&app, Pane::Left), ["a!", "b"]);
    assert_eq!(app.window.get_diff_count(), 1);
    assert!(app.window.get_has_unsaved_changes());
    assert_eq!(app.status(), "Compared");
}

#[test]
fn auto_rescan_does_not_overwrite_unsaved_edits() {
    // What: 自動再スキャンは編集が無ければ外部の変更を読み、未保存の編集があれば読み直さない。
    let app = open("auto-rescan", "a\n", "a\n");
    app.window.set_opt_auto_rescan(true);
    let wait = || (0..4).for_each(|_| app.settle());

    app.write_file("l.txt", "external\n");
    wait();
    assert_eq!(app.text(Pane::Left), "external\n");

    app.click_line(Pane::Left, "external");
    end_and_type(&app, "!");
    app.write_file("l.txt", "external again\n");
    wait();
    assert_eq!(app.text(Pane::Left), "external!\n");
}

#[test]
fn repeated_undo_and_redo_restore_each_step() {
    // What: Ctrl+Z / Ctrl+Shift+Z とツールバーで、編集を 1 段ずつ何度でも戻してやり直せる。
    let app = open("undo-redo", "a\nb\n", "a\nb\n");
    app.click_line(Pane::Left, "a");
    end_and_type(&app, "123");
    for _ in 0..2 {
        for expected in ["a12\nb\n", "a1\nb\n", "a\nb\n"] {
            app.press(&[Key::Control], 'z');
            assert_eq!(app.text(Pane::Left), expected);
        }
        for expected in ["a1\nb\n", "a12\nb\n", "a123\nb\n"] {
            app.press(&[Key::Control, Key::Shift], 'Z');
            assert_eq!(app.text(Pane::Left), expected);
        }
    }
    app.click_id("MainWindow::tb-undo");
    assert_eq!(screen(&app, Pane::Left), ["a12", "b"]);
    app.click_id("MainWindow::tb-redo");
    assert_eq!(screen(&app, Pane::Left), ["a123", "b"]);
}

#[test]
fn saving_keeps_lines_excluded_from_comparison() {
    // What: 「空行を無視」と行フィルタを掛けて編集・保存しても、比較から外した行はファイルに残る。
    let app = App::launch(
        "ignored-lines",
        &[("l.txt", "# memo\na\n\nb\nc\n\n"), ("r.txt", "a\nb\nC\n")],
        &["--ignore-blank-lines", "l.txt", "r.txt"],
    );
    app.window.set_opt_line_filters("^#".into());
    app.window.invoke_apply_options();
    app.settle();
    assert_eq!(app.window.get_diff_count(), 1);
    app.click_line(Pane::Left, "a");
    end_and_type(&app, "!");
    app.press(&[], Key::F5);
    save_left(&app);
    assert_eq!(app.file("l.txt"), "# memo\na!\n\nb\nc\n\n");
    assert!(!app.window.get_has_unsaved_changes());
}

#[test]
fn three_way_ignores_the_ignore_blank_lines_option() {
    // What: 「空行を無視」が ON でも、3-way では空行の違いが差分になる。
    let app = App::launch(
        "blank-3way",
        &[
            ("b.txt", "a\nb\n"),
            ("l.txt", "a\n\nb\n"),
            ("r.txt", "a\nb\n"),
        ],
        &["--ignore-blank-lines", "b.txt", "l.txt", "r.txt"],
    );
    assert!(app.window.get_opt_ignore_blank_lines());
    assert_eq!(app.window.get_conflict_count(), 1);
    assert_eq!(screen(&app, Pane::Left), ["a", "", "b"]);
}
