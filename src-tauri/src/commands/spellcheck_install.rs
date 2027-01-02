//! 맞춤법 검사 도구 다운로드. 주소·크기·SHA-256을 앱에 고정하고, 모두 확인한 뒤에만 자리에 놓는다.
//! 설계: docs/plans/spellcheck.md

use crate::commands::spellcheck::{engine_dir, SpellEngine, ENGINE};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, State};

/// 받는 동안의 파일을 두는 폴더. 검증이 끝난 파일은 실패해도 남겨 다시 받지 않는다.
const PARTIAL: &str = ".download";

#[derive(Clone, Copy)]
pub struct PackFile {
    /// 설치 폴더 안의 경로
    pub path: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
}

#[derive(Serialize, Clone)]
pub struct InstallProgress {
    pub received: u64,
    pub total: u64,
}

include!("spellcheck_pack.rs");

/// 설치한 도구의 버전을 적는 파일.
const VERSIONS: &str = "versions.json";
const NOTICES: &str = "THIRD-PARTY-LICENSES.txt";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Versions {
    pub engine: String,
    pub models: String,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ToolState {
    Missing,
    /// 최소 버전보다 낮다. 업데이트해야 검사할 수 있다.
    Required,
    /// 새 버전이 있다. 그대로 검사할 수 있다.
    Update,
    Ready,
}

/// 버전 파일이 없거나 읽지 못하면, 버전을 적기 전에 배포했던 것으로 본다.
pub fn installed_versions(dir: &Path) -> Versions {
    std::fs::read_to_string(dir.join(VERSIONS))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| Versions {
            engine: "0.1.0".to_string(),
            models: "1.0.0".to_string(),
        })
}

fn number(version: &str) -> [u32; 3] {
    let mut out = [0; 3];
    for (slot, part) in out.iter_mut().zip(version.split('.')) {
        *slot = part.parse().unwrap_or(0);
    }
    out
}

pub fn tool_state(dir: &Path, installed: bool) -> ToolState {
    if !installed {
        return ToolState::Missing;
    }
    let have = installed_versions(dir);
    let below = |engine: &str, models: &str| {
        number(&have.engine) < number(engine) || number(&have.models) < number(models)
    };
    if below(MIN_ENGINE_VERSION, MIN_MODELS_VERSION) {
        ToolState::Required
    } else if below(ENGINE_VERSION, MODELS_VERSION) {
        ToolState::Update
    } else {
        ToolState::Ready
    }
}

/// 받아야 하는 파일. 설치된 쪽이 앱과 같거나 새것인 묶음(검사기·모델)은 그대로 둔다.
fn wanted(dir: &Path) -> Vec<PackFile> {
    let have = installed_versions(dir);
    let versioned = dir.join(VERSIONS).exists() || dir.join(ENGINE).exists();
    pack()
        .into_iter()
        .filter(|file| {
            let (mine, pinned) = match file.path {
                ENGINE | NOTICES => (&have.engine, ENGINE_VERSION),
                _ => (&have.models, MODELS_VERSION),
            };
            !(versioned && number(mine) >= number(pinned) && dir.join(file.path).exists())
        })
        .collect()
}

fn is_engine(file: &PackFile) -> bool {
    matches!(file.path, ENGINE | NOTICES)
}

/// 받을 파일이 속한 묶음의 어림 크기(MB).
fn approximate_mb(files: &[PackFile]) -> u64 {
    let engine = if files.iter().any(is_engine) { ENGINE_MB } else { 0 };
    let models = if files.iter().any(|f| !is_engine(f)) { MODELS_MB } else { 0 };
    engine + models
}

/// 화면에 알릴 받을 용량(MB, 어림). 검사기가 없는 OS면 0.
pub fn download_mb(dir: &Path) -> u64 {
    approximate_mb(&wanted(dir))
}

fn write_versions(dir: &Path, installed: &[PackFile]) -> Result<(), String> {
    let have = installed_versions(dir);
    // 이번에 받은 묶음은 고정 버전이고, 받지 않은 묶음은 적혀 있던 더 새 버전을 둔다.
    let newest = |mine: &str, pinned: &str, replaced: bool| {
        let keep = !replaced && dir.join(VERSIONS).exists() && number(mine) > number(pinned);
        if keep { mine.to_string() } else { pinned.to_string() }
    };
    let got = |engine: bool| installed.iter().any(|f| is_engine(f) == engine);
    let versions = Versions {
        engine: newest(&have.engine, ENGINE_VERSION, got(true)),
        models: newest(&have.models, MODELS_VERSION, got(false)),
    };
    let text = serde_json::to_string(&versions).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(VERSIONS), text).map_err(|e| format!("설치 버전을 기록하지 못했습니다: {e}"))
}

/// 이 OS에서 받을 파일. 검사기가 없는 OS면 비어 있다. 검사기는 마지막에 둔다.
pub fn pack() -> Vec<PackFile> {
    match ENGINE_FILE {
        Some(engine) => MODEL_FILES.iter().copied().chain([engine]).collect(),
        None => Vec::new(),
    }
}

fn matches(path: &Path, file: &PackFile) -> bool {
    let Ok(mut reader) = std::fs::File::open(path) else { return false };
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
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        hash.update(&chunk);
        out.write_all(&chunk).map_err(disk)?;
        received(chunk.len() as u64);
    }
    out.sync_all().map_err(disk)?;
    if hex(&hash.finalize()) != file.sha256 {
        return Err(mismatch());
    }
    Ok(())
}

/// 설치와 삭제를 한 번에 한 창만 하게 한다. 창 두 개는 프로세스가 둘이라, 같은 임시 파일을 함께 쓰면
/// 깨진 것이 설치될 수 있다. 잠금 파일은 지우는 폴더 밖에 두고, 돌려준 파일을 닫으면 풀린다.
fn lock(dir: &Path) -> Result<std::fs::File, String> {
    let path = dir.with_extension("lock");
    let fail = |e: std::io::Error| format!("설치 폴더를 잠그지 못했습니다: {e}");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(fail)?;
    }
    let file = std::fs::File::create(path).map_err(fail)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err("다른 창에서 다운로드하고 있습니다.".to_string()),
        Err(std::fs::TryLockError::Error(e)) => Err(fail(e)),
    }
}

/// `removing`은 지워도 된다는 것이 정해진 뒤(잠금을 얻은 뒤) 부른다.
pub fn remove_impl(dir: &Path, removing: impl FnOnce()) -> Result<(), String> {
    let _lock = lock(dir)?;
    removing();
    match std::fs::remove_dir_all(dir) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("맞춤법 검사 도구를 지우지 못했습니다: {e}")),
    }
}

pub async fn install_impl(
    dir: &Path,
    files: &[PackFile],
    mut progress: impl FnMut(InstallProgress),
    // 모두 받아 확인한 뒤, 파일을 바꾸기 직전에 부른다.
    replacing: impl FnOnce(),
) -> Result<(), String> {
    if files.is_empty() {
        return Err("이 운영체제에서는 맞춤법 검사를 지원하지 않습니다.".to_string());
    }
    let disk = |e: std::io::Error| format!("설치 폴더를 만들지 못했습니다: {e}");
    let _lock = lock(dir)?;
    let partial = dir.join(PARTIAL);
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| format!("다운로드를 시작하지 못했습니다: {e}"))?;

    // 크기는 앱에 적지 않는다. 진행률은 묶음의 어림 크기로 재고, 끝나기 전에는 99%를 넘기지 않는다.
    let total = approximate_mb(files) * 1_000_000;
    let mut received = 0u64;
    let mut percent = u64::MAX;
    let mut advance = |n: u64| {
        received += n;
        let now = u64::min(received * 100 / u64::max(total, 1), 99);
        if now != percent {
            percent = now;
            progress(InstallProgress { received: now, total: 100 });
        }
    };
    let length = |path: &Path| std::fs::metadata(path).map_or(0, |m| m.len());
    // 이미 자리에 있는 온전한 파일(실행 파일만 없어진 경우 등)은 다시 받지 않는다.
    let mut missing = Vec::new();
    for file in files {
        if matches(&dir.join(file.path), file) {
            advance(length(&dir.join(file.path)));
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
            advance(length(&to));
        } else {
            fetch(&client, file, &to, &mut advance).await?;
        }
    }

    // 모두 확인했다. 검사기가 목록의 마지막이라, 옮기다 끊기면 "설치 안 됨"으로 남는다.
    replacing();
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
        std::fs::rename(partial.join(file.path), &to)
            .map_err(|e| format!("검사 도구를 설치하지 못했습니다. 다른 창의 검사를 끝낸 뒤 다시 시도하세요: {e}"))?;
    }
    progress(InstallProgress { received: 100, total: 100 });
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
pub async fn spellcheck_install(
    app: AppHandle,
    engine: State<'_, SpellEngine>,
    on_progress: Channel<InstallProgress>,
) -> Result<Option<String>, String> {
    if INSTALLING.swap(true, SeqCst) {
        return Err("이미 다운로드하고 있습니다.".to_string());
    }
    let _running = Running;
    // 돌던 검사기는 바꿔 놓을 파일을 쥐고 있고, 캐시는 옛 모델의 결과다.
    engine.stop()?;
    engine.forget();
    let cache = crate::commands::spellcheck_cache::cache_dir(&app)?;
    let mut warning = None;
    let dir = engine_dir(&app)?;
    if pack().is_empty() {
        return Err("이 운영체제에서는 맞춤법 검사를 지원하지 않습니다.".to_string());
    }
    let files = wanted(&dir);
    // 화면이 닫혀 진행률을 못 보내도 설치는 계속한다.
    let mut installed = Ok(());
    if !files.is_empty() {
        let progress = |p| {
            let _ = on_progress.send(p);
        };
        installed = install_impl(&dir, &files, progress, || {
            warning = crate::commands::spellcheck_cache::remove_all(&cache);
        })
        .await;
    }
    let done = installed.and_then(|()| write_versions(&dir, &files));
    crate::commands::spellcheck_cache::with_warning(done, warning)
}
