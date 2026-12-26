use super::*;

pub fn search_text(window: &MainWindow, state: &mut AppState, query: &str) {
    let tab = state.current_tab_mut();
    tab.search_matches.clear();
    tab.current_search_match = -1;

    // 3-way search — operates directly on PaneBuffers
    if tab.view_mode == ViewMode::ThreeWayText {
        if query.is_empty() {
            sync_search_match_to_3way_pane_buffers(state, false);
            window.set_search_match_count(0);
            window.set_status_text(SharedString::from("Search cleared"));
            return;
        }

        let query_lower = query.to_lowercase();
        let row_count = tab
            .left_buffer
            .as_ref()
            .map(|b| b.model.row_count())
            .unwrap_or(0);
        let tab = state.current_tab_mut();
        for i in 0..row_count {
            let left_match = tab
                .left_buffer
                .as_ref()
                .and_then(|b| b.model.row_data(i))
                .is_some_and(|r| {
                    !r.is_ghost && r.text.to_string().to_lowercase().contains(&query_lower)
                });
            let middle_match = tab
                .middle_buffer
                .as_ref()
                .and_then(|b| b.model.row_data(i))
                .is_some_and(|r| {
                    !r.is_ghost && r.text.to_string().to_lowercase().contains(&query_lower)
                });
            let right_match = tab
                .right_buffer
                .as_ref()
                .and_then(|b| b.model.row_data(i))
                .is_some_and(|r| {
                    !r.is_ghost && r.text.to_string().to_lowercase().contains(&query_lower)
                });
            if left_match || middle_match || right_match {
                tab.search_matches.push(i);
            }
        }

        let count = tab.search_matches.len();
        window.set_search_match_count(count as i32);
        if count > 0 {
            tab.current_search_match = 0;
            window.set_status_text(SharedString::from(format!(
                "Found {} matches for \"{}\"",
                count, query
            )));
        } else {
            window.set_status_text(SharedString::from(format!(
                "No matches found for \"{}\"",
                query
            )));
        }
        sync_search_match_to_3way_pane_buffers_from_matches(state);
        return;
    }

    // 2-way search — operates directly on PaneBuffers
    if query.is_empty() {
        sync_search_match_to_pane_buffers(state, false);
        window.set_search_match_count(0);
        window.set_status_text(SharedString::from("Search cleared"));
        return;
    }

    let query_lower = query.to_lowercase();
    // Search across both pane buffers
    {
        let tab_ref = state.current_tab();
        let lb = &tab_ref.left_buffer;
        let rb = &tab_ref.right_buffer;
        let row_count = lb
            .as_ref()
            .map(|b| b.model.row_count())
            .unwrap_or(0)
            .max(rb.as_ref().map(|b| b.model.row_count()).unwrap_or(0));
        // Re-borrow mutably to store matches
        let tab = state.current_tab_mut();
        for i in 0..row_count {
            let left_match = tab
                .left_buffer
                .as_ref()
                .and_then(|b| b.model.row_data(i))
                .is_some_and(|r| {
                    !r.is_ghost && r.text.to_string().to_lowercase().contains(&query_lower)
                });
            let right_match = tab
                .right_buffer
                .as_ref()
                .and_then(|b| b.model.row_data(i))
                .is_some_and(|r| {
                    !r.is_ghost && r.text.to_string().to_lowercase().contains(&query_lower)
                });
            if left_match || right_match {
                tab.search_matches.push(i);
            }
        }
    }

    let tab = state.current_tab();
    let count = tab.search_matches.len();
    window.set_search_match_count(count as i32);

    if count > 0 {
        let tab = state.current_tab_mut();
        tab.current_search_match = 0;
        window.set_status_text(SharedString::from(format!(
            "Found {} matches for \"{}\"",
            count, query
        )));
    } else {
        window.set_status_text(SharedString::from(format!(
            "No matches found for \"{}\"",
            query
        )));
    }

    // Set is_search_match on PaneBuffer rows
    sync_search_match_to_pane_buffers_from_matches(state);
}

/// Clear is_search_match on all PaneBuffer rows.
fn sync_search_match_to_pane_buffers(state: &AppState, value: bool) {
    let tab = state.current_tab();
    for buf in [&tab.left_buffer, &tab.right_buffer].into_iter().flatten() {
        for i in 0..buf.model.row_count() {
            if let Some(mut row) = buf.model.row_data(i)
                && row.is_search_match != value
            {
                row.is_search_match = value;
                buf.model.set_row_data(i, row);
            }
        }
    }
}

/// Set is_search_match on PaneBuffer rows based on tab.search_matches.
fn sync_search_match_to_pane_buffers_from_matches(state: &AppState) {
    let tab = state.current_tab();
    let matches: std::collections::HashSet<usize> = tab.search_matches.iter().copied().collect();
    for buf in [&tab.left_buffer, &tab.right_buffer].into_iter().flatten() {
        for i in 0..buf.model.row_count() {
            if let Some(mut row) = buf.model.row_data(i) {
                let matched = matches.contains(&i);
                if row.is_search_match != matched {
                    row.is_search_match = matched;
                    buf.model.set_row_data(i, row);
                }
            }
        }
    }
}

/// Clear/set is_search_match on all 3-way PaneBuffer rows.
fn sync_search_match_to_3way_pane_buffers(state: &AppState, value: bool) {
    let tab = state.current_tab();
    for buf in [&tab.left_buffer, &tab.middle_buffer, &tab.right_buffer]
        .into_iter()
        .flatten()
    {
        for i in 0..buf.model.row_count() {
            if let Some(mut row) = buf.model.row_data(i)
                && row.is_search_match != value
            {
                row.is_search_match = value;
                buf.model.set_row_data(i, row);
            }
        }
    }
}

/// Set is_search_match on 3-way PaneBuffer rows based on tab.search_matches.
fn sync_search_match_to_3way_pane_buffers_from_matches(state: &AppState) {
    let tab = state.current_tab();
    let matches: std::collections::HashSet<usize> = tab.search_matches.iter().copied().collect();
    for buf in [&tab.left_buffer, &tab.middle_buffer, &tab.right_buffer]
        .into_iter()
        .flatten()
    {
        for i in 0..buf.model.row_count() {
            if let Some(mut row) = buf.model.row_data(i) {
                let matched = matches.contains(&i);
                if row.is_search_match != matched {
                    row.is_search_match = matched;
                    buf.model.set_row_data(i, row);
                }
            }
        }
    }
}

pub fn replace_text(window: &MainWindow, state: &mut AppState, search: &str, replacement: &str) {
    let tab = state.current_tab();
    if search.is_empty() || tab.search_matches.is_empty() || tab.current_search_match < 0 {
        return;
    }

    let search_lower = search.to_lowercase();
    push_replace_undo(window, state);
    let tab = state.current_tab();

    if tab.view_mode == ViewMode::ThreeWayText {
        let match_idx = tab.search_matches[tab.current_search_match as usize];
        // Replace directly in PaneBuffers (authoritative source)
        for buf_opt in [&tab.left_buffer, &tab.middle_buffer, &tab.right_buffer] {
            if let Some(buf) = buf_opt
                && let Some(row) = buf.model.row_data(match_idx)
                && !row.is_ghost
            {
                replace_pane_row(buf_opt, match_idx, |t| {
                    case_insensitive_replace(t, &search_lower, replacement)
                });
            }
        }
        mark_dirty(window, state);
        search_text(window, state, search);
        return;
    }

    let match_idx = tab.search_matches[tab.current_search_match as usize];

    // Replace text in PaneBuffers (authoritative source)
    let tab = state.current_tab();
    for buf_opt in [&tab.left_buffer, &tab.right_buffer] {
        replace_pane_row(buf_opt, match_idx, |t| {
            case_insensitive_replace(t, &search_lower, replacement)
        });
    }

    mark_dirty(window, state);

    search_text(window, state, search);
}

pub fn replace_all_text(
    window: &MainWindow,
    state: &mut AppState,
    search: &str,
    replacement: &str,
) {
    let tab = state.current_tab();
    if search.is_empty() || tab.search_matches.is_empty() {
        return;
    }

    let search_lower = search.to_lowercase();
    let matches = tab.search_matches.clone();
    push_replace_undo(window, state);
    let tab = state.current_tab();

    if tab.view_mode == ViewMode::ThreeWayText {
        // Replace directly in PaneBuffers (authoritative source)
        let tab = state.current_tab();
        for &match_idx in &matches {
            for buf_opt in [&tab.left_buffer, &tab.middle_buffer, &tab.right_buffer] {
                if let Some(buf) = buf_opt
                    && let Some(row) = buf.model.row_data(match_idx)
                    && !row.is_ghost
                {
                    replace_pane_row(buf_opt, match_idx, |t| {
                        case_insensitive_replace(t, &search_lower, replacement)
                    });
                }
            }
        }
    } else {
        // 2-way: replace directly in PaneBuffers
        let tab = state.current_tab();
        for &match_idx in &matches {
            for buf_opt in [&tab.left_buffer, &tab.right_buffer] {
                replace_pane_row(buf_opt, match_idx, |t| {
                    case_insensitive_replace(t, &search_lower, replacement)
                });
            }
        }
    }

    let count = matches.len();
    mark_dirty(window, state);

    search_text(window, state, search);
    window.set_status_text(SharedString::from(format!(
        "Replaced {} occurrences",
        count
    )));
}

/// 置換の前に、表示モードに合った undo スナップショットを積む。
fn push_replace_undo(window: &MainWindow, state: &mut AppState) {
    if state.current_tab().view_mode == ViewMode::ThreeWayText {
        push_undo_snapshot_3way(state);
    } else {
        push_undo_snapshot(state);
    }
    window.set_can_undo(true);
    window.set_can_redo(false);
}

fn case_insensitive_replace(text: &str, search_lower: &str, replacement: &str) -> String {
    let text_lower = text.to_lowercase();
    // 小文字化で長さが変わる文字 (İ など) があり、text_lower の位置は text に使えない。
    // 文字の境界ごとに (text_lower の位置, text の位置) を対応付ける。
    let mut bounds = Vec::with_capacity(text.len() + 1);
    let mut lower_pos = 0;
    for (pos, c) in text.char_indices() {
        bounds.push((lower_pos, pos));
        lower_pos += c.to_lowercase().map(char::len_utf8).sum::<usize>();
    }
    bounds.push((lower_pos, text.len()));
    let to_text = |pos: usize| {
        bounds
            .binary_search_by_key(&pos, |b| b.0)
            .ok()
            .map(|i| bounds[i].1)
    };

    let mut result = String::new();
    let mut last = 0;
    for (idx, _) in text_lower.match_indices(search_lower) {
        // 1 文字の一部だけに一致したものは、文字を割れないので置き換えない
        let (Some(start), Some(end)) = (to_text(idx), to_text(idx + search_lower.len())) else {
            continue;
        };
        result.push_str(&text[last..start]);
        result.push_str(replacement);
        last = end;
    }
    result.push_str(&text[last..]);
    result
}

pub fn navigate_search(window: &MainWindow, state: &mut AppState, forward: bool) {
    let tab = state.current_tab_mut();
    if tab.search_matches.is_empty() {
        return;
    }

    let new_index = if forward {
        if tab.current_search_match < tab.search_matches.len() as i32 - 1 {
            tab.current_search_match + 1
        } else {
            0
        }
    } else if tab.current_search_match > 0 {
        tab.current_search_match - 1
    } else {
        tab.search_matches.len() as i32 - 1
    };

    tab.current_search_match = new_index;
    let total = tab.search_matches.len();
    window.invoke_scroll_diff_to_row(tab.search_matches[new_index as usize] as i32);
    window.set_status_text(SharedString::from(format!(
        "Match {} of {}",
        new_index + 1,
        total
    )));
}

#[cfg(test)]
mod tests {
    use super::super::save_tests::open_pair;
    use super::*;

    fn left(state: &AppState) -> String {
        extract_real_lines(state.current_tab().left_buffer.as_ref().unwrap())
    }

    #[test]
    fn replace_can_be_undone_and_redone() {
        // What: 1 件の置換も全置換も、1 回の Undo で元に戻り、Redo でやり直せる (#97)。
        let (window, mut state, _) = open_pair("replace", "txt", "foo\n\tfoo\n", "foo\nbar\n");
        for all in [false, true] {
            search_text(&window, &mut state, "foo");
            if all {
                replace_all_text(&window, &mut state, "foo", "x");
            } else {
                replace_text(&window, &mut state, "foo", "x");
            }
            let replaced = left(&state);
            assert_ne!(replaced, "foo\n\tfoo\n");
            assert!(window.get_can_undo());
            undo(&window, &mut state);
            assert_eq!(left(&state), "foo\n\tfoo\n");
            redo(&window, &mut state);
            assert_eq!(left(&state), replaced);
            undo(&window, &mut state);
        }
    }

    #[test]
    fn replace_in_three_way_can_be_undone() {
        // What: 3-way の全置換を Undo すると、3 ペインとも元に戻る (#97)。
        let (window, mut state, dir) = open_pair("replace3", "txt", "foo\n", "foo\n");
        let base = dir.join("b.txt");
        fs::write(&base, "foo\n").unwrap();
        state.current_tab_mut().base_path = Some(base);
        run_three_way_diff(&window, &mut state);
        search_text(&window, &mut state, "foo");
        replace_all_text(&window, &mut state, "foo", "x");
        assert_eq!(left(&state), "x\n");
        undo(&window, &mut state);
        let tab = state.current_tab();
        for buf in [&tab.left_buffer, &tab.middle_buffer, &tab.right_buffer] {
            assert_eq!(extract_real_lines(buf.as_ref().unwrap()), "foo\n");
        }
    }

    #[test]
    fn replace_handles_chars_whose_lowercase_has_another_length() {
        // What: 小文字化で長さが変わる文字があっても、一致した部分だけを置き換える (#97)。
        let cases = [
            ("İfoo", "foo", "İx"),
            ("İİ日FOO本foo", "foo", "İİ日x本x"),
            ("ẞfoo", "foo", "ẞx"),
            ("aİb", "i̇", "axb"),
            // İ の一部だけに一致しても、文字を割らない
            ("İi", "i", "İx"),
            ("ΟΔΟΣ οδος", "οδος", "x x"),
        ];
        for (text, search, expected) in cases {
            assert_eq!(case_insensitive_replace(text, search, "x"), expected);
        }
    }
}
