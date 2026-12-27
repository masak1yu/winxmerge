//! Linux: 実行ファイル 1 つを入れ替える。
//!
//! 配布ファイルに署名は無い。SHA-256 で分かるのは、GitHub にあるものと同じかどうかまで。

use std::fs::{self, File, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Blocker, CURRENT, run};

pub const APP_NAME: &str = "winxmerge";
const BACKUP_SUFFIX: &str = ".backup";

/// 入れ替える実行ファイルを求める。`exe` はリンクをたどった後のパス。
pub fn find_bundle(exe: &Path) -> Result<PathBuf, Blocker> {
    let distributed = cfg!(all(target_os = "linux", target_arch = "x86_64"));
    // cargo は出力フォルダに .cargo-lock を置く
    let cargo_output = exe.with_file_name(".cargo-lock").exists();
    let backup = exe.to_string_lossy().ends_with(BACKUP_SUFFIX);
    if !distributed || cargo_output || backup {
        return Err(Blocker::Unsupported);
    }
    Ok(exe.to_path_buf())
}

/// 実行ファイルだけを取り出し、今の実行ファイルと同じ権限にする。
pub fn unpack(archive: &Path, dir: &Path, bundle: &Path) -> Result<PathBuf, String> {
    let error = |e: io::Error| e.to_string();
    fs::create_dir(dir).map_err(error)?;
    run(Command::new("tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(dir)
        .arg(APP_NAME))?;
    let app = dir.join(APP_NAME);
    if !fs::symlink_metadata(&app).map_err(error)?.is_file() {
        return Err(format!("{APP_NAME} is not a regular file"));
    }
    let mode = fs::metadata(bundle).map_err(error)?.permissions().mode();
    fs::set_permissions(&app, Permissions::from_mode(mode & 0o777)).map_err(error)?;
    // 入れ替えた直後に電源が落ちても、中身の無いファイルが残らないようにする
    File::open(&app).and_then(|f| f.sync_all()).map_err(error)?;
    Ok(app)
}

/// この環境で起動でき、`version` を名乗ることを確かめる。
///
/// glibc が古くて動かない場合も、入れ替える前にここで分かる。
pub fn verify_app(app: &Path, version: &str) -> Result<(), String> {
    let found = run(Command::new(app).arg("--version"))?;
    let found = found.trim();
    if found != format!("{APP_NAME} {version}") {
        return Err(format!("expected version {version}, found {found}"));
    }
    Ok(())
}

/// 今の実行ファイルの写しを隣に残し、新しい版で上書きする。
///
/// 移動ではなく写し: 途中で止まっても、元の場所には必ず起動できる版がある。
pub fn swap(bundle: &Path, app: &Path) -> Result<(), String> {
    let backup = backup_path(bundle, CURRENT);
    let copy = app.with_extension("old");
    fs::copy(bundle, &copy).map_err(|e| e.to_string())?;
    fs::rename(&copy, &backup).map_err(|e| e.to_string())?;
    fs::rename(app, bundle).map_err(|e| {
        let _ = fs::remove_file(&backup);
        e.to_string()
    })
}

fn file_name(bundle: &Path) -> String {
    bundle
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub fn backup_path(bundle: &Path, version: &str) -> PathBuf {
    bundle.with_file_name(format!("{}-{version}{BACKUP_SUFFIX}", file_name(bundle)))
}

/// `name` が `bundle` の退避なら、その版の番号を返す。
pub fn backup_version<'a>(bundle: &Path, name: &'a str) -> Option<&'a str> {
    name.strip_prefix(&format!("{}-", file_name(bundle)))?
        .strip_suffix(BACKUP_SUFFIX)
}

pub fn is_our_app(app: &Path) -> bool {
    app.is_file()
}

pub fn relaunch(bundle: &Path) -> io::Result<()> {
    Command::new(bundle).spawn().map(|_| ())
}

#[cfg(test)]
pub mod tests {
    use super::super::tests::{Dir, fake_release};
    use super::*;

    /// `--version` に `marker` と答える実行ファイルを作る。
    pub fn fake_app(path: &Path, marker: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("#!/bin/sh\necho winxmerge {marker}\n")).unwrap();
        fs::set_permissions(path, Permissions::from_mode(0o755)).unwrap();
    }

    pub fn marker(app: &Path) -> String {
        let text = fs::read_to_string(app).unwrap();
        text.rsplit(' ').next().unwrap().trim().to_string()
    }

    /// `app` を配布ファイルの形にまとめる。
    pub fn pack(app: &Path, archive: &Path) {
        run(Command::new("tar")
            .arg("-czf")
            .arg(archive)
            .arg("-C")
            .arg(app.parent().unwrap())
            .arg(app.file_name().unwrap()))
        .unwrap();
    }

    fn unpacked(dir: &Dir, marker: &str) -> PathBuf {
        fake_release(&dir.0, marker);
        unpack(&dir.0.join("archive"), &dir.0.join("new"), &dir.bundle()).unwrap()
    }

    #[test]
    fn permissions_are_kept() {
        // What: 新しい版も退避も、今の実行ファイルと同じ権限になる。
        let dir = Dir::new("mode");
        fake_app(&dir.bundle(), "old");
        fs::set_permissions(dir.bundle(), Permissions::from_mode(0o750)).unwrap();
        let app = unpacked(&dir, "new");
        swap(&dir.bundle(), &app).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(marker(&dir.bundle()), "new");
        assert_eq!(mode(&dir.bundle()), 0o750);
        assert_eq!(mode(&backup_path(&dir.bundle(), CURRENT)), 0o750);
    }

    #[test]
    fn verification_runs_the_new_version() {
        // What: 起動できて版が合うものだけを通す。番号違いと、起動できないものは拒否する。
        let dir = Dir::new("verify");
        fake_app(&dir.bundle(), "old");
        let app = unpacked(&dir, "9.0.0");
        assert_eq!(verify_app(&app, "9.0.0"), Ok(()));
        let wrong = verify_app(&app, "9.0.1").unwrap_err();
        assert!(wrong.contains("expected version 9.0.1"), "{wrong}");
        fs::set_permissions(&app, Permissions::from_mode(0o644)).unwrap();
        assert!(verify_app(&app, "9.0.0").is_err());
    }

    #[test]
    fn an_archive_without_a_regular_executable_is_rejected() {
        // What: 中身が別の場所へのリンクなら使わない。
        let dir = Dir::new("link");
        fake_app(&dir.bundle(), "old");
        let release = dir.0.join("release");
        fs::create_dir(&release).unwrap();
        std::os::unix::fs::symlink("/bin/sh", release.join(APP_NAME)).unwrap();
        let archive = dir.0.join("archive");
        pack(&release.join(APP_NAME), &archive);
        assert!(unpack(&archive, &dir.0.join("new"), &dir.bundle()).is_err());
    }

    #[test]
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    fn only_an_installed_executable_can_be_updated() {
        // What: 置かれた実行ファイルが対象。退避した版と cargo の出力は対象にしない。
        let dir = Dir::new("where");
        let exe = dir.bundle();
        assert_eq!(find_bundle(&exe), Ok(exe.clone()));
        let backup = backup_path(&exe, "0.1.0");
        assert_eq!(find_bundle(&backup), Err(Blocker::Unsupported));
        fs::write(exe.with_file_name(".cargo-lock"), "").unwrap();
        assert_eq!(find_bundle(&exe), Err(Blocker::Unsupported));
        let this_test = std::env::current_exe().unwrap();
        let output = this_test
            .ancestors()
            .find(|dir| dir.join(".cargo-lock").exists())
            .expect("cargo の出力フォルダを見分けられない");
        assert_eq!(
            find_bundle(&output.join(APP_NAME)),
            Err(Blocker::Unsupported)
        );
    }

    #[test]
    fn relaunch_starts_the_executable_in_place() {
        // What: 入れ替えた場所の実行ファイルが起動する。
        let dir = Dir::new("relaunch");
        fake_app(&dir.bundle(), "old");
        let started = dir.0.join("started");
        let release = dir.0.join("release").join(APP_NAME);
        fs::create_dir(release.parent().unwrap()).unwrap();
        fs::write(
            &release,
            format!("#!/bin/sh\n: > '{}'\n", started.display()),
        )
        .unwrap();
        let archive = dir.0.join("archive");
        pack(&release, &archive);
        let app = unpack(&archive, &dir.0.join("new"), &dir.bundle()).unwrap();
        swap(&dir.bundle(), &app).unwrap();
        relaunch(&dir.bundle()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !started.exists() {
            assert!(std::time::Instant::now() < deadline, "起動していない");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    #[ignore = "GitHub からダウンロードする。手元で確かめるとき用"]
    fn the_published_release_can_be_prepared_and_swapped() {
        // What: 公開中の配布ファイルを、照合、展開、入れ替えまで通せる。
        use crate::update::{self, UpdateStatus};
        use std::sync::atomic::{AtomicBool, AtomicU64};
        let dir = Dir::new("real");
        fake_app(&dir.bundle(), "old");
        let Ok(UpdateStatus::Available {
            version, package, ..
        }) = update::check("0.0.1", update::fetch_latest)
        else {
            panic!("no release");
        };
        let mut installer = super::super::Installer::system();
        installer.bundle = Ok(dir.bundle());
        // v0.58.0 には --version が無いので、起動の確認は --help で代える
        installer.verify = |app, _| run(Command::new(app).arg("--help")).map(|_| ());
        let staged = super::super::prepare(
            &installer,
            &version,
            &package.unwrap(),
            &AtomicU64::new(0),
            &AtomicBool::new(false),
        )
        .unwrap();
        staged.install().unwrap();
        assert!(run(Command::new(dir.bundle()).arg("--help")).is_ok());
    }
}
