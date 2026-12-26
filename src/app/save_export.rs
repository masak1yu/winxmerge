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
                state.tabs[i].has_unsaved_changes = false;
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
                    rebuild_table_csv(
                        &tab.table_rows,
                        table_pane,
                        tab.csv_delimiters[table_pane as usize],
                    ),
                    encoding.clone(),
                    path.as_deref().map_or("", detect_eol_of_file),
                );
            }
            if all_have_paths {
                state.tabs[i].has_unsaved_changes = false;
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
                state.tabs[i].has_unsaved_changes = false;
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

pub fn save_file(window: &MainWindow, state: &mut AppState, save_left: bool) {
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
            None => return,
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
        return;
    }
    state.current_tab_mut().has_unsaved_changes = false;
    window.set_has_unsaved_changes(false);
    let side = if save_left { "Left" } else { "Right" };
    window.set_status_text(SharedString::from(format!(
        "{} file saved: {} ({})",
        side,
        path.to_string_lossy(),
        encoding
    )));
}

/// Save a pane of 3-way diff.  pane: 0=left, 1=base(middle), 2=right.
pub fn save_three_way_pane(window: &MainWindow, state: &mut AppState, pane: i32) {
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
            None => return,
        }
    };

    // 3-way は EOL を保持していないため、保存先の既存ファイルから検出する
    let eol = detect_eol_of_file(&path);
    let bytes = encode_for_save(&text, eol, &encoding, Some(&path));
    if let Err(e) = fs::write(&path, &bytes) {
        window.set_status_text(SharedString::from(format!("Error saving: {}", e)));
        return;
    }
    state.current_tab_mut().has_unsaved_changes = false;
    window.set_has_unsaved_changes(false);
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
}

/// Rebuild CSV text from table rows for a given pane (0=left, 2=right, 1=base).
pub(super) fn rebuild_table_csv(rows: &[TableRowData], pane: i32, delimiter: u8) -> String {
    let delim = delimiter as char;
    let mut output = String::new();
    for row in rows {
        let cells = match pane {
            0 => &row.left_cells,
            1 => &row.base_cells,
            _ => &row.right_cells,
        };
        let count = cells.row_count();
        for i in 0..count {
            if i > 0 {
                output.push(delim);
            }
            if let Some(cell) = cells.row_data(i) {
                let text = cell.text.to_string();
                // Quote if the field contains delimiter, quote, or newline
                if text.contains(delim)
                    || text.contains('"')
                    || text.contains('\n')
                    || text.contains('\r')
                {
                    output.push('"');
                    output.push_str(&text.replace('"', "\"\""));
                    output.push('"');
                } else {
                    output.push_str(&text);
                }
            }
        }
        output.push('\n');
    }
    output
}

/// Save table (CSV) file for a given pane. pane: 0=left, 2=right, 1=base.
pub fn save_table_file(window: &MainWindow, state: &mut AppState, pane: i32) {
    let tab = state.current_tab();
    // Excel は読み取り専用。CSV テキストを書くとブックが壊れる
    if tab.view_mode == ViewMode::ExcelCompare {
        window.set_status_text(SharedString::from("Excel files are read-only"));
        return;
    }
    let delimiter = tab.csv_delimiters[pane as usize];
    let text = rebuild_table_csv(&tab.table_rows, pane, delimiter);

    let (path, encoding) = match pane {
        0 => (tab.left_path.clone(), tab.left_encoding.clone()),
        1 => (tab.base_path.clone(), tab.base_encoding.clone()),
        _ => (tab.right_path.clone(), tab.right_encoding.clone()),
    };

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
            None => return,
        }
    };

    // テーブルタブは EOL を保持しないため、保存先の既存ファイルから検出する
    let eol = detect_eol_of_file(&path);
    let bytes = encode_for_save(&text, eol, &encoding, Some(&path));
    if let Err(e) = fs::write(&path, &bytes) {
        window.set_status_text(SharedString::from(format!("Error saving: {}", e)));
        return;
    }
    state.current_tab_mut().has_unsaved_changes = false;
    window.set_has_unsaved_changes(false);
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
}
