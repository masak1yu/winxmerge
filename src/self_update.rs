//! アプリ自身を新しい版に入れ替える（macOS のみ）。
//!
//! 照合がすべて済むまで、今のアプリには触れない。

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::update::{self, Package, parse_version};

const APP_NAME: &str = "WinXMerge.app";
const BUNDLE_ID: &str = "io.github.masak1yu.winxmerge";
const TEAM_ID: &str = "3D5V7PNTDJ";
const STAGING_PREFIX: &str = ".winxmerge-update-";
const STALE_STAGING: Duration = Duration::from_secs(24 * 60 * 60);
const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// アプリ内で更新できない理由。画面の `update-blocker` と同じ値。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocker {
    /// macOS が一時的な場所で動かしている（App Translocation）
    TemporaryLocation = 1,
    /// 置き場所に書き込めない
    NotWritable = 2,
    /// `.app` ではない、または配布ファイルが無い
    Unsupported = 3,
}

pub type Source = Box<dyn Read + Send>;
type Download = dyn Fn(&str) -> Result<Source, String> + Send + Sync;

/// 外の世界との境目。テストでは差し替える。
#[derive(Clone)]
pub struct Installer {
    pub bundle: Result<PathBuf, Blocker>,
    pub download: Arc<Download>,
    pub verify: fn(&Path, &str) -> Result<(), String>,
}

impl Installer {
    pub fn system() -> Self {
        Self {
            bundle: std::env::current_exe()
                .and_then(|exe| exe.canonicalize())
                .map_err(|_| Blocker::Unsupported)
                .and_then(|exe| updatable_bundle(&exe)),
            download: Arc::new(update::download),
            verify: verify_app,
        }
    }
}

/// 実行ファイルのパスから、入れ替えられる `.app` を求める。
fn updatable_bundle(exe: &Path) -> Result<PathBuf, Blocker> {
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
    // 権限の値からは ACL などを読み切れないので、実際に作って確かめる
    let parent = bundle.parent().ok_or(Blocker::Unsupported)?;
    Staging::create(parent).map_err(|_| Blocker::NotWritable)?;
    Ok(bundle.to_path_buf())
}

/// アプリの隣に作る作業フォルダ。同じボリュームなので rename で入れ替えられる。
struct Staging(PathBuf);

impl Staging {
    fn create(parent: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = parent.join(format!("{STAGING_PREFIX}{}-{n}", std::process::id()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 照合が済み、入れ替えるだけになった新しい版。捨てると作業フォルダも消える。
pub struct StagedUpdate {
    bundle: PathBuf,
    app: PathBuf,
    _staging: Staging,
}

/// ダウンロードと照合を行う。`received` に受け取ったバイト数を書く。
pub fn prepare(
    installer: &Installer,
    version: &str,
    package: &Package,
    received: &AtomicU64,
    cancel: &AtomicBool,
) -> Result<StagedUpdate, String> {
    let bundle = installer.bundle.clone().map_err(|b| format!("{b:?}"))?;
    let parent = bundle.parent().ok_or("no parent folder")?;
    let staging = Staging::create(parent).map_err(|e| e.to_string())?;

    let zip = staging.0.join("update.zip");
    let source = (installer.download)(version)?;
    let digest = save(source, &zip, package.size, received, cancel)?;
    if !digest.eq_ignore_ascii_case(&package.sha256) {
        return Err("SHA-256 mismatch".to_string());
    }

    // zip クレートではなく ditto: 配布物を作ったのと同じ道具で、署名に必要な属性を保てる
    let unpacked = staging.0.join("new");
    run(Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(&zip)
        .arg(&unpacked))?;
    let app = unpacked.join(APP_NAME);
    (installer.verify)(&app, version)?;
    let _ = fs::remove_file(&zip);
    Ok(StagedUpdate {
        bundle,
        app,
        _staging: staging,
    })
}

/// `source` を `path` に書き、SHA-256 を返す。
fn save(
    mut source: Source,
    path: &Path,
    size: u64,
    received: &AtomicU64,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let mut file = File::create(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("cancelled".to_string());
        }
        let n = source.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        total += n as u64;
        // 照合は最後なので、ここで止めないとディスクを使い切るまで書き続けうる
        if total > size {
            return Err("the download is larger than expected".to_string());
        }
        hasher.update(&buffer[..n]);
        file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        received.store(total, Ordering::Relaxed);
    }
    file.sync_all().map_err(|e| e.to_string())?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// 自分たちが署名し、公証を受けた、`version` のアプリであることを確かめる。
fn verify_app(app: &Path, version: &str) -> Result<(), String> {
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

fn run(command: &mut Command) -> Result<String, String> {
    let output = command.output().map_err(|e| e.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

impl StagedUpdate {
    pub fn bundle(&self) -> &Path {
        &self.bundle
    }

    /// 今のアプリを隣に退避し、新しい版を同じ場所に置く。置けなければ元に戻す。
    ///
    /// 退避した分は、新しい版が起動したときに `remove_leftovers` が消す。
    pub fn install(self) -> Result<(), String> {
        let backup = backup_path(&self.bundle, CURRENT);
        if is_our_app(&backup) {
            fs::remove_dir_all(&backup).map_err(|e| e.to_string())?;
        }
        fs::rename(&self.bundle, &backup).map_err(|e| e.to_string())?;
        if let Err(e) = fs::rename(&self.app, &self.bundle) {
            return Err(match fs::rename(&backup, &self.bundle) {
                Ok(()) => e.to_string(),
                Err(_) => format!("{e}\nThe previous version is at {}", backup.display()),
            });
        }
        Ok(())
    }
}

fn stem(bundle: &Path) -> String {
    bundle
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn backup_path(bundle: &Path, version: &str) -> PathBuf {
    bundle.with_file_name(format!("{} {version} (backup).app", stem(bundle)))
}

fn is_our_app(app: &Path) -> bool {
    app.is_dir() && plist_value(app, "CFBundleIdentifier").is_ok_and(|id| id == BUNDLE_ID)
}

/// 前の更新で退避した古い版と、途中で終わった作業フォルダを消す。起動できた後に呼ぶ。
pub fn remove_leftovers() {
    if let Ok(bundle) = Installer::system().bundle {
        remove_leftovers_of(&bundle, CURRENT);
    }
}

fn remove_leftovers_of(bundle: &Path, current: &str) {
    let Some(entries) = bundle.parent().and_then(|p| fs::read_dir(p).ok()) else {
        return;
    };
    let prefix = format!("{} ", stem(bundle));
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let older_backup = name
            .strip_prefix(&prefix)
            .and_then(|n| n.strip_suffix(" (backup).app"))
            .and_then(parse_version)
            .is_some_and(|v| Some(v) < parse_version(current));
        // 別のウィンドウが今ダウンロードしている分は消さない
        let stale_staging = name.starts_with(STAGING_PREFIX)
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > STALE_STAGING));
        if stale_staging || (older_backup && is_our_app(&entry.path())) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// このプロセスが終わるのを待って `bundle` を開く。
///
/// 先に開くと、macOS は起動中の古い版を前に出すだけで、新しい版を起動しない。
pub fn relaunch_after_exit(bundle: &Path) -> io::Result<()> {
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

    /// `marker` の版を入れた配布ファイルと、その正しい情報を作る。
    pub fn fake_release(dir: &Path, marker: &str) -> (Vec<u8>, Package) {
        let app = dir.join("release").join(APP_NAME);
        fake_app(&app, marker);
        let zip = dir.join("release.zip");
        run(Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&app)
            .arg(&zip))
        .unwrap();
        let bytes = fs::read(&zip).unwrap();
        let sha256 = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let size = bytes.len() as u64;
        (bytes, Package { size, sha256 })
    }

    pub fn installer(bundle: &Path, bytes: Vec<u8>) -> Installer {
        Installer {
            bundle: Ok(bundle.to_path_buf()),
            download: Arc::new(move |_| Ok(Box::new(io::Cursor::new(bytes.clone())))),
            verify: |_, _| Ok(()),
        }
    }

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("wxm-upd-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("Apps")).unwrap();
            Self(dir)
        }

        fn bundle(&self) -> PathBuf {
            self.0.join("Apps").join(APP_NAME)
        }

        /// アプリの隣にあるものの名前
        fn siblings(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(self.0.join("Apps"))
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn prepare_simple(i: &Installer, p: &Package) -> Result<StagedUpdate, String> {
        prepare(i, "9.0.0", p, &AtomicU64::new(0), &AtomicBool::new(false))
    }

    #[test]
    fn a_verified_update_replaces_the_app_and_keeps_a_backup() {
        // What: 入れ替えると同じ場所に新しい版が入り、古い版は隣に残る。作業フォルダは残らない。
        let dir = Dir::new("ok");
        fake_app(&dir.bundle(), "old");
        let (bytes, package) = fake_release(&dir.0, "new");
        let received = AtomicU64::new(0);
        let staged = prepare(
            &installer(&dir.bundle(), bytes),
            "9.0.0",
            &package,
            &received,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(received.into_inner(), package.size);
        assert_eq!(marker(&dir.bundle()), "old", "準備だけでは変わらない");
        staged.install().unwrap();
        assert_eq!(marker(&dir.bundle()), "new");
        assert_eq!(marker(&backup_path(&dir.bundle(), CURRENT)), "old");
        assert_eq!(dir.siblings().len(), 2);
    }

    #[test]
    fn a_rejected_download_leaves_everything_untouched() {
        // What: 照合に失敗、大きすぎる、途中で切れた、検証で拒否、中止のどれでも、今のアプリだけが残る。
        let dir = Dir::new("reject");
        fake_app(&dir.bundle(), "old");
        let (bytes, good) = fake_release(&dir.0, "new");
        let ok = installer(&dir.bundle(), bytes.clone());

        let wrong_hash = Package {
            sha256: "00".repeat(32),
            ..good.clone()
        };
        assert_eq!(
            prepare_simple(&ok, &wrong_hash).err().unwrap(),
            "SHA-256 mismatch"
        );

        let too_small = Package {
            size: good.size - 1,
            ..good.clone()
        };
        assert!(
            prepare_simple(&ok, &too_small)
                .err()
                .unwrap()
                .contains("larger")
        );

        let cut = installer(&dir.bundle(), bytes[..bytes.len() / 2].to_vec());
        assert_eq!(
            prepare_simple(&cut, &good).err().unwrap(),
            "SHA-256 mismatch"
        );

        let mut unsigned = ok.clone();
        unsigned.verify = |_, _| Err("bad signature".to_string());
        assert_eq!(
            prepare_simple(&unsigned, &good).err().unwrap(),
            "bad signature"
        );

        let cancelled = prepare(
            &ok,
            "9.0.0",
            &good,
            &AtomicU64::new(0),
            &AtomicBool::new(true),
        );
        assert_eq!(cancelled.err().unwrap(), "cancelled");

        assert_eq!(marker(&dir.bundle()), "old");
        assert_eq!(dir.siblings(), [APP_NAME]);
    }

    #[test]
    fn a_failed_swap_restores_the_old_app() {
        // What: 新しい版を置けなかったら、古い版が元の場所に戻る。
        let dir = Dir::new("rollback");
        fake_app(&dir.bundle(), "old");
        let (bytes, package) = fake_release(&dir.0, "new");
        let staged = prepare_simple(&installer(&dir.bundle(), bytes), &package).unwrap();
        fs::remove_dir_all(&staged.app).unwrap();
        assert!(staged.install().is_err());
        assert_eq!(marker(&dir.bundle()), "old");
        assert_eq!(dir.siblings(), [APP_NAME]);
    }

    #[test]
    fn verification_rejects_an_app_we_did_not_sign() {
        // What: 識別子と版が合っていても、自分たちの署名が無いアプリは拒否する。
        let dir = Dir::new("unsigned");
        fake_app(&dir.bundle(), "9.0.0");
        assert!(verify_app(&dir.bundle(), "9.0.0").is_err());
    }

    #[test]
    fn only_older_backups_of_this_app_are_removed() {
        // What: 起動後の片付けは、このアプリの古い退避だけを消す。利用者のものや新しい版は残す。
        let dir = Dir::new("leftovers");
        let apps = dir.0.join("Apps");
        fake_app(&dir.bundle(), "current");
        fake_app(&apps.join("WinXMerge 0.9.0 (backup).app"), "x");
        fake_app(&apps.join("WinXMerge 0.11.0 (backup).app"), "x");
        fake_app(&apps.join("WinXMerge mine (backup).app"), "x");
        fs::create_dir(apps.join("WinXMerge 0.8.0 (backup).app")).unwrap();
        fs::create_dir(apps.join(".winxmerge-update-1-0")).unwrap();
        remove_leftovers_of(&dir.bundle(), "0.10.0");
        assert_eq!(
            dir.siblings(),
            [
                ".winxmerge-update-1-0",
                "WinXMerge 0.11.0 (backup).app",
                "WinXMerge 0.8.0 (backup).app",
                "WinXMerge mine (backup).app",
                APP_NAME,
            ]
        );
    }

    #[test]
    #[cfg(target_arch = "aarch64")]
    fn only_a_writable_installed_app_can_be_updated() {
        // What: 書き込める場所の .app だけが対象。開発ビルド、一時的な場所、書き込めない場所は理由を返す。
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new("where");
        let exe = dir.bundle().join("Contents/MacOS/winxmerge");
        assert_eq!(updatable_bundle(&exe), Ok(dir.bundle()));
        assert_eq!(dir.siblings(), [""; 0], "調べた跡を残さない");
        let blocked = |p: &str| updatable_bundle(Path::new(p)).unwrap_err();
        assert_eq!(blocked("/x/target/debug/winxmerge"), Blocker::Unsupported);
        assert_eq!(
            blocked(
                "/private/var/folders/a/AppTranslocation/b/d/WinXMerge.app/Contents/MacOS/winxmerge"
            ),
            Blocker::TemporaryLocation
        );
        let apps = dir.0.join("Apps");
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o555)).unwrap();
        let result = updatable_bundle(&exe);
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(result, Err(Blocker::NotWritable));
    }
}
