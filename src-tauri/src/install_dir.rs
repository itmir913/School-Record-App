//! 자동 업데이트가 설치 파일을 푸는 앱 전용 폴더와 그 정리(#120).
//!
//! 업데이터 플러그인은 설치 파일을 `tempfile`의 기본 위치(운영체제 임시 폴더)에 풀고, 실행한 뒤
//! `process::exit`로 끝나 지우지 않는다. 그래서 **설치 직전에** 그 기본 위치를 앱 전용 폴더로
//! 바꾸고, 앱을 켤 때 그 폴더만 비운다.
//!
//! - 폴더를 준비하지 못하면 임시 폴더로 물러나지 않고 설치하지 않는다.
//! - 지우는 것은 전용 폴더 바로 아래 항목뿐이다. 그 바깥에는 WebView 데이터가 있다.
//! - 폴더가 링크·정션이면 들어가지 않고, 안에 있는 링크는 링크만 지운다.
//!
//! Windows만 이 문제가 있다. 다른 운영체제에서는 폴더가 생기지 않아 정리할 것도 없다.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const DIR_NAME: &str = "update-installer";

/// 설치 프로그램이 아직 파일을 쥐고 있을 때 다시 해 보는 횟수와 간격.
const CLEAN_ATTEMPTS: u32 = 5;
const CLEAN_WAIT: Duration = Duration::from_secs(2);

/// 이번 실행에서 설치가 시작됐는가. 켜지면 정리를 멈춘다.
static INSTALL_STARTED: AtomicBool = AtomicBool::new(false);

/// 전용 폴더의 자리. `local_data`는 `app_local_data_dir()`의 값이다.
pub fn dir_in(local_data: &Path) -> PathBuf {
    local_data.join(DIR_NAME)
}

/// 심볼릭 링크인가. Windows의 정션도 std가 링크로 본다(테스트로 확인한다).
fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// 전용 폴더를 만든다. 링크이거나 만들지 못하면 오류다.
pub fn create(local_data: &Path) -> Result<PathBuf, String> {
    let dir = dir_in(local_data);
    if is_link(&dir) {
        return Err(format!("설치 폴더가 링크입니다: {}", dir.display()));
    }
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("설치 폴더를 만들지 못했습니다({}): {e}", dir.display()))?;
    Ok(dir)
}

/// `tempfile`의 기본 위치를 `dir`로 지정한다. `set`은 `tempfile::env::override_temp_dir`다.
/// 프로세스에서 처음 한 번만 성공하므로, 다시 시도할 때 이미 같은 경로면 성공으로 본다.
pub fn claim(dir: &Path, set: impl FnOnce(&Path) -> Result<(), PathBuf>) -> Result<(), String> {
    match set(dir) {
        Ok(()) => Ok(()),
        Err(already) if already == dir => Ok(()),
        Err(already) => Err(format!(
            "임시 폴더가 이미 다른 곳으로 지정돼 있습니다: {}",
            already.display()
        )),
    }
}

/// 전용 폴더가 준비된 뒤에만 `install`을 부른다. 준비하지 못하면 설치하지 않는다.
pub fn install_in_private_dir<T>(
    local_data: &Path,
    set: impl FnOnce(&Path) -> Result<(), PathBuf>,
    install: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    INSTALL_STARTED.store(true, Ordering::SeqCst);
    let dir = create(local_data)?;
    claim(&dir, set)?;
    install()
}

/// 지금 전용 폴더에 있는 항목. 폴더가 없거나 링크이면 비어 있다.
pub fn snapshot(local_data: &Path) -> Vec<PathBuf> {
    let dir = dir_in(local_data);
    if is_link(&dir) {
        return Vec::new();
    }
    match std::fs::read_dir(&dir) {
        Ok(entries) => entries.filter_map(|e| e.ok().map(|e| e.path())).collect(),
        Err(_) => Vec::new(),
    }
}

fn remove_one(path: &Path) -> std::io::Result<()> {
    let file_type = std::fs::symlink_metadata(path)?.file_type();
    if file_type.is_symlink() {
        // 폴더 링크(Windows)는 remove_dir, 그 밖의 링크는 remove_file이 링크 자체만 지운다.
        std::fs::remove_dir(path).or_else(|_| std::fs::remove_file(path))
    } else if file_type.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

/// `items`를 지운다. `stop`이 켜지면 멈춘다.
///
/// 끝내 지우지 못한 항목은 **알리지 않고 둔다**(#120에서 정한 동작). 앱 사용에 지장이 없고
/// 다음에 켤 때 다시 지운다.
pub fn clean(items: &[PathBuf], attempts: u32, wait: Duration, stop: &AtomicBool) {
    for item in items {
        for attempt in 1..=attempts {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            match remove_one(item) {
                Ok(()) => break,
                Err(e) if e.kind() == ErrorKind::NotFound => break,
                Err(_) if attempt < attempts => std::thread::sleep(wait),
                Err(_) => {}
            }
        }
    }
}

/// 앱을 켤 때 부른다. **그때 이미 있던 항목만** 뒤에서 지워 화면을 막지 않는다.
pub fn start_cleanup(local_data: &Path) {
    let items = snapshot(local_data);
    if items.is_empty() {
        return;
    }
    // 스레드를 못 띄워도 다음에 켤 때 다시 지우므로 앱을 막지 않는다.
    let _ = std::thread::Builder::new()
        .name("install-dir-cleanup".into())
        .spawn(move || clean(&items, CLEAN_ATTEMPTS, CLEAN_WAIT, &INSTALL_STARTED));
}
