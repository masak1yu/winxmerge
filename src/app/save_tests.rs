//! 保存がファイルを壊さないことを、ウィンドウを開かないテスト用バックエンドで確かめる。
use super::*;
use crate::encoding::encode_text;

/// left/right を実ファイルとして開いた状態を作る。
pub(super) fn open_pair(
    name: &str,
    ext: &str,
    left: &str,
    right: &str,
) -> (MainWindow, AppState, PathBuf) {
    i_slint_backend_testing::init_no_event_loop();
    let dir = std::env::temp_dir().join(format!("winxmerge-{}-{}", name, std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (l, r) = (dir.join(format!("l.{ext}")), dir.join(format!("r.{ext}")));
    fs::write(&l, left).unwrap();
    fs::write(&r, right).unwrap();
    let window = MainWindow::new().unwrap();
    let mut state = AppState::new();
    let tab = state.current_tab_mut();
    tab.left_path = Some(l);
    tab.right_path = Some(r);
    tab.view_mode = ViewMode::FileDiff;
    run_diff(&window, &mut state);
    (window, state, dir)
}

#[test]
fn save_all_keeps_csv_contents() {
    // What: 未保存の CSV タブを一括保存しても、表の内容が残る。
    let (window, mut state, dir) = open_pair("csv", "csv", "a,b\n1,2\n", "a,b\n1,3\n");
    assert_eq!(state.current_tab().view_mode, ViewMode::CsvCompare);
    state.current_tab_mut().has_unsaved_changes = true;
    collect_pending_saves(&window, &mut state);
    assert_eq!(fs::read_to_string(dir.join("l.csv")).unwrap(), "a,b\n1,2\n");
    assert_eq!(fs::read_to_string(dir.join("r.csv")).unwrap(), "a,b\n1,3\n");
}

#[test]
fn save_all_keeps_all_panes_of_three_way_csv() {
    // What: 3-way CSV を一括保存すると、3 ペインとも表の内容が残る。
    let (window, mut state, dir) = open_pair("csv3", "csv", "a,b\n1,2\n", "a,b\n1,3\n");
    let base = dir.join("b.csv");
    fs::write(&base, "a,b\n1,1\n").unwrap();
    state.current_tab_mut().base_path = Some(base.clone());
    run_three_way_diff(&window, &mut state);
    assert_eq!(state.current_tab().view_mode, ViewMode::CsvThreeWay);
    state.current_tab_mut().has_unsaved_changes = true;
    collect_pending_saves(&window, &mut state);
    assert_eq!(fs::read_to_string(dir.join("l.csv")).unwrap(), "a,b\n1,2\n");
    assert_eq!(fs::read_to_string(base).unwrap(), "a,b\n1,1\n");
    assert_eq!(fs::read_to_string(dir.join("r.csv")).unwrap(), "a,b\n1,3\n");
}

#[test]
fn saving_csv_keeps_encoding() {
    // What: Shift_JIS の CSV を保存しても Shift_JIS のまま。
    let (window, mut state, dir) = open_pair("sjis", "csv", "", "");
    let text = "名前,住所\n山田太郎,東京都千代田区\n鈴木花子,大阪府大阪市\n";
    let bytes = encode_text(text, "Shift_JIS");
    fs::write(dir.join("l.csv"), &bytes).unwrap();
    fs::write(dir.join("r.csv"), &bytes).unwrap();
    run_diff(&window, &mut state);
    save_table_file(&window, &mut state, 0);
    assert_eq!(fs::read(dir.join("l.csv")).unwrap(), bytes);
}

#[test]
fn excel_tab_is_never_written() {
    // What: Excel タブは個別保存でも一括保存でもファイルに書き込まない。
    let (window, mut state, dir) = open_pair("excel", "txt", "book", "book");
    let tab = state.current_tab_mut();
    tab.view_mode = ViewMode::ExcelCompare;
    tab.has_unsaved_changes = true;
    save_table_file(&window, &mut state, 0);
    collect_pending_saves(&window, &mut state);
    assert_eq!(fs::read_to_string(dir.join("l.txt")).unwrap(), "book");
}

#[test]
fn cr_only_file_is_split_into_lines_and_saved_unchanged() {
    // What: CR だけの改行のファイルが行ごとに分割され、保存してもバイト列が変わらない。
    let (window, mut state, dir) = open_pair("cr", "txt", "a\rb\rc\r", "a\rx\rc\r");
    let buf = state.current_tab().left_buffer.as_ref().unwrap();
    assert_eq!(extract_real_lines(buf), "a\nb\nc\n");
    state.current_tab_mut().has_unsaved_changes = true;
    collect_pending_saves(&window, &mut state);
    assert_eq!(fs::read(dir.join("l.txt")).unwrap(), b"a\rb\rc\r");
    assert_eq!(fs::read(dir.join("r.txt")).unwrap(), b"a\rx\rc\r");
}

const MIXED: &str = "a\r\nb\nc\r\nd\n";

#[test]
fn saving_unedited_mixed_eol_file_keeps_bytes() {
    // What: 改行が混在するファイルは、無編集で保存してもバイト列が変わらない。
    let (window, mut state, dir) = open_pair("mixed", "txt", MIXED, MIXED);
    state.current_tab_mut().has_unsaved_changes = true;
    collect_pending_saves(&window, &mut state);
    assert_eq!(fs::read_to_string(dir.join("l.txt")).unwrap(), MIXED);
    save_file(&window, &mut state, false);
    assert_eq!(fs::read_to_string(dir.join("r.txt")).unwrap(), MIXED);
}

#[test]
fn editing_one_line_of_mixed_eol_file_changes_only_its_text() {
    // What: 混在ファイルの 1 行を編集して保存すると、変わるのはその行の本文だけ。
    let (window, mut state, dir) = open_pair("mixed-edit", "txt", MIXED, MIXED);
    edit_line(&window, &mut state, 1, "B", true);
    save_file(&window, &mut state, true);
    assert_eq!(
        fs::read_to_string(dir.join("l.txt")).unwrap(),
        "a\r\nB\nc\r\nd\n"
    );
}

#[test]
fn three_way_keeps_mixed_eol_of_left_pane() {
    // What: 3-way の左ペインを保存しても、混在した改行が保たれる。
    let (window, mut state, dir) = open_pair("mixed3", "txt", MIXED, "a\nb\nc\nd\n");
    let base = dir.join("b.txt");
    fs::write(&base, "a\nb\nc\nd\n").unwrap();
    state.current_tab_mut().base_path = Some(base);
    run_three_way_diff(&window, &mut state);
    save_three_way_pane(&window, &mut state, 0);
    assert_eq!(fs::read_to_string(dir.join("l.txt")).unwrap(), MIXED);
}

const TABBED: &str = "\tif x {\n\t\ty();\t// z\n\t}\nend\n";

#[test]
fn saving_untouched_tabbed_file_keeps_bytes() {
    // What: タブ入りファイルは開いてそのまま保存してもバイト列が変わらない。
    let (window, mut state, dir) = open_pair("tab-same", "txt", TABBED, TABBED);
    save_file(&window, &mut state, true);
    assert_eq!(fs::read_to_string(dir.join("l.txt")).unwrap(), TABBED);
}

#[test]
fn editing_another_line_keeps_tabs() {
    // What: 別の行を編集して保存しても、他の行のタブは残る。
    let (window, mut state, dir) = open_pair("tab-other", "txt", TABBED, TABBED);
    edit_line(&window, &mut state, 3, "END", true);
    save_file(&window, &mut state, true);
    assert_eq!(
        fs::read_to_string(dir.join("l.txt")).unwrap(),
        "\tif x {\n\t\ty();\t// z\n\t}\nEND\n"
    );
}

#[test]
fn editing_end_of_tabbed_line_keeps_indent() {
    // What: タブ行の末尾を編集しても、行頭と途中のタブは残る。
    let (window, mut state, dir) = open_pair("tab-tail", "txt", TABBED, TABBED);
    edit_line(&window, &mut state, 1, "        y();    // zz", true);
    save_file(&window, &mut state, true);
    assert_eq!(
        fs::read_to_string(dir.join("l.txt")).unwrap(),
        "\tif x {\n\t\ty();\t// zz\n\t}\nend\n"
    );
}

#[test]
fn copy_block_keeps_tabs() {
    // What: 差分ブロックを右へコピーして保存すると、コピーした行のタブが残る。
    let (window, mut state, dir) = open_pair("tab-copy", "txt", TABBED, "\tif x {\n\t}\nend\n");
    copy_to_right(&window, &mut state, 0);
    save_file(&window, &mut state, false);
    assert_eq!(fs::read_to_string(dir.join("r.txt")).unwrap(), TABBED);
}

const OTHER_BODY: &str = "\tif x {\n\t\tother();\n\t}\nend\n";

#[test]
fn copy_selection_to_right_keeps_tabs() {
    // What: 選択行を右へコピーして保存すると、コピーした行のタブが残る。
    let (window, mut state, dir) = open_pair("tab-sel-r", "txt", TABBED, OTHER_BODY);
    set_row_selection(&window, &mut state, 1, false);
    copy_selection_to_right(&window, &mut state);
    save_file(&window, &mut state, false);
    assert_eq!(fs::read_to_string(dir.join("r.txt")).unwrap(), TABBED);
}

#[test]
fn copy_selection_to_left_keeps_tabs() {
    // What: 選択行を左へコピーして保存すると、コピーした行のタブが残る。
    let (window, mut state, dir) = open_pair("tab-sel-l", "txt", OTHER_BODY, TABBED);
    set_row_selection(&window, &mut state, 1, false);
    copy_selection_to_left(&window, &mut state);
    save_file(&window, &mut state, true);
    assert_eq!(fs::read_to_string(dir.join("l.txt")).unwrap(), TABBED);
}

#[test]
fn splitting_tabbed_line_keeps_tabs() {
    // What: 行の途中で Enter しても、前半と後半の両方のタブが残る。
    let (window, mut state, dir) = open_pair("tab-split", "txt", "\t\ta\tb\n", "\t\ta\tb\n");
    insert_line_after(&window, &mut state, 0, true, 4);
    save_file(&window, &mut state, true);
    assert_eq!(
        fs::read_to_string(dir.join("l.txt")).unwrap(),
        "\t\n\ta\tb\n"
    );
}

#[test]
fn replace_keeps_tabs_between_matches() {
    // What: 1 行に複数の一致がある置換でも、一致の間のタブは残る。
    let text = "foo\tfoo\n";
    let (window, mut state, dir) = open_pair("tab-replace", "txt", text, text);
    search_text(&window, &mut state, "foo");
    replace_all_text(&window, &mut state, "foo", "bar");
    save_file(&window, &mut state, true);
    assert_eq!(fs::read_to_string(dir.join("l.txt")).unwrap(), "bar\tbar\n");
}

#[test]
fn undo_keeps_tabs() {
    // What: 編集を Undo して保存すると、元のバイト列に戻る。
    let (window, mut state, dir) = open_pair("tab-undo", "txt", TABBED, TABBED);
    edit_line(&window, &mut state, 1, "changed", true);
    undo(&window, &mut state);
    save_file(&window, &mut state, true);
    assert_eq!(fs::read_to_string(dir.join("l.txt")).unwrap(), TABBED);
}

/// 拡張子の違う 2 つの表 (l.csv と r.tsv) を開く。
fn open_csv_and_tsv(name: &str) -> (MainWindow, AppState, PathBuf, PathBuf) {
    let (window, mut state, dir) = open_pair(name, "csv", "a,b\n1,2\n", "");
    let tsv = dir.join("r.tsv");
    fs::write(&tsv, "a\tb\n1\t3\n").unwrap();
    state.current_tab_mut().right_path = Some(tsv.clone());
    run_diff(&window, &mut state);
    (window, state, dir, tsv)
}

#[test]
fn saving_tables_keeps_each_delimiter() {
    // What: CSV と TSV を比較して保存しても、それぞれの区切り文字が保たれる (#98)。
    let (window, mut state, dir, tsv) = open_csv_and_tsv("delim");
    table_cell_edit(&window, &mut state, 1, 1, 2, "9");
    // 再比較しても区切り文字は変わらない
    rescan(&window, &mut state);
    collect_pending_saves(&window, &mut state);
    assert_eq!(fs::read_to_string(&tsv).unwrap(), "a\tb\n1\t9\n");
    assert_eq!(fs::read_to_string(dir.join("l.csv")).unwrap(), "a,b\n1,2\n");
    save_table_file(&window, &mut state, 2);
    assert_eq!(fs::read_to_string(&tsv).unwrap(), "a\tb\n1\t9\n");
}

#[test]
fn saving_three_way_tables_keeps_each_delimiter() {
    // What: 3-way でも、ペインごとの区切り文字が保たれる (#98)。
    let (window, mut state, dir, tsv) = open_csv_and_tsv("delim3");
    let base = dir.join("b.tsv");
    fs::write(&base, "a\tb\n1\t1\n").unwrap();
    state.current_tab_mut().base_path = Some(base.clone());
    run_three_way_diff(&window, &mut state);
    state.current_tab_mut().has_unsaved_changes = true;
    rescan(&window, &mut state);
    collect_pending_saves(&window, &mut state);
    assert_eq!(fs::read_to_string(dir.join("l.csv")).unwrap(), "a,b\n1,2\n");
    assert_eq!(fs::read_to_string(base).unwrap(), "a\tb\n1\t1\n");
    assert_eq!(fs::read_to_string(tsv).unwrap(), "a\tb\n1\t3\n");
}

#[test]
fn saving_shorter_table_adds_no_padding() {
    // What: 行数・列数が違う表を保存しても、短い方に空の行や列が増えない (#100)。
    let right = "a,b\n1,2\n";
    let (window, mut state, dir) = open_pair("pad", "csv", "a,b,c\n1,2,3\n4,5,6\n", right);
    state.current_tab_mut().has_unsaved_changes = true;
    collect_pending_saves(&window, &mut state);
    assert_eq!(fs::read_to_string(dir.join("r.csv")).unwrap(), right);
}

#[test]
fn saving_table_keeps_real_empty_cells_and_copied_cells() {
    // What: 元からある空のセルと行は残り、コピーで増えた行や列は書き出される (#100)。
    let right = "a,b\n,\n1,\n\n";
    let (window, mut state, dir) = open_pair("pad2", "csv", "a,b\n,\n1,\n\n7,8,9\n", right);
    save_table_file(&window, &mut state, 2);
    assert_eq!(fs::read_to_string(dir.join("r.csv")).unwrap(), right);
    let last = state.current_tab().diff_positions.len() as i32 - 1;
    table_copy_to_right(&window, &mut state, last);
    save_table_file(&window, &mut state, 2);
    assert_eq!(
        fs::read_to_string(dir.join("r.csv")).unwrap(),
        format!("{right}7,8,9\n")
    );
}
