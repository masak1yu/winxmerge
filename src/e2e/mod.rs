//! 画面の操作から結果までを、ウィンドウを開かずに通しで確かめるテスト。
//!
//! `src/app` の単体テストと違い、`setup_app` がつないだ本物の経路（キー、ボタン、
//! タイマー）を通す。`tests/` に置かないのは、アプリがバイナリで外から呼べないため。

mod edit;
#[cfg(target_os = "macos")]
mod finder;
mod harness;
mod options;
mod save;
mod search;
mod table;
mod tabs;
mod three_way;
mod two_way;
mod update;
#[cfg(unix)]
mod update_install;
