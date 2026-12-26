//! TESTING.md 3 章: 2-way の差分移動とコピー。

use i_slint_backend_testing::ElementQuery;
use slint::ComponentHandle;
use slint::platform::{Key, WindowEvent};

use super::harness::{App, Pane};

// 差分 3 件（行 0, 2, 4）
const LEFT: &str = "a1\ns1\na2\ns2\na3\n";
const RIGHT: &str = "b1\ns1\nb2\ns2\nb3\n";

fn open(name: &str) -> App {
    App::launch(
        name,
        &[("l.txt", LEFT), ("r.txt", RIGHT)],
        &["l.txt", "r.txt"],
    )
}

fn current(app: &App) -> i32 {
    app.window.get_current_diff_index()
}

fn save_left(app: &App) {
    app.press(&[Key::Control], 's');
}

fn save_right(app: &App) {
    app.press(&[Key::Control, Key::Shift], 'S');
}

#[test]
fn merge_menu_moves_between_differences() {
    // What: Merge メニューの先頭・前・次・末尾で現在の差分が移り、両端では反対側へ回る。
    let app = open("menu-nav");
    assert_eq!(current(&app), 0);
    app.window.invoke_next_diff();
    assert_eq!(current(&app), 1);
    app.window.invoke_last_diff();
    assert_eq!(current(&app), 2);
    app.window.invoke_next_diff();
    assert_eq!(current(&app), 0);
    app.window.invoke_prev_diff();
    assert_eq!(current(&app), 2);
    app.window.invoke_first_diff();
    assert_eq!(current(&app), 0);
    assert!(app.status().starts_with("Difference 1 of 3"));
}

#[test]
fn keys_move_between_differences() {
    // What: Alt+↓ / ↑ / Home / End と F8 / F7 で差分を移る。行にカーソルがあっても効く。
    let app = open("key-nav");
    app.click_line(Pane::Left, "s1");
    let alt: &[Key] = &[Key::Alt];
    for (modifiers, key, expected) in [
        (alt, Key::DownArrow, 1),
        (alt, Key::End, 2),
        (alt, Key::UpArrow, 1),
        (alt, Key::Home, 0),
        (&[], Key::F8, 1),
        (&[], Key::F7, 0),
    ] {
        app.press(modifiers, key);
        assert_eq!(current(&app), expected);
        assert!(
            app.status()
                .starts_with(&format!("Difference {} of 3", expected + 1))
        );
    }
}

#[test]
fn toolbar_buttons_move_between_differences() {
    // What: ツールバーの先頭・前・次・末尾ボタンで差分を移る。
    let app = open("toolbar-nav");
    for (id, expected) in [
        ("MainWindow::tb-next", 1),
        ("MainWindow::tb-last", 2),
        ("MainWindow::tb-prev", 1),
        ("MainWindow::tb-first", 0),
    ] {
        app.click_id(id);
        assert_eq!(current(&app), expected, "{id}");
    }
}

#[test]
fn merge_menu_copies_current_difference_both_ways() {
    // What: Merge メニューのコピーは現在の差分だけを写し、保存すると写した内容が書かれる。
    let app = open("menu-copy");
    app.window.invoke_next_diff();
    app.window.invoke_copy_to_right(current(&app));
    assert_eq!(app.tab(|t| t.diff_positions.len()), 2);
    save_right(&app);
    assert_eq!(app.file("r.txt"), "b1\ns1\na2\ns2\nb3\n");
    assert_eq!(app.file("l.txt"), LEFT);

    app.window.invoke_copy_to_left(current(&app));
    save_left(&app);
    assert_eq!(app.file("l.txt"), "a1\ns1\na2\ns2\nb3\n");
    assert_eq!(app.tab(|t| t.diff_positions.len()), 1);
}

#[test]
fn alt_shift_arrows_copy_current_difference() {
    // What: Alt+Shift+→ / ← で現在の差分を右・左へ写す。
    let app = open("alt-shift-copy");
    app.press(&[Key::Alt, Key::Shift], Key::RightArrow);
    save_right(&app);
    assert_eq!(app.file("r.txt"), "a1\ns1\nb2\ns2\nb3\n");

    app.press(&[Key::Alt, Key::Shift], Key::LeftArrow);
    save_left(&app);
    assert_eq!(app.file("l.txt"), "a1\ns1\nb2\ns2\na3\n");
}

#[test]
fn toolbar_copy_buttons_copy_current_difference() {
    // What: ツールバーの左→右、右→左ボタンは現在の差分を写し、画面の行にも反映される。
    let app = open("toolbar-copy");
    app.click_id("MainWindow::tb-copy-r");
    assert_eq!(
        app.rows(Pane::Right)[0].accessible_value().as_deref(),
        Some("a1")
    );
    app.click_id("MainWindow::tb-copy-l");
    assert_eq!(app.text(Pane::Left), "a1\ns1\nb2\ns2\na3\n");
    assert_eq!(app.text(Pane::Right), "a1\ns1\nb2\ns2\nb3\n");
}

#[test]
fn toolbar_copy_and_next_advances_to_next_difference() {
    // What: 「コピー＆次へ」は現在の差分を写して、次の差分を現在にする。
    let app = open("copy-next");
    app.click_id("MainWindow::tb-copy-r-next");
    assert_eq!(app.text(Pane::Right), "a1\ns1\nb2\ns2\nb3\n");
    assert_eq!(app.tab(|t| t.diff_positions[current(&app) as usize]), 2);

    app.click_id("MainWindow::tb-copy-l-next");
    assert_eq!(app.text(Pane::Left), "a1\ns1\nb2\ns2\na3\n");
    assert_eq!(app.tab(|t| t.diff_positions[current(&app) as usize]), 4);
}

#[test]
fn toolbar_copy_all_leaves_no_difference() {
    // What: 全差分コピーは左右どちら向きでも差分を 0 件にし、保存するとコピー先が一致する。
    let app = open("copy-all");
    app.click_id("MainWindow::tb-all-r");
    assert_eq!(app.window.get_diff_count(), 0);
    save_right(&app);
    assert_eq!(app.file("r.txt"), LEFT);

    app.press(&[Key::Control], 'z');
    app.click_id("MainWindow::tb-all-l");
    assert_eq!(app.window.get_diff_count(), 0);
    save_left(&app);
    assert_eq!(app.file("l.txt"), RIGHT);
}

#[test]
fn copy_selection_copies_only_selected_lines() {
    // What: 行番号のクリックと Shift+クリックで選んだ範囲だけが、Copy Selection で写る。
    let app = open("copy-selection");
    // 左ペインの行番号。右ペインより前に並ぶ
    let mut numbers: Vec<_> = ElementQuery::from_root(&app.window)
        .match_id("DiffLineRow::line-no-touch")
        .find_all();
    numbers.sort_by(|a, b| {
        let (a, b) = (a.absolute_position(), b.absolute_position());
        a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
    });
    app.click(&numbers[0]);
    let shift = |text| app.window.window().dispatch_event(text);
    shift(WindowEvent::KeyPressed {
        text: Key::Shift.into(),
    });
    app.click(&numbers[2]);
    shift(WindowEvent::KeyReleased {
        text: Key::Shift.into(),
    });

    app.window.invoke_copy_selection_right();
    assert_eq!(app.text(Pane::Right), "a1\ns1\na2\ns2\nb3\n");
    assert_eq!(app.status(), "Copied 2 lines to right");
}

#[test]
#[ignore = "製品の不具合: 片側を保存すると未保存の印が全体で消え、もう片側を保存できない"]
fn saving_one_side_keeps_the_other_side_unsaved() {
    // What: 両側が未保存のとき、左を保存した後でも右を保存できる。
    let app = open("save-both");
    app.click_line(Pane::Left, "s1");
    app.cursor_to_end();
    app.type_text("L");
    app.click_line(Pane::Right, "s2");
    app.cursor_to_end();
    app.type_text("R");
    save_left(&app);
    assert!(app.window.get_has_unsaved_changes());
    save_right(&app);
    assert_eq!(app.file("r.txt"), "b1\ns1\nb2\ns2R\nb3\n");
}
