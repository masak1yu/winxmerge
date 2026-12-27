//! macOS: 署名と公証を確認できる `.app` を、丸ごと入れ替える。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Blocker, CURRENT, run};

pub const APP_NAME: &str = "WinXMerge.app";
const BUNDLE_ID: &str = "io.github.masak1yu.winxmerge";
const TEAM_ID: &str = "3D5V7PNTDJ";

/// 実行ファイルのパスから、入れ替える `.app` を求める。
pub fn find_bundle(exe: &Path) -> Result<PathBuf, Blocker> {
    // 配布しているのは Apple シリコン用だけ
    if !cfg!(target_arch = "aarch64") {
        return Err(Blocker::Unsupported);
    }
    let bundle = exe
        .ancestors()
        .nth(3)
        .filter(|b| b.extension().is_some_and(|e| e == "app"))
        .filter(|b| exe.starts_with(b.join("Contents/MacOS")))
        .ok_or(Blocker::Unsupported)?;
    if bundle
        .components()
        .any(|c| c.as_os_str() == "AppTranslocation")
    {
        return Err(Blocker::TemporaryLocation);
    }
    Ok(bundle.to_path_buf())
}

/// zip クレートではなく ditto: 配布物を作ったのと同じ道具で、署名に必要な属性を保てる
pub fn unpack(archive: &Path, dir: &Path, _bundle: &Path) -> Result<PathBuf, String> {
    run(Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(archive)
        .arg(dir))?;
    Ok(dir.join(APP_NAME))
}

/// 自分たちが署名し、公証を受けた、`version` のアプリであることを確かめる。
pub fn verify_app(app: &Path, version: &str) -> Result<(), String> {
    let requirement = format!(
        "-R=anchor apple generic and identifier \"{BUNDLE_ID}\" \
         and certificate leaf[subject.OU] = \"{TEAM_ID}\" and notarized"
    );
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict", "--check-notarization"])
        .arg(requirement)
        .arg(app))?;
    let found = plist_value(app, "CFBundleShortVersionString")?;
    if found != version {
        return Err(format!("expected version {version}, found {found}"));
    }
    Ok(())
}

fn plist_value(app: &Path, key: &str) -> Result<String, String> {
    run(Command::new("/usr/bin/plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist")))
    .map(|out| out.trim().to_string())
}

/// 今のアプリを隣に退避し、新しい版を同じ場所に置く。置けなければ元に戻す。
pub fn swap(bundle: &Path, app: &Path) -> Result<(), String> {
    let backup = backup_path(bundle, CURRENT);
    if is_our_app(&backup) {
        fs::remove_dir_all(&backup).map_err(|e| e.to_string())?;
    }
    fs::rename(bundle, &backup).map_err(|e| e.to_string())?;
    if let Err(e) = fs::rename(app, bundle) {
        return Err(match fs::rename(&backup, bundle) {
            Ok(()) => e.to_string(),
            Err(_) => format!("{e}\nThe previous version is at {}", backup.display()),
        });
    }
    Ok(())
}

fn stem(bundle: &Path) -> String {
    bundle
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub fn backup_path(bundle: &Path, version: &str) -> PathBuf {
    bundle.with_file_name(format!("{} {version} (backup).app", stem(bundle)))
}

/// `name` が `bundle` の退避なら、その版の番号を返す。
pub fn backup_version<'a>(bundle: &Path, name: &'a str) -> Option<&'a str> {
    name.strip_prefix(&format!("{} ", stem(bundle)))?
        .strip_suffix(" (backup).app")
}

pub fn is_our_app(app: &Path) -> bool {
    app.is_dir() && plist_value(app, "CFBundleIdentifier").is_ok_and(|id| id == BUNDLE_ID)
}

/// このプロセスが終わるのを待って `bundle` を開く。
///
/// 先に開くと、macOS は起動中の古い版を前に出すだけで、新しい版を起動しない。
pub fn relaunch(bundle: &Path) -> io::Result<()> {
    Command::new("/bin/sh")
        .args([
            "-c",
            "i=0; while kill -0 \"$1\" 2>/dev/null && [ $i -lt 150 ]; do sleep 0.2; i=$((i+1)); done; exec /usr/bin/open \"$2\"",
            "sh",
        ])
        .arg(std::process::id().to_string())
        .arg(bundle)
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
pub mod tests {
    use super::super::tests::Dir;
    use super::*;

    /// 中身が `marker` の、それらしい `.app` を作る。
    pub fn fake_app(path: &Path, marker: &str) {
        fs::create_dir_all(path.join("Contents/MacOS")).unwrap();
        fs::write(path.join("Contents/MacOS/winxmerge"), marker).unwrap();
        fs::write(
            path.join("Contents/Info.plist"),
            format!(
                "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>\
                 <key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string>\
                 <key>CFBundleShortVersionString</key><string>{marker}</string>\
                 </dict></plist>"
            ),
        )
        .unwrap();
    }

    pub fn marker(app: &Path) -> String {
        fs::read_to_string(app.join("Contents/MacOS/winxmerge")).unwrap()
    }

    /// `app` を配布ファイルの形にまとめる。
    pub fn pack(app: &Path, archive: &Path) {
        run(Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(app)
            .arg(archive))
        .unwrap();
    }

    #[test]
    fn verification_rejects_an_app_we_did_not_sign() {
        // What: 識別子と版が合っていても、自分たちの署名が無いアプリは拒否する。
        let dir = Dir::new("unsigned");
        fake_app(&dir.bundle(), "9.0.0");
        assert!(verify_app(&dir.bundle(), "9.0.0").is_err());
    }

    #[test]
    fn a_folder_that_only_looks_like_a_backup_is_kept() {
        // What: 退避と同じ名前でも、このアプリでないものは片付けない。
        let dir = Dir::new("lookalike");
        fake_app(&dir.bundle(), "current");
        let other = backup_path(&dir.bundle(), "0.8.0");
        fs::create_dir(&other).unwrap();
        super::super::remove_leftovers_of(&dir.bundle(), "0.10.0");
        assert!(other.exists());
    }

    #[test]
    #[cfg(target_arch = "aarch64")]
    fn only_an_installed_app_can_be_updated() {
        // What: .app だけが対象。開発ビルドと、一時的な場所は理由を返す。
        let dir = Dir::new("where");
        let exe = dir.bundle().join("Contents/MacOS/winxmerge");
        assert_eq!(find_bundle(&exe), Ok(dir.bundle()));
        let blocked = |p: &str| find_bundle(Path::new(p)).unwrap_err();
        assert_eq!(blocked("/x/target/debug/winxmerge"), Blocker::Unsupported);
        assert_eq!(
            blocked(
                "/private/var/folders/a/AppTranslocation/b/d/WinXMerge.app/Contents/MacOS/winxmerge"
            ),
            Blocker::TemporaryLocation
        );
    }
}
