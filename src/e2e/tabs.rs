use slint::Model;
use slint::platform::Key;

use super::harness::{App, Pane};

const CTRL: &[Key] = &[Key::Control];
const CTRL_SHIFT: &[Key] = &[Key::Control, Key::Shift];
const LEFT: &str = "one\ntwo\nthree\nfour\n";
const RIGHT: &str = "one\nTWO\nthree\nFOUR\n";

fn open(name: &str) -> App {
    App::launch(
        name,
        &[
            ("l.txt", LEFT),
            ("r.txt", RIGHT),
            ("l2.txt", "x\n"),
            ("r2.txt", "y\n"),
        ],
        &["l.txt", "r.txt"],
    )
}

fn tab_titles(app: &App) -> Vec<String> {
    let tabs = app.window.get_tab_list();
    tabs.iter().map(|t| t.title.to_string()).collect()
}

fn append(app: &App, pane: Pane, line: &str) {
    app.click_line(pane, line);
    app.press(&[], Key::End);
    app.type_text("!");
}

/// 新しいタブで l2.txt と r2.txt を比較する。
fn open_second_tab(app: &App) {
    app.press(CTRL, 't');
    // Open ダイアログの Compare
    app.window
        .invoke_start_compare(app.path("l2.txt").into(), app.path("r2.txt").into(), false);
    app.settle();
}

#[test]
fn new_button_and_menu_create_blank_documents() {
    // What: 新規ボタンは空の 2-way、New (3-pane) は空の 3-way を開き、どのペインも空の 1 行。
    let app = App::launch("tab-new", &[], &[]);
    app.click_id("MainWindow::tb-new");
    assert_eq!(app.elements("DiffLineRow::ti").len(), 2);
    assert_eq!(app.text(Pane::Left), "\n");
    app.click_id("DiffLineRow::ti");
    app.type_text("abc");
    assert_eq!(app.text(Pane::Left), "abc\n");
    assert!(app.window.get_has_unsaved_changes());

    // メニューの File → New (3-pane) → Text
    app.window.invoke_new_blank_text_3way();
    app.settle();
    assert_eq!(app.elements("ThreeWayLineRow::ti").len(), 3);
    for pane in [Pane::Left, Pane::Base, Pane::Right] {
        assert_eq!(app.text(pane), "\n");
    }
    assert_eq!(tab_titles(&app).len(), 2);
}

#[test]
fn ctrl_t_adds_and_ctrl_w_closes_a_tab() {
    // What: Ctrl+T でタブが増え Ctrl+W で閉じる。最後の 1 つは閉じない。
    let app = open("tab-add-close");
    app.press(CTRL, 't');
    assert_eq!(tab_titles(&app).len(), 2);
    assert_eq!(app.window.get_active_tab_index(), 1);
    app.press(CTRL, 'w');
    assert_eq!(tab_titles(&app), ["l.txt ↔ r.txt"]);
    app.press(CTRL, 'w');
    assert_eq!(tab_titles(&app), ["l.txt ↔ r.txt"]);
    assert_eq!(app.text(Pane::Left), LEFT);
}

#[test]
fn switching_tabs_keeps_each_tabs_position() {
    // What: タブを押すか Ctrl+(Shift+)Tab で切り替えても、本文と現在の差分はタブごとに保たれる。
    let app = open("tab-switch");
    app.press(&[Key::Alt], Key::End);
    assert_eq!(app.window.get_current_diff_index(), 1);
    open_second_tab(&app);
    assert_eq!(app.text(Pane::Left), "x\n");

    app.click_id("TabBar::tab-touch");
    assert_eq!(app.text(Pane::Left), LEFT);
    assert_eq!(app.window.get_current_diff_index(), 1);
    app.press(CTRL, Key::Tab);
    assert_eq!(app.text(Pane::Left), "x\n");
    app.press(CTRL_SHIFT, Key::Tab);
    assert_eq!(app.text(Pane::Left), LEFT);
}

#[test]
fn closing_a_dirty_tab_asks_and_can_discard() {
    // What: 未保存のタブを閉じると確認が出る。Cancel は残し、Don't Save は書かずに閉じる。
    let app = open("tab-close-discard");
    open_second_tab(&app);
    append(&app, Pane::Left, "x");
    app.click_nth("TabBar::close-touch", 1);
    assert!(app.window.get_show_tab_close_confirm());
    app.click_label("Cancel");
    assert_eq!(tab_titles(&app).len(), 2);
    assert_eq!(app.text(Pane::Left), "x!\n");

    app.press(CTRL, 'w');
    app.click_label("Don't Save(D)");
    assert_eq!(tab_titles(&app), ["l.txt ↔ r.txt"]);
    assert_eq!(app.file("l2.txt"), "x\n");
}

#[test]
fn closing_a_dirty_tab_can_save() {
    // What: 確認で Save を選ぶと、そのタブの内容を書き込んでから閉じる。
    let app = open("tab-close-save");
    open_second_tab(&app);
    append(&app, Pane::Right, "y");
    app.press(CTRL, 'w');
    app.click_label("Save(S)");
    assert_eq!(app.file("r2.txt"), "y!\n");
    assert_eq!(app.file("l2.txt"), "x\n");
    assert_eq!(tab_titles(&app).len(), 1);
}

#[test]
fn quitting_with_two_dirty_tabs_saves_all_of_them() {
    // What: 未保存のタブが 2 つあるとき、Cancel は何も書かず、Save は両方を書き込む。
    let app = open("tab-save-all");
    append(&app, Pane::Left, "one");
    open_second_tab(&app);
    append(&app, Pane::Right, "y");

    app.request_close();
    app.click_label("Cancel");
    assert!(!app.window.get_show_quit_confirm());
    assert_eq!(app.file("l.txt"), LEFT);
    assert_eq!(app.file("r2.txt"), "y\n");

    app.request_close();
    app.click_label("Save(S)");
    assert_eq!(app.file("l.txt"), "one!\ntwo\nthree\nfour\n");
    assert_eq!(app.file("r2.txt"), "y!\n");
    assert_eq!(app.file("r.txt"), RIGHT);
}

#[test]
fn ctrl_shift_s_saves_only_the_right_file() {
    // What: Ctrl+Shift+S は右のファイルだけを保存する。
    let app = open("tab-ctrl-shift-s");
    append(&app, Pane::Right, "one");
    app.press(CTRL_SHIFT, 'S');
    assert_eq!(app.file("r.txt"), "one!\nTWO\nthree\nFOUR\n");
    assert_eq!(app.file("l.txt"), LEFT);
}

#[test]
fn ctrl_n_asks_only_when_there_are_unsaved_changes() {
    // What: Ctrl+N は未保存の編集があれば確認を出し、無ければ新しい比較の Open ダイアログを出す。
    let mut app = open("tab-ctrl-n");
    app.press(CTRL, 'n');
    assert!(!app.window.get_show_save_confirm_dialog());
    assert!(app.window.get_show_open_dialog());

    app.restart(&["l.txt", "r.txt"]);
    append(&app, Pane::Left, "one");
    app.press(CTRL, 'n');
    assert!(app.window.get_show_save_confirm_dialog());
    assert_eq!(app.text(Pane::Left), "one!\ntwo\nthree\nfour\n");
}

#[test]
fn view_shortcuts_open_dialog_diff_only_and_zoom() {
    // What: Ctrl+D で差分のみ、Ctrl++ / Ctrl+- で文字の大きさ、Ctrl+O で Open ダイアログ。
    let app = open("tab-shortcuts");
    app.press(CTRL, 'd');
    assert!(app.window.get_opt_diff_only());
    app.press(CTRL, 'd');
    assert!(!app.window.get_opt_diff_only());
    let size = app.window.get_opt_font_size();
    app.press(CTRL, '+');
    app.press(CTRL, '=');
    assert_eq!(app.window.get_opt_font_size(), size + 2);
    app.press(CTRL, '-');
    assert_eq!(app.window.get_opt_font_size(), size + 1);
    app.press(CTRL, 'o');
    assert!(app.window.get_show_open_dialog());
}
