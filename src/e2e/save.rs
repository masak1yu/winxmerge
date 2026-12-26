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
