//! 맞춤법 검사 캐시. 메모리에 두고, **암호화한 파일만** 데이터 키로 암호화해 디스크에 남긴다.
//! 설계: docs/plans/spellcheck-file-cache.md
//!
//! 잠금 순서는 `DbState` → `DbPathState` → 캐시다. 캐시 잠금을 쥔 채 앞의 둘을 잡지 말 것.

use crate::commands::crypto::{encryption_material, is_encryption_enabled, resolve_data_key};
use crate::commands::spellcheck::{SpellEngine, Suggestion};
use crate::commands::spellcheck_install::installed_versions;
use crate::crypto::{decrypt, encrypt};
use crate::state::{CryptoStateHandle, DbPathState, DbState};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// 저장본의 형식 번호. 앱의 밑줄 계산(`suggestions`·`align`)이 바뀌면 올린다.
const FORMAT: u32 = 1;
/// 넘으면 오래 쓰지 않은 것부터 버린다.
pub(crate) const MAX_ENTRIES: usize = 50_000;
const KEEP: Duration = Duration::from_secs(180 * 24 * 60 * 60);
const FOLDER: &str = "spellcheck-cache";

/// 검사 도구 폴더(버전을 읽는다)와 캐시 폴더.
pub struct Places {
    pub tool: PathBuf,
    pub cache: PathBuf,
}

/// 개발 실행에서 검사기 폴더를 바꾸면 캐시도 그 폴더에 둔다.
pub(crate) fn cache_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("SCHOOL_RECORD_SPELLCHECK_DIR") {
        return Ok(PathBuf::from(dir).join(FOLDER));
    }
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join(FOLDER))
}

/// 캐시가 어느 파일의 것인지. 암호화 파일은 salt라 옮기거나 복사해도 이어진다.
#[derive(Clone, PartialEq)]
enum FileId {
    Encrypted(Vec<u8>),
    Plain(PathBuf),
}

/// 파일과 검사기·모델 버전.
type Owner = (FileId, String);

/// 소유 표시, 바뀜 여부, 항목을 한 잠금 안에 둔다(`SpellEngine`의 mutex).
#[derive(Default)]
pub struct SpellCache {
    owner: Option<Owner>,
    /// 소유 파일의 저장본을 읽었는가. 읽기 전에는 저장하지 않는다 — 못 읽은 저장본을 덮어쓰게 된다.
    loaded: bool,
    dirty: bool,
    clock: u64,
    /// 문장 해시 → (마지막으로 쓴 차례, 밑줄)
    entries: HashMap<[u8; 32], (u64, Vec<Suggestion>)>,
}

impl SpellCache {
    pub(crate) fn get(&mut self, hash: &[u8; 32]) -> Option<Vec<Suggestion>> {
        self.clock += 1;
        let entry = self.entries.get_mut(hash)?;
        entry.0 = self.clock;
        Some(entry.1.clone())
    }

    pub(crate) fn insert(&mut self, hash: [u8; 32], list: Vec<Suggestion>) {
        self.clock += 1;
        self.entries.insert(hash, (self.clock, list));
        self.dirty = true;
        if self.entries.len() > MAX_ENTRIES {
            // 넘칠 때마다 정렬하지 않게 조금 넉넉히 버린다.
            let mut used: Vec<u64> = self.entries.values().map(|e| e.0).collect();
            used.sort_unstable();
            let oldest_kept = used[used.len() - MAX_ENTRIES * 9 / 10];
            self.entries.retain(|_, e| e.0 >= oldest_kept);
        }
    }

    /// 저장본을 지금 가진 것보다 오래된 것으로 합친다.
    fn merge_older(&mut self, stored: Vec<([u8; 32], Vec<Suggestion>)>) {
        let dirty = self.dirty;
        let mut newer: Vec<_> = self.entries.drain().collect();
        newer.sort_unstable_by_key(|(_, e)| e.0);
        for (hash, list) in stored {
            self.insert(hash, list);
        }
        for (hash, (_, list)) in newer {
            self.insert(hash, list);
        }
        self.dirty = dirty;
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Serialize, Deserialize)]
struct Stored {
    format: u32,
    version: String,
    /// 오래 쓰지 않은 것이 앞이다.
    entries: Vec<([u8; 32], Vec<Suggestion>)>,
}

fn path_for(dir: &Path, salt: &[u8]) -> PathBuf {
    let name: String = Sha256::digest(salt).iter().map(|b| format!("{b:02x}")).collect();
    dir.join(format!("{name}.cache"))
}

fn owner_now(conn: &Connection, db_path: &Path, tool: &Path) -> Result<Owner, String> {
    let file = if is_encryption_enabled(conn)? {
        FileId::Encrypted(encryption_material(conn)?.0)
    } else {
        FileId::Plain(db_path.to_path_buf())
    };
    let versions = installed_versions(tool);
    Ok((file, format!("{}/{}", versions.engine, versions.models)))
}

/// 키를 `Option`으로 받지 않는다. 키 없이 디스크에 쓰는 코드는 만들 수 없다.
fn write(path: &Path, key: &[u8; 32], stored: &Stored) -> Result<(), String> {
    let text = serde_json::to_string(stored).map_err(|e| e.to_string())?;
    let sealed = encrypt(&text, key)?;
    let dir = path.parent().ok_or("캐시 폴더를 알 수 없습니다.")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    // DB 사본을 연 두 창은 캐시 이름이 같다. 임시 파일은 섞이지 않게 한다.
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, sealed)
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| {
            // 남아도 암호문이고 오래되면 시작할 때 지운다.
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })
}

/// 없거나, 손상됐거나, 버전이 다르면 빈 목록이다. 입출력 오류만 알린다.
fn read(path: &Path, key: &[u8; 32], version: &str) -> Result<Vec<([u8; 32], Vec<Suggestion>)>, String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let stored = String::from_utf8(bytes)
        .ok()
        .and_then(|sealed| decrypt(&sealed, key).ok())
        .and_then(|text| serde_json::from_str::<Stored>(&text).ok());
    let Some(stored) = stored else {
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
        return Ok(Vec::new());
    };
    if stored.format != FORMAT || stored.version != version {
        return Ok(Vec::new());
    }
    // 읽은 것도 쓴 것이다. 안 하면 새 문장이 없는 파일의 캐시가 쓰는데도 지워진다.
    let touched = std::fs::File::options().write(true).open(path).and_then(|f| f.set_modified(SystemTime::now()));
    if let Err(e) = touched {
        eprintln!("맞춤법 검사 캐시의 사용 시각을 적지 못했습니다: {e}");
    }
    Ok(stored.entries)
}

/// 소유 파일의 저장본을 아직 읽지 않았으면 읽는다. 실패하면 다음에 다시 읽는다.
fn load(cache: &mut SpellCache, conn: &Connection, crypto: &CryptoStateHandle, dir: &Path) -> Result<(), String> {
    if cache.loaded {
        return Ok(());
    }
    if let Some((FileId::Encrypted(salt), version)) = cache.owner.clone() {
        let key = resolve_data_key(conn, crypto)?.ok_or("암호화가 잠금 상태입니다.")?;
        let stored = read(&path_for(dir, &salt), &key, &version)?;
        cache.merge_older(stored);
    }
    cache.loaded = true;
    Ok(())
}

/// 지금 연 파일에 소유 표시를 맞춘다. 다르면 먼저 비우고, 암호화 파일이면 저장본을 읽는다.
/// 돌려주는 값은 화면에 알릴 경고다. 실패해도 검사는 계속한다.
pub fn adopt(
    engine: &SpellEngine,
    state: &DbState,
    db_path: &DbPathState,
    crypto: &CryptoStateHandle,
    places: &Places,
) -> Option<String> {
    let result = (|| -> Result<(), String> {
        let guard = state.0.lock()?;
        let path_guard = db_path.0.lock().map_err(|e| e.to_string())?;
        let (Some(conn), Some(path)) = (guard.as_ref(), path_guard.as_ref()) else {
            return Err("DB가 열려있지 않습니다.".to_string());
        };
        let now = owner_now(conn, path, &places.tool)?;
        let mut cache = engine.cache()?;
        if cache.owner.as_ref() != Some(&now) {
            *cache = SpellCache { owner: Some(now), ..Default::default() };
        }
        load(&mut cache, conn, crypto, &places.cache)
    })();
    result.err().map(|e| {
        // 어느 파일의 것인지 모르는 캐시는 남기지 않는다.
        if engine.cache().is_ok_and(|c| c.owner.is_none()) {
            engine.forget();
        }
        format!("보관한 맞춤법 검사 결과를 읽지 못했습니다: {e}")
    })
}

/// 바뀐 것이 있으면 저장한다. 실패하면 "바뀜"을 두어 다음에 다시 쓴다. 돌려주는 값은 경고다.
pub fn save(
    engine: &SpellEngine,
    state: &DbState,
    db_path: &DbPathState,
    crypto: &CryptoStateHandle,
    places: &Places,
) -> Option<String> {
    let result = (|| -> Result<(), String> {
        // 먼저 본다. 바뀐 것이 없으면 DB도 키도 건드리지 않는다.
        if !engine.cache()?.dirty {
            return Ok(());
        }
        let guard = state.0.lock()?;
        let path_guard = db_path.0.lock().map_err(|e| e.to_string())?;
        let (Some(conn), Some(path)) = (guard.as_ref(), path_guard.as_ref()) else {
            return Ok(());
        };
        let now = owner_now(conn, path, &places.tool)?;
        let mut cache = engine.cache()?;
        if cache.owner.as_ref() != Some(&now) {
            *cache = SpellCache::default();
            return Ok(());
        }
        load(&mut cache, conn, crypto, &places.cache)?;
        if let (FileId::Encrypted(salt), version) = now {
            let key = resolve_data_key(conn, crypto)?.ok_or("암호화가 잠금 상태입니다.")?;
            let mut entries: Vec<_> = cache.entries.iter().collect();
            entries.sort_unstable_by_key(|(_, e)| e.0);
            let entries = entries.into_iter().map(|(hash, e)| (*hash, e.1.clone())).collect();
            write(&path_for(&places.cache, &salt), &key, &Stored { format: FORMAT, version, entries })?;
        }
        cache.dirty = false;
        Ok(())
    })();
    result.err().map(|e| format!("맞춤법 검사 결과를 이 컴퓨터에 보관하지 못했습니다: {e}"))
}

/// 비밀번호를 바꾸거나 암호화를 끄는 작업을 돌리고, 성공하면 옛 salt의 캐시를 지운다.
/// 지우지 못해도 남는 것은 암호문이라 작업은 성공이고, 경고만 돌려준다.
pub(crate) fn discarding_old<T>(
    conn: &mut Connection,
    dir: Result<PathBuf, String>,
    op: impl FnOnce(&mut Connection) -> Result<T, String>,
) -> Result<(T, Option<String>), String> {
    let old = encryption_material(conn).ok().map(|(salt, _)| salt);
    let value = op(conn)?;
    let removed = match old {
        Some(salt) => dir.and_then(|dir| match std::fs::remove_file(path_for(&dir, &salt)) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }),
        None => Ok(()),
    };
    Ok((value, removed.err().map(|e| format!("보관한 맞춤법 검사 결과를 지우지 못했습니다: {e}"))))
}

/// 작업이 성공했으면 경고를 값으로, 실패했으면 오류 뒤에 붙여 돌려준다.
pub(crate) fn with_warning(result: Result<(), String>, warning: Option<String>) -> Result<Option<String>, String> {
    match result {
        Ok(()) => Ok(warning),
        Err(e) => Err(warning.map_or(e.clone(), |w| format!("{e}\n{w}"))),
    }
}

/// 캐시 폴더를 지운다(검사 도구를 지우거나 새로 받을 때). 돌려주는 값은 경고다.
pub(crate) fn remove_all(dir: &Path) -> Option<String> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != ErrorKind::NotFound => Some(format!("보관한 맞춤법 검사 결과를 지우지 못했습니다: {e}")),
        _ => None,
    }
}

/// 앱을 시작할 때, 오래 쓰지 않은 캐시를 지운다.
pub(crate) fn remove_unused(dir: &Path, now: SystemTime) {
    let files = match std::fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == ErrorKind::NotFound => return,
        Err(e) => return eprintln!("맞춤법 검사 캐시 폴더를 읽지 못했습니다: {e}"),
    };
    for file in files.flatten() {
        let old = file
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEEP));
        if old {
            if let Err(e) = std::fs::remove_file(file.path()) {
                eprintln!("오래된 맞춤법 검사 캐시를 지우지 못했습니다: {e}");
            }
        }
    }
}
