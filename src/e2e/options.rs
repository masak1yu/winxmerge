use slint::Model;
use slint::platform::Key;

use super::harness::{App, Pane};

fn open(name: &str, left: &str, right: &str) -> App {
    App::launch(
        name,
        &[("l.txt", left), ("r.txt", right)],
        &["l.txt", "r.txt"],
    )
}

/// ツールバーの設定ボタンから Options を開く。
fn open_options(app: &App) {
    app.click_id("MainWindow::tb-options");
    assert!(app.window.get_show_options_dialog());
}

fn fill(app: &App, field: &str, text: &str) {
    app.click_id(&format!("OptionsDialog::{field}"));
    app.type_text(text);
}

/// Apply は一番下にあるので、最後までスクロールして押す。
fn apply(app: &App) {
    app.scroll(-5000.0);
    app.click_label("Apply");
    assert!(!app.window.get_show_options_dialog());
}

/// 左の行に `!` を足して Ctrl+S で保存する。
fn append_and_save(app: &App, line: &str) {
    app.click_line(Pane::Left, line);
    app.press(&[], Key::End);
    app.type_text("!");
    app.press(&[Key::Control], 's');
}

fn diff_count(app: &App) -> i32 {
    app.window.get_diff_count()
}

#[test]
fn line_filter_excludes_lines_but_saving_keeps_them() {
    // What: 行フィルタに当たる行は差分にならず、編集して保存してもファイルに残る。
    let app = open("opt-line-filter", "a\nTODO x\nb\nFIXME\n", "a\nb\n");
    assert_eq!(diff_count(&app), 2);
    open_options(&app);
    fill(&app, "line-filters-input", "TODO|FIXME");
    apply(&app);
    assert_eq!(diff_count(&app), 0);
    append_and_save(&app, "a");
    assert_eq!(app.file("l.txt"), "a!\nTODO x\nb\nFIXME\n");
}

#[test]
fn substitution_filter_affects_comparison_only() {
    // What: 置換フィルタは比較だけに効き、保存するファイルは元の文字のまま。
    let app = open("opt-substitution", "a\nid=123\n", "a\nid=456\n");
    assert_eq!(diff_count(&app), 1);
    open_options(&app);
    fill(&app, "substitution-patterns-input", "[0-9]+");
    fill(&app, "substitution-replacements-input", "N");
    apply(&app);
    assert_eq!(diff_count(&app), 0);
    append_and_save(&app, "a");
    assert_eq!(app.file("l.txt"), "a!\nid=123\n");
}

#[test]
fn toolbar_and_view_menu_toggle_whitespace_and_case() {
    // What: ツールバーと View メニューは同じ設定を切り替え、どちらでも比較し直される。
    let app = open("opt-toolbar", "a b\nKey\n", "a  b\nkey\n");
    assert_eq!(diff_count(&app), 1);
    app.click_id("MainWindow::tb-ws");
    app.click_id("MainWindow::tb-case");
    assert!(app.window.get_ignore_whitespace() && app.window.get_ignore_case());
    assert_eq!(diff_count(&app), 0);
    // メニューの View → Ignore Case
    app.window.invoke_toggle_ignore_case();
    app.settle();
    assert!(!app.window.get_ignore_case());
    assert_eq!(diff_count(&app), 1);
}

#[test]
fn ignore_blank_lines_and_eol_from_options() {
    // What: Options で空行と改行コードの無視を有効にして Apply すると、その違いは差分にならない。
    let app = open("opt-blank-eol", "a\r\n\r\nb\r\n", "a\nb\n");
    assert_ne!(diff_count(&app), 0);
    open_options(&app);
    app.click_label("Ignore blank lines");
    app.click_label("Ignore line ending differences (CR/LF)");
    apply(&app);
    assert_eq!(diff_count(&app), 0);
}

#[test]
fn moved_line_detection_can_be_turned_off() {
    // What: 移動行の検出を切ると、移動扱いの行が無くなり追加と削除になる。
    let app = open(
        "opt-moved",
        "moved line\na\nb\nc\n",
        "a\nb\nc\nmoved line\n",
    );
    // 4=Moved 1=Added 2=Removed
    let count = |status: i32| {
        [app.window.get_left_lines(), app.window.get_right_lines()]
            .iter()
            .flat_map(|m| m.iter())
            .filter(|r| !r.is_ghost && r.status == status)
            .count()
    };
    assert_eq!(count(4), 2);
    open_options(&app);
    app.click_label("Detect moved lines");
    apply(&app);
    assert_eq!(count(4), 0);
    assert_eq!((count(1), count(2)), (1, 1));
}

#[test]
fn applied_options_survive_a_restart() {
    // What: Options で Apply した無視の設定とフィルタは、起動し直しても効く。
    let mut app = open("opt-persist", "Key\n#x\n", "key\n#y\n");
    open_options(&app);
    app.click_label("Ignore case differences");
    fill(&app, "line-filters-input", "^#");
    apply(&app);
    assert_eq!(diff_count(&app), 0);
    app.restart(&["l.txt", "r.txt"]);
    assert!(app.window.get_ignore_case());
    assert_eq!(app.window.get_opt_line_filters(), "^#");
    assert_eq!(diff_count(&app), 0);
}

#[test]
fn toolbar_toggles_survive_a_restart() {
    // What: ツールバーで切り替えた設定は、閉じて起動し直しても残る。
    let mut app = open("opt-toolbar-persist", "Key\n", "key\n");
    app.click_id("MainWindow::tb-case");
    app.request_close();
    app.restart(&["l.txt", "r.txt"]);
    assert!(app.window.get_ignore_case());
}

#[test]
fn cli_ignore_options_reach_the_options_state() {
    // What: /ignorews:2 と /ignoreblanklines /ignoreeol の指定が、比較と Options の状態に反映される。
    let app = App::launch(
        "opt-cli",
        &[("l.txt", "a b\r\n\r\nc\r\n"), ("r.txt", "ab\nc\n")],
        &[
            "/ignorews:2",
            "/ignoreblanklines",
            "/ignoreeol",
            "l.txt",
            "r.txt",
        ],
    );
    assert!(app.window.get_ignore_whitespace());
    assert!(app.window.get_opt_ignore_whitespace_all());
    assert!(app.window.get_opt_ignore_blank_lines());
    assert!(app.window.get_opt_ignore_eol());
    assert_eq!(diff_count(&app), 0);
}

#[test]
fn diff_algorithm_choice_recompares_and_survives_a_restart() {
    // What: Options でアルゴリズムを選んで Apply すると比較し直され、起動し直しても同じ結果になる。
    let mut app = open("opt-algorithm", "a\ne\na\ne\nd\nc\ne\n", "c\ne\nb\nd\nd\n");
    assert_eq!(diff_count(&app), 3);
    open_options(&app);
    app.click_id("OptionsDialog::diff-algorithm-select");
    // 自動 → Myers → Patience
    app.press(&[], Key::DownArrow);
    app.press(&[], Key::DownArrow);
    app.press(&[], Key::Return);
    assert_eq!(app.window.get_opt_diff_algorithm(), 2);
    apply(&app);
    assert_eq!(diff_count(&app), 2);
    app.restart(&["l.txt", "r.txt"]);
    assert_eq!(app.window.get_opt_diff_algorithm(), 2);
    assert_eq!(diff_count(&app), 2);
}

#[test]
fn changing_the_diff_algorithm_keeps_unsaved_edits() {
    // What: 未保存の編集があるままアルゴリズムを変えても、編集は消えず保存できる。
    let app = open("opt-algorithm-dirty", "a\nb\n", "a\nc\n");
    app.click_line(Pane::Left, "a");
    app.press(&[], Key::End);
    app.type_text("!");
    open_options(&app);
    app.window.set_opt_diff_algorithm(4);
    apply(&app);
    assert_eq!(app.text(Pane::Left), "a!\nb\n");
    app.press(&[Key::Control], 's');
    assert_eq!(app.file("l.txt"), "a!\nb\n");
}

#[test]
fn diff_algorithm_is_kept_per_tab() {
    // What: アルゴリズムは他の比較設定と同じくタブごとで、切り替えて戻っても残る。
    let app = open("opt-algorithm-tab", "a\n", "b\n");
    app.window.set_opt_diff_algorithm(2);
    app.window.invoke_apply_options();
    app.settle();
    app.window.invoke_new_tab();
    app.settle();
    app.window.set_opt_diff_algorithm(4);
    app.window.invoke_switch_tab(0);
    app.settle();
    assert_eq!(app.window.get_opt_diff_algorithm(), 2);
    app.window.invoke_switch_tab(1);
    app.settle();
    assert_eq!(app.window.get_opt_diff_algorithm(), 4);
}
