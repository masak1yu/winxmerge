use slint::Model;
use slint::platform::Key;

use super::harness::App;

const CTRL: &[Key] = &[Key::Control];

fn open(name: &str, ext: &str, left: &str, right: &str) -> App {
    let (l, r) = (format!("l.{ext}"), format!("r.{ext}"));
    App::launch(name, &[(&l, left), (&r, right)], &[&l, &r])
}

fn open_three_way(name: &str) -> App {
    App::launch(
        name,
        &[
            ("b.csv", "a,b\n1,2\n"),
            ("l.csv", "a,b\n1,L\n"),
            ("r.csv", "a,b\n1,R\n"),
        ],
        &["b.csv", "l.csv", "r.csv"],
    )
}

/// `pane`（left / base / right）の表で、本文が `text` のセルの末尾に `add` を打つ。
fn append_to_cell(app: &App, pane: &str, text: &str, add: &str) {
    let cell = app
        .elements(&format!("TableGridView::{pane}-cell"))
        .into_iter()
        .find(|e| e.accessible_value().as_deref() == Some(text))
        .unwrap_or_else(|| panic!("セル「{text}」が画面に無い"));
    app.click(&cell);
    app.press(&[], Key::End);
    app.type_text(add);
}

/// 画面に出ている `pane` の表のセル。行ごと、左の列から。
fn cells(app: &App, pane: &str) -> Vec<String> {
    app.elements(&format!("TableGridView::{pane}-cell"))
        .iter()
        .map(|e| e.accessible_value().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn csv_cell_edit_undo_redo_and_ctrl_s() {
    // What: セルを編集して Ctrl+Z / Ctrl+Shift+Z で戻し・やり直し、Ctrl+S で左だけ保存する。
    let app = open("tbl-edit", "csv", "a,b\n1,2\n", "a,b\n1,3\n");
    append_to_cell(&app, "left", "2", "9");
    assert_eq!(cells(&app, "left"), ["a", "b", "1", "29"]);
    app.press(CTRL, 'z');
    assert_eq!(cells(&app, "left"), ["a", "b", "1", "2"]);
    app.press(&[Key::Control, Key::Shift], 'Z');
    assert_eq!(cells(&app, "left"), ["a", "b", "1", "29"]);
    app.press(CTRL, 's');
    assert_eq!(app.file("l.csv"), "a,b\n1,29\n");
    assert_eq!(app.file("r.csv"), "a,b\n1,3\n");
}

#[test]
fn tsv_is_saved_with_tabs() {
    // What: TSV を編集して保存しても、区切りはタブのまま。
    let app = open("tbl-tsv", "tsv", "a\tb\n1\t2\n", "a\tb\n1\t3\n");
    append_to_cell(&app, "right", "3", "0");
    app.press(&[Key::Control, Key::Shift], 'S');
    assert_eq!(app.file("r.tsv"), "a\tb\n1\t30\n");
    assert_eq!(app.file("l.tsv"), "a\tb\n1\t2\n");
}

#[test]
fn f5_keeps_unsaved_cell_edits() {
    // What: セルを編集して F5 で比較し直しても、編集は消えず差分に反映される。
    let app = open("tbl-f5", "csv", "a,b\n1,2\n", "a,b\n1,2\n");
    assert_eq!(app.window.get_diff_count(), 0);
    append_to_cell(&app, "left", "2", "9");
    app.press(&[], Key::F5);
    assert_eq!(cells(&app, "left"), ["a", "b", "1", "29"]);
    assert_eq!(app.window.get_diff_count(), 1);
    assert_eq!(app.file("l.csv"), "a,b\n1,2\n");
}

#[test]
fn quoted_fields_and_mismatched_extensions() {
    // What: 引用符で囲んだ区切り文字と改行は 1 セルになり、csv と tsv の組は警告が出る。
    let app = App::launch(
        "tbl-quoted",
        &[("l.csv", "\"x,y\",\"1\n2\",z\n"), ("r.tsv", "x\ty\tz\n")],
        &["l.csv", "r.tsv"],
    );
    assert_eq!(cells(&app, "left"), ["x,y", "1\n2", "z"]);
    assert_eq!(cells(&app, "right"), ["x", "y", "z"]);
    assert!(app.status().contains(".csv vs .tsv"), "{}", app.status());
    assert!(app.status().contains("different delimiters"));
}

#[test]
fn dragging_a_column_edge_resizes_the_column() {
    // What: 列ヘッダーの境界をドラッグすると、その列の幅が変わる。
    let app = open("tbl-resize", "csv", "a,b\n1,2\n", "a,b\n1,3\n");
    let width = |app: &App| app.window.get_table_columns().row_data(0).unwrap().width_px;
    let before = width(&app);
    app.drag_id("TableGridView::left-drag", 0, 50.0);
    assert_eq!(width(&app), before + 50);
}

#[test]
fn new_table_dialog_creates_an_empty_grid() {
    // What: New → Table のダイアログを確定すると、5 列 × 10 行の空の表が開く。
    let app = App::launch("tbl-new", &[], &[]);
    // メニューの File → New → Table
    app.window.set_show_new_table_dialog(true);
    app.settle();
    app.click_label("OK");
    let rows = app.window.get_table_rows();
    assert_eq!(app.window.get_table_columns().row_count(), 5);
    assert_eq!(rows.row_count(), 10);
    assert!(
        rows.iter()
            .all(|r| r.left_cells.iter().all(|c| c.text.is_empty()))
    );
}

#[test]
fn three_way_toolbar_takes_left_or_right() {
    // What: 3-way CSV のツールバーで左・右を採用すると、中央のセルがその値になる。
    let mut app = open_three_way("tbl-3way-adopt");
    for (button, value) in [
        ("MainWindow::tb-copy-r", "L"),
        ("MainWindow::tb-copy-l", "R"),
    ] {
        app.restart(&["b.csv", "l.csv", "r.csv"]);
        app.click_id("MainWindow::tb-first");
        app.click_id(button);
        assert_eq!(cells(&app, "base"), ["a", "b", "1", value]);
    }
}

#[test]
fn three_way_base_edit_is_saved_by_save_middle() {
    // What: 3-way CSV の中央を編集して Save Middle すると、中央のファイルだけが変わる。
    let app = open_three_way("tbl-3way-save");
    append_to_cell(&app, "base", "2", "0");
    // メニューの File → Save Middle
    app.window.invoke_save_base();
    app.settle();
    assert_eq!(app.file("b.csv"), "a,b\n1,20\n");
    assert_eq!(app.file("l.csv"), "a,b\n1,L\n");
    assert_eq!(app.file("r.csv"), "a,b\n1,R\n");
}

#[test]
fn three_way_adopted_value_can_be_saved() {
    // What: 左を採用した中央は未保存になり、Save Middle で書き込める。
    let app = open_three_way("tbl-3way-adopt-save");
    app.click_id("MainWindow::tb-first");
    app.click_id("MainWindow::tb-copy-r");
    assert!(app.window.get_has_unsaved_changes());
    app.window.invoke_save_base();
    app.settle();
    assert_eq!(app.file("b.csv"), "a,b\n1,L\n");
}

#[test]
fn copied_table_row_can_be_saved() {
    // What: ツールバーで左の行を右へコピーすると未保存になり、右へ保存できる。
    let app = open("tbl-copy-save", "csv", "a\n1\n", "a\n2\n");
    app.click_id("MainWindow::tb-first");
    app.click_id("MainWindow::tb-copy-r");
    assert_eq!(cells(&app, "right"), ["a", "1"]);
    assert!(app.window.get_has_unsaved_changes());
    app.press(&[Key::Control, Key::Shift], 'S');
    assert_eq!(app.file("r.csv"), "a\n1\n");
}

#[test]
fn excel_is_read_only() {
    // What: Excel の表は打ち込んでも変わらず、保存を指示してもファイルは書き換わらない。
    let app = App::launch("tbl-excel", &[], &[]);
    let write = |name: &str, value: &str| {
        let mut book = rust_xlsxwriter::Workbook::new();
        for sheet in ["One", "Two"] {
            let s = book.add_worksheet().set_name(sheet).unwrap();
            s.write_string(0, 0, value).unwrap();
        }
        book.save(app.path(name)).unwrap();
    };
    write("l.xlsx", "old");
    write("r.xlsx", "new");
    let before = std::fs::read(app.path("l.xlsx")).unwrap();
    // Open ダイアログの Compare
    app.window
        .invoke_start_compare(app.path("l.xlsx").into(), app.path("r.xlsx").into(), false);
    app.settle();

    let sheets: Vec<_> = app.window.get_excel_sheet_names().iter().collect();
    assert_eq!(sheets, ["", "One", "Two"]);
    assert_eq!(cells(&app, "left"), ["old", "old"]);
    app.click_id("TableGridView::left-cell");
    app.type_text("x");
    assert_eq!(cells(&app, "left"), ["old", "old"]);
    assert!(!app.window.get_has_unsaved_changes());

    app.window.invoke_save_left();
    app.settle();
    assert_eq!(app.status(), "Excel files are read-only");
    assert_eq!(std::fs::read(app.path("l.xlsx")).unwrap(), before);

    app.window.invoke_table_sheet_changed("Two".into());
    app.settle();
    assert_eq!(cells(&app, "left"), ["old"]);
}

#[test]
fn table_copy_and_adopt_can_be_undone() {
    // What: 行コピー・全コピー・全採用は 1 回の Ctrl+Z で内容も差分の件数も戻り、
    // Ctrl+Shift+Z でやり直せる (#104)。
    let app = open("tbl-copy-undo", "csv", "a\n1\n2\n", "a\n8\n9\n");
    app.click_id("MainWindow::tb-first");
    for (button, right, count) in [
        ("MainWindow::tb-copy-r", ["a", "1", "9"], 1),
        ("MainWindow::tb-all-r", ["a", "1", "2"], 0),
    ] {
        app.click_id(button);
        assert_eq!(cells(&app, "right"), right);
        assert_eq!(app.window.get_diff_count(), count);
        app.press(CTRL, 'z');
        assert_eq!(cells(&app, "right"), ["a", "8", "9"]);
        assert_eq!(app.window.get_diff_count(), 2);
        app.press(&[Key::Control, Key::Shift], 'Z');
        assert_eq!(cells(&app, "right"), right);
        assert_eq!(app.window.get_diff_count(), count);
        app.press(CTRL, 'z');
    }
}

#[test]
fn undo_all_adoptions_in_three_way_table() {
    // What: 3-way CSV の全採用は未保存になり、Ctrl+Z で中央が元に戻る (#104)。
    let app = open_three_way("tbl-3way-all-undo");
    app.click_id("MainWindow::tb-all-r");
    assert_eq!(cells(&app, "base"), ["a", "b", "1", "L"]);
    assert!(app.window.get_has_unsaved_changes());
    app.press(CTRL, 'z');
    assert_eq!(cells(&app, "base"), ["a", "b", "1", "2"]);
    assert_eq!(app.window.get_diff_count(), 1);
}
