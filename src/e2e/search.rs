use slint::ComponentHandle;
use slint::platform::Key;

use super::harness::{App, Pane};

const CTRL: &[Key] = &[Key::Control];

fn open(name: &str, left: &str, right: &str) -> App {
    App::launch(
        name,
        &[("l.txt", left), ("r.txt", right)],
        &["l.txt", "r.txt"],
    )
}

/// 追加・削除・変更が 1 つずつある組。差分は順に 変更・削除・追加。
fn open_three_kinds(name: &str) -> App {
    open(
        name,
        "a\nmod1\nb\nremoved\nc\nd\n",
        "a\nmod2\nb\nc\nadded\nd\n",
    )
}

/// 検索バーを開き、検索欄に打ち込む。
fn search(app: &App, query: &str) {
    app.press(CTRL, 'f');
    app.click_id("MainWindow::search-input");
    app.type_text(query);
}

fn fill_replacement(app: &App, text: &str) {
    app.click_id("MainWindow::replace-input");
    app.type_text(text);
}

/// 画面に見えている編集欄に、本文が `text` のものがあるか。
fn is_on_screen(app: &App, text: &str) -> bool {
    let height = app.window.window().size().to_logical(1.0).height;
    app.elements("DiffLineRow::ti").into_iter().any(|e| {
        e.accessible_value().as_deref() == Some(text)
            && (0.0..height).contains(&e.absolute_position().y)
    })
}

#[test]
fn ctrl_f_toggles_the_search_bar() {
    // What: Ctrl+F で検索バーが開き、もう一度押すと閉じる。
    let app = open("search-toggle", "a\n", "a\n");
    app.press(CTRL, 'f');
    assert!(app.window.get_show_search());
    assert_eq!(app.elements("MainWindow::search-input").len(), 1);
    app.press(CTRL, 'f');
    assert!(!app.window.get_show_search());
    assert!(app.elements("MainWindow::search-input").is_empty());
}

#[test]
fn search_shows_the_count_and_moves_between_matches() {
    // What: 打ち込むとマッチ数が出て、次へ・前へのボタンで位置が巡回する。
    let app = open(
        "search-count",
        "key\nx\nkey\ny\nKEY\n",
        "key\nx\nkey\ny\nKEY\n",
    );
    search(&app, "key");
    assert_eq!(app.window.get_search_match_count(), 3);
    for (button, expected) in [
        ("MainWindow::search-next-btn", "Match 2 of 3"),
        ("MainWindow::search-next-btn", "Match 3 of 3"),
        ("MainWindow::search-next-btn", "Match 1 of 3"),
        ("MainWindow::search-prev-btn", "Match 3 of 3"),
    ] {
        app.click_id(button);
        assert_eq!(app.status(), expected);
    }
}

#[test]
#[ignore = "製品の不具合: 次へ・前へはステータス表示だけで、マッチした行へスクロールしない"]
fn next_match_scrolls_to_the_match() {
    // What: 画面の外にあるマッチへ「次へ」で移動すると、その行が見える。
    let text: String = (0..300)
        .map(|i| match i {
            0 => "needle first\n".to_string(),
            250 => "needle last\n".to_string(),
            _ => format!("line{i}\n"),
        })
        .collect();
    let app = open("search-scroll", &text, &text);
    search(&app, "needle");
    assert!(!is_on_screen(&app, "needle last"));
    app.click_id("MainWindow::search-next-btn");
    assert!(is_on_screen(&app, "needle last"));
}

#[test]
fn replace_changes_only_the_current_match() {
    // What: 「次へ」で選んだマッチだけが置換され、保存するとファイルに反映される。
    let app = open("search-replace", "foo 1\nfoo 2\nfoo 3\n", "bar\nbar\nbar\n");
    search(&app, "foo");
    app.click_id("MainWindow::search-next-btn");
    fill_replacement(&app, "baz");
    app.click_label("Replace");
    assert_eq!(app.text(Pane::Left), "foo 1\nbaz 2\nfoo 3\n");
    app.press(CTRL, 's');
    assert_eq!(app.file("l.txt"), "foo 1\nbaz 2\nfoo 3\n");
}

#[test]
fn replace_all_is_undone_by_one_ctrl_z() {
    // What: 全置換は全マッチを一度に書き換え、Ctrl+Z 1 回で元に戻る。
    let app = open("search-replace-all", "foo\nx\nfoo\n", "bar\nx\nbar\n");
    search(&app, "foo");
    fill_replacement(&app, "baz");
    app.click_label("Replace All");
    assert_eq!(app.text(Pane::Left), "baz\nx\nbaz\n");
    assert_eq!(app.status(), "Replaced 2 occurrences");
    app.press(CTRL, 'z');
    assert_eq!(app.text(Pane::Left), "foo\nx\nfoo\n");
    assert_eq!(app.text(Pane::Right), "bar\nx\nbar\n");
}

#[test]
fn three_way_search_and_replace_all() {
    // What: 3-way でも Ctrl+F で検索でき、どのペインのマッチも数えて置換できる。
    let app = App::launch(
        "search-3way",
        &[
            ("b.txt", "key base\nsame\nx\n"),
            ("l.txt", "a\nsame\nx\n"),
            ("r.txt", "a\nsame\nkey right\n"),
        ],
        &["b.txt", "l.txt", "r.txt"],
    );
    search(&app, "key");
    assert_eq!(app.window.get_search_match_count(), 2);
    fill_replacement(&app, "lock");
    app.click_label("Replace All");
    assert_eq!(app.text(Pane::Base), "lock base\nsame\nx\n");
    assert_eq!(app.text(Pane::Right), "a\nsame\nlock right\n");
    assert_eq!(app.text(Pane::Left), "a\nsame\nx\n");
}

#[test]
fn goto_dialog_moves_to_a_line_and_to_a_difference() {
    // What: Ctrl+G のダイアログは行を選んで開き、行番号と差分番号の両方へ移動できる。
    // 件数より大きい差分番号は最後の差分になる。
    let app = open_three_kinds("search-goto");
    app.press(CTRL, 'g');
    assert!(app.window.get_show_goto_dialog());
    assert!(!app.window.get_goto_by_diff());
    app.click_label("Line");
    app.type_text("3");
    app.press(&[], Key::Return);
    assert!(!app.window.get_show_goto_dialog());
    assert_eq!(app.status(), "Line 3");

    // 閉じた後はフォーカスが無いので、行を押して戻す（下の ignore のテストを参照）
    app.click_line(Pane::Left, "a");
    app.window.invoke_first_diff();
    app.press(CTRL, 'g');
    app.click_label("Difference");
    app.type_text("99");
    app.click_label("Go");
    assert_eq!(app.window.get_current_diff_index(), 2);
    assert!(app.status().starts_with("Difference 3 of 3"));
}

#[test]
#[ignore = "製品の不具合: 移動ダイアログを閉じるとフォーカスが失われ、ショートカットが効かない"]
fn shortcuts_work_after_the_goto_dialog_closes() {
    // What: 移動ダイアログで移動した後も、Ctrl+G でもう一度開ける。
    let app = open_three_kinds("search-goto-focus");
    app.press(CTRL, 'g');
    app.click_label("Line");
    app.type_text("2");
    app.press(&[], Key::Return);
    app.press(CTRL, 'g');
    assert!(app.window.get_show_goto_dialog());
}

#[test]
#[ignore = "製品の不具合: 検索欄にフォーカスがあるまま閉じるとフォーカスが失われ、ショートカットが効かない"]
fn shortcuts_work_after_the_search_bar_closes() {
    // What: 検索欄に打った後 Ctrl+F で閉じても、もう一度 Ctrl+F で開ける。
    let app = open("search-bar-focus", "a\n", "a\n");
    search(&app, "a");
    app.press(CTRL, 'f');
    assert!(!app.window.get_show_search());
    app.press(CTRL, 'f');
    assert!(app.window.get_show_search());
}

#[test]
fn bookmarks_toggle_and_f2_jumps_to_them() {
    // What: Ctrl+M で現在の差分行に付け外しでき、F2 で次のブックマークへ移る。
    let app = open_three_kinds("search-bookmark");
    app.window.invoke_first_diff();
    app.press(CTRL, 'm');
    app.press(&[Key::Alt], Key::End);
    // メニューの Navigate → Toggle Bookmark
    app.window
        .invoke_toggle_bookmark(app.window.get_current_diff_index());
    app.press(&[Key::Alt], Key::UpArrow);
    assert_eq!(app.window.get_current_diff_index(), 1);
    app.press(&[], Key::F2);
    assert_eq!(app.window.get_current_diff_index(), 0);
    app.press(&[], Key::F2);
    assert_eq!(app.window.get_current_diff_index(), 2);
    app.window.invoke_prev_bookmark();
    assert_eq!(app.window.get_current_diff_index(), 0);

    app.press(CTRL, 'm');
    app.press(&[Key::Alt], Key::End);
    app.press(CTRL, 'm');
    app.press(&[], Key::F2);
    assert_eq!(app.status(), "No bookmarks");
}

#[test]
fn navigate_by_diff_kind_visits_only_that_kind() {
    // What: 追加・削除・変更の各「次へ」「前へ」は、その種別の差分にだけ移動する。
    let app = open_three_kinds("search-kind");
    assert_eq!(app.window.get_diff_count(), 3);
    // 1=added 2=removed 3=modified
    for (status, index) in [(1, 2), (2, 1), (3, 0)] {
        app.window.invoke_next_diff_status(status);
        assert_eq!(app.window.get_current_diff_index(), index, "next {status}");
        app.window.invoke_first_diff();
        app.window.invoke_prev_diff_status(status);
        assert_eq!(app.window.get_current_diff_index(), index, "prev {status}");
    }
}
