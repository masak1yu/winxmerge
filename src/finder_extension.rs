//! Finder の右クリックメニューを出す拡張が、有効かどうかを調べる（macOS のみ）。

use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::Path;
use std::process::Command;

use objc2::msg_send;
use objc2::runtime::AnyClass;

/// 画面の `finder-extension` と同じ値。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// 拡張が入っていない（開発ビルドなど）か、調べられない
    Missing = 0,
    Enabled = 1,
    Disabled = 2,
    /// 入っているが、macOS にまだ登録されていない（入れた直後の最初の起動など）
    Unregistered = 3,
}

const EXTENSION_ID: &str = "io.github.masak1yu.winxmerge.FinderSync";
const EXTENSION: &str = "PlugIns/WinXMergeFinderSync.appex";
const FRAMEWORK: &CStr = c"/System/Library/Frameworks/FinderSync.framework/FinderSync";
const RTLD_LAZY: c_int = 1;

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
}

/// リンクせず実行時に読む: 拡張の無い開発ビルドでは使わないため。
fn controller() -> Option<&'static AnyClass> {
    if unsafe { dlopen(FRAMEWORK.as_ptr(), RTLD_LAZY) }.is_null() {
        return None;
    }
    AnyClass::get("FIFinderSyncController")
}

pub fn status() -> Status {
    let exe = std::env::current_exe().and_then(|exe| exe.canonicalize());
    if !exe.is_ok_and(|exe| has_extension(&exe)) {
        return Status::Missing;
    }
    // Why not FIFinderSyncController.isExtensionEnabled: 有効でも false を返す（macOS 26.7 で確認）
    Command::new("/usr/bin/pluginkit")
        .args(["-m", "-i", EXTENSION_ID])
        .output()
        .map_or(Status::Unregistered, |o| {
            parse_pluginkit(&String::from_utf8_lossy(&o.stdout))
        })
}

/// `pluginkit -m` の行頭は、有効なら `+`、無効にしたなら `-`、選んでいなければ空白。
fn parse_pluginkit(output: &str) -> Status {
    let mut lines = output
        .lines()
        .filter(|l| l.contains(EXTENSION_ID))
        .peekable();
    if lines.peek().is_none() {
        // 設定画面にも出ないので、登録されるまで案内しても有効にできない
        Status::Unregistered
    } else if lines.any(|l| l.starts_with('+')) {
        Status::Enabled
    } else {
        Status::Disabled
    }
}

/// `exe` が、拡張の入った `.app` の中にあるか。
fn has_extension(exe: &Path) -> bool {
    exe.ancestors()
        .nth(2)
        .is_some_and(|contents| contents.join(EXTENSION).is_dir())
}

/// macOS の、拡張を管理する画面を開く。
pub fn open_settings() {
    // Why not そのまま送る: 無いセレクタを送ると落ちる
    if let Some(class) = controller()
        && class
            .metaclass()
            .responds_to(objc2::sel!(showExtensionManagementInterface))
    {
        unsafe {
            let () = msg_send![class, showExtensionManagementInterface];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bundle_with_the_extension_has_it() {
        // What: 拡張の入った .app の中の実行ファイルだけを、拡張ありとみなす。
        let dir = std::env::temp_dir().join(format!("wxm-finder-{}", std::process::id()));
        let app = dir.join("WinXMerge.app/Contents");
        let exe = app.join("MacOS/winxmerge");
        assert!(!has_extension(&exe));
        std::fs::create_dir_all(app.join(EXTENSION)).unwrap();
        assert!(has_extension(&exe));
        assert!(!has_extension(&dir.join("target/debug/winxmerge")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_development_build_reports_missing() {
        // What: 拡張の無いビルドでは「無効」ではなく「なし」になり、案内を出さない。
        assert_eq!(status(), Status::Missing);
    }

    #[test]
    fn pluginkit_marks_are_read() {
        // What: 有効の印があるときだけ有効。印なしと - は無効、一覧に無ければ「未登録」。
        let line = |mark: &str| format!("{mark}    {EXTENSION_ID}(0.57.0)\n");
        assert_eq!(parse_pluginkit(&line("+")), Status::Enabled);
        assert_eq!(parse_pluginkit(&line(" ")), Status::Disabled);
        assert_eq!(parse_pluginkit(&line("-")), Status::Disabled);
        assert_eq!(parse_pluginkit(""), Status::Unregistered);
        let other = "+    com.example.FinderSync(1.0)\n";
        assert_eq!(parse_pluginkit(other), Status::Unregistered);
        assert_eq!(
            parse_pluginkit(&format!("{other}{}", line(" "))),
            Status::Disabled
        );
    }

    #[test]
    fn macos_still_offers_the_settings_window() {
        // What: 使っている macOS の機能が、この OS にある。
        let class = controller().unwrap().metaclass();
        assert!(class.responds_to(objc2::sel!(showExtensionManagementInterface)));
    }
}
