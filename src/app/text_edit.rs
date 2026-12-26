use std::rc::Rc;

use super::*;

pub(super) fn push_undo_snapshot(state: &mut AppState) {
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
    let tab = state.current_tab_mut();
    tab.undo_stack.push(TextSnapshot {
        left_text,
        right_text,
        middle_text: None,
    });
    tab.redo_stack.clear();
}

pub fn undo(window: &MainWindow, state: &mut AppState) {
    let vm = state.current_tab().view_mode;
    if vm == ViewMode::ThreeWayText {
        three_way_undo(window, state);
        return;
    }
    if vm.is_table_mode() {
        table_undo(window, state);
        return;
    }

    let tab = state.current_tab_mut();
    if tab.undo_stack.is_empty() {
        return;
    }

    // Save current state to redo stack (derive from PaneBuffers)
    let current_left = tab
        .left_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let current_right = tab
        .right_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    tab.redo_stack.push(TextSnapshot {
        left_text: current_left,
        right_text: current_right,
        middle_text: None,
    });

    let Some(snapshot) = tab.undo_stack.pop() else {
        return;
    };
    recompute_diff_from_text(window, state, &snapshot.left_text, &snapshot.right_text);

    let tab = state.current_tab();
    window.set_can_undo(!tab.undo_stack.is_empty());
    window.set_can_redo(!tab.redo_stack.is_empty());
    window.set_status_text(SharedString::from("Undo"));
}

pub fn redo(window: &MainWindow, state: &mut AppState) {
    let vm = state.current_tab().view_mode;
    if vm == ViewMode::ThreeWayText {
        three_way_redo(window, state);
        return;
    }
    if vm.is_table_mode() {
        table_redo(window, state);
        return;
    }

    let tab = state.current_tab_mut();
    if tab.redo_stack.is_empty() {
        return;
    }

    // Save current state to undo stack (derive from PaneBuffers)
    let current_left = tab
        .left_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let current_right = tab
        .right_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    tab.undo_stack.push(TextSnapshot {
        left_text: current_left,
        right_text: current_right,
        middle_text: None,
    });

    let Some(snapshot) = tab.redo_stack.pop() else {
        return;
    };
    recompute_diff_from_text(window, state, &snapshot.left_text, &snapshot.right_text);

    let tab = state.current_tab();
    window.set_can_undo(!tab.undo_stack.is_empty());
    window.set_can_redo(!tab.redo_stack.is_empty());
    window.set_status_text(SharedString::from("Redo"));
}

pub fn copy_to_right(window: &MainWindow, state: &mut AppState, diff_index: i32) {
    let tab = state.current_tab();
    // Hex tabs are read-only — copying would rebuild the pane text buffers and
    // could clobber the binary file on next save.
    if tab.view_mode == ViewMode::HexCompare {
        return;
    }
    if diff_index < 0 || diff_index as usize >= tab.diff_positions.len() {
        return;
    }

    push_undo_snapshot(state);

    let tab = state.current_tab();
    let left_text = tab
        .left_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let right_text = rebuild_after_block_copy(&tab.left_buffer, &tab.right_buffer, diff_index);

    mark_dirty(window, state);

    recompute_diff_from_text(window, state, &left_text, &right_text);

    // Update diff index without scrolling — copy-only should not move the view
    let tab = state.current_tab_mut();
    if !tab.diff_positions.is_empty() {
        let new_idx = (diff_index as usize).min(tab.diff_positions.len() - 1) as i32;
        tab.current_diff = new_idx;
        window.set_current_diff_index(new_idx);
        window.set_status_text(SharedString::from(format!(
            "Difference {} of {} [{}]",
            new_idx + 1,
            tab.diff_positions.len(),
            tab.diff_stats
        )));
    }
    window.set_can_undo(true);
    window.set_can_redo(false);
    sync_tab_list(window, state);
}

pub fn copy_right_and_next(window: &MainWindow, state: &mut AppState) {
    let diff_index = state.current_tab().current_diff;
    copy_to_right(window, state, diff_index);
    // After copy, current_diff already points to the next diff (shifted),
    // so use update_current_diff to scroll to it
    let tab = state.current_tab();
    if !tab.diff_positions.is_empty() {
        let idx = tab.current_diff.min(tab.diff_positions.len() as i32 - 1);
        update_current_diff(window, state, idx);
    }
}

pub fn copy_left_and_next(window: &MainWindow, state: &mut AppState) {
    let diff_index = state.current_tab().current_diff;
    copy_to_left(window, state, diff_index);
    let tab = state.current_tab();
    if !tab.diff_positions.is_empty() {
        let idx = tab.current_diff.min(tab.diff_positions.len() as i32 - 1);
        update_current_diff(window, state, idx);
    }
}

pub fn copy_to_left(window: &MainWindow, state: &mut AppState, diff_index: i32) {
    let tab = state.current_tab();
    // Hex tabs are read-only — copying would rebuild the pane text buffers and
    // could clobber the binary file on next save.
    if tab.view_mode == ViewMode::HexCompare {
        return;
    }
    if diff_index < 0 || diff_index as usize >= tab.diff_positions.len() {
        return;
    }

    push_undo_snapshot(state);

    let tab = state.current_tab();
    let right_text = tab
        .right_buffer
        .as_ref()
        .map(extract_real_lines)
        .unwrap_or_else(|| "\n".to_string());
    let left_text = rebuild_after_block_copy(&tab.right_buffer, &tab.left_buffer, diff_index);

    mark_dirty(window, state);

    recompute_diff_from_text(window, state, &left_text, &right_text);

    // Update diff index without scrolling
    let tab = state.current_tab_mut();
    if !tab.diff_positions.is_empty() {
        let new_idx = (diff_index as usize).min(tab.diff_positions.len() - 1) as i32;
        tab.current_diff = new_idx;
        window.set_current_diff_index(new_idx);
        window.set_status_text(SharedString::from(format!(
            "Difference {} of {} [{}]",
            new_idx + 1,
            tab.diff_positions.len(),
            tab.diff_stats
        )));
    }
    window.set_can_undo(true);
    window.set_can_redo(false);
    sync_tab_list(window, state);
}

pub fn copy_all_diffs_to_right(window: &MainWindow, state: &mut AppState) {
    copy_all_diffs(window, state, true);
}

pub fn copy_all_diffs_to_left(window: &MainWindow, state: &mut AppState) {
    copy_all_diffs(window, state, false);
}

fn copy_all_diffs(window: &MainWindow, state: &mut AppState, to_right: bool) {
    let tab = state.current_tab();
    if tab.diff_positions.is_empty() {
        return;
    }

    let text_of = |buf: &Option<PaneBuffer>| {
        buf.as_ref()
            .map(extract_real_lines)
            .unwrap_or_else(|| "\n".to_string())
    };
    let mut left_text = text_of(&tab.left_buffer);
    let mut right_text = text_of(&tab.right_buffer);
    // バッファの diff_index は使わない。F5 前の編集行に番号が無く、コピーから漏れる
    let result = compute_diff_with_options(&left_text, &right_text, &tab.diff_options);
    let merged = merge_all_blocks(&result, to_right);
    if to_right {
        right_text = merged;
    } else {
        left_text = merged;
    }

    push_undo_snapshot(state);
    mark_dirty(window, state);

    recompute_diff_from_text(window, state, &left_text, &right_text);

    window.set_can_undo(true);
    window.set_can_redo(false);
    sync_tab_list(window, state);
}

pub fn copy_all_text(window: &MainWindow, state: &AppState, is_left: bool) {
    let tab = state.current_tab();
    let buf = if is_left {
        &tab.left_buffer
    } else {
        &tab.right_buffer
    };
    let text = buf.as_ref().map(extract_real_lines).unwrap_or_default();
    // extract_real_lines adds trailing newline; trim for clipboard
    let text = text.trim_end_matches('\n').to_string();

    if let Ok(mut clipboard) = arboard::Clipboard::new() {
        let _ = clipboard.set_text(&text);
        let side = if is_left { "Left" } else { "Right" };
        window.set_status_text(SharedString::from(format!(
            "{} file text copied to clipboard",
            side
        )));
    }
}

pub fn insert_line_after(
    window: &MainWindow,
    state: &mut AppState,
    line_index: i32,
    is_left: bool,
    byte_offset: i32,
) {
    {
        let tab = state.current_tab();
        let buf = if is_left {
            &tab.left_buffer
        } else {
            &tab.right_buffer
        };
        let Some(b) = buf else { return };
        if line_index < 0 || line_index as usize >= b.model.row_count() {
            return;
        }
    }

    push_undo_snapshot(state);

    let tail_row = {
        let tab = state.current_tab();
        let buf = if is_left {
            &tab.left_buffer
        } else {
            &tab.right_buffer
        };
        let mut row = buf
            .as_ref()
            .and_then(|b| b.model.row_data(line_index as usize))
            .unwrap_or_else(|| ghost_pane_line(-1));
        let text = row.text.clone();
        let (head, tail) = split_at_cursor(&text, byte_offset);
        sync_pane_row_text(buf, line_index as usize, head);
        set_row_text(&mut row, tail);
        row
    };

    let insert_at = (line_index + 1) as usize;

    // Insert real row in target pane, ghost row in other pane
    let status = if is_left {
        STATUS_REMOVED
    } else {
        STATUS_ADDED
    };
    let real_row = PaneLineData {
        line_no: SharedString::from("?"),
        text: tail_row.text,
        raw_text: tail_row.raw_text,
        is_ghost: false,
        status,
        diff_index: -1,
        word_diff: SharedString::from(""),
        is_current_diff: false,
        is_search_match: false,
        is_selected: false,
        highlight: -1,
    };
    let ghost_row = PaneLineData {
        line_no: SharedString::from(""),
        text: SharedString::from(""),
        raw_text: SharedString::default(),
        is_ghost: true,
        status: STATUS_EQUAL,
        diff_index: -1,
        word_diff: SharedString::from(""),
        is_current_diff: false,
        is_search_match: false,
        is_selected: false,
        highlight: -1,
    };

    {
        let tab = state.current_tab();
        if is_left {
            tab.left_buffer
                .as_ref()
                .unwrap()
                .model
                .insert(insert_at, real_row);
            tab.right_buffer
                .as_ref()
                .unwrap()
                .model
                .insert(insert_at, ghost_row);
        } else {
            tab.left_buffer
                .as_ref()
                .unwrap()
                .model
                .insert(insert_at, ghost_row);
            tab.right_buffer
                .as_ref()
                .unwrap()
                .model
                .insert(insert_at, real_row);
        }
    }

    // Renumber line numbers in both PaneBuffers
    let tab = state.current_tab_mut();
    if let Some(lb) = &mut tab.left_buffer {
        renumber_pane_buffer(lb);
    }
    if let Some(rb) = &mut tab.right_buffer {
        renumber_pane_buffer(rb);
    }

    mark_dirty_editing(window, state);
    window.set_can_undo(true);
    window.set_can_redo(false);

    // Move focus to the newly inserted row
    if is_left {
        window.set_diff_edit_focus_row(insert_at as i32);
    } else {
        window.set_diff_edit_focus_right_row(insert_at as i32);
    }
}

/// Delete a row (Backspace at start of line). Removes from both PaneBuffers.
pub fn delete_line(window: &MainWindow, state: &mut AppState, line_index: i32, is_left: bool) {
    if line_index < 0 {
        return;
    }
    let idx = line_index as usize;

    let deletion = {
        let tab = state.current_tab();
        let (target, other) = if is_left {
            (&tab.left_buffer, &tab.right_buffer)
        } else {
            (&tab.right_buffer, &tab.left_buffer)
        };
        let (Some(target), Some(other)) = (target, other) else {
            return;
        };
        if idx >= target.model.row_count() {
            return;
        }
        plan_line_deletion(target, other, idx)
    };

    if let Some(deletion) = deletion {
        push_undo_snapshot(state);

        let tab = state.current_tab_mut();
        let (target, other) = if is_left {
            (tab.left_buffer.as_mut(), tab.right_buffer.as_mut())
        } else {
            (tab.right_buffer.as_mut(), tab.left_buffer.as_mut())
        };
        if let (Some(target), Some(other)) = (target, other) {
            apply_line_deletion(target, other, idx, deletion);
        }

        mark_dirty_editing(window, state);
        window.set_can_undo(true);
        window.set_can_redo(false);
    }

    // Find the nearest previous editable (non-ghost) row
    let mut prev = if line_index > 0 { line_index - 1 } else { 0 };
    {
        let tab = state.current_tab();
        let buf = if is_left {
            &tab.left_buffer
        } else {
            &tab.right_buffer
        };
        if let Some(b) = buf {
            while prev > 0 {
                if let Some(r) = b.model.row_data(prev as usize)
                    && !r.is_ghost
                {
                    break;
                }
                prev -= 1;
            }
        }
    }
    if is_left {
        window.set_diff_edit_focus_row(prev);
    } else {
        window.set_diff_edit_focus_right_row(prev);
    }
}

pub fn edit_line(
    window: &MainWindow,
    state: &mut AppState,
    line_index: i32,
    new_text: &str,
    is_left: bool,
) {
    {
        let tab = state.current_tab();
        let buf = if is_left {
            &tab.left_buffer
        } else {
            &tab.right_buffer
        };
        let Some(b) = buf else { return };
        if line_index < 0 || line_index as usize >= b.model.row_count() {
            return;
        }
    }

    push_undo_snapshot(state);

    // F7: not just sync_pane_row_text — a row left as ghost is skipped on save.
    {
        let tab = state.current_tab_mut();
        let buf = if is_left {
            tab.left_buffer.as_mut()
        } else {
            tab.right_buffer.as_mut()
        };
        if let Some(b) = buf {
            materialize_ghost(b, line_index as usize);
        }
    }

    // Update PaneBuffer row text (authoritative source)
    {
        let tab = state.current_tab();
        let buf = if is_left {
            &tab.left_buffer
        } else {
            &tab.right_buffer
        };
        sync_pane_row_text(buf, line_index as usize, new_text);
    }

    mark_dirty_editing(window, state);
    window.set_can_undo(true);
    window.set_can_redo(false);
}

pub fn copy_current_line_text(window: &MainWindow, state: &AppState, is_left: bool) {
    let tab = state.current_tab();
    if tab.current_diff < 0 || tab.current_diff as usize >= tab.diff_positions.len() {
        return;
    }

    let pos = tab.diff_positions[tab.current_diff as usize];
    let buf = if is_left {
        &tab.left_buffer
    } else {
        &tab.right_buffer
    };
    if let Some(b) = buf
        && let Some(row) = b.model.row_data(pos)
    {
        let text = real_text(&row).to_string();
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            let _ = clipboard.set_text(&text);
            let side = if is_left { "Left" } else { "Right" };
            window.set_status_text(SharedString::from(format!(
                "{} text copied to clipboard",
                side
            )));
        }
    }
}

pub fn set_row_selection(_window: &MainWindow, state: &mut AppState, row_idx: i32, extend: bool) {
    let tab = state.current_tab_mut();
    if !extend || tab.selection_start < 0 {
        tab.selection_start = row_idx;
    }
    tab.selection_end = row_idx;

    let sel_min = tab.selection_start.min(tab.selection_end) as usize;
    let sel_max = tab.selection_start.max(tab.selection_end) as usize;

    // Set is_selected on PaneBuffers directly
    let tab = state.current_tab();
    for buf in [&tab.left_buffer, &tab.right_buffer].into_iter().flatten() {
        for i in 0..buf.model.row_count() {
            if let Some(mut row) = buf.model.row_data(i) {
                let selected = i >= sel_min && i <= sel_max;
                if row.is_selected != selected {
                    row.is_selected = selected;
                    buf.model.set_row_data(i, row);
                }
            }
        }
    }
}

pub fn copy_selection_to_right(window: &MainWindow, state: &mut AppState) {
    copy_selection(window, state, true);
}

pub fn copy_selection_to_left(window: &MainWindow, state: &mut AppState) {
    copy_selection(window, state, false);
}

fn copy_selection(window: &MainWindow, state: &mut AppState, to_right: bool) {
    let tab = state.current_tab();
    if tab.selection_start < 0 {
        return;
    }
    let sel_min = tab.selection_start.min(tab.selection_end) as usize;
    let sel_max = tab.selection_start.max(tab.selection_end) as usize;

    let (Some(lb), Some(rb)) = (&tab.left_buffer, &tab.right_buffer) else {
        return;
    };
    let (src, dst) = if to_right { (lb, rb) } else { (rb, lb) };
    let (src, dst) = (src.model.clone(), dst.model.clone());

    // 選択後に行数が減っていることがあるので、範囲は行数で切る
    let rows: Vec<usize> = (sel_min..src.row_count().min(sel_max + 1))
        .filter(|&i| {
            matches!((src.row_data(i), dst.row_data(i)), (Some(s), Some(d))
                if !s.is_ghost && !d.is_ghost && s.status != STATUS_EQUAL)
        })
        .collect();

    if !rows.is_empty() {
        push_undo_snapshot(state);
        for &i in &rows {
            if let (Some(mut s), Some(mut d)) = (src.row_data(i), dst.row_data(i)) {
                d.text = s.text.clone();
                d.raw_text = s.raw_text.clone();
                d.status = STATUS_EQUAL;
                s.status = STATUS_EQUAL;
                dst.set_row_data(i, d);
                src.set_row_data(i, s);
            }
        }
        mark_dirty(window, state);
        window.set_can_undo(true);
        window.set_can_redo(false);
    }
    window.set_status_text(SharedString::from(format!(
        "Copied {} lines to {}",
        rows.len(),
        if to_right { "right" } else { "left" }
    )));
}

pub fn new_blank_text(window: &MainWindow, state: &mut AppState) {
    // Reuse current tab if it is blank; otherwise open a new tab
    let current_is_blank = {
        let tab = state.current_tab();
        tab.view_mode == ViewMode::Blank && tab.left_path.is_none() && tab.right_path.is_none()
    };
    if !current_is_blank {
        add_tab(window, state);
    }

    {
        let tab = state.current_tab_mut();
        tab.view_mode = ViewMode::FileDiff;
        tab.left_path = None;
        tab.right_path = None;
        tab.title = "Untitled".to_string();
        tab.diff_positions.clear();
        tab.diff_stats = String::new();
        tab.has_unsaved_changes = false;
        tab.editing_dirty = false;
        tab.left_encoding = "UTF-8".to_string();
        tab.right_encoding = "UTF-8".to_string();
        tab.left_eol_type = "LF".to_string();
        tab.right_eol_type = "LF".to_string();
    }

    // Build per-pane buffers for blank document
    {
        let blank_line = PaneLineData {
            line_no: SharedString::from("1"),
            text: SharedString::from(""),
            raw_text: SharedString::default(),
            is_ghost: false,
            status: STATUS_EQUAL,
            diff_index: -1,
            word_diff: SharedString::from(""),
            is_current_diff: false,
            is_search_match: false,
            is_selected: false,
            highlight: -1,
        };
        let left_model = Rc::new(VecModel::from(vec![blank_line.clone()]));
        let right_model = Rc::new(VecModel::from(vec![blank_line]));
        window.set_left_lines(ModelRc::from(left_model.clone()));
        window.set_right_lines(ModelRc::from(right_model.clone()));
        let tab = state.current_tab_mut();
        tab.left_buffer = Some(PaneBuffer {
            model: left_model,
            row_to_line: vec![Some(0)],
            line_to_row: vec![0],
            ghost_rows: vec![],
        });
        tab.right_buffer = Some(PaneBuffer {
            model: right_model,
            row_to_line: vec![Some(0)],
            line_to_row: vec![0],
            ghost_rows: vec![],
        });
        tab.middle_buffer = None;
    }

    window.set_view_mode(ViewMode::FileDiff.as_i32());
    window.set_diff_count(0);
    window.set_current_diff_index(-1);
    window.set_left_path(SharedString::from(""));
    window.set_right_path(SharedString::from(""));
    window.set_has_unsaved_changes(false);
    window.set_left_encoding_display(SharedString::from("UTF-8"));
    window.set_right_encoding_display(SharedString::from("UTF-8"));
    window.set_left_eol_type(SharedString::from("LF"));
    window.set_right_eol_type(SharedString::from("LF"));
    window.set_status_text(SharedString::from("New blank document"));
    sync_tab_list(window, state);
}

pub fn discard_and_proceed(
    window: &MainWindow,
    state: &mut AppState,
    show_picker: impl Fn(i32, &str),
) {
    state.current_tab_mut().has_unsaved_changes = false;
    window.set_has_unsaved_changes(false);

    let action = window.get_pending_action();
    window.set_pending_action(0);

    match action {
        1 => {
            if let Some(path) = open_file_dialog("Select left file") {
                let path_str = path.to_string_lossy().to_string();
                {
                    let tab = state.current_tab_mut();
                    tab.left_path = Some(path);
                    tab.view_mode = ViewMode::FileDiff;
                }
                window.set_open_left_path_input(SharedString::from(&path_str));
                window.set_left_path(SharedString::from(&path_str));
                window.set_view_mode(ViewMode::FileDiff.as_i32());
                run_diff(window, state);
            } else if !has_native_file_dialog() {
                show_picker(11, "Select left file");
            }
        }
        2 => {
            if let Some(path) = open_file_dialog("Select right file") {
                let path_str = path.to_string_lossy().to_string();
                {
                    let tab = state.current_tab_mut();
                    tab.right_path = Some(path);
                    tab.view_mode = ViewMode::FileDiff;
                }
                window.set_open_right_path_input(SharedString::from(&path_str));
                window.set_right_path(SharedString::from(&path_str));
                window.set_view_mode(ViewMode::FileDiff.as_i32());
                run_diff(window, state);
            } else if !has_native_file_dialog() {
                show_picker(12, "Select right file");
            }
        }
        3 => {
            if let Some(path) = open_folder_dialog("Select left folder") {
                state.current_tab_mut().left_folder = Some(path.clone());
                window.set_open_left_path_input(SharedString::from(
                    path.to_string_lossy().to_string(),
                ));
                run_folder_compare(window, state);
            } else if !has_native_file_dialog() {
                show_picker(13, "Select left folder");
            }
        }
        4 => {
            if let Some(path) = open_folder_dialog("Select right folder") {
                state.current_tab_mut().right_folder = Some(path.clone());
                window.set_open_right_path_input(SharedString::from(
                    path.to_string_lossy().to_string(),
                ));
                run_folder_compare(window, state);
            } else if !has_native_file_dialog() {
                show_picker(14, "Select right folder");
            }
        }
        5 => {
            // New compare: show open dialog as modal
            window.set_show_open_dialog(true);
        }
        _ => {}
    }
}

/// 差分ブロック 1 つを `src` から `dst` へコピーした後の、`dst` の本文を返す。
fn rebuild_after_block_copy(
    src: &Option<PaneBuffer>,
    dst: &Option<PaneBuffer>,
    target_diff_index: i32,
) -> String {
    let (Some(src), Some(dst)) = (src, dst) else {
        return "\n".to_string();
    };
    let mut lines = Vec::new();
    for i in 0..src.model.row_count() {
        let (Some(s), Some(d)) = (src.model.row_data(i), dst.model.row_data(i)) else {
            continue;
        };
        let in_target = s.diff_index == target_diff_index || d.diff_index == target_diff_index;
        let row = if in_target { s } else { d };
        if !row.is_ghost {
            lines.push(real_text(&row).to_string());
        }
    }
    join_lines(&lines)
}

/// 全差分ブロックをコピーした後の、コピー先の本文を返す。
///
/// コピー元の全文で置き換えないのは、ブロックの外にある Ignored 行が
/// コピー先から消えるため (#91)。
fn merge_all_blocks(result: &DiffResult, to_right: bool) -> String {
    let mut lines = Vec::new();
    for (line, block) in result.lines.iter().zip(diff_block_indices(result)) {
        let take_left = (block >= 0) == to_right;
        let (line_no, text) = if take_left {
            (line.left_line_no, &line.left_text)
        } else {
            (line.right_line_no, &line.right_text)
        };
        if line_no.is_some() {
            lines.push(text.clone());
        }
    }
    join_lines(&lines)
}

fn join_lines(lines: &[String]) -> String {
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(left: &str, right: &str) -> DiffResult {
        let options = DiffOptions {
            ignore_blank_lines: true,
            line_filters: vec!["^#".to_string()],
            ..Default::default()
        };
        compute_diff_with_options(left, right, &options)
    }

    #[test]
    fn block_copy_includes_ignored_lines_inside_the_block() {
        // What: ブロックの途中にある空行も一緒にコピーされ、外側の空行は変わらない (#90)。
        let result = diff("top\na\n\nb\nend\n", "\ntop\nx\ny\nend\n\n");
        let (left, right) = build_pane_buffers_2way(&result, &[], &[], 4);
        assert_eq!(
            rebuild_after_block_copy(&Some(left), &Some(right), 0),
            "\ntop\na\n\nb\nend\n\n"
        );
    }

    #[test]
    fn copy_all_keeps_ignored_lines_outside_blocks() {
        // What: 全差分をコピーしても、コピー先だけにある空行とフィルタ対象の行が残る (#91)。
        let plain = "top\nend\na\n";
        let with_ignored = "# note\ntop\n\nend\nb\n";
        let expected = "# note\ntop\n\nend\na\n";
        assert_eq!(merge_all_blocks(&diff(plain, with_ignored), true), expected);
        assert_eq!(
            merge_all_blocks(&diff(with_ignored, plain), false),
            expected
        );
    }

    #[test]
    fn copy_all_leaves_no_difference() {
        // What: どちら向きに全差分をコピーしても、差分が 0 件になる。
        let (left, right) = ("a\n\nb\nc\n# x\nd\n", "b\nq\n\nd\n# y\ne\n");
        let result = diff(left, right);
        assert!(result.diff_count > 0);
        assert_eq!(diff(left, &merge_all_blocks(&result, true)).diff_count, 0);
        assert_eq!(diff(&merge_all_blocks(&result, false), right).diff_count, 0);
    }

    #[test]
    fn selection_copy_can_be_undone() {
        // What: 選択行のコピーは左右どちら向きでも、Undo で元に戻る (#97)。
        let (window, mut state, _) =
            super::super::save_tests::open_pair("selcopy", "txt", "a\nb\n", "a\nc\n");
        for to_right in [true, false] {
            set_row_selection(&window, &mut state, 0, false);
            set_row_selection(&window, &mut state, 1, true);
            if to_right {
                copy_selection_to_right(&window, &mut state);
            } else {
                copy_selection_to_left(&window, &mut state);
            }
            let text = |state: &AppState| {
                let tab = state.current_tab();
                [&tab.left_buffer, &tab.right_buffer]
                    .map(|b| extract_real_lines(b.as_ref().unwrap()))
            };
            let copied = if to_right { "a\nb\n" } else { "a\nc\n" };
            assert_eq!(text(&state), [copied, copied]);
            undo(&window, &mut state);
            assert_eq!(text(&state), ["a\nb\n", "a\nc\n"]);
        }
    }

    #[test]
    fn selection_copy_without_changes_does_nothing() {
        // What: 差分の無い行や範囲外の選択では、Undo の記録も未保存の印も付かない。
        let (window, mut state, _) =
            super::super::save_tests::open_pair("selnone", "txt", "a\nb\n", "a\nc\n");
        for row in [0, 99] {
            set_row_selection(&window, &mut state, row, false);
            copy_selection_to_right(&window, &mut state);
            assert!(state.current_tab().undo_stack.is_empty());
            assert!(!state.current_tab().has_unsaved_changes);
        }
    }
}
