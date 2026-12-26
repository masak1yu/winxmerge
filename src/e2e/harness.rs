use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, ElementQuery};
use slint::platform::{Key, WindowEvent};
use slint::{ComponentHandle, SharedString};

use crate::app::pane_buffer::extract_real_lines;
use crate::app::{AppState, TabState};
use crate::{MainWindow, cli, setup_app};

/// 起動済みのアプリと、テストごとの作業フォルダ。
pub struct App {
    pub window: MainWindow,
    pub state: Rc<RefCell<AppState>>,
    dir: PathBuf,
}

#[derive(Clone, Copy)]
pub enum Pane {
    Left,
    Base,
    Right,
}

impl App {
    /// `files` を作業フォルダに書き、`args` を付けて起動する。
    /// `args` のうち `files` の名前と同じものは、そのファイルのパスに置き換える。
    pub fn launch(name: &str, files: &[(&str, &str)], args: &[&str]) -> Self {
        i_slint_backend_testing::init_no_event_loop();
        let dir = std::env::temp_dir().join(format!("winxmerge-e2e-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, content) in files {
            std::fs::write(dir.join(file), content).unwrap();
        }

        let mut argv = vec!["winxmerge".to_string()];
        argv.extend(args.iter().map(|a| {
            if files.iter().any(|(file, _)| file == a) {
                dir.join(a).to_string_lossy().into_owned()
            } else {
                a.to_string()
            }
        }));
        let mut cli = cli::parse(&argv);
        let positional = std::mem::take(&mut cli.paths);

        let window = MainWindow::new().unwrap();
        let (state, _) = setup_app(
            &window,
            &cli,
            &positional,
            #[cfg(unix)]
            None,
        );
        window.show().unwrap();
        let app = Self { window, state, dir };
        app.settle();
        app
    }

    /// タイマーと変更通知を進め、画面が落ち着くまで待つ。
    pub fn settle(&self) {
        for _ in 0..5 {
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(50));
        }
    }

    /// 修飾キーを押しながらキーを打つ。
    pub fn press(&self, modifiers: &[Key], key: impl Into<SharedString>) {
        let key = key.into();
        let window = self.window.window();
        for m in modifiers {
            window.dispatch_event(WindowEvent::KeyPressed { text: (*m).into() });
        }
        window.dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text: key });
        for m in modifiers.iter().rev() {
            window.dispatch_event(WindowEvent::KeyReleased { text: (*m).into() });
        }
        self.settle();
    }

    /// 1 文字ずつ打ち込む。
    pub fn type_text(&self, text: &str) {
        for c in text.chars() {
            self.press(&[], c);
        }
    }

    /// ウィンドウを閉じる操作をする。
    pub fn request_close(&self) {
        self.window
            .window()
            .dispatch_event(WindowEvent::CloseRequested);
        self.settle();
    }

    /// 画面に出ている要素のうち、ラベルが `label` のものを押す。
    pub fn click_label(&self, label: &str) {
        let element = ElementHandle::find_by_accessible_label(&self.window, label)
            .find(|e| e.size().height > 0.0)
            .unwrap_or_else(|| panic!("ボタン「{label}」が見つからない"));
        self.click(&element);
    }

    pub fn click(&self, element: &ElementHandle) {
        let (pos, size) = (element.absolute_position(), element.size());
        let position =
            slint::LogicalPosition::new(pos.x + size.width / 2.0, pos.y + size.height / 2.0);
        let window = self.window.window();
        let button = slint::platform::PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        self.settle();
    }

    /// 本文が `text` の行（2-way / 3-way の編集欄）を押して、カーソルを置く。
    pub fn click_line(&self, pane: Pane, text: &str) {
        let three_way = self.tab(|t| t.middle_buffer.is_some());
        let id = if three_way {
            "ThreeWayLineRow::ti"
        } else {
            "DiffLineRow::ti"
        };
        let mut rows: Vec<_> = ElementQuery::from_root(&self.window)
            .match_id(id)
            .find_all()
            .into_iter()
            .filter(|e| e.accessible_value().as_deref() == Some(text))
            .collect();
        // 同じ本文の行は左のペインから順に並べる
        rows.sort_by(|a, b| a.absolute_position().x.total_cmp(&b.absolute_position().x));
        let width = self.window.window().size().to_logical(1.0).width;
        let panes = if three_way { 3.0 } else { 2.0 };
        let index = match pane {
            Pane::Left => 0.0,
            Pane::Base => 1.0,
            Pane::Right => panes - 1.0,
        };
        // ミニマップの分だけペインは少し左に寄るので、行の左端が入る範囲で選ぶ
        let row = rows
            .iter()
            .find(|e| (e.absolute_position().x / (width / panes)).floor() == index)
            .unwrap_or_else(|| panic!("行「{text}」が画面に無い"));
        self.click(row);
    }

    pub fn tab<R>(&self, f: impl FnOnce(&TabState) -> R) -> R {
        f(self.state.borrow().current_tab())
    }

    /// ペインの本文（ゴースト行を除く）。
    pub fn text(&self, pane: Pane) -> String {
        self.tab(|t| {
            let buffer = match pane {
                Pane::Left => &t.left_buffer,
                Pane::Base => &t.middle_buffer,
                Pane::Right => &t.right_buffer,
            };
            extract_real_lines(buffer.as_ref().expect("ペインが無い"))
        })
    }

    pub fn status(&self) -> String {
        self.window.get_status_text().to_string()
    }

    /// 作業フォルダのファイルの中身。
    pub fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap()
    }

    /// 外部のエディタが書き換えたことにする。
    pub fn write_file(&self, name: &str, content: &str) {
        std::fs::write(self.dir.join(name), content).unwrap();
    }

    /// 書き込みを失敗させるため、ファイルを同名のフォルダに置き換える。
    pub fn replace_with_directory(&self, name: &str) {
        let path = self.dir.join(name);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(path).unwrap();
    }

    /// ペインの行の編集欄を、画面の上から順に返す。
    pub fn rows(&self, pane: Pane) -> Vec<ElementHandle> {
        let three_way = self.tab(|t| t.middle_buffer.is_some());
        let (id, panes) = if three_way {
            ("ThreeWayLineRow::ti", 3.0)
        } else {
            ("DiffLineRow::ti", 2.0)
        };
        let width = self.window.window().size().to_logical(1.0).width;
        let index = match pane {
            Pane::Left => 0.0,
            Pane::Base => 1.0,
            Pane::Right => panes - 1.0,
        };
        let mut rows: Vec<_> = ElementQuery::from_root(&self.window)
            .match_id(id)
            .find_all()
            .into_iter()
            .filter(|e| (e.absolute_position().x / (width / panes)).floor() == index)
            .collect();
        rows.sort_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y));
        rows
    }

    /// 画面の `row` 行目（0 始まり、ゴースト行も数える）を押す。空の行を選ぶときに使う。
    pub fn click_row(&self, pane: Pane, row: usize) {
        self.click(&self.rows(pane)[row]);
    }

    /// 要素 id（`コンポーネント名::id`）で指定した要素を押す。
    pub fn click_id(&self, id: &str) {
        self.click_nth(id, 0);
    }

    /// カーソルを行末へ送る。macOS の Slint は End キーが効かないので矢印で送る。
    pub fn cursor_to_end(&self) {
        (0..40).for_each(|_| self.press(&[], Key::RightArrow));
    }

    /// カーソルを行頭へ送る。
    pub fn cursor_to_start(&self) {
        (0..40).for_each(|_| self.press(&[], Key::LeftArrow));
    }

    /// 画面に出ている要素のうち、id が `id`（"コンポーネント名::id"）のもの。
    pub fn elements(&self, id: &str) -> Vec<ElementHandle> {
        ElementQuery::from_root(&self.window)
            .match_id(id)
            .find_all()
            .into_iter()
            .filter(|e| e.size().height > 0.0)
            .collect()
    }

    /// id が `id` の `index` 番目の要素を押す。
    pub fn click_nth(&self, id: &str, index: usize) {
        let elements = self.elements(id);
        let element = elements
            .get(index)
            .unwrap_or_else(|| panic!("要素「{id}」の {index} 番目が無い"));
        self.click(element);
    }

    /// id が `id` の `index` 番目の要素を、横に `dx` だけドラッグする。
    pub fn drag_id(&self, id: &str, index: usize, dx: f32) {
        let element = &self.elements(id)[index];
        let (pos, size) = (element.absolute_position(), element.size());
        let start =
            slint::LogicalPosition::new(pos.x + size.width / 2.0, pos.y + size.height / 2.0);
        let end = slint::LogicalPosition::new(start.x + dx, start.y);
        let window = self.window.window();
        let button = slint::platform::PointerEventButton::Left;
        window.dispatch_event(WindowEvent::PointerMoved { position: start });
        window.dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button,
        });
        window.dispatch_event(WindowEvent::PointerMoved { position: end });
        window.dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button,
        });
        self.settle();
    }

    /// 作業フォルダのファイルのパス。
    pub fn path(&self, name: &str) -> String {
        self.dir.join(name).to_string_lossy().into_owned()
    }

    /// ウィンドウの中央でホイールを回す。負の `dy` で下へ進む。
    pub fn scroll(&self, dy: f32) {
        let window = self.window.window();
        let size = window.size().to_logical(1.0);
        window.dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(size.width / 2.0, size.height / 2.0),
            delta_x: 0.0,
            delta_y: dy,
        });
        self.settle();
    }

    /// 同じ設定ファイルと作業フォルダのまま、アプリを起動し直す。
    /// `files` は作業フォルダにあるファイル名。
    pub fn restart(&mut self, files: &[&str]) {
        let mut argv = vec!["winxmerge".to_string()];
        argv.extend(files.iter().map(|f| self.path(f)));
        let mut cli = cli::parse(&argv);
        let positional = std::mem::take(&mut cli.paths);

        // Platform はスレッドに 1 度しか設定できないので、launch は呼び直せない
        let window = MainWindow::new().unwrap();
        let (state, _) = setup_app(
            &window,
            &cli,
            &positional,
            #[cfg(unix)]
            None,
        );
        window.show().unwrap();
        self.window = window;
        self.state = state;
        self.settle();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
