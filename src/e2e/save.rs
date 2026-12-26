use slint::platform::Key;

use super::harness::{App, Pane};

const LEFT: &str = "one\ntwo\nthree\n";
const RIGHT: &str = "one\nTWO\nthree\n";

fn open_text(name: &str) -> App {
    App::launch(
        name,
        &[("l.txt", LEFT), ("r.txt", RIGHT)],
        &["l.txt", "r.txt"],
    )
}

#[test]
fn typing_and_ctrl_s_saves_only_the_left_file() {
    // What: 左の行に打ち込んで Ctrl+S を押すと、左のファイルだけが変わる。
    let app = open_text("ctrl-s");
    app.click_line(Pane::Left, "one");
    app.press(&[], Key::End);
    app.type_text("!");
    app.press(&[Key::Control], 's');
    assert_eq!(app.file("l.txt"), "one!\ntwo\nthree\n");
    assert_eq!(app.file("r.txt"), RIGHT);
}

#[test]
fn quit_save_all_saves_edits() {
    // What: 編集後に閉じようとすると確認が出て、「保存」で書き込まれる。
    let app = open_text("quit-save");
    app.click_line(Pane::Right, "one");
    app.press(&[], Key::End);
    app.type_text("?");
    app.request_close();
    assert!(app.window.get_show_quit_confirm());
    app.click_label("Save(S)");
    assert_eq!(app.file("r.txt"), "one?\nTWO\nthree\n");
    assert_eq!(app.file("l.txt"), LEFT);
}

#[test]
fn closing_after_saving_one_side_still_asks() {
    // What: 両側を編集して左だけ保存した後に閉じると、右の編集のために確認が出る (#102)。
    let app = open_text("close-one-side");
    for pane in [Pane::Left, Pane::Right] {
        app.click_line(pane, "one");
        app.cursor_to_end();
        app.type_text("!");
    }
    app.press(&[Key::Control], 's');
    app.request_close();
    assert!(app.window.get_show_quit_confirm());
    app.click_label("Save(S)");
    assert_eq!(app.file("r.txt"), "one!\nTWO\nthree\n");
}

#[test]
fn saving_both_sides_clears_the_unsaved_mark() {
    // What: 末尾に改行の無いファイルでも、両側を保存すれば未保存の印が消える (#102)。
    let app = App::launch(
        "both-saved",
        &[("l.txt", "a\nb"), ("r.txt", "a\nc")],
        &["l.txt", "r.txt"],
    );
    app.click_line(Pane::Left, "a");
    app.type_text("!");
    app.press(&[Key::Control], 's');
    // 右は触っていないので、左の保存だけで未保存は無くなる
    assert!(!app.window.get_has_unsaved_changes());
}

#[test]
fn failed_save_all_does_not_quit() {
    // What: 「すべて保存」で書き込めなかったら、終了せずに未保存のまま残す (#102)。
    let app = open_text("save-fails");
    app.click_line(Pane::Left, "one");
    app.type_text("!");
    app.replace_with_directory("l.txt");
    app.request_close();
    app.click_label("Save(S)");
    assert!(app.window.get_has_unsaved_changes());
    assert!(!app.window.get_show_quit_confirm());
    assert!(app.status().starts_with("Error saving"));
}
