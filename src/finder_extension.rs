//! Finder の右クリックメニューを出す拡張の状態確認と、更新後の起動し直し（macOS のみ）。

use std::ffi::{CStr, OsStr, c_char, c_int, c_void};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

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

/// 更新直後は、拡張が二重に起動したり古い版が残ったりするので、1つに起動し直す。
pub fn restart_after_update(bundle: &Path) {
    let run = |program: &str, args: &[&OsStr]| {
        // 失敗しても右クリックの項目の話なので、アプリは止めない
        Command::new(program).args(args).output().map_or_else(
            |_| String::new(),
            |o| String::from_utf8_lossy(&o.stdout).into_owned(),
        )
    };
    restart(bundle, run, thread::sleep);
}

/// 終了から登録までを別プロセスにする: 途中でアプリを閉じても登録まで進み、項目が消えない。
/// 出力は捨てる: アプリが先に終わると書き込み先が無くなり、コマンドが途中で止まる。
const RESTART_SCRIPT: &str = r#"exec >/dev/null 2>&1; appex=$1; shift; /bin/kill "$@"; /bin/sleep 0.5; exec /usr/bin/pluginkit -a "$appex""#;

/// コマンドと待ち時間は、テストで差し替える。
fn restart(
    bundle: &Path,
    mut run: impl FnMut(&str, &[&OsStr]) -> String,
    mut wait: impl FnMut(Duration),
) {
    let appex = bundle.join("Contents").join(EXTENSION);
    let exe = appex.join("Contents/MacOS/WinXMergeFinderSync");
    // Why not -a: 他の利用者の拡張まで数えてしまう
    let ps = ["-xww", "-o", "pid=,comm="].map(OsStr::new);
    // 退避の削除による登録解除の通知と、こちらの登録を重ねない
    wait(Duration::from_secs(1));
    let pids = extension_pids(&run("/bin/ps", &ps), &exe);
    // 無ければ拡張が無効か、まだ動いていない
    if pids.is_empty() {
        return;
    }
    // Why not 1つだけ残す: 残るのが古い版のことがある
    // Why not `-e ignore` → `-e use`: プロセスが増えて悪化する
    let mut args = ["-c", RESTART_SCRIPT, "sh"].map(OsStr::new).to_vec();
    args.push(appex.as_os_str());
    args.extend(pids.iter().map(OsStr::new));
    run("/bin/sh", &args);
    // Why not すぐ再登録: 起動の途中に重ねると、二重起動を自分で招く
    for _ in 0..10 {
        wait(Duration::from_secs(1));
        if !extension_pids(&run("/bin/ps", &ps), &exe).is_empty() {
            return;
        }
    }
    // 起動しないままだと項目が消えるので、もう一度だけ登録する
    run("/usr/bin/pluginkit", &[OsStr::new("-a"), appex.as_os_str()]);
}

/// `ps -o pid=,comm=` の出力から、実行ファイルが `exe` と完全に一致する pid を集める。
fn extension_pids(output: &str, exe: &Path) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.trim_start().split_once(' '))
        .filter(|(pid, comm)| pid.parse::<u32>().is_ok() && Path::new(comm.trim_start()) == exe)
        .map(|(pid, _)| pid.to_string())
        .collect()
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

    const BUNDLE: &str = "/Apps (old)/Win X.app";
    const EXE: &str = "/Apps (old)/Win X.app/Contents/PlugIns/WinXMergeFinderSync.appex\
                       /Contents/MacOS/WinXMergeFinderSync";

    #[test]
    fn only_this_apps_extension_processes_are_picked() {
        // What: 空白や括弧を含むパスでも完全一致だけを拾う。別の場所の同名やアプリ本体は拾わない。
        let output = format!(
            "    1 /sbin/launchd\n\
             \x20 501 {EXE}\n\
             \x20 502 /Other{EXE}\n\
             \x20 503 {BUNDLE}/Contents/MacOS/winxmerge\n\
             \x20 504 {EXE} (old)\n\
             12345 {EXE}\n"
        );
        assert_eq!(extension_pids(&output, Path::new(EXE)), ["501", "12345"]);
        assert!(extension_pids("", Path::new(EXE)).is_empty());
    }

    /// `ps` が順に `listings` を返すとして、`ps` 以外に呼んだコマンドと待ちを記録する。
    /// コマンドは引数の区切りが分かる形にする。
    fn restart_log(listings: &[&str]) -> Vec<Vec<String>> {
        let log = std::cell::RefCell::new(Vec::new());
        let mut listings = listings.iter();
        restart(
            Path::new(BUNDLE),
            |program, args| {
                if program == "/bin/ps" {
                    assert_eq!(args, ["-xww", "-o", "pid=,comm="]);
                    return listings.next().unwrap().to_string();
                }
                let mut call = vec![program.to_string()];
                call.extend(args.iter().map(|a| a.to_string_lossy().into_owned()));
                log.borrow_mut().push(call);
                String::new()
            },
            |time| {
                log.borrow_mut()
                    .push(vec![format!("wait {}", time.as_millis())])
            },
        );
        assert!(listings.next().is_none());
        log.into_inner()
    }

    fn call(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| p.to_string()).collect()
    }

    fn running() -> String {
        format!("  7 {EXE}\n  8 {EXE}\n")
    }

    /// 待ち → 終了と登録、の後に `checks` 回調べるまでの記録。
    fn restarted(checks: usize) -> Vec<Vec<String>> {
        let appex = format!("{BUNDLE}/Contents/PlugIns/WinXMergeFinderSync.appex");
        let mut log = vec![
            call(&["wait 1000"]),
            call(&["/bin/sh", "-c", RESTART_SCRIPT, "sh", &appex, "7", "8"]),
        ];
        log.extend(vec![call(&["wait 1000"]); checks]);
        log
    }

    #[test]
    fn running_extensions_are_restarted_once() {
        // What: 全部の pid と、空白や括弧を含むパス(1つの引数)を渡し、すぐ起動すれば終わる。
        let running = running();
        assert_eq!(restart_log(&[&running, &running]), restarted(1));
    }

    #[test]
    fn a_slow_start_is_not_registered_again() {
        // What: 数秒後に起動した場合は、再登録しない。
        let running = running();
        assert_eq!(restart_log(&[&running, "", "", &running]), restarted(3));
    }

    #[test]
    fn an_extension_that_never_starts_is_registered_once_more() {
        // What: 10回調べても動いていなければ、1回だけ再登録する。
        let running = running();
        let mut listings = vec![""; 11];
        listings[0] = &running;
        let mut expected = restarted(10);
        expected.push(call(&[
            "/usr/bin/pluginkit",
            "-a",
            &format!("{BUNDLE}/Contents/PlugIns/WinXMergeFinderSync.appex"),
        ]));
        assert_eq!(restart_log(&listings), expected);
    }

    #[test]
    fn nothing_happens_without_a_running_extension() {
        // What: 拡張が動いていなければ、終了も登録もしない。
        assert_eq!(restart_log(&[""]), [call(&["wait 1000"])]);
    }

    #[test]
    fn macos_still_offers_the_settings_window() {
        // What: 使っている macOS の機能が、この OS にある。
        let class = controller().unwrap().metaclass();
        assert!(class.responds_to(objc2::sel!(showExtensionManagementInterface)));
    }
}
