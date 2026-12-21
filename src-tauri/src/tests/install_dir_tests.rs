use crate::install_dir::{claim, clean, create, dir_in, install_in_private_dir, snapshot};
use std::cell::Cell;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

/// 테스트마다 새 폴더. 끝나면(실패해도) 지운다.
struct TempRoot(PathBuf);

impl TempRoot {
    fn new() -> Self {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "school_record_install_dir_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        TempRoot(dir)
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 폴더 링크. Windows는 관리자 권한이 필요 없는 정션을 만든다.
#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) {
    let out = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(out.status.success(), "정션을 만들지 못했다");
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) {
    std::os::unix::fs::symlink(target, link).unwrap();
}

fn clean_now(local: &Path) {
    clean(&snapshot(local), 1, Duration::ZERO, &AtomicBool::new(false));
}

#[test]
fn test_clean_empties_only_the_private_dir() {
    let root = TempRoot::new();
    let dir = create(&root.0).unwrap();
    fs::create_dir(dir.join("app-0.4.0-updater-abc")).unwrap();
    fs::write(dir.join("app-0.4.0-updater-abc/installer.exe"), b"x").unwrap();
    fs::write(dir.join("stray.exe"), b"x").unwrap();
    // 같은 앱 데이터 폴더의 WebView 데이터
    fs::create_dir(root.0.join("EBWebView")).unwrap();
    fs::write(root.0.join("EBWebView/recent"), b"keep").unwrap();

    clean_now(&root.0);

    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert_eq!(fs::read(root.0.join("EBWebView/recent")).unwrap(), b"keep");
}

#[test]
fn test_clean_removes_links_but_not_their_targets() {
    let root = TempRoot::new();
    let dir = create(&root.0).unwrap();
    let outside = root.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("file"), b"keep").unwrap();
    link_dir(&outside, &dir.join("link"));
    // 지울 폴더 안쪽에 든 링크도 따라가지 않아야 한다.
    fs::create_dir(dir.join("nested")).unwrap();
    link_dir(&outside, &dir.join("nested").join("link"));

    clean_now(&root.0);

    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert_eq!(fs::read(outside.join("file")).unwrap(), b"keep");
}

#[test]
fn test_linked_private_dir_is_never_entered() {
    let root = TempRoot::new();
    let outside = root.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("file"), b"keep").unwrap();
    link_dir(&outside, &dir_in(&root.0));

    assert!(snapshot(&root.0).is_empty());
    assert!(create(&root.0).is_err());
    assert_eq!(fs::read(outside.join("file")).unwrap(), b"keep");
}

#[test]
fn test_items_created_after_snapshot_survive() {
    let root = TempRoot::new();
    let dir = create(&root.0).unwrap();
    fs::write(dir.join("old"), b"x").unwrap();
    let items = snapshot(&root.0);
    fs::write(dir.join("new"), b"x").unwrap();

    clean(&items, 1, Duration::ZERO, &AtomicBool::new(false));

    assert!(!dir.join("old").exists());
    assert!(dir.join("new").exists());
}

#[test]
fn test_clean_stops_once_install_started() {
    let root = TempRoot::new();
    let dir = create(&root.0).unwrap();
    fs::write(dir.join("old"), b"x").unwrap();

    clean(&snapshot(&root.0), 1, Duration::ZERO, &AtomicBool::new(true));

    assert!(dir.join("old").exists());
}

#[test]
fn test_missing_dir_and_vanished_items_are_fine() {
    let root = TempRoot::new();
    assert!(snapshot(&root.0).is_empty());
    clean(&[root.0.join("gone")], 3, Duration::from_secs(60), &AtomicBool::new(false));
}

/// 설치 프로그램이 파일을 쥐고 있는 동안에는 지워지지 않고, 놓으면 다시 시도해 지운다.
#[cfg(windows)]
#[test]
fn test_clean_retries_while_file_is_locked() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = TempRoot::new();
    let dir = create(&root.0).unwrap();
    let file = dir.join("installer.exe");
    fs::write(&file, b"x").unwrap();
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();

    clean_now(&root.0);
    assert!(file.exists(), "쥐고 있는 파일은 지워지지 않는다");

    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        drop(held);
    });
    clean(&snapshot(&root.0), 200, Duration::from_millis(20), &AtomicBool::new(false));
    release.join().unwrap();
    assert!(!file.exists());
}

#[test]
fn test_install_runs_after_dir_is_ready() {
    let root = TempRoot::new();
    let claimed = Cell::new(false);
    let got = install_in_private_dir(
        &root.0,
        |dir| {
            assert_eq!(dir, dir_in(&root.0));
            assert!(dir.is_dir());
            claimed.set(true);
            Ok(())
        },
        || {
            assert!(claimed.get(), "폴더를 지정하기 전에 설치했다");
            Ok(7)
        },
    );
    assert_eq!(got, Ok(7));
}

#[test]
fn test_no_install_when_dir_cannot_be_prepared() {
    let must_not_install = || -> Result<(), String> { panic!("준비에 실패했는데 설치했다") };

    // 같은 이름의 파일이 있어 폴더를 만들 수 없다.
    let root = TempRoot::new();
    fs::write(dir_in(&root.0), b"x").unwrap();
    assert!(install_in_private_dir(&root.0, |_| Ok(()), must_not_install).is_err());

    // 이미 다른 폴더로 지정돼 있다.
    let root = TempRoot::new();
    let other = root.0.join("other");
    assert!(install_in_private_dir(&root.0, |_| Err(other), must_not_install).is_err());
}

/// 실제 `tempfile`로 확인한다. 지정은 프로세스에서 한 번뿐이라 **이 테스트만** 진짜로 지정한다.
#[test]
fn test_claim_redirects_tempfile_and_allows_retry() {
    let root = TempRoot::new();
    let dir = create(&root.0).unwrap();
    claim(&dir, tempfile::env::override_temp_dir).unwrap();
    claim(&dir, tempfile::env::override_temp_dir).expect("같은 폴더로 다시 지정하면 성공이다");
    assert!(claim(&root.0, tempfile::env::override_temp_dir).is_err());

    let made = tempfile::Builder::new().prefix("probe-").tempdir().unwrap();
    assert_eq!(made.path().parent(), Some(dir.as_path()));
}

/// 두 벌이면 위치 지정이 플러그인이 쓰는 쪽에 닿지 않아, 설치 파일이 다시 임시 폴더에 쌓인다.
#[test]
fn test_cargo_lock_has_single_tempfile() {
    let lock = include_str!("../../Cargo.lock");
    let count = lock.lines().filter(|l| *l == r#"name = "tempfile""#).count();
    assert_eq!(count, 1, "Cargo.toml의 tempfile 버전을 업데이터 플러그인과 맞출 것");
}

/// 받기와 설치를 한 번에 하는 호출은 전용 폴더 지정을 건너뛴다. 정리 호출도 빠지면 안 된다.
#[test]
fn test_install_and_cleanup_stay_wired() {
    let update = include_str!("../commands/update.rs");
    assert!(!update.contains(".download_and_install("));
    assert_eq!(update.matches(".install(").count(), 1);
    assert!(update.contains("install_in_private_dir("));
    assert!(include_str!("../main.rs").contains("install_dir::start_cleanup("));
}
