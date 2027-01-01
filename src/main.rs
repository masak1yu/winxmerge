#[cfg(not(target_arch = "wasm32"))]
mod app;
#[cfg(not(target_arch = "wasm32"))]
mod archive;
#[cfg(not(target_arch = "wasm32"))]
mod cli;
#[cfg(not(target_arch = "wasm32"))]
mod csv;
mod diff;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod e2e;
#[cfg(not(target_arch = "wasm32"))]
mod encoding;
#[cfg(not(target_arch = "wasm32"))]
mod excel;
#[cfg(not(target_arch = "wasm32"))]
mod export;
#[cfg(target_os = "macos")]
mod finder_extension;
mod highlight;
#[cfg(not(target_arch = "wasm32"))]
mod image_compare;
#[cfg(all(not(target_arch = "wasm32"), unix))]
mod ipc;
mod models;
#[cfg(unix)]
mod self_update;
#[cfg(not(target_arch = "wasm32"))]
mod settings;
#[cfg(not(target_arch = "wasm32"))]
mod update;

slint::include_modules!();

#[cfg(not(target_arch = "wasm32"))]
use std::cell::{Cell, RefCell};
#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::rc::Rc;

#[cfg(not(target_arch = "wasm32"))]
use crate::diff::engine::DiffAlgorithm;
#[cfg(not(target_arch = "wasm32"))]
use crate::encoding::encode_text;
#[cfg(not(target_arch = "wasm32"))]
use app::{
    AppState, ViewMode, add_tab, apply_options, apply_pending_diff_if_ready, check_files_changed,
    close_tab, collect_pending_saves, compare_clipboard_as_left, compare_clipboard_as_right,
    copy_all_diffs_to_left, copy_all_diffs_to_right, copy_all_text, copy_current_line_text,
    copy_left_and_next, copy_right_and_next, copy_selection_to_left, copy_selection_to_right,
    copy_to_left, copy_to_right, delete_line, discard_and_proceed, edit_line, export_all_comments,
    export_csv_report, export_folder_html_report, export_html_report, export_patch,
    export_xlsx_report, first_diff, folder_copy_to_left, folder_copy_to_right, folder_delete_item,
    force_close_tab, goto_diff, goto_line, has_native_file_dialog, insert_line_after, last_diff,
    navigate_bookmark, navigate_conflict, navigate_diff, navigate_diff_by_status, navigate_search,
    new_blank_table, new_blank_table_3way, new_blank_text, new_blank_text_3way, open_file_dialog,
    open_folder_dialog, open_folder_item, open_in_editor, open_project, open_releases_page,
    paste_clipboard_path_base, paste_clipboard_path_left, paste_clipboard_path_right,
    preview_folder_item, print_diff, recompare_as, redo, reorder_tab, replace_all_text,
    replace_text, rescan, resolve_all_use_left, resolve_all_use_right, resolve_conflict_use_left,
    resolve_conflict_use_right, resolve_use_left_and_next, resolve_use_right_and_next, run_diff,
    run_folder_compare, run_plugin, save_file, save_project, save_table_file, save_three_way_pane,
    search_text, select_diff, set_diff_comment, set_diff_filter, set_row_selection, sort_folder,
    start_compare, start_three_way_compare, start_update_check, switch_tab, three_way_delete_line,
    three_way_edit_line, three_way_insert_line_after, toggle_bookmark, toggle_ignore_case,
    toggle_ignore_whitespace, undo,
};
#[cfg(not(target_arch = "wasm32"))]
use slint::{Model, ModelRc, SharedString, VecModel};

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    // Parse CLI arguments early (before creating any UI) so --help, --version, --clear-history
    // and IPC client mode can exit without creating a MainWindow.
    let mut cli = cli::parse(&std::env::args().collect::<Vec<String>>());

    if cli.help {
        println!("{}", cli::USAGE);
        return;
    }

    // アプリ内の更新が、入れ替える前に新しい版をこれで確かめる（self_update/linux.rs）
    if cli.version {
        println!("winxmerge {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    // --clear-history: wipe session + recent files and exit
    if cli.clear_history {
        let mut s = settings::AppSettings::load();
        s.session = Vec::new();
        s.recent_files = Vec::new();
        s.save();
        println!("[winxmerge] comparison history cleared");
        return;
    }

    // 書き換えるのは Unix 専用の Finder 連携だけ
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut positional: Vec<String> = std::mem::take(&mut cli.paths);

    // Check for pending Finder Sync request (shared App Group container file).
    // If no CLI positional args, pick up paths from Finder extension.
    #[cfg(unix)]
    if positional.is_empty()
        && let Some(finder_paths) = ipc::check_finder_request()
    {
        positional = finder_paths;
    }

    // IPC client mode (Unix only): if we have file args and are NOT the server,
    // try to send to a running instance. If no server is running, fall through
    // to become the server ourselves and open the files directly.
    #[cfg(unix)]
    if !cli.server && positional.len() >= 2 {
        let copied = ipc::copy_to_temp(&positional);
        if ipc::try_send(&copied).is_ok() {
            return;
        }
        // No running instance — fall through to become the server with these files.
        // The positional args will be opened directly below.
    }

    let window = MainWindow::new().unwrap();
    #[cfg(target_os = "macos")]
    install_quit_guard(&window);

    // Server mode (--server) or no-args launch: start IPC listener (Unix only)
    #[cfg(unix)]
    let (ipc_tx, ipc_rx) = std::sync::mpsc::channel::<IpcMessage>();
    #[cfg(unix)]
    ipc::start_listener(ipc_tx);

    #[cfg_attr(not(unix), allow(unused_variables))]
    let (state, cli_exit_code) = setup_app(
        &window,
        &cli,
        &positional,
        #[cfg(unix)]
        Some(ipc_rx),
    );

    // 5 秒動けば起動できたとみなし、前の更新で退避した版を消す
    #[cfg(unix)]
    slint::Timer::single_shot(std::time::Duration::from_secs(5), || {
        std::thread::spawn(|| {
            let _updated = self_update::remove_leftovers();
            #[cfg(target_os = "macos")]
            if let Some(bundle) = _updated {
                finder_extension::restart_after_update(&bundle);
            }
        });
    });

    window.run().unwrap();
    #[cfg(unix)]
    ipc::cleanup();
    #[cfg(unix)]
    app::finish_update(&mut state.borrow_mut());
    if cli.enable_exit_code {
        std::process::exit(cli_exit_code.get());
    }
}

/// IPC で届く (元のパス, 一時コピーのパス) の組
#[cfg(all(not(target_arch = "wasm32"), unix))]
type IpcMessage = Vec<(String, String)>;

/// 設定と CLI の指定を反映し、画面のすべての操作を `state` につなぐ。
///
/// `ipc_rx` が None なら、他プロセスや Finder からの要求を受け取らない。
/// テストが、起動中のアプリ宛ての要求を横取りしないようにするため。
#[cfg(not(target_arch = "wasm32"))]
fn setup_app(
    window: &MainWindow,
    cli: &cli::CliArgs,
    positional: &[String],
    #[cfg(unix)] ipc_rx: Option<std::sync::mpsc::Receiver<IpcMessage>>,
) -> (Rc<RefCell<AppState>>, Rc<Cell<i32>>) {
    let state = Rc::new(RefCell::new(AppState::new()));
    let settings = Rc::new(RefCell::new(settings::AppSettings::load()));
    // browse_ctx: tracks which Browse action is pending when path picker dialog is shown
    // 1=open-left-file, 2=open-right-file, 3=open-left-folder, 4=open-right-folder, 5=browse-base
    // 11=direct-open-left, 12=direct-open-right, 13=direct-open-left-folder, 14=direct-open-right-folder
    let browse_ctx: Rc<Cell<i32>> = Rc::new(Cell::new(0));

    // Restore window size
    {
        let s = settings.borrow();
        let size = slint::LogicalSize::new(s.window_width, s.window_height);
        window.window().set_size(size);
    }

    // Apply loaded settings
    {
        let s = settings.borrow();
        window.set_ignore_whitespace(s.ignore_whitespace);
        window.set_opt_ignore_whitespace_all(s.ignore_whitespace_all);
        window.set_ignore_case(s.ignore_case);
        window.set_show_toolbar(s.show_toolbar);
        window.set_opt_ignore_blank_lines(s.ignore_blank_lines);
        window.set_opt_ignore_eol(s.ignore_eol);
        window.set_opt_detect_moved_lines(s.detect_moved_lines);
        window.set_opt_diff_algorithm(s.diff_algorithm);
        window.set_opt_show_line_numbers(s.show_line_numbers);
        window.set_opt_word_wrap(s.word_wrap);
        window.set_opt_syntax_highlighting(s.syntax_highlighting);
        window.set_opt_font_size(s.font_size as i32);
        window.set_opt_tab_width(s.tab_width);
        window.set_opt_enable_context_menu(s.enable_context_menu);
        let theme_index = if s.theme == "dark" { 1 } else { 0 };
        window.set_opt_theme(theme_index);
        window.invoke_set_theme(theme_index);
        let lang_index = if s.language == "ja" { 1 } else { 0 };
        window.set_opt_language(lang_index);
        let lang_code = if s.language == "ja" { "ja" } else { "" };
        if let Err(e) = slint::select_bundled_translation(lang_code) {
            eprintln!("Translation init error: {}", e);
        }
        // Load filter settings into UI
        window.set_opt_line_filters(SharedString::from(s.line_filters.join("|")));
        let sub_patterns: Vec<&str> = s
            .substitution_filters
            .iter()
            .map(|f| f.pattern.as_str())
            .collect();
        let sub_replacements: Vec<&str> = s
            .substitution_filters
            .iter()
            .map(|f| f.replacement.as_str())
            .collect();
        window.set_opt_substitution_patterns(SharedString::from(sub_patterns.join("|")));
        window.set_opt_substitution_replacements(SharedString::from(sub_replacements.join("|")));
        window.set_opt_auto_rescan(s.auto_rescan);
        window.set_opt_folder_exclude_patterns(SharedString::from(&s.folder_exclude_patterns));
        window.set_opt_folder_max_depth(s.folder_max_depth as i32);
        window.set_opt_folder_min_size(s.folder_min_size as i32);
        window.set_opt_folder_max_size(s.folder_max_size as i32);
        window.set_opt_folder_modified_after(SharedString::from(&s.folder_modified_after));
        window.set_opt_folder_modified_before(SharedString::from(&s.folder_modified_before));
        window.set_opt_folder_compare_method(s.folder_compare_method);
        window.set_show_location_pane(s.show_location_pane);
        window.set_show_word_diff(s.show_word_diff);
        window.set_show_detail_pane(s.show_detail_pane);
        window.set_opt_diff_only(s.diff_only);
        // Load plugin list as pipe-separated "name:command" pairs (for options dialog)
        let plugin_str: Vec<String> = s
            .plugins
            .iter()
            .map(|p| format!("{}:{}", p.name, p.command))
            .collect();
        window.set_plugin_list(SharedString::from(plugin_str.join("|")));
        // Build plugin model for dynamic menu
        let plugin_entries: Vec<PluginEntryData> = s
            .plugins
            .iter()
            .map(|p| PluginEntryData {
                name: SharedString::from(&p.name),
                command: SharedString::from(&p.command),
            })
            .collect();
        window.set_plugins(ModelRc::new(VecModel::from(plugin_entries)));

        let mut app = state.borrow_mut();
        let tab = app.current_tab_mut();
        tab.diff_options.ignore_whitespace = s.ignore_whitespace;
        tab.diff_options.ignore_whitespace_all = s.ignore_whitespace_all;
        tab.diff_options.ignore_case = s.ignore_case;
        tab.diff_options.ignore_blank_lines = s.ignore_blank_lines;
        tab.diff_options.ignore_eol = s.ignore_eol;
        tab.diff_options.detect_moved_lines = s.detect_moved_lines;
        tab.diff_options.algorithm = DiffAlgorithm::from_index(s.diff_algorithm);
        tab.diff_options.line_filters = s.line_filters.clone();
        tab.diff_options.substitution_filters = s
            .substitution_filters
            .iter()
            .map(|f| (f.pattern.clone(), f.replacement.clone()))
            .collect();
        app.folder_exclude_patterns = s
            .folder_exclude_patterns
            .split(';')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
    }

    // Load recent entries into UI
    sync_recent_entries(window, &settings.borrow());

    // Initialize tab list
    app::sync_tab_list(window, &state.borrow());

    // Apply CLI compare options to the initial tab, overriding the saved settings
    {
        let mut s = state.borrow_mut();
        let tab = s.current_tab_mut();
        if let Some(v) = cli.ignore_whitespace {
            tab.diff_options.ignore_whitespace = v;
        }
        if let Some(v) = cli.ignore_whitespace_all {
            tab.diff_options.ignore_whitespace_all = v;
        }
        if let Some(v) = cli.ignore_case {
            tab.diff_options.ignore_case = v;
        }
        if let Some(v) = cli.ignore_blank_lines {
            tab.diff_options.ignore_blank_lines = v;
        }
        if let Some(v) = cli.ignore_eol {
            tab.diff_options.ignore_eol = v;
        }
        // Pane header overrides (/dl /dm /dr) live on the tab so switching tabs drops them
        if let Some(ref t) = cli.left_title {
            tab.left_title_override = t.clone();
        }
        if let Some(ref t) = cli.base_title {
            tab.base_title_override = t.clone();
        }
        if let Some(ref t) = cli.right_title {
            tab.right_title_override = t.clone();
        }
        // Sync UI toggles so the options dialog shows what the CLI asked for
        drop(s);
        if let Some(v) = cli.ignore_whitespace {
            window.set_ignore_whitespace(v);
        }
        if let Some(v) = cli.ignore_whitespace_all {
            window.set_opt_ignore_whitespace_all(v);
        }
        if let Some(v) = cli.ignore_case {
            window.set_ignore_case(v);
        }
        if let Some(v) = cli.ignore_blank_lines {
            window.set_opt_ignore_blank_lines(v);
        }
        if let Some(v) = cli.ignore_eol {
            window.set_opt_ignore_eol(v);
        }
        if let Some(ref t) = cli.left_title {
            window.set_left_title_override(SharedString::from(t));
        }
        if let Some(ref t) = cli.base_title {
            window.set_base_title_override(SharedString::from(t));
        }
        if let Some(ref t) = cli.right_title {
            window.set_right_title_override(SharedString::from(t));
        }
        if let Some(m) = cli.folder_compare_method {
            window.set_opt_folder_compare_method(m as i32);
        }
    }

    // CLI automation (/l /x /xq /enableexitcode). The verdict is only known once the
    // compare finishes, and large files take the async path, so both the line jump and
    // the auto-close run from the polling timer instead of here.
    // ponytail: /x therefore flashes the window before closing. A second, run()-time
    // path for small files would double the logic to save one frame — not worth it.
    // /xq only differs from /x by suppressing a message box we never show.
    let cli_exit_code = Rc::new(Cell::new(0i32));
    let cli_startup_done = Rc::new(Cell::new(false));
    window.set_esc_closes(cli.esc_closes);
    let cli_goto_line = cli.goto_line;
    let cli_auto_close = cli.auto_close_identical;
    if positional.iter().any(|p| !std::path::Path::new(p).exists()) {
        cli_exit_code.set(2);
        cli_startup_done.set(true);
    }

    // Handle positional arguments (direct launch without IPC):
    //   winxmerge <left> <right>           — 2-way diff
    //   winxmerge <base> <left> <right>    — 3-way merge
    //   winxmerge <project.WinMerge>       — open a saved project file
    if positional.len() >= 3 {
        // 3-way merge
        let mut s = state.borrow_mut();
        start_three_way_compare(
            window,
            &mut s,
            &positional[0],
            &positional[1],
            &positional[2],
        );
        app::sync_tab_list(window, &s);
    } else if positional.len() >= 2 {
        // 2-way diff (folder compare when both paths are directories)
        let is_folder = std::path::Path::new(&positional[0]).is_dir()
            && std::path::Path::new(&positional[1]).is_dir();
        let mut s = state.borrow_mut();
        start_compare(
            window,
            &mut s,
            &positional[0],
            &positional[1],
            is_folder,
            cli.force_hex,
        );
        app::sync_tab_list(window, &s);
    } else if positional.len() == 1 && cli::is_project_path(&positional[0]) {
        // Project file: the only way to reopen a saved comparison, since sessions
        // are never restored across launches (see cli.rs USAGE / is_project_path).
        let mut s = state.borrow_mut();
        open_project(window, &mut s, std::path::Path::new(&positional[0]));
        app::sync_tab_list(window, &s);
    } else {
        // No CLI args / --server: start with blank screen, wait for IPC
    }

    // New blank text document
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_new_blank_text(move || {
            let window = window_weak.unwrap();
            new_blank_text(&window, &mut state.borrow_mut());
        });
    }

    // New blank 3-way text document
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_new_blank_text_3way(move || {
            let window = window_weak.unwrap();
            new_blank_text_3way(&window, &mut state.borrow_mut());
        });
    }

    // New blank table document
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_new_blank_table(move |file_type, delimiter, newline_in_quotes, quote_char| {
            let window = window_weak.unwrap();
            new_blank_table(
                &window,
                &mut state.borrow_mut(),
                file_type,
                &delimiter,
                newline_in_quotes,
                &quote_char,
            );
        });
    }

    // New blank table (3-pane)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_new_blank_table_3way(
            move |file_type, delimiter, newline_in_quotes, quote_char| {
                let window = window_weak.unwrap();
                new_blank_table_3way(
                    &window,
                    &mut state.borrow_mut(),
                    file_type,
                    &delimiter,
                    newline_in_quotes,
                    &quote_char,
                );
            },
        );
    }

    // Save and proceed (save-confirm dialog)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let browse_ctx = browse_ctx.clone();
        window.on_save_and_proceed(move |left_choice, right_choice| {
            let window = window_weak.unwrap();
            {
                let mut s = state.borrow_mut();
                let vm = s.current_tab().view_mode;
                let mut saved = true;
                if left_choice == 0 {
                    if vm.is_table_mode() {
                        saved &= save_table_file(&window, &mut s, 0);
                    } else if vm == ViewMode::ThreeWayText {
                        saved &= save_three_way_pane(&window, &mut s, 0);
                    } else {
                        saved &= save_file(&window, &mut s, true);
                    }
                }
                if right_choice == 0 {
                    if vm.is_table_mode() {
                        saved &= save_table_file(&window, &mut s, 2);
                    } else if vm == ViewMode::ThreeWayText {
                        saved &= save_three_way_pane(&window, &mut s, 2);
                    } else {
                        saved &= save_file(&window, &mut s, false);
                    }
                }
                // 保存できなかった編集を捨てて先へ進まない
                if !saved {
                    return;
                }
            }
            let ww = window.as_weak();
            let bc = browse_ctx.clone();
            discard_and_proceed(&window, &mut state.borrow_mut(), move |ctx, _title| {
                let w = ww.unwrap();
                let is_folder = ctx == 13 || ctx == 14;
                show_file_browser(&w, &bc, ctx, SharedString::from(""), is_folder);
            });
        });
    }

    // --- Tab management ---
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_new_tab(move || {
            let window = window_weak.unwrap();
            add_tab(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_close_tab(move |idx| {
            let window = window_weak.unwrap();
            close_tab(&window, &mut state.borrow_mut(), idx);
        });
    }

    // Tab close: save then close
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_tab_close_save(move || {
            let window = window_weak.unwrap();
            let idx = window.get_tab_close_target_index();
            window.set_show_tab_close_confirm(false);
            let mut s = state.borrow_mut();
            // Switch to target tab so save_file operates on it
            let prev_active = s.active_tab;
            s.active_tab = idx as usize;
            let vm = s.current_tab().view_mode;
            let mut saved = true;
            if vm.is_table_mode() {
                saved &= save_table_file(&window, &mut s, 0);
                if vm == ViewMode::CsvThreeWay {
                    saved &= save_table_file(&window, &mut s, 1);
                }
                saved &= save_table_file(&window, &mut s, 2);
            } else if vm == ViewMode::ThreeWayText {
                saved &= save_three_way_pane(&window, &mut s, 0);
                saved &= save_three_way_pane(&window, &mut s, 1);
                saved &= save_three_way_pane(&window, &mut s, 2);
            } else {
                saved &= save_file(&window, &mut s, true);
                saved &= save_file(&window, &mut s, false);
            }
            if !saved {
                // 保存できなかった編集があるので、閉じずにそのタブを見せる
                s.active_tab = prev_active;
                switch_tab(&window, &mut s, idx);
                return;
            }
            if let Some(tab) = s.tabs.get_mut(idx as usize) {
                tab.has_unsaved_changes = false;
            }
            s.active_tab = prev_active;
            force_close_tab(&window, &mut s, idx);
        });
    }

    // Tab close: discard and close
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_tab_close_discard(move || {
            let window = window_weak.unwrap();
            let idx = window.get_tab_close_target_index();
            window.set_show_tab_close_confirm(false);
            let mut s = state.borrow_mut();
            if let Some(tab) = s.tabs.get_mut(idx as usize) {
                tab.has_unsaved_changes = false;
            }
            force_close_tab(&window, &mut s, idx);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_switch_tab(move |idx| {
            let window = window_weak.unwrap();
            switch_tab(&window, &mut state.borrow_mut(), idx);
        });
    }

    // Helper: populate file browser listing from a directory path
    fn populate_file_browser(window: &MainWindow, dir: &std::path::Path) {
        let dir_str = dir.to_string_lossy();
        let display_dir = dir_str.trim_end_matches('/').to_string();
        window.set_file_browser_current_dir(SharedString::from(display_dir));
        window.set_file_browser_selected_index(-1);

        let mut dirs: Vec<String> = Vec::new();
        let mut files: Vec<String> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    dirs.push(name);
                } else {
                    files.push(name);
                }
            }
        }
        dirs.sort();
        files.sort();
        let entries: Vec<FileEntryData> = dirs
            .into_iter()
            .map(|n| FileEntryData {
                name: SharedString::from(n),
                is_dir: true,
            })
            .chain(files.into_iter().map(|n| FileEntryData {
                name: SharedString::from(n),
                is_dir: false,
            }))
            .collect();
        window.set_file_browser_entries(ModelRc::new(VecModel::from(entries)));
    }

    // Helper: show file browser as fallback when native dialog unavailable
    fn show_file_browser(
        window: &MainWindow,
        browse_ctx: &Cell<i32>,
        ctx: i32,
        current: SharedString,
        is_folder: bool,
    ) {
        browse_ctx.set(ctx);
        window.set_file_browser_ctx(ctx);
        window.set_file_browser_is_folder_mode(is_folder);
        let start = if current.is_empty() {
            dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/"))
        } else {
            let p = std::path::PathBuf::from(current.as_str());
            if p.is_dir() {
                p
            } else {
                p.parent().map(|x| x.to_path_buf()).unwrap_or_else(|| {
                    dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/"))
                })
            }
        };
        populate_file_browser(window, &start);
        window.set_file_browser_visible(true);
    }

    // --- File operations ---
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let browse_ctx = browse_ctx.clone();
        window.on_open_left_file(move || {
            let window = window_weak.unwrap();
            let is_folder = window.get_open_is_folder_mode();
            if is_folder {
                if let Some(path) = open_folder_dialog("Select left folder") {
                    window.set_open_left_path_input(SharedString::from(
                        path.to_string_lossy().to_string(),
                    ));
                    state.borrow_mut().current_tab_mut().left_folder = Some(path);
                } else if !has_native_file_dialog() {
                    show_file_browser(
                        &window,
                        &browse_ctx,
                        3,
                        window.get_open_left_path_input(),
                        true,
                    );
                }
            } else if let Some(path) = open_file_dialog("Select left file") {
                let path_str = path.to_string_lossy().to_string();
                window.set_open_left_path_input(SharedString::from(&path_str));
                window.set_left_path(SharedString::from(&path_str));
                {
                    let mut s = state.borrow_mut();
                    let tab = s.current_tab_mut();
                    tab.left_path = Some(path);
                    if tab.view_mode == ViewMode::Blank {
                        tab.view_mode = ViewMode::FileDiff;
                        window.set_view_mode(ViewMode::FileDiff.as_i32());
                    }
                }
            } else if !has_native_file_dialog() {
                show_file_browser(
                    &window,
                    &browse_ctx,
                    1,
                    window.get_open_left_path_input(),
                    false,
                );
            }
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let browse_ctx = browse_ctx.clone();
        window.on_open_right_file(move || {
            let window = window_weak.unwrap();
            let is_folder = window.get_open_is_folder_mode();
            if is_folder {
                if let Some(path) = open_folder_dialog("Select right folder") {
                    window.set_open_right_path_input(SharedString::from(
                        path.to_string_lossy().to_string(),
                    ));
                    state.borrow_mut().current_tab_mut().right_folder = Some(path);
                } else if !has_native_file_dialog() {
                    show_file_browser(
                        &window,
                        &browse_ctx,
                        4,
                        window.get_open_right_path_input(),
                        true,
                    );
                }
            } else if let Some(path) = open_file_dialog("Select right file") {
                let path_str = path.to_string_lossy().to_string();
                window.set_open_right_path_input(SharedString::from(&path_str));
                window.set_right_path(SharedString::from(&path_str));
                {
                    let mut s = state.borrow_mut();
                    let tab = s.current_tab_mut();
                    tab.right_path = Some(path);
                    if tab.view_mode == ViewMode::Blank {
                        tab.view_mode = ViewMode::FileDiff;
                        window.set_view_mode(ViewMode::FileDiff.as_i32());
                    }
                }
            } else if !has_native_file_dialog() {
                show_file_browser(
                    &window,
                    &browse_ctx,
                    2,
                    window.get_open_right_path_input(),
                    false,
                );
            }
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let browse_ctx = browse_ctx.clone();
        window.on_open_folder_left(move || {
            let window = window_weak.unwrap();
            if let Some(path) = open_folder_dialog("Select left folder") {
                window.set_open_left_path_input(SharedString::from(
                    path.to_string_lossy().to_string(),
                ));
                state.borrow_mut().current_tab_mut().left_folder = Some(path);
            } else if !has_native_file_dialog() {
                show_file_browser(
                    &window,
                    &browse_ctx,
                    3,
                    window.get_open_left_path_input(),
                    true,
                );
            }
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let browse_ctx = browse_ctx.clone();
        window.on_open_folder_right(move || {
            let window = window_weak.unwrap();
            if let Some(path) = open_folder_dialog("Select right folder") {
                window.set_open_right_path_input(SharedString::from(
                    path.to_string_lossy().to_string(),
                ));
                state.borrow_mut().current_tab_mut().right_folder = Some(path);
            } else if !has_native_file_dialog() {
                show_file_browser(
                    &window,
                    &browse_ctx,
                    4,
                    window.get_open_right_path_input(),
                    true,
                );
            }
        });
    }

    // Start compare (from open dialog)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let settings = settings.clone();
        window.on_start_compare(move |left, right, is_folder| {
            let window = window_weak.unwrap();
            let is_three_way = window.get_open_is_three_way();
            if is_three_way {
                let base = window.get_open_base_path_input().to_string();
                start_three_way_compare(&window, &mut state.borrow_mut(), &base, &left, &right);
            } else {
                start_compare(
                    &window,
                    &mut state.borrow_mut(),
                    &left,
                    &right,
                    is_folder,
                    false,
                );
            }
            let mut s = settings.borrow_mut();
            s.add_recent(&left, &right, is_folder);
            s.save();
            sync_recent_entries(&window, &s);
        });
    }

    // Discard unsaved and proceed
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let browse_ctx = browse_ctx.clone();
        window.on_discard_and_proceed(move || {
            let window = window_weak.unwrap();
            let ww = window.as_weak();
            let bc = browse_ctx.clone();
            discard_and_proceed(&window, &mut state.borrow_mut(), move |ctx, _title| {
                let w = ww.unwrap();
                let is_folder = ctx == 13 || ctx == 14;
                show_file_browser(&w, &bc, ctx, SharedString::from(""), is_folder);
            });
        });
    }

    // Folder item double click
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_folder_item_double_clicked(move |idx| {
            let window = window_weak.unwrap();
            open_folder_item(&window, &mut state.borrow_mut(), idx, false);
        });
    }

    // Folder context menu: Compare as Hex
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_folder_item_open_hex(move |idx| {
            let window = window_weak.unwrap();
            open_folder_item(&window, &mut state.borrow_mut(), idx, true);
        });
    }

    // Back to folder view
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_back_to_folder_view(move || {
            let window = window_weak.unwrap();
            let mut s = state.borrow_mut();
            let tab = s.current_tab_mut();
            tab.view_mode = ViewMode::FolderCompare;
            window.set_view_mode(ViewMode::FolderCompare.as_i32());
            if tab.is_virtual_folder {
                // Restore from cached data (no disk rescan)
                let data = tab.folder_item_data.clone();
                let summary = tab.folder_summary.clone();
                window.set_folder_items(slint::ModelRc::new(slint::VecModel::from(data)));
                window.set_folder_summary_text(slint::SharedString::from(&summary));
                window.set_has_folder_context(false);
            } else {
                run_folder_compare(&window, &mut s);
            }
        });
    }

    // Navigation
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_next_diff(move || {
            let window = window_weak.unwrap();
            navigate_diff(&window, &mut state.borrow_mut(), true);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_prev_diff(move || {
            let window = window_weak.unwrap();
            navigate_diff(&window, &mut state.borrow_mut(), false);
        });
    }

    // Status-filtered diff navigation
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_next_diff_status(move |status| {
            let window = window_weak.unwrap();
            navigate_diff_by_status(&window, &mut state.borrow_mut(), true, status);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_prev_diff_status(move |status| {
            let window = window_weak.unwrap();
            navigate_diff_by_status(&window, &mut state.borrow_mut(), false, status);
        });
    }

    // Merge
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_to_right(move |diff_index| {
            let window = window_weak.unwrap();
            copy_to_right(&window, &mut state.borrow_mut(), diff_index);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_to_left(move |diff_index| {
            let window = window_weak.unwrap();
            copy_to_left(&window, &mut state.borrow_mut(), diff_index);
        });
    }

    // Save
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_save_left(move || {
            let window = window_weak.unwrap();
            let mut s = state.borrow_mut();
            let vm = s.current_tab().view_mode;
            if vm.is_table_mode() {
                save_table_file(&window, &mut s, 0);
            } else if vm == ViewMode::ThreeWayText {
                save_three_way_pane(&window, &mut s, 0);
            } else {
                save_file(&window, &mut s, true);
            }
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_save_right(move || {
            let window = window_weak.unwrap();
            let mut s = state.borrow_mut();
            let vm = s.current_tab().view_mode;
            if vm.is_table_mode() {
                save_table_file(&window, &mut s, 2);
            } else if vm == ViewMode::ThreeWayText {
                save_three_way_pane(&window, &mut s, 2);
            } else {
                save_file(&window, &mut s, false);
            }
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_save_base(move || {
            let window = window_weak.unwrap();
            let mut s = state.borrow_mut();
            if s.current_tab().view_mode.is_table_mode() {
                save_table_file(&window, &mut s, 1);
            } else {
                save_three_way_pane(&window, &mut s, 1);
            }
        });
    }

    // Diff options
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let settings = settings.clone();
        window.on_toggle_ignore_whitespace(move || {
            let window = window_weak.unwrap();
            toggle_ignore_whitespace(&window, &mut state.borrow_mut());
            let mut s = settings.borrow_mut();
            s.ignore_whitespace = window.get_ignore_whitespace();
            s.save();
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let settings = settings.clone();
        window.on_toggle_ignore_case(move || {
            let window = window_weak.unwrap();
            toggle_ignore_case(&window, &mut state.borrow_mut());
            let mut s = settings.borrow_mut();
            s.ignore_case = window.get_ignore_case();
            s.save();
        });
    }

    // Search
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_search(move |query| {
            let window = window_weak.unwrap();
            search_text(&window, &mut state.borrow_mut(), &query);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_search_next(move || {
            let window = window_weak.unwrap();
            navigate_search(&window, &mut state.borrow_mut(), true);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_search_prev(move || {
            let window = window_weak.unwrap();
            navigate_search(&window, &mut state.borrow_mut(), false);
        });
    }

    // Replace
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_replace(move |search, replacement| {
            let window = window_weak.unwrap();
            replace_text(&window, &mut state.borrow_mut(), &search, &replacement);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_replace_all(move |search, replacement| {
            let window = window_weak.unwrap();
            replace_all_text(&window, &mut state.borrow_mut(), &search, &replacement);
        });
    }

    // Select diff (from line number click)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_select_diff(move |idx| {
            let window = window_weak.unwrap();
            select_diff(&window, &mut state.borrow_mut(), idx);
        });
    }

    // Undo/Redo
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_undo(move || {
            let window = window_weak.unwrap();
            undo(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_redo(move || {
            let window = window_weak.unwrap();
            redo(&window, &mut state.borrow_mut());
        });
    }

    // First/Last diff
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_first_diff(move || {
            let window = window_weak.unwrap();
            first_diff(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_last_diff(move || {
            let window = window_weak.unwrap();
            last_diff(&window, &mut state.borrow_mut());
        });
    }

    // Go to difference
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_goto_diff(move |number| {
            let window = window_weak.unwrap();
            goto_diff(&window, &mut state.borrow_mut(), number);
        });
    }

    // Go to line
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_goto_line(move |line_no| {
            let window = window_weak.unwrap();
            goto_line(&window, &state.borrow(), line_no);
        });
    }

    // Bookmarks
    {
        let state = state.clone();
        window.on_toggle_bookmark(move |line_index| {
            toggle_bookmark(&mut state.borrow_mut(), line_index);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_next_bookmark(move || {
            let window = window_weak.unwrap();
            navigate_bookmark(&window, &mut state.borrow_mut(), true);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_prev_bookmark(move || {
            let window = window_weak.unwrap();
            navigate_bookmark(&window, &mut state.borrow_mut(), false);
        });
    }

    // Folder file operations
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_folder_copy_to_right(move |idx| {
            let window = window_weak.unwrap();
            folder_copy_to_right(&window, &mut state.borrow_mut(), idx);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_folder_copy_to_left(move |idx| {
            let window = window_weak.unwrap();
            folder_copy_to_left(&window, &mut state.borrow_mut(), idx);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_folder_delete_item(move |idx| {
            let window = window_weak.unwrap();
            folder_delete_item(&window, &mut state.borrow_mut(), idx);
        });
    }

    // Folder sort
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_folder_sort(move |col| {
            let window = window_weak.unwrap();
            sort_folder(&window, &mut state.borrow_mut(), col);
        });
    }

    // Copy text to clipboard (from context menu)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_left_text(move || {
            let window = window_weak.unwrap();
            copy_current_line_text(&window, &state.borrow(), true);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_right_text(move || {
            let window = window_weak.unwrap();
            copy_current_line_text(&window, &state.borrow(), false);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_all_left(move || {
            let window = window_weak.unwrap();
            copy_all_text(&window, &state.borrow(), true);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_all_right(move || {
            let window = window_weak.unwrap();
            copy_all_text(&window, &state.borrow(), false);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_right_and_next(move || {
            let window = window_weak.unwrap();
            copy_right_and_next(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_left_and_next(move || {
            let window = window_weak.unwrap();
            copy_left_and_next(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_all_diffs_right(move || {
            let window = window_weak.unwrap();
            copy_all_diffs_to_right(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_all_diffs_left(move || {
            let window = window_weak.unwrap();
            copy_all_diffs_to_left(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_edit_left_line(move |idx, text| {
            let window = window_weak.unwrap();
            edit_line(&window, &mut state.borrow_mut(), idx, &text, true);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_edit_right_line(move |idx, text| {
            let window = window_weak.unwrap();
            edit_line(&window, &mut state.borrow_mut(), idx, &text, false);
        });
    }

    // Insert line after (Enter key in blank text editor)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_insert_line_after(move |idx, is_left, off| {
            let window = window_weak.unwrap();
            insert_line_after(&window, &mut state.borrow_mut(), idx, is_left, off);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_delete_line(move |idx, is_left| {
            let window = window_weak.unwrap();
            delete_line(&window, &mut state.borrow_mut(), idx, is_left);
        });
    }

    // Arrow key up/down: move focus to prev/next editable (non-ghost) row
    {
        let window_weak = window.as_weak();
        window.on_move_focus_up(move |line_index, is_left| {
            let window = window_weak.unwrap();
            let model = if is_left {
                window.get_left_lines()
            } else {
                window.get_right_lines()
            };
            if let Some(vec_model) = model.as_any().downcast_ref::<VecModel<PaneLineData>>() {
                let mut target = line_index - 1;
                while target >= 0 {
                    if let Some(r) = vec_model.row_data(target as usize)
                        && !r.is_ghost
                    {
                        break;
                    }
                    target -= 1;
                }
                if target >= 0 {
                    if is_left {
                        window.set_diff_edit_focus_row(target);
                    } else {
                        window.set_diff_edit_focus_right_row(target);
                    }
                }
            }
        });
    }

    {
        let window_weak = window.as_weak();
        window.on_move_focus_down(move |line_index, is_left| {
            let window = window_weak.unwrap();
            let model = if is_left {
                window.get_left_lines()
            } else {
                window.get_right_lines()
            };
            if let Some(vec_model) = model.as_any().downcast_ref::<VecModel<PaneLineData>>() {
                let count = vec_model.row_count() as i32;
                let mut target = line_index + 1;
                while target < count {
                    if let Some(r) = vec_model.row_data(target as usize)
                        && !r.is_ghost
                    {
                        break;
                    }
                    target += 1;
                }
                if target < count {
                    if is_left {
                        window.set_diff_edit_focus_row(target);
                    } else {
                        window.set_diff_edit_focus_right_row(target);
                    }
                }
            }
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_three_way_edit_line(move |row, text, pane| {
            let window = window_weak.unwrap();
            three_way_edit_line(&window, &mut state.borrow_mut(), row, text.as_str(), pane);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_three_way_insert_line_after(move |row, pane, off| {
            let window = window_weak.unwrap();
            three_way_insert_line_after(&window, &mut state.borrow_mut(), row, pane, off);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_three_way_delete_line(move |row, pane| {
            let window = window_weak.unwrap();
            three_way_delete_line(&window, &mut state.borrow_mut(), row, pane);
        });
    }

    {
        let window_weak = window.as_weak();
        window.on_three_way_move_focus_up(move |row, pane| {
            let window = window_weak.unwrap();
            let pane_model = match pane {
                0 => window.get_left_lines(),
                1 => window.get_middle_lines(),
                _ => window.get_right_lines(),
            };
            let mut target = row - 1;
            while target >= 0 {
                if let Some(r) = pane_model.row_data(target as usize)
                    && !r.is_ghost
                {
                    break;
                }
                target -= 1;
            }
            if target >= 0 {
                match pane {
                    0 => window.set_three_way_edit_focus_left_row(target),
                    1 => window.set_three_way_edit_focus_base_row(target),
                    _ => window.set_three_way_edit_focus_right_row(target),
                }
            }
        });
    }

    {
        let window_weak = window.as_weak();
        window.on_three_way_move_focus_down(move |row, pane| {
            let window = window_weak.unwrap();
            let pane_model = match pane {
                0 => window.get_left_lines(),
                1 => window.get_middle_lines(),
                _ => window.get_right_lines(),
            };
            let count = pane_model.row_count() as i32;
            let mut target = row + 1;
            while target < count {
                if let Some(r) = pane_model.row_data(target as usize)
                    && !r.is_ghost
                {
                    break;
                }
                target += 1;
            }
            if target < count {
                match pane {
                    0 => window.set_three_way_edit_focus_left_row(target),
                    1 => window.set_three_way_edit_focus_base_row(target),
                    _ => window.set_three_way_edit_focus_right_row(target),
                }
            }
        });
    }

    // Apply options
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let settings = settings.clone();
        window.on_apply_options(move || {
            let window = window_weak.unwrap();
            apply_options(&window, &mut state.borrow_mut(), &mut settings.borrow_mut());
        });
    }

    // Export HTML
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_export_html(move || {
            let window = window_weak.unwrap();
            export_html_report(&window, &state.borrow());
        });
    }

    // Export All Comments CSV
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_export_comments_csv(move || {
            let window = window_weak.unwrap();
            export_all_comments(&window, &state.borrow(), false);
        });
    }

    // Export All Comments JSON
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_export_comments_json(move || {
            let window = window_weak.unwrap();
            export_all_comments(&window, &state.borrow(), true);
        });
    }

    // Export Excel
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_export_xlsx(move || {
            let window = window_weak.unwrap();
            export_xlsx_report(&window, &state.borrow());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_export_patch(move || {
            let window = window_weak.unwrap();
            export_patch(&window, &state.borrow());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_print_diff(move || {
            let window = window_weak.unwrap();
            print_diff(&window, &state.borrow());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_export_csv(move || {
            let window = window_weak.unwrap();
            export_csv_report(&window, &state.borrow(), false);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_export_tsv(move || {
            let window = window_weak.unwrap();
            export_csv_report(&window, &state.borrow(), true);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_export_folder_html(move || {
            let window = window_weak.unwrap();
            export_folder_html_report(&window, &state.borrow());
        });
    }

    // Row selection (multi-line)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_row_shift_clicked(move |idx| {
            let window = window_weak.unwrap();
            set_row_selection(&window, &mut state.borrow_mut(), idx, true);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_row_clicked(move |idx| {
            let window = window_weak.unwrap();
            set_row_selection(&window, &mut state.borrow_mut(), idx, false);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_selection_right(move || {
            let window = window_weak.unwrap();
            copy_selection_to_right(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_copy_selection_left(move || {
            let window = window_weak.unwrap();
            copy_selection_to_left(&window, &mut state.borrow_mut());
        });
    }

    // Clipboard comparison
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_compare_clipboard_left(move || {
            let window = window_weak.unwrap();
            compare_clipboard_as_left(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_compare_clipboard_right(move || {
            let window = window_weak.unwrap();
            compare_clipboard_as_right(&window, &mut state.borrow_mut());
        });
    }

    // Tab reorder
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_tab_move_left(move |idx| {
            let window = window_weak.unwrap();
            let from = idx as usize;
            if from > 0 {
                reorder_tab(&window, &mut state.borrow_mut(), from, from - 1);
            }
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_tab_move_right(move |idx| {
            let window = window_weak.unwrap();
            let from = idx as usize;
            let to = from + 1;
            reorder_tab(&window, &mut state.borrow_mut(), from, to);
        });
    }

    // Browse base file (for 3-way)
    {
        let window_weak = window.as_weak();
        let browse_ctx = browse_ctx.clone();
        window.on_browse_base(move || {
            let window = window_weak.unwrap();
            if let Some(path) = open_file_dialog("Select base file") {
                window.set_open_base_path_input(SharedString::from(
                    path.to_string_lossy().to_string(),
                ));
            } else if !has_native_file_dialog() {
                show_file_browser(
                    &window,
                    &browse_ctx,
                    5,
                    window.get_open_base_path_input(),
                    false,
                );
            }
        });
    }

    // Open project file
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let browse_ctx = browse_ctx.clone();
        window.on_open_project(move || {
            let window = window_weak.unwrap();
            if let Some(path) = open_file_dialog("Open Project") {
                open_project(&window, &mut state.borrow_mut(), &path);
            } else if !has_native_file_dialog() {
                show_file_browser(&window, &browse_ctx, 20, SharedString::from(""), false);
            }
        });
    }

    // Save current tab as project file
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_save_project(move || {
            let window = window_weak.unwrap();
            save_project(&window, &mut state.borrow_mut());
        });
    }

    // File browser dialog callbacks
    {
        let window_weak = window.as_weak();
        window.on_file_browser_navigate(move |path| {
            let window = window_weak.unwrap();
            let p = std::path::PathBuf::from(path.as_str());
            if p.is_dir() {
                populate_file_browser(&window, &p);
            }
        });
    }

    {
        let window_weak = window.as_weak();
        window.on_file_browser_go_parent(move || {
            let window = window_weak.unwrap();
            let current = window.get_file_browser_current_dir().to_string();
            let p = std::path::PathBuf::from(&current);
            if let Some(parent) = p.parent() {
                populate_file_browser(&window, parent);
            }
        });
    }

    {
        let window_weak = window.as_weak();
        window.on_file_browser_cancelled(move || {
            window_weak.unwrap().set_file_browser_visible(false);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let browse_ctx = browse_ctx.clone();
        window.on_file_browser_confirmed(move |path| {
            let window = window_weak.unwrap();
            window.set_file_browser_visible(false);
            let path_str = path.to_string();
            if path_str.is_empty() {
                return;
            }
            // Normalize path (remove double slashes from string concat)
            let path_buf = std::path::PathBuf::from(&path_str);
            let normalized = SharedString::from(path_buf.to_string_lossy().to_string());
            let ctx = browse_ctx.get();
            browse_ctx.set(0);
            match ctx {
                1 => {
                    window.set_open_left_path_input(normalized.clone());
                    window.set_left_path(normalized);
                    let mut s = state.borrow_mut();
                    let tab = s.current_tab_mut();
                    tab.left_path = Some(path_buf);
                    if tab.view_mode == ViewMode::Blank {
                        tab.view_mode = ViewMode::FileDiff;
                        window.set_view_mode(ViewMode::FileDiff.as_i32());
                    }
                }
                2 => {
                    window.set_open_right_path_input(normalized.clone());
                    window.set_right_path(normalized);
                    let mut s = state.borrow_mut();
                    let tab = s.current_tab_mut();
                    tab.right_path = Some(path_buf);
                    if tab.view_mode == ViewMode::Blank {
                        tab.view_mode = ViewMode::FileDiff;
                        window.set_view_mode(ViewMode::FileDiff.as_i32());
                    }
                }
                3 => {
                    window.set_open_left_path_input(normalized);
                    state.borrow_mut().current_tab_mut().left_folder = Some(path_buf);
                }
                4 => {
                    window.set_open_right_path_input(normalized);
                    state.borrow_mut().current_tab_mut().right_folder = Some(path_buf);
                }
                5 => {
                    window.set_open_base_path_input(normalized);
                }
                11 => {
                    let mut s = state.borrow_mut();
                    s.current_tab_mut().left_path = Some(path_buf);
                    s.current_tab_mut().view_mode = ViewMode::FileDiff;
                    drop(s);
                    window.set_view_mode(ViewMode::FileDiff.as_i32());
                    run_diff(&window, &mut state.borrow_mut());
                }
                12 => {
                    let mut s = state.borrow_mut();
                    s.current_tab_mut().right_path = Some(path_buf);
                    s.current_tab_mut().view_mode = ViewMode::FileDiff;
                    drop(s);
                    window.set_view_mode(ViewMode::FileDiff.as_i32());
                    run_diff(&window, &mut state.borrow_mut());
                }
                13 => {
                    state.borrow_mut().current_tab_mut().left_folder = Some(path_buf);
                    run_folder_compare(&window, &mut state.borrow_mut());
                }
                14 => {
                    state.borrow_mut().current_tab_mut().right_folder = Some(path_buf);
                    run_folder_compare(&window, &mut state.borrow_mut());
                }
                20 => {
                    open_project(&window, &mut state.borrow_mut(), &path_buf);
                }
                _ => {}
            }
        });
    }

    // 3-way conflict navigation
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_next_conflict(move || {
            let window = window_weak.unwrap();
            navigate_conflict(&window, &mut state.borrow_mut(), true);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_prev_conflict(move || {
            let window = window_weak.unwrap();
            navigate_conflict(&window, &mut state.borrow_mut(), false);
        });
    }

    // 3-way conflict resolution
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_use_left(move |idx| {
            let window = window_weak.unwrap();
            resolve_conflict_use_left(&window, &mut state.borrow_mut(), idx);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_use_right(move |idx| {
            let window = window_weak.unwrap();
            resolve_conflict_use_right(&window, &mut state.borrow_mut(), idx);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_use_left_and_next(move || {
            let window = window_weak.unwrap();
            resolve_use_left_and_next(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_use_right_and_next(move || {
            let window = window_weak.unwrap();
            resolve_use_right_and_next(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_use_all_left(move || {
            let window = window_weak.unwrap();
            resolve_all_use_left(&window, &mut state.borrow_mut());
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_use_all_right(move || {
            let window = window_weak.unwrap();
            resolve_all_use_right(&window, &mut state.borrow_mut());
        });
    }

    // Open in external editor
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let settings = settings.clone();
        window.on_open_left_in_editor(move || {
            let window = window_weak.unwrap();
            let editor = settings.borrow().external_editor.clone();
            open_in_editor(&window, &state.borrow(), true, &editor);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let settings = settings.clone();
        window.on_open_right_in_editor(move || {
            let window = window_weak.unwrap();
            let editor = settings.borrow().external_editor.clone();
            open_in_editor(&window, &state.borrow(), false, &editor);
        });
    }

    // Plugin execution
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_run_plugin(move |command| {
            let window = window_weak.unwrap();
            run_plugin(&window, &state.borrow(), command.as_str());
        });
    }

    // Rescan
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_rescan(move || {
            let window = window_weak.unwrap();
            rescan(&window, &mut state.borrow_mut());
        });
    }

    // Recompare As Hex/Normal
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_recompare_as(move |hex| {
            let window = window_weak.unwrap();
            recompare_as(&window, &mut state.borrow_mut(), hex);
        });
    }

    // Auto-rescan timer
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_check_auto_rescan(move || {
            let window = window_weak.unwrap();
            if window.get_opt_auto_rescan() && check_files_changed(&state.borrow()) {
                rescan(&window, &mut state.borrow_mut());
            }
        });
    }

    // Set up auto-rescan timer (check every 2 seconds)
    {
        let window_weak = window.as_weak();
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(500),
            move || {
                if let Some(window) = window_weak.upgrade()
                    && window.get_opt_auto_rescan()
                {
                    window.invoke_check_auto_rescan();
                }
            },
        );
        // Keep timer alive by leaking it (it runs for the lifetime of the app)
        std::mem::forget(timer);
    }

    // Background diff result polling timer (100ms interval)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        #[cfg(unix)]
        let settings = settings.clone();
        let cli_exit_code = cli_exit_code.clone();
        let cli_startup_done = cli_startup_done.clone();

        // IPC accumulation buffer: (orig_left, temp_left, orig_right, temp_right)
        #[cfg(unix)]
        type IpcPair = (String, String, String, String);
        #[cfg(unix)]
        let ipc_buffer: Rc<RefCell<Vec<IpcPair>>> = Rc::new(RefCell::new(Vec::new()));
        #[cfg(unix)]
        let ipc_last_received: Rc<Cell<Option<std::time::Instant>>> = Rc::new(Cell::new(None));
        #[cfg(unix)]
        let ipc_buffer_clone = ipc_buffer.clone();
        #[cfg(unix)]
        let ipc_last_clone = ipc_last_received.clone();

        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(100),
            move || {
                if let Some(window) = window_weak.upgrade() {
                    apply_pending_diff_if_ready(&window, &mut state.borrow_mut());

                    // One-shot CLI startup action, once the initial compare has a verdict.
                    if !cli_startup_done.get() {
                        let verdict = {
                            let s = state.borrow();
                            let tab = s.current_tab();
                            if tab.is_computing {
                                None
                            } else {
                                tab.compare_identical
                            }
                        };
                        if let Some(identical) = verdict {
                            cli_startup_done.set(true);
                            cli_exit_code.set(if identical { 0 } else { 1 });
                            // PaneBuffers only exist now, so this is the earliest /l can work.
                            if let Some(n) = cli_goto_line {
                                goto_line(&window, &state.borrow(), n);
                            }
                            if cli_auto_close && identical {
                                let _ = slint::quit_event_loop();
                            }
                        }
                    }

                    // IPC: accumulate file pairs, then flush as virtual folder or single diff
                    #[cfg(unix)]
                    if let Some(ipc_rx) = &ipc_rx {
                        // Check for Finder Sync extension requests (shared file)
                        if let Some(finder_paths) = ipc::check_finder_request() {
                            let mut s = state.borrow_mut();
                            add_tab(&window, &mut s);
                            if finder_paths.len() >= 3 {
                                start_three_way_compare(
                                    &window,
                                    &mut s,
                                    &finder_paths[0],
                                    &finder_paths[1],
                                    &finder_paths[2],
                                );
                            } else if finder_paths.len() >= 2 {
                                {
                                    let tab = s.current_tab_mut();
                                    tab.left_path =
                                        Some(std::path::PathBuf::from(&finder_paths[0]));
                                    tab.right_path =
                                        Some(std::path::PathBuf::from(&finder_paths[1]));
                                    tab.view_mode = ViewMode::FileDiff;
                                }
                                window.set_view_mode(ViewMode::FileDiff.as_i32());
                                run_diff(&window, &mut s);
                            }
                            app::sync_tab_list(&window, &s);
                        }

                        // Phase 1: Drain incoming IPC messages into buffer
                        while let Ok(pairs) = ipc_rx.try_recv() {
                            if pairs.len() == 3 {
                                // 3-way merge: handle immediately (base, left, right)
                                let mut s = state.borrow_mut();
                                add_tab(&window, &mut s);
                                start_three_way_compare(
                                    &window,
                                    &mut s,
                                    &pairs[0].1, // temp_base
                                    &pairs[1].1, // temp_left
                                    &pairs[2].1, // temp_right
                                );
                                app::sync_tab_list(&window, &s);
                            } else if pairs.len() >= 2 {
                                let mut buf = ipc_buffer_clone.borrow_mut();
                                // pairs is Vec<(orig, temp)>, expected in left/right order
                                buf.push((
                                    pairs[0].0.clone(),
                                    pairs[0].1.clone(),
                                    pairs[1].0.clone(),
                                    pairs[1].1.clone(),
                                ));
                                ipc_last_clone.set(Some(std::time::Instant::now()));
                            }
                        }

                        // Phase 2: Flush if 500ms elapsed since last receive
                        if let Some(last) = ipc_last_clone.get()
                            && last.elapsed() >= std::time::Duration::from_millis(500)
                        {
                            let entries: Vec<(String, String, String, String)> =
                                ipc_buffer_clone.borrow_mut().drain(..).collect();
                            ipc_last_clone.set(None);

                            if !entries.is_empty() {
                                let mut s = state.borrow_mut();

                                if entries.len() == 1 {
                                    // Single pair: open as 2-way diff tab (existing behavior)
                                    let (_, temp_left, _, temp_right) = &entries[0];
                                    add_tab(&window, &mut s);
                                    {
                                        let tab = s.current_tab_mut();
                                        tab.left_path = Some(std::path::PathBuf::from(temp_left));
                                        tab.right_path = Some(std::path::PathBuf::from(temp_right));
                                        tab.view_mode = ViewMode::FileDiff;
                                    }
                                    window.set_view_mode(ViewMode::FileDiff.as_i32());
                                    run_diff(&window, &mut s);
                                    app::sync_tab_list(&window, &s);
                                } else {
                                    // Multiple pairs: build virtual folder comparison
                                    use crate::diff::folder::compare_file_contents;
                                    use crate::models::folder_item::FolderItem;

                                    // Check for existing virtual folder tab
                                    let existing_vf =
                                        s.tabs.iter().position(|t| t.is_virtual_folder);

                                    if let Some(idx) = existing_vf {
                                        app::switch_tab(&window, &mut s, idx as i32);
                                    } else {
                                        add_tab(&window, &mut s);
                                    }

                                    let items: Vec<FolderItem> = entries
                                        .iter()
                                        .map(|(orig_left, temp_left, orig_right, temp_right)| {
                                            let left_p = std::path::Path::new(temp_left);
                                            let right_p = std::path::Path::new(temp_right);
                                            let status = compare_file_contents(left_p, right_p);
                                            // Use orig_right as fallback when orig_left is /dev/null (new file)
                                            let display_path = if orig_left == "/dev/null" {
                                                orig_right
                                            } else {
                                                orig_left
                                            };
                                            let name = std::path::Path::new(display_path)
                                                .file_name()
                                                .map(|n| n.to_string_lossy().to_string())
                                                .unwrap_or_else(|| display_path.clone());
                                            let left_meta = std::fs::metadata(temp_left).ok();
                                            let right_meta = std::fs::metadata(temp_right).ok();
                                            FolderItem {
                                                relative_path: name,
                                                is_directory: false,
                                                status,
                                                left_path: Some(left_p.to_path_buf()),
                                                right_path: Some(right_p.to_path_buf()),
                                                left_size: left_meta.as_ref().map(|m| m.len()),
                                                right_size: right_meta.as_ref().map(|m| m.len()),
                                                left_modified: None,
                                                right_modified: None,
                                            }
                                        })
                                        .collect();

                                    if existing_vf.is_some() {
                                        // Append to existing virtual folder
                                        let tab = s.current_tab_mut();
                                        tab.folder_items.extend(items.clone());
                                    }

                                    let all_items = if existing_vf.is_some() {
                                        s.current_tab().folder_items.clone()
                                    } else {
                                        items
                                    };

                                    app::display_virtual_folder(&window, &mut s, all_items);
                                }

                                // Save first pair to recent
                                let (orig_left, _, orig_right, _) = &entries[0];
                                let mut ss = settings.borrow_mut();
                                ss.add_recent(orig_left, orig_right, false);
                                sync_recent_entries(&window, &ss);
                            }
                        }
                    }
                }
            },
        );
        std::mem::forget(timer);
    }

    // Open recent entry
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        let settings = settings.clone();
        window.on_open_recent(move |idx| {
            let window = window_weak.unwrap();
            let s = settings.borrow();
            if let Some(entry) = s.recent_files.get(idx as usize) {
                let left = entry.left_path.clone();
                let right = entry.right_path.clone();
                let is_folder = entry.is_folder;
                drop(s);
                start_compare(
                    &window,
                    &mut state.borrow_mut(),
                    &left,
                    &right,
                    is_folder,
                    false,
                );
            }
        });
    }

    // Diff block comments
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_diff_comment_changed(move |comment| {
            let window = window_weak.unwrap();
            set_diff_comment(&window, &mut state.borrow_mut(), comment.to_string());
        });
    }

    // Table sheet switching (Excel grid view)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_sheet_changed(move |sheet_name| {
            let window = window_weak.unwrap();
            crate::app::switch_excel_sheet(&window, &mut state.borrow_mut(), &sheet_name);
        });
    }

    // Table column resize
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_column_resized(move |col_idx, new_width| {
            let window = window_weak.unwrap();
            crate::app::resize_table_column(&window, &mut state.borrow_mut(), col_idx, new_width);
        });
    }

    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_cell_edited(move |row, col, pane, text| {
            let window = window_weak.unwrap();
            crate::app::table_cell_edit(&window, &mut state.borrow_mut(), row, col, pane, &text);
        });
    }

    // Table copy callbacks (view-mode 4/6)
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_copy_to_right(move |diff_index| {
            let window = window_weak.unwrap();
            crate::app::table_copy_to_right(&window, &mut state.borrow_mut(), diff_index);
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_copy_to_left(move |diff_index| {
            let window = window_weak.unwrap();
            crate::app::table_copy_to_left(&window, &mut state.borrow_mut(), diff_index);
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_copy_right_and_next(move || {
            let window = window_weak.unwrap();
            crate::app::table_copy_right_and_next(&window, &mut state.borrow_mut());
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_copy_left_and_next(move || {
            let window = window_weak.unwrap();
            crate::app::table_copy_left_and_next(&window, &mut state.borrow_mut());
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_copy_all_right(move || {
            let window = window_weak.unwrap();
            crate::app::table_copy_all_right(&window, &mut state.borrow_mut());
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_copy_all_left(move || {
            let window = window_weak.unwrap();
            crate::app::table_copy_all_left(&window, &mut state.borrow_mut());
        });
    }
    // 3-way table resolve callbacks
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_use_left(move |diff_index| {
            let window = window_weak.unwrap();
            crate::app::table_use_left(&window, &mut state.borrow_mut(), diff_index);
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_use_right(move |diff_index| {
            let window = window_weak.unwrap();
            crate::app::table_use_right(&window, &mut state.borrow_mut(), diff_index);
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_use_left_and_next(move || {
            let window = window_weak.unwrap();
            crate::app::table_use_left_and_next(&window, &mut state.borrow_mut());
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_use_right_and_next(move || {
            let window = window_weak.unwrap();
            crate::app::table_use_right_and_next(&window, &mut state.borrow_mut());
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_use_all_left(move || {
            let window = window_weak.unwrap();
            crate::app::table_use_all_left(&window, &mut state.borrow_mut());
        });
    }
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_table_use_all_right(move || {
            let window = window_weak.unwrap();
            crate::app::table_use_all_right(&window, &mut state.borrow_mut());
        });
    }

    // Diff status filter
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_diff_filter_changed(move |filter| {
            let window = window_weak.unwrap();
            set_diff_filter(&window, &mut state.borrow_mut(), filter);
        });
    }

    // Clipboard paste path
    {
        let window_weak = window.as_weak();
        window.on_paste_left_path(move || {
            paste_clipboard_path_left(&window_weak.unwrap());
        });
    }

    {
        let window_weak = window.as_weak();
        window.on_paste_right_path(move || {
            paste_clipboard_path_right(&window_weak.unwrap());
        });
    }

    {
        let window_weak = window.as_weak();
        window.on_paste_base_path(move || {
            paste_clipboard_path_base(&window_weak.unwrap());
        });
    }

    // Folder item preview
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_folder_item_preview(move |idx| {
            let window = window_weak.unwrap();
            preview_folder_item(&window, &state.borrow(), idx);
        });
    }

    // Image compare tolerance slider
    {
        let window_weak = window.as_weak();
        let state = state.clone();
        window.on_image_tolerance_changed(move |v| {
            let window = window_weak.unwrap();
            let mut s = state.borrow_mut();
            s.current_tab_mut().image_tolerance = v.round().clamp(0.0, 255.0) as u8;
            // ponytail: run_diff re-reads and re-decodes both images on every slider
            // release; cache decoded RGBA in TabState if large images feel slow.
            run_diff(&window, &mut s);
        });
    }

    // Keyboard shortcuts dialog close
    {
        let window_weak = window.as_weak();
        window.on_shortcuts_dialog_close(move || {
            window_weak.unwrap().set_show_shortcuts_dialog(false);
        });
    }

    // Update check (Help menu)
    {
        let timer = Rc::new(slint::Timer::default());
        window.set_app_version(env!("CARGO_PKG_VERSION").into());
        let window_weak = window.as_weak();
        let check_timer = timer.clone();
        #[cfg(unix)]
        let check_state = state.clone();
        window.on_check_updates(move || {
            start_update_check(
                &window_weak.unwrap(),
                &check_timer,
                #[cfg(unix)]
                &check_state,
            );
        });
        #[cfg(unix)]
        {
            let window_weak = window.as_weak();
            let timer = timer.clone();
            let state = state.clone();
            window.on_install_update(move || {
                app::start_update_install(&window_weak.unwrap(), &timer, &state);
            });
        }
        #[cfg(unix)]
        {
            let window_weak = window.as_weak();
            let state = state.clone();
            // 先に閉じる処理を呼ぶ: request-close は、普通の終了で更新しないよう印を消す
            window.on_restart_to_update(move || {
                window_weak.unwrap().invoke_request_close();
                state.borrow_mut().restart_to_update = true;
            });
        }
        #[cfg(unix)]
        let cancel_state = state.clone();
        window.on_cancel_update_check(move || {
            timer.stop();
            #[cfg(unix)]
            app::discard_update(&mut cancel_state.borrow_mut());
        });
        let window_weak = window.as_weak();
        window.on_open_releases_page(move || {
            open_releases_page(&window_weak.unwrap());
        });
    }

    // Finder extension (macOS): hint bar and Help menu dialog
    #[cfg(target_os = "macos")]
    {
        // ファイルを指定した起動（git difftool など）では、比較の邪魔になるので出さない
        let show_hint = positional.is_empty() && !settings.borrow().hide_finder_hint;
        // コールバックが持ち続ける。手放すと見直しが止まる
        let watch = app::start_finder_hint(window, show_hint);
        let settings_watch = watch.clone();
        window.on_open_finder_settings(move || {
            app::open_finder_settings();
            settings_watch.recheck();
        });
        let window_weak = window.as_weak();
        window.on_open_finder_dialog(move || {
            window_weak.unwrap().set_show_finder_dialog(true);
            watch.recheck();
        });
        let window_weak = window.as_weak();
        let settings = settings.clone();
        window.on_never_show_finder_hint(move || {
            window_weak.unwrap().set_show_finder_hint(false);
            let mut settings = settings.borrow_mut();
            settings.hide_finder_hint = true;
            settings.save();
        });
    }

    // Save window size/settings and session to disk
    let do_save_settings = {
        let settings = settings.clone();
        let state = state.clone();
        move |window: &MainWindow| {
            let size = window
                .window()
                .size()
                .to_logical(window.window().scale_factor());
            let mut s = settings.borrow_mut();
            s.window_width = size.width;
            s.window_height = size.height;
            s.show_toolbar = window.get_show_toolbar();
            s.show_location_pane = window.get_show_location_pane();
            s.show_word_diff = window.get_show_word_diff();
            s.show_detail_pane = window.get_show_detail_pane();
            s.diff_only = window.get_opt_diff_only();
            s.folder_max_depth = window.get_opt_folder_max_depth().max(0) as usize;
            s.folder_min_size = window.get_opt_folder_min_size().max(0) as u64;
            s.folder_max_size = window.get_opt_folder_max_size().max(0) as u64;
            s.folder_modified_after = window.get_opt_folder_modified_after().to_string();
            s.folder_modified_before = window.get_opt_folder_modified_before().to_string();
            let app = state.borrow();
            s.session = app
                .tabs
                .iter()
                .filter(|tab| tab.view_mode != ViewMode::Blank)
                .filter_map(|tab| {
                    let left = match tab.view_mode {
                        ViewMode::FolderCompare => tab
                            .left_folder
                            .as_ref()
                            .map(|p| p.to_string_lossy().to_string()),
                        _ => tab
                            .left_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().to_string()),
                    }?;
                    let right = match tab.view_mode {
                        ViewMode::FolderCompare => tab
                            .right_folder
                            .as_ref()
                            .map(|p| p.to_string_lossy().to_string()),
                        _ => tab
                            .right_path
                            .as_ref()
                            .map(|p| p.to_string_lossy().to_string()),
                    }?;
                    let base = tab
                        .base_path
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let diff_comments: Vec<settings::SessionComment> = tab
                        .diff_comments
                        .iter()
                        .map(|(&block_index, text)| settings::SessionComment {
                            block_index,
                            text: text.clone(),
                        })
                        .collect();
                    Some(settings::SessionEntry {
                        left_path: left,
                        right_path: right,
                        base_path: base,
                        left_encoding: tab.left_encoding.clone(),
                        right_encoding: tab.right_encoding.clone(),
                        left_eol: tab.left_eol_type.clone(),
                        right_eol: tab.right_eol_type.clone(),
                        tab_width: window.get_opt_tab_width(),
                        diff_only: false,
                        diff_status_filter: tab.diff_status_filter,
                        diff_comments,
                    })
                })
                .collect();
            s.save();
        }
    };

    // Close handler: check for unsaved changes before quitting
    {
        let state = state.clone();
        let window_weak = window.as_weak();
        let do_save = do_save_settings.clone();
        window.window().on_close_requested(move || {
            let window = window_weak.unwrap();
            #[cfg(unix)]
            {
                state.borrow_mut().restart_to_update = false;
            }
            let has_unsaved = state.borrow().tabs.iter().any(|t| t.has_unsaved_changes);
            if has_unsaved {
                window.set_show_quit_confirm(true);
                return slint::CloseRequestResponse::KeepWindowShown;
            }
            do_save(&window);
            slint::CloseRequestResponse::HideWindow
        });
    }

    // /e — Esc close. Mirrors on_close_requested; hide() would bypass the unsaved check.
    {
        let state = state.clone();
        let window_weak = window.as_weak();
        let do_save = do_save_settings.clone();
        window.on_request_close(move || {
            let window = window_weak.unwrap();
            #[cfg(unix)]
            {
                state.borrow_mut().restart_to_update = false;
            }
            if state.borrow().tabs.iter().any(|t| t.has_unsaved_changes) {
                window.set_show_quit_confirm(true);
                return;
            }
            do_save(&window);
            let _ = slint::quit_event_loop();
        });
    }

    // Pending save-as queue
    let pending_saves: Rc<RefCell<Vec<app::PendingSave>>> = Rc::new(RefCell::new(Vec::new()));

    // Helper: populate save-as dialog directory listing
    fn populate_save_as_browser(window: &MainWindow, dir: &std::path::Path) {
        let dir_str = dir.to_string_lossy();
        let display_dir = dir_str.trim_end_matches('/').to_string();
        window.set_save_as_dir(SharedString::from(display_dir));
        window.set_save_as_selected_index(-1);

        let mut dirs: Vec<String> = Vec::new();
        let mut files: Vec<String> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(dir) {
            for entry in rd.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    dirs.push(name);
                } else {
                    files.push(name);
                }
            }
        }
        dirs.sort();
        files.sort();
        let entries: Vec<FileEntryData> = dirs
            .into_iter()
            .map(|n| FileEntryData {
                name: SharedString::from(n),
                is_dir: true,
            })
            .chain(files.into_iter().map(|n| FileEntryData {
                name: SharedString::from(n),
                is_dir: false,
            }))
            .collect();
        window.set_save_as_entries(ModelRc::new(VecModel::from(entries)));
    }

    // Show the next pending save-as dialog, or quit if queue is empty
    let advance_pending = {
        let pending_saves = pending_saves.clone();
        let window_weak = window.as_weak();
        let do_save = do_save_settings.clone();
        Rc::new(move || {
            let window = window_weak.unwrap();
            if pending_saves.borrow().is_empty() {
                window.set_show_quit_confirm(false);
                window.set_show_save_as_dialog(false);
                do_save(&window);
                let _ = slint::quit_event_loop();
            } else {
                let (_, pane, _, _) = pending_saves.borrow()[0].clone();
                let title = match pane {
                    0 => "Save Left File As",
                    2 => "Save Middle File As",
                    _ => "Save Right File As",
                };
                window.set_save_as_title(SharedString::from(title));
                window.set_save_as_filename(SharedString::from(""));
                let start = std::env::current_dir().unwrap_or_else(|_| {
                    dirs::home_dir().unwrap_or_else(|| std::path::PathBuf::from("/"))
                });
                populate_save_as_browser(&window, &start);
                window.set_show_quit_confirm(false);
                window.set_show_save_as_dialog(true);
            }
        })
    };

    // Quit: save all unsaved files, using in-app dialog for pathless files
    {
        let state = state.clone();
        let window_weak = window.as_weak();
        let pending_saves = pending_saves.clone();
        let advance = advance_pending.clone();
        window.on_quit_save_all(move || {
            let window = window_weak.unwrap();
            let queue = collect_pending_saves(&window, &mut state.borrow_mut());
            // パスがあるのに未保存のまま残ったタブは、書き込みに失敗している。終了すると失われる
            let failed =
                state.borrow().tabs.iter().enumerate().any(|(i, t)| {
                    t.has_unsaved_changes && !queue.iter().any(|(tab, ..)| *tab == i)
                });
            if failed {
                window.set_show_quit_confirm(false);
                return;
            }
            *pending_saves.borrow_mut() = queue;
            advance();
        });
    }

    // Save As: user confirmed a path
    {
        let state = state.clone();
        let pending_saves = pending_saves.clone();
        let advance = advance_pending.clone();
        let window_weak = window.as_weak();
        window.on_save_as_confirmed(move |path_str| {
            let window = window_weak.unwrap();
            let path = std::path::PathBuf::from(path_str.as_str());
            if !path_str.is_empty()
                && let Some((tab_idx, pane, text, enc)) = {
                    let b = pending_saves.borrow();
                    b.first().cloned()
                }
            {
                let bytes = encode_text(&text, &enc);
                match fs::write(&path, &bytes) {
                    Ok(()) => {
                        let mut s = state.borrow_mut();
                        match pane {
                            0 => s.tabs[tab_idx].left_path = Some(path),
                            2 => s.tabs[tab_idx].base_path = Some(path),
                            _ => s.tabs[tab_idx].right_path = Some(path),
                        }
                        // Check if this tab is now fully saved (all sides have paths)
                        let all_saved = if s.tabs[tab_idx].view_mode == ViewMode::ThreeWayText {
                            s.tabs[tab_idx].left_path.is_some()
                                && s.tabs[tab_idx].base_path.is_some()
                                && s.tabs[tab_idx].right_path.is_some()
                        } else {
                            s.tabs[tab_idx].left_path.is_some()
                                && s.tabs[tab_idx].right_path.is_some()
                        };
                        if all_saved {
                            s.tabs[tab_idx].has_unsaved_changes = false;
                        }
                        let still_unsaved = s.tabs.iter().any(|t| t.has_unsaved_changes);
                        window.set_has_unsaved_changes(still_unsaved);
                    }
                    Err(e) => {
                        window.set_status_text(slint::SharedString::from(format!(
                            "Error saving {}: {}",
                            path.display(),
                            e
                        )));
                    }
                }
            }
            pending_saves.borrow_mut().remove(0);
            advance();
        });
    }

    // Save As: user cancelled → cancel quit entirely (WinMerge spec)
    {
        let pending_saves = pending_saves.clone();
        let window_weak = window.as_weak();
        window.on_save_as_cancelled(move || {
            let window = window_weak.unwrap();
            pending_saves.borrow_mut().clear();
            window.set_show_save_as_dialog(false);
            // Do NOT quit — user chose to cancel
        });
    }

    // Save As: navigate to directory
    {
        let window_weak = window.as_weak();
        window.on_save_as_navigate(move |path_str| {
            let window = window_weak.unwrap();
            let path = std::path::PathBuf::from(path_str.as_str());
            if path.is_dir() {
                populate_save_as_browser(&window, &path);
            }
        });
    }

    // Save As: go to parent directory
    {
        let window_weak = window.as_weak();
        window.on_save_as_go_parent(move || {
            let window = window_weak.unwrap();
            let current = window.get_save_as_dir();
            let current_path = std::path::PathBuf::from(current.as_str());
            if let Some(parent) = current_path.parent() {
                populate_save_as_browser(&window, parent);
            }
        });
    }

    // Quit: discard all changes and close
    {
        let state = state.clone();
        let window_weak = window.as_weak();
        let do_save = do_save_settings.clone();
        window.on_quit_discard_all(move || {
            let window = window_weak.unwrap();
            // Mark all tabs as clean so close won't re-prompt
            for tab in &mut state.borrow_mut().tabs {
                tab.has_unsaved_changes = false;
            }
            window.set_show_quit_confirm(false);
            do_save(&window);
            let _ = slint::quit_event_loop();
        });
    }

    (state, cli_exit_code)
}

/// App menu Quit and Cmd+Q send `terminate:` to NSApp, which never reaches winit's
/// CloseRequested (winit's delegate has no `applicationShouldTerminate:`), so the
/// unsaved-changes dialog was skipped. Route it through request_close instead.
#[cfg(target_os = "macos")]
fn install_quit_guard(window: &MainWindow) {
    use objc2::runtime::{AnyClass, AnyObject, Sel};
    use objc2::{class, ffi, msg_send, sel};

    thread_local! {
        static QUIT_WINDOW: std::cell::OnceCell<slint::Weak<MainWindow>> =
            const { std::cell::OnceCell::new() };
    }

    // ponytail: always cancels, so a logout/shutdown stops once even with nothing unsaved;
    // return NSTerminateLater and reply via replyToApplicationShouldTerminate: if that matters.
    extern "C" fn should_terminate(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        QUIT_WINDOW.with(|w| {
            if let Some(w) = w.get() {
                let _ = w.upgrade_in_event_loop(|w| w.invoke_request_close());
            }
        });
        0 // NSTerminateCancel
    }

    let _ = QUIT_WINDOW.with(|w| w.set(window.as_weak()));
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        let Some(delegate) = delegate.as_ref() else {
            return;
        };
        let imp = std::mem::transmute::<
            extern "C" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize,
            unsafe extern "C" fn(),
        >(should_terminate);
        ffi::class_addMethod(
            delegate.class() as *const AnyClass as *mut ffi::objc_class,
            sel!(applicationShouldTerminate:).as_ptr(),
            Some(imp),
            c"Q@:@".as_ptr(),
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn sync_recent_entries(window: &MainWindow, settings: &settings::AppSettings) {
    let entries: Vec<RecentEntryData> = settings
        .recent_files
        .iter()
        .map(|r| RecentEntryData {
            left_path: SharedString::from(&r.left_path),
            right_path: SharedString::from(&r.right_path),
            is_folder: r.is_folder,
        })
        .collect();
    window.set_recent_entries(ModelRc::new(VecModel::from(entries)));
}
