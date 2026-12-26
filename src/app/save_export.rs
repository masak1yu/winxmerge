use super::*;

/// Save As 待ちの 1 件: (tab_index, pane: 0=left 1=right 2=base, text, encoding)
pub type PendingSave = (usize, i32, String, String);

/// Save all tabs with unsaved changes.
/// Tabs with file paths are auto-saved. Tabs without paths prompt for a filename via dialog.
/// Sync VecModel, auto-save tabs with paths, and return a queue of
/// (tab_index, is_left, text, encoding) for pathless sides needing a Save As dialog.
pub fn collect_pending_saves(window: &MainWindow, state: &mut AppState) -> Vec<PendingSave> {
    let mut queue = Vec::new();
    let n = state.tabs.len();
    for i in 0..n {
        if !state.tabs[i].has_unsaved_changes {
            continue;
        }

        if state.tabs[i].view_mode == ViewMode::ThreeWayText {
            // 3-way tab: save left, base, right — derive from PaneBuffers
            let left_text = state.tabs[i]
                .left_buffer
                .as_ref()
                .map(extract_real_lines)
                .unwrap_or_else(|| "\n".to_string());
            let base_text = state.tabs[i]
                .middle_buffer
                .as_ref()
                .map(extract_real_lines)
                .unwrap_or_else(|| "\n".to_string());
            let right_text = state.tabs[i]
                .right_buffer
                .as_ref()
                .map(extract_real_lines)
                .unwrap_or_else(|| "\n".to_string());
            let left_enc = state.tabs[i].left_encoding.clone();
            let right_enc = state.tabs[i].right_encoding.clone();
            let base_enc = state.tabs[i].base_encoding.clone();

            save_or_queue(
                window,
                &mut queue,
                i,
                0,
                &state.tabs[i].left_path,
                left_text,
                left_enc,
                state.tabs[i]
                    .left_path
                    .as_deref()
                    .map_or("", detect_eol_of_file),
            );
            save_or_queue(
                window,
                &mut queue,
                i,
                2,
                &state.tabs[i].base_path,
                base_text,
                base_enc,
                state.tabs[i]
                    .base_path
                    .as_deref()
                    .map_or("", detect_eol_of_file),
            );
            save_or_queue(
                window,
                &mut queue,
                i,
                1,
                &state.tabs[i].right_path,
                right_text,
                right_enc,
                state.tabs[i]
                    .right_path
                    .as_deref()
                    .map_or("", detect_eol_of_file),
            );

            if state.tabs[i].left_path.is_some()
                && state.tabs[i].base_path.is_some()
                && state.tabs[i].right_path.is_some()
            {
                state.tabs[i].has_unsaved_changes = has_unsaved_pane(&state.tabs[i]);
            }
        } else if state.tabs[i].view_mode.is_table_mode() {
            // Excel は読み取り専用。CSV テキストを書くとブックが壊れる
            if state.tabs[i].view_mode == ViewMode::ExcelCompare {
                continue;
            }
            let tab = &state.tabs[i];
            // (キューのペイン番号, rebuild_table_csv のペイン番号, パス, 文字コード)
            let mut panes = vec![(0, 0, &tab.left_path, &tab.left_encoding)];
            if tab.view_mode == ViewMode::CsvThreeWay {
                panes.push((2, 1, &tab.base_path, &tab.base_encoding));
            }
            panes.push((1, 2, &tab.right_path, &tab.right_encoding));
            let all_have_paths = panes.iter().all(|(_, _, path, _)| path.is_some());
            for (queue_pane, table_pane, path, encoding) in panes {
                save_or_queue(
                    window,
                    &mut queue,
                    i,
                    queue_pane,
                    path,
                    table_csv_for_save(
                        &tab.table_rows,
                        table_pane,
                        tab.csv_delimiters[table_pane as usize],
                        path.as_deref(),
                    ),
                    encoding.clone(),
                    path.as_deref().map_or("", detect_eol_of_file),
                );
            }
            if all_have_paths {
                state.tabs[i].has_unsaved_changes = has_unsaved_pane(&state.tabs[i]);
            }
        } else {
            // 2-way tab: extract text from PaneBuffers (authoritative source)

            let left_enc = state.tabs[i].left_encoding.clone();
            let left_text = state.tabs[i]
                .left_buffer
                .as_ref()
                .map(extract_real_lines)
                .unwrap_or_else(|| "\n".to_string());
            save_or_queue(
                window,
                &mut queue,
                i,
                0,
                &state.tabs[i].left_path,
                left_text,
                left_enc,
                &state.tabs[i].left_eol_type.clone(),
            );

            let right_enc = state.tabs[i].right_encoding.clone();
            let right_text = state.tabs[i]
                .right_buffer
                .as_ref()
                .map(extract_real_lines)
                .unwrap_or_else(|| "\n".to_string());
            save_or_queue(
                window,
                &mut queue,
                i,
                1,
                &state.tabs[i].right_path,
                right_text,
                right_enc,
                &state.tabs[i].right_eol_type.clone(),
            );

            if state.tabs[i].left_path.is_some() && state.tabs[i].right_path.is_some() {
                state.tabs[i].has_unsaved_changes = has_unsaved_pane(&state.tabs[i]);
            }
        }
    }

    queue
}

/// Save text to path if available, otherwise queue for Save-As dialog.
#[allow(clippy::too_many_arguments)]
fn save_or_queue(
    window: &MainWindow,
    queue: &mut Vec<PendingSave>,
    tab_idx: usize,
    pane: i32,
    path: &Option<std::path::PathBuf>,
    text: String,
    encoding: String,
    eol: &str,
) {
    if let Some(path) = path {
        let bytes = encode_for_save(&text, eol, &encoding, Some(path));
        if let Err(e) = fs::write(path, bytes) {
            window.set_status_text(SharedString::from(format!(
                "Error saving {}: {}",
                path.display(),
                e
            )));
        }
    } else if !text.trim().is_empty() {
        queue.push((tab_idx, pane, apply_eol(&text, eol), encoding));
    }
}

pub fn export_html_report(window: &MainWindow, state: &AppState) {
    let tab = state.current_tab();

    // Rebuild DiffResult from PaneBuffers (authoritative source)
    let left_text = tab
        .left_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let right_text = tab
        .right_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let result = compute_diff_with_options(&left_text, &right_text, &tab.diff_options);

    let left_title = tab
        .left_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Left".to_string());
    let right_title = tab
        .right_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Right".to_string());

    let html = crate::export::export_html(&result, &left_title, &right_title, &tab.diff_comments);

    // Save dialog
    if let Some(path) = rfd::FileDialog::new()
        .set_title("Export HTML Report")
        .set_file_name("diff-report.html")
        .add_filter("HTML", &["html"])
        .save_file()
    {
        match fs::write(&path, &html) {
            Ok(_) => {
                window.set_status_text(SharedString::from(format!(
                    "Exported to {}",
                    path.to_string_lossy()
                )));
            }
            Err(e) => {
                window.set_status_text(SharedString::from(format!("Export error: {}", e)));
            }
        }
    }
}

pub fn export_xlsx_report(window: &MainWindow, state: &AppState) {
    let tab = state.current_tab();

    let left_text = tab
        .left_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let right_text = tab
        .right_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let result = compute_diff_with_options(&left_text, &right_text, &tab.diff_options);

    let left_title = tab
        .left_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Left".to_string());
    let right_title = tab
        .right_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Right".to_string());

    match crate::export::export_xlsx(&result, &left_title, &right_title, &tab.diff_comments) {
        Ok(bytes) => {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Export Excel Report")
                .set_file_name("diff-report.xlsx")
                .add_filter("Excel", &["xlsx"])
                .save_file()
            {
                match fs::write(&path, &bytes) {
                    Ok(_) => {
                        window.set_status_text(SharedString::from(format!(
                            "Exported to {}",
                            path.to_string_lossy()
                        )));
                    }
                    Err(e) => {
                        window.set_status_text(SharedString::from(format!("Export error: {}", e)));
                    }
                }
            }
        }
        Err(e) => {
            window.set_status_text(SharedString::from(format!("Excel export error: {}", e)));
        }
    }
}

/// Collect all non-empty comments from every tab
fn collect_all_comments(state: &AppState) -> Vec<crate::export::CommentEntry> {
    let mut entries = Vec::new();
    for tab in &state.tabs {
        if tab.diff_comments.is_empty() {
            continue;
        }
        let left_file = tab
            .left_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let right_file = tab
            .right_path
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let tab_title = tab.title.clone();
        let mut indices: Vec<usize> = tab.diff_comments.keys().copied().collect();
        indices.sort_unstable();
        for idx in indices {
            let comment = &tab.diff_comments[&idx];
            if comment.is_empty() {
                continue;
            }
            entries.push(crate::export::CommentEntry {
                tab_title: tab_title.clone(),
                left_file: left_file.clone(),
                right_file: right_file.clone(),
                diff_block: idx,
                comment: comment.clone(),
            });
        }
    }
    entries
}

pub fn export_all_comments(window: &MainWindow, state: &AppState, use_json: bool) {
    let entries = collect_all_comments(state);
    if entries.is_empty() {
        window.set_status_text(SharedString::from("No comments to export"));
        return;
    }

    let (content, ext, filter_name) = if use_json {
        (
            crate::export::export_all_comments_json(&entries),
            "json",
            "JSON",
        )
    } else {
        (
            crate::export::export_all_comments_csv(&entries),
            "csv",
            "CSV",
        )
    };

    let filename = if use_json {
        "diff-comments.json"
    } else {
        "diff-comments.csv"
    };
    if let Some(path) = rfd::FileDialog::new()
        .set_title("Export All Comments")
        .set_file_name(filename)
        .add_filter(filter_name, &[ext])
        .save_file()
    {
        match fs::write(&path, &content) {
            Ok(_) => {
                window.set_status_text(SharedString::from(format!(
                    "Exported {} comment(s) to {}",
                    entries.len(),
                    path.to_string_lossy()
                )));
            }
            Err(e) => {
                window.set_status_text(SharedString::from(format!("Export error: {}", e)));
            }
        }
    }
}

pub fn print_diff(window: &MainWindow, state: &AppState) {
    let tab = state.current_tab();
    let left_text = tab
        .left_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let right_text = tab
        .right_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let result = compute_diff_with_options(&left_text, &right_text, &tab.diff_options);

    let left_title = tab
        .left_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Left".to_string());
    let right_title = tab
        .right_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Right".to_string());

    let html = crate::export::export_html_for_print(
        &result,
        &left_title,
        &right_title,
        &tab.diff_comments,
    );

    // Write to a temp file and open in default browser
    let tmp = std::env::temp_dir().join("winxmerge-print.html");
    match fs::write(&tmp, &html) {
        Ok(_) => {
            if let Err(e) = open::that_detached(&tmp) {
                window.set_status_text(SharedString::from(format!("Print error: {}", e)));
            } else {
                window.set_status_text(SharedString::from("Opened in browser for printing"));
            }
        }
        Err(e) => {
            window.set_status_text(SharedString::from(format!("Print error: {}", e)));
        }
    }
}

pub fn export_patch(window: &MainWindow, state: &AppState) {
    let tab = state.current_tab();

    let left_text = tab
        .left_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let right_text = tab
        .right_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let result = compute_diff_with_options(&left_text, &right_text, &tab.diff_options);

    let left_title = tab
        .left_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Left".to_string());
    let right_title = tab
        .right_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Right".to_string());

    let patch = crate::export::export_unified_diff(&result, &left_title, &right_title);

    if let Some(path) = rfd::FileDialog::new()
        .set_title("Export Patch (Unified Diff)")
        .set_file_name("diff.patch")
        .add_filter("Patch", &["patch", "diff"])
        .save_file()
    {
        match fs::write(&path, &patch) {
            Ok(_) => {
                window.set_status_text(SharedString::from(format!(
                    "Exported patch to {}",
                    path.to_string_lossy()
                )));
            }
            Err(e) => {
                window.set_status_text(SharedString::from(format!("Export error: {}", e)));
            }
        }
    }
}

pub fn export_csv_report(window: &MainWindow, state: &AppState, use_tab: bool) {
    let tab = state.current_tab();
    let left_text = tab
        .left_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let right_text = tab
        .right_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let result = compute_diff_with_options(&left_text, &right_text, &tab.diff_options);
    let sep = if use_tab { '\t' } else { ',' };
    let ext = if use_tab { "tsv" } else { "csv" };
    let left_title = tab
        .left_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Left".to_string());
    let right_title = tab
        .right_path
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Right".to_string());
    let content = crate::export::export_csv(&result, &left_title, &right_title, sep);
    if let Some(path) = rfd::FileDialog::new()
        .set_title("Export CSV")
        .set_file_name(format!("diff-report.{}", ext))
        .add_filter(ext.to_uppercase().as_str(), &[ext])
        .save_file()
    {
        match fs::write(&path, content.as_bytes()) {
            Ok(_) => window.set_status_text(SharedString::from(format!(
                "Exported to {}",
                path.to_string_lossy()
            ))),
            Err(e) => window.set_status_text(SharedString::from(format!("Export error: {}", e))),
        }
    }
}

pub fn export_folder_html_report(window: &MainWindow, state: &AppState) {
    let tab = state.current_tab();
    if tab.folder_items.is_empty() {
        return;
    }
    let left_title = tab
        .left_folder
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Left".to_string());
    let right_title = tab
        .right_folder
        .as_ref()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| "Right".to_string());
    let html = crate::export::export_folder_html(&tab.folder_items, &left_title, &right_title);
    if let Some(path) = rfd::FileDialog::new()
        .set_title("Export Folder Report")
        .set_file_name("folder-report.html")
        .add_filter("HTML", &["html"])
        .save_file()
    {
        match fs::write(&path, html.as_bytes()) {
            Ok(_) => window.set_status_text(SharedString::from(format!(
                "Folder report exported to {}",
                path.to_string_lossy()
            ))),
            Err(e) => window.set_status_text(SharedString::from(format!("Export error: {}", e))),
        }
    }
}

/// 保存した後、まだ保存していないペインが残っているかを調べて未保存の印を付け直す。
///
/// 印を無条件に消すと、他のペインの編集が確認なしに失われる (#102)。
fn refresh_unsaved(window: &MainWindow, state: &mut AppState) {
    let unsaved = has_unsaved_pane(state.current_tab());
    state.current_tab_mut().has_unsaved_changes = unsaved;
    window.set_has_unsaved_changes(unsaved);
    sync_tab_list(window, state);
}

/// 画面の内容が保存先のファイルと違うペインがあるか。
///
/// ファイルと比べるのは、編集のたびにペインごとの印を付ける方式だと、付け忘れが
/// そのままデータの消失になるため。読めないファイルは未保存とみなす。
fn has_unsaved_pane(tab: &TabState) -> bool {
    let read = |path: &std::path::Path| fs::read(path).ok().map(|b| decode_text_file(&b).0);

    if tab.view_mode.is_table_mode() {
        let mut panes = vec![(0, &tab.left_path), (2, &tab.right_path)];
        if tab.view_mode == ViewMode::CsvThreeWay {
            panes.push((1, &tab.base_path));
        }
        return tab.view_mode != ViewMode::ExcelCompare
            && panes.into_iter().any(|(pane, path)| {
                let delimiter = tab.csv_delimiters[pane as usize];
                let text = table_csv_for_save(&tab.table_rows, pane, delimiter, path.as_deref());
                let grid = |t: &str| crate::csv::parse_csv(t, delimiter);
                match path {
                    // 引用符の付け方の違いは編集ではないので、セルの値で比べる
                    Some(p) => read(p).is_none_or(|file| grid(&file) != grid(&text)),
                    None => grid(&text).iter().flatten().any(|c| !c.is_empty()),
                }
            });
    }

    [
        (&tab.left_buffer, &tab.left_path),
        (&tab.middle_buffer, &tab.base_path),
        (&tab.right_buffer, &tab.right_path),
    ]
    .into_iter()
    .filter_map(|(buffer, path)| Some((extract_real_lines(buffer.as_ref()?), path)))
    .any(|(text, path)| match path {
        // 末尾の改行の有無は保存時に揃うだけなので、行の並びで比べる
        Some(p) => read(p).is_none_or(|file| {
            let same = file.lines().eq(text.lines()) || (file.is_empty() && text == "\n");
            !same
        }),
        None => !text.trim().is_empty(),
    })
}

pub fn save_file(window: &MainWindow, state: &mut AppState, save_left: bool) -> bool {
    let tab = state.current_tab();

    let (text, path, encoding) = if save_left {
        let text = tab
            .left_buffer
            .as_ref()
            .map(extract_real_lines)
            .unwrap_or_else(|| "\n".to_string());
        (text, tab.left_path.clone(), tab.left_encoding.clone())
    } else {
        let text = tab
            .right_buffer
            .as_ref()
            .map(extract_real_lines)
            .unwrap_or_else(|| "\n".to_string());
        (text, tab.right_path.clone(), tab.right_encoding.clone())
    };

    let path = if let Some(p) = path {
        p
    } else {
        // New document (no path yet) — show Save As dialog
        match rfd::FileDialog::new().set_title("Save As").save_file() {
            Some(p) => {
                if save_left {
                    state.current_tab_mut().left_path = Some(p.clone());
                    window.set_left_path(SharedString::from(p.to_string_lossy().to_string()));
                } else {
                    state.current_tab_mut().right_path = Some(p.clone());
                    window.set_right_path(SharedString::from(p.to_string_lossy().to_string()));
                }
                sync_tab_list(window, state);
                p
            }
            None => return false,
        }
    };

    let eol = if save_left {
        state.current_tab().left_eol_type.clone()
    } else {
        state.current_tab().right_eol_type.clone()
    };
    let bytes = encode_for_save(&text, &eol, &encoding, Some(&path));
    if let Err(e) = fs::write(&path, &bytes) {
        window.set_status_text(SharedString::from(format!("Error saving: {}", e)));
        return false;
    }
    refresh_unsaved(window, state);
    let side = if save_left { "Left" } else { "Right" };
    window.set_status_text(SharedString::from(format!(
        "{} file saved: {} ({})",
        side,
        path.to_string_lossy(),
        encoding
    )));
    true
}

/// Save a pane of 3-way diff.  pane: 0=left, 1=base(middle), 2=right.
pub fn save_three_way_pane(window: &MainWindow, state: &mut AppState, pane: i32) -> bool {
    let tab = state.current_tab();
    let buf = match pane {
        0 => &tab.left_buffer,
        1 => &tab.middle_buffer,
        _ => &tab.right_buffer,
    };
    let text = buf
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let tab = state.current_tab();
    let (path, encoding) = match pane {
        0 => (tab.left_path.clone(), tab.left_encoding.clone()),
        1 => (tab.base_path.clone(), tab.base_encoding.clone()),
        _ => (tab.right_path.clone(), tab.right_encoding.clone()),
    };

    let path = if let Some(p) = path {
        p
    } else {
        match rfd::FileDialog::new().set_title("Save As").save_file() {
            Some(p) => {
                match pane {
                    0 => {
                        state.current_tab_mut().left_path = Some(p.clone());
                        window.set_left_path(SharedString::from(p.to_string_lossy().to_string()));
                    }
                    1 => {
                        state.current_tab_mut().base_path = Some(p.clone());
                    }
                    _ => {
                        state.current_tab_mut().right_path = Some(p.clone());
                        window.set_right_path(SharedString::from(p.to_string_lossy().to_string()));
                    }
                }
                sync_tab_list(window, state);
                p
            }
            None => return false,
        }
    };

    // 3-way は EOL を保持していないため、保存先の既存ファイルから検出する
    let eol = detect_eol_of_file(&path);
    let bytes = encode_for_save(&text, eol, &encoding, Some(&path));
    if let Err(e) = fs::write(&path, &bytes) {
        window.set_status_text(SharedString::from(format!("Error saving: {}", e)));
        return false;
    }
    refresh_unsaved(window, state);
    let side = match pane {
        0 => "Left",
        1 => "Middle",
        _ => "Right",
    };
    window.set_status_text(SharedString::from(format!(
        "{} file saved: {} ({})",
        side,
        path.to_string_lossy(),
        encoding
    )));
    true
}

/// 保存用の CSV テキストを作る。比較のために足した空の行と列は書き出さない (#100)。
///
/// 水増しかどうかは、保存先の既存ファイルの行数・列数で判断する。表に行の挿入や
/// 削除は無く、行番号がファイルと対応するため。既存ファイルが無ければ全セルを書く。
fn table_csv_for_save(
    rows: &[TableRowData],
    pane: i32,
    delimiter: u8,
    path: Option<&std::path::Path>,
) -> String {
    let Some(bytes) = path.and_then(|p| fs::read(p).ok()) else {
        return rebuild_table_csv(rows, pane, delimiter);
    };
    let original = crate::csv::parse_csv(&decode_file(&bytes).0, delimiter);
    let width = original.iter().map(Vec::len).max().unwrap_or(0);

    let mut cells: Vec<Vec<String>> = table_pane_cells(rows, pane);
    for (i, row) in cells.iter_mut().enumerate() {
        let used = row.iter().rposition(|c| !c.is_empty()).map_or(0, |n| n + 1);
        row.truncate(used.max(original.get(i).map_or(width, Vec::len)));
    }
    while cells.len() > original.len()
        && cells.last().is_some_and(|r| r.iter().all(String::is_empty))
    {
        cells.pop();
    }
    join_csv(&cells, delimiter)
}

/// Rebuild CSV text from table rows for a given pane (0=left, 2=right, 1=base).
pub(super) fn rebuild_table_csv(rows: &[TableRowData], pane: i32, delimiter: u8) -> String {
    join_csv(&table_pane_cells(rows, pane), delimiter)
}

fn table_pane_cells(rows: &[TableRowData], pane: i32) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| {
            let cells = match pane {
                0 => &row.left_cells,
                1 => &row.base_cells,
                _ => &row.right_cells,
            };
            cells.iter().map(|c| c.text.to_string()).collect()
        })
        .collect()
}

fn join_csv(rows: &[Vec<String>], delimiter: u8) -> String {
    let delim = delimiter as char;
    let mut output = String::new();
    for row in rows {
        for (i, text) in row.iter().enumerate() {
            if i > 0 {
                output.push(delim);
            }
            // Quote if the field contains delimiter, quote, or newline
            if text.contains([delim, '"', '\n', '\r']) {
                output.push('"');
                output.push_str(&text.replace('"', "\"\""));
                output.push('"');
            } else {
                output.push_str(text);
            }
        }
        output.push('\n');
    }
    output
}

/// Save table (CSV) file for a given pane. pane: 0=left, 2=right, 1=base.
pub fn save_table_file(window: &MainWindow, state: &mut AppState, pane: i32) -> bool {
    let tab = state.current_tab();
    // Excel は読み取り専用。CSV テキストを書くとブックが壊れる
    if tab.view_mode == ViewMode::ExcelCompare {
        window.set_status_text(SharedString::from("Excel files are read-only"));
        return true;
    }
    let delimiter = tab.csv_delimiters[pane as usize];
    let (path, encoding) = match pane {
        0 => (tab.left_path.clone(), tab.left_encoding.clone()),
        1 => (tab.base_path.clone(), tab.base_encoding.clone()),
        _ => (tab.right_path.clone(), tab.right_encoding.clone()),
    };
    // Save As で選んだ別のファイルの大きさに合わせないよう、ダイアログより先に作る
    let text = table_csv_for_save(&tab.table_rows, pane, delimiter, path.as_deref());

    let path = if let Some(p) = path {
        p
    } else {
        match rfd::FileDialog::new()
            .set_title("Save As")
            .add_filter("CSV", &["csv"])
            .add_filter("TSV", &["tsv"])
            .add_filter("All Files", &["*"])
            .save_file()
        {
            Some(p) => {
                match pane {
                    0 => {
                        state.current_tab_mut().left_path = Some(p.clone());
                        window.set_left_path(SharedString::from(p.to_string_lossy().to_string()));
                    }
                    1 => {
                        state.current_tab_mut().base_path = Some(p.clone());
                    }
                    _ => {
                        state.current_tab_mut().right_path = Some(p.clone());
                        window.set_right_path(SharedString::from(p.to_string_lossy().to_string()));
                    }
                }
                sync_tab_list(window, state);
                p
            }
            None => return false,
        }
    };

    // テーブルタブは EOL を保持しないため、保存先の既存ファイルから検出する
    let eol = detect_eol_of_file(&path);
    let bytes = encode_for_save(&text, eol, &encoding, Some(&path));
    if let Err(e) = fs::write(&path, &bytes) {
        window.set_status_text(SharedString::from(format!("Error saving: {}", e)));
        return false;
    }
    refresh_unsaved(window, state);
    let side = match pane {
        0 => "Left",
        1 => "Middle",
        _ => "Right",
    };
    window.set_status_text(SharedString::from(format!(
        "{} file saved: {} ({})",
        side,
        path.to_string_lossy(),
        encoding
    )));
    true
}
