//! 保存がファイルを壊さないことを、ウィンドウを開かないテスト用バックエンドで確かめる。
use super::*;
use crate::encoding::encode_text;

/// left/right を実ファイルとして開いた状態を作る。
fn open_pair(name: &str, ext: &str, left: &str, right: &str) -> (MainWindow, AppState, PathBuf) {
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
