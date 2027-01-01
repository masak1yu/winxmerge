//! アプリ自身を新しい版に入れ替える（macOS と Linux）。
//!
//! 対象の判定、展開、検証、入れ替えは OS ごとのモジュールが受け持つ。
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

#[cfg(not(target_os = "macos"))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(not(target_os = "macos"))]
use linux as platform;
#[cfg(target_os = "macos")]
use macos as platform;

pub use platform::relaunch;

const STAGING_PREFIX: &str = ".winxmerge-update-";
const STALE_STAGING: Duration = Duration::from_secs(24 * 60 * 60);
const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// アプリ内で更新できない理由。画面の `update-blocker` と同じ値。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocker {
    /// macOS が一時的な場所で動かしている（App Translocation）
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    TemporaryLocation = 1,
    /// 置き場所に書き込めない
    NotWritable = 2,
    /// 配布した形のアプリではない、または配布ファイルが無い
    Unsupported = 3,
}

pub type Source = Box<dyn Read + Send>;
type Download = dyn Fn(&str) -> Result<Source, String> + Send + Sync;

/// 外の世界との境目。テストでは差し替える。
#[derive(Clone)]
pub struct Installer {
    /// 入れ替える対象。macOS は `.app`、Linux は実行ファイル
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
            verify: platform::verify_app,
        }
    }
}

/// 実行ファイルのパスから、入れ替えられる対象を求める。
fn updatable_bundle(exe: &Path) -> Result<PathBuf, Blocker> {
    let bundle = platform::find_bundle(exe)?;
    // 権限の値からは ACL などを読み切れないので、実際に作って確かめる
    let parent = bundle.parent().ok_or(Blocker::Unsupported)?;
    Staging::create(parent).map_err(|_| Blocker::NotWritable)?;
    Ok(bundle)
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

    let archive = staging.0.join("archive");
    let source = (installer.download)(version)?;
    let digest = save(source, &archive, package.size, received, cancel)?;
    if !digest.eq_ignore_ascii_case(&package.sha256) {
        return Err("SHA-256 mismatch".to_string());
    }

    let app = platform::unpack(&archive, &staging.0.join("new"), &bundle)?;
    (installer.verify)(&app, version)?;
    let _ = fs::remove_file(&archive);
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

    /// 新しい版を今のアプリの場所に置く。置けなければ、元の版がそのまま残る。
    ///
    /// 隣に退避した元の版は、新しい版が起動したときに `remove_leftovers` が消す。
    pub fn install(self) -> Result<(), String> {
        platform::swap(&self.bundle, &self.app)
    }
}

/// 前の更新で退避した古い版と、途中で終わった作業フォルダを消す。起動できた後に呼ぶ。
///
/// 退避を消した（更新後の最初の起動）なら、今のアプリの場所を返す。
pub fn remove_leftovers() -> Option<PathBuf> {
    let bundle = Installer::system().bundle.ok()?;
    remove_leftovers_of(&bundle, CURRENT).then_some(bundle)
}

/// 古い版の退避を消したら `true`。作業フォルダだけなら `false`。
fn remove_leftovers_of(bundle: &Path, current: &str) -> bool {
    let Some(entries) = bundle.parent().and_then(|p| fs::read_dir(p).ok()) else {
        return false;
    };
    let mut removed_backup = false;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let older_backup = platform::backup_version(bundle, &name)
            .and_then(parse_version)
            .is_some_and(|v| Some(v) < parse_version(current));
        // 別のウィンドウが今ダウンロードしている分は消さない
        let stale_staging = name.starts_with(STAGING_PREFIX)
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > STALE_STAGING));
        let backup = older_backup && platform::is_our_app(&entry.path());
        if stale_staging || backup {
            let removed = remove(&entry.path()).is_ok();
            removed_backup |= backup && removed;
        }
    }
    removed_backup
}

fn remove(path: &Path) -> io::Result<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub use platform::APP_NAME;
    use platform::backup_path;
    use platform::tests::pack;
    pub use platform::tests::{fake_app, marker};

    /// `marker` の版を入れた配布ファイルと、その正しい情報を作る。
    pub fn fake_release(dir: &Path, marker: &str) -> (Vec<u8>, Package) {
        let app = dir.join("release").join(APP_NAME);
        fake_app(&app, marker);
        let archive = dir.join("archive");
        pack(&app, &archive);
        let bytes = fs::read(&archive).unwrap();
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

    pub struct Dir(pub PathBuf);

    impl Dir {
        pub fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("wxm-upd-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(dir.join("Apps")).unwrap();
            Self(dir)
        }

        pub fn bundle(&self) -> PathBuf {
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
        remove(&staged.app).unwrap();
        assert!(staged.install().is_err());
        assert_eq!(marker(&dir.bundle()), "old");
        assert_eq!(dir.siblings(), [APP_NAME]);
    }

    #[test]
    fn only_older_backups_of_this_app_are_removed() {
        // What: 起動後の片付けは、このアプリの古い退避だけを消す。利用者のものや新しい版は残す。
        let dir = Dir::new("leftovers");
        let bundle = dir.bundle();
        fake_app(&bundle, "current");
        let stale = backup_path(&bundle, "0.9.0");
        fake_app(&stale, "x");
        let kept = [
            bundle.clone(),
            backup_path(&bundle, "0.11.0"),
            backup_path(&bundle, "mine"),
        ];
        for app in &kept {
            fake_app(app, "x");
        }
        let downloading = bundle.with_file_name(".winxmerge-update-1-0");
        fs::create_dir(&downloading).unwrap();
        assert!(remove_leftovers_of(&bundle, "0.10.0"));
        assert!(!stale.exists());
        assert!(kept.iter().all(|app| app.exists()));
        assert!(downloading.exists());
        assert_eq!(dir.siblings().len(), 4);
    }

    #[test]
    fn removing_only_a_stale_folder_is_not_an_update() {
        // What: 古い作業フォルダを消しただけでは、更新後とはみなさない。
        let dir = Dir::new("stale");
        let bundle = dir.bundle();
        fake_app(&bundle, "current");
        let staging = bundle.with_file_name(".winxmerge-update-1-0");
        fs::create_dir(&staging).unwrap();
        let old = std::time::SystemTime::now() - STALE_STAGING * 2;
        File::open(&staging).unwrap().set_modified(old).unwrap();
        assert!(!remove_leftovers_of(&bundle, "0.10.0"));
        assert!(!staging.exists());
    }

    #[test]
    #[cfg(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64")
    ))]
    fn only_a_writable_folder_can_be_updated() {
        // What: 書き込めない場所では理由を返す。調べた跡は残さない。
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new("writable");
        fake_app(&dir.bundle(), "old");
        let exe = if cfg!(target_os = "macos") {
            dir.bundle().join("Contents/MacOS/winxmerge")
        } else {
            dir.bundle()
        };
        assert_eq!(updatable_bundle(&exe), Ok(dir.bundle()));
        assert_eq!(dir.siblings(), [APP_NAME]);
        let apps = dir.0.join("Apps");
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o555)).unwrap();
        let result = updatable_bundle(&exe);
        fs::set_permissions(&apps, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(result, Err(Blocker::NotWritable));
    }
}
