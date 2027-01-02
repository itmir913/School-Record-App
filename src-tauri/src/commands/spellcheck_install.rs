//! 맞춤법 검사 도구 다운로드. 주소·크기·SHA-256을 앱에 고정하고, 모두 확인한 뒤에만 자리에 놓는다.
//! 설계: docs/plans/spellcheck.md

use crate::commands::spellcheck::{engine_dir, ENGINE};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::AppHandle;

/// 받는 동안의 파일을 두는 폴더. 검증이 끝난 파일은 실패해도 남겨 다시 받지 않는다.
const PARTIAL: &str = ".download";

#[derive(Clone, Copy)]
pub struct PackFile {
    /// 설치 폴더 안의 경로
    pub path: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

#[derive(Serialize, Clone)]
pub struct InstallProgress {
    pub received: u64,
    pub total: u64,
}

include!("spellcheck_pack.rs");

/// 이 OS에서 받을 파일. 검사기가 없는 OS면 비어 있다. 검사기는 마지막에 둔다.
pub fn pack() -> Vec<PackFile> {
    match ENGINE_FILE {
        Some(engine) => MODEL_FILES.iter().copied().chain([engine]).collect(),
        None => Vec::new(),
    }
}

fn matches(path: &Path, file: &PackFile) -> bool {
    let Ok(mut reader) = std::fs::File::open(path) else { return false };
    if reader.metadata().map_or(true, |m| m.len() != file.size) {
        return false;
    }
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hash.update(&buffer[..n]),
            Err(_) => return false,
        }
    }
    hex(&hash.finalize()) == file.sha256
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

async fn fetch(
    client: &reqwest::Client,
    file: &PackFile,
    to: &Path,
    mut received: impl FnMut(u64),
) -> Result<(), String> {
    let network = |e: reqwest::Error| format!("다운로드하지 못했습니다. 인터넷 연결을 확인하세요: {e}");
    let disk = |e: std::io::Error| format!("파일을 저장하지 못했습니다. 저장 공간을 확인하세요: {e}");
    let mismatch = || format!("다운로드한 파일이 원본과 다릅니다({}). 다시 시도하세요.", file.path);

    let mut response = client.get(file.url).send().await.and_then(|r| r.error_for_status()).map_err(network)?;
    let mut out = std::fs::File::create(to).map_err(disk)?;
    let mut hash = Sha256::new();
    let mut size = 0u64;
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        size += chunk.len() as u64;
        if size > file.size {
            return Err(mismatch());
        }
        hash.update(&chunk);
        out.write_all(&chunk).map_err(disk)?;
        received(chunk.len() as u64);
    }
    out.sync_all().map_err(disk)?;
    if size != file.size || hex(&hash.finalize()) != file.sha256 {
        return Err(mismatch());
    }
    Ok(())
}

pub async fn install_impl(
    dir: &Path,
    files: &[PackFile],
    mut progress: impl FnMut(InstallProgress),
) -> Result<(), String> {
    if files.is_empty() {
        return Err("이 운영체제에서는 맞춤법 검사를 지원하지 않습니다.".to_string());
    }
    let disk = |e: std::io::Error| format!("설치 폴더를 만들지 못했습니다: {e}");
    // 창 두 개는 프로세스가 둘이다. 같은 임시 파일을 함께 쓰면 깨진 것이 설치될 수 있어 폴더를 잠근다.
    // 잠금은 파일을 닫을 때(이 함수가 끝날 때) 풀린다.
    std::fs::create_dir_all(dir).map_err(disk)?;
    let lock = std::fs::File::create(dir.join(".lock")).map_err(disk)?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err("다른 창에서 다운로드하고 있습니다.".to_string()),
        Err(std::fs::TryLockError::Error(e)) => return Err(format!("설치 폴더를 잠그지 못했습니다: {e}")),
    }
    let partial = dir.join(PARTIAL);
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| format!("다운로드를 시작하지 못했습니다: {e}"))?;

    let total = files.iter().map(|f| f.size).sum();
    let mut received = 0u64;
    let mut percent = u64::MAX;
    let mut advance = |n: u64| {
        received += n;
        let now = received * 100 / u64::max(total, 1);
        if now != percent {
            percent = now;
            progress(InstallProgress { received, total });
        }
    };
    // 이미 자리에 있는 온전한 파일(실행 파일만 없어진 경우 등)은 다시 받지 않는다.
    let mut missing = Vec::new();
    for file in files {
        if matches(&dir.join(file.path), file) {
            advance(file.size);
        } else {
            missing.push(file);
        }
    }
    for file in &missing {
        let to = partial.join(file.path);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(disk)?;
        }
        if matches(&to, file) {
            advance(file.size);
        } else {
            fetch(&client, file, &to, &mut advance).await?;
        }
    }

    // 모두 확인했다. 검사기가 목록의 마지막이라, 옮기다 끊기면 "설치 안 됨"으로 남는다.
    for file in missing {
        let to = dir.join(file.path);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(disk)?;
        }
        #[cfg(unix)]
        if file.path == ENGINE {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(partial.join(file.path), std::fs::Permissions::from_mode(0o755))
                .map_err(|e| format!("검사 도구의 실행 권한을 설정하지 못했습니다: {e}"))?;
        }
        std::fs::rename(partial.join(file.path), &to).map_err(|e| format!("검사 도구를 설치하지 못했습니다: {e}"))?;
    }
    // 남은 것은 빈 폴더다. 지우지 못해도 설치에는 영향이 없다.
    if let Err(e) = std::fs::remove_dir_all(&partial) {
        eprintln!("맞춤법 검사 도구의 임시 폴더를 지우지 못했습니다: {e}");
    }
    Ok(())
}

static INSTALLING: AtomicBool = AtomicBool::new(false);

struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        INSTALLING.store(false, SeqCst);
    }
}

#[tauri::command]
pub async fn spellcheck_install(app: AppHandle, on_progress: Channel<InstallProgress>) -> Result<(), String> {
    if INSTALLING.swap(true, SeqCst) {
        return Err("이미 다운로드하고 있습니다.".to_string());
    }
    let _running = Running;
    // 화면이 닫혀 진행률을 못 보내도 설치는 계속한다.
    install_impl(&engine_dir(&app)?, &pack(), |p| {
        let _ = on_progress.send(p);
    })
    .await
}
