use rusqlite::Connection;
use std::collections::HashMap;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use zeroize::{Zeroize, ZeroizeOnDrop};

pub struct DbState(pub DbMutex);

impl DbState {
    pub fn new(conn: Option<Connection>) -> Self {
        DbState(DbMutex(Mutex::new(conn)))
    }
}

/// 연결을 감싼 mutex. **저널을 놓는 일을 명령마다 적지 않도록** 여기 한 곳에 둔다
/// (`db::release_journal`, macOS). guard가 놓일 때 놓고, 내주기 전에도 확인한다.
pub struct DbMutex(Mutex<Option<Connection>>);

impl DbMutex {
    pub fn lock(&self) -> Result<DbGuard<'_>, String> {
        let mut guard = self.0.lock().map_err(|e| e.to_string())?;
        if cfg!(target_os = "macos") {
            if let Some(conn) = guard.as_mut() {
                crate::db::reclaim_connection(conn)?;
            }
        }
        Ok(DbGuard(guard))
    }

    /// 닫기 전용. 저널이 고장 난 파일도 닫을 수 있어야 하므로 확인 없이 내준다.
    pub(crate) fn lock_for_close(&self) -> Result<DbGuard<'_>, String> {
        self.0.lock().map(DbGuard).map_err(|e| e.to_string())
    }
}

pub struct DbGuard<'a>(MutexGuard<'a, Option<Connection>>);

impl Deref for DbGuard<'_> {
    type Target = Option<Connection>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for DbGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Drop for DbGuard<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        if let Some(conn) = self.0.as_ref() {
            // 여기서는 오류를 돌려줄 곳이 없다. 다음 `lock()`이 다시 시도하고 알린다.
            let _ = crate::db::release_journal(conn);
        }
    }
}
pub struct DbPathState(pub Mutex<Option<PathBuf>>);

/// 이번 실행의 메모리에 올린 데이터 키와, **그 키를 만든 salt**.
///
/// salt를 함께 두는 이유: 같은 파일을 다른 곳에서 비밀번호를 바꾸면 파일의 salt가 바뀐다.
/// 이 창은 그 사실을 모른 채 옛 키로 저장하고, 그 행은 어디서도 복호화되지 않는다(2026-12-27 감사).
/// 데이터 키 조회(`resolve_data_key_unchecked`)가 파일의 salt와 이 값을 비교해 막는다.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct CryptoState {
    pub key: Option<[u8; 32]>,
    pub salt: Option<Vec<u8>>,
}

impl CryptoState {
    pub fn empty() -> Self {
        CryptoState { key: None, salt: None }
    }
}

pub type CryptoStateHandle = Mutex<CryptoState>;

/// 키만 본다. 데이터를 읽고 쓰는 길은 이것이 아니라 `resolve_data_key_unchecked`를 거친다.
pub fn current_crypto_key(crypto: &CryptoStateHandle) -> Result<Option<[u8; 32]>, String> {
    let guard = crypto.lock().map_err(|e| e.to_string())?;
    Ok(guard.key)
}

/// 키와 그 키를 만든 salt. salt 비교용이다.
pub fn current_crypto_material(
    crypto: &CryptoStateHandle,
) -> Result<Option<([u8; 32], Vec<u8>)>, String> {
    let guard = crypto.lock().map_err(|e| e.to_string())?;
    Ok(match (&guard.key, &guard.salt) {
        (Some(k), Some(s)) => Some((*k, s.clone())),
        _ => None,
    })
}

pub fn set_crypto_state(
    crypto: &CryptoStateHandle,
    key: [u8; 32],
    salt: &[u8],
) -> Result<(), String> {
    let mut guard = crypto.lock().map_err(|e| e.to_string())?;
    guard.zeroize();
    guard.key = Some(key);
    guard.salt = Some(salt.to_vec());
    Ok(())
}

/// 키와 salt를 지운다.
///
/// **mutex가 오염돼도 지운다.** 오염은 다른 스레드가 이 락을 쥔 채 패닉했다는 표시일 뿐,
/// 안의 키는 그대로 남아 있다. 오류만 돌려주고 빠지면 그 키가 메모리에 계속 남고, 이후 모든
/// 열기가 같은 오류로 멈춘다. 그래서 `into_inner`로 꺼내 zeroize한 뒤 오염 표시를 지운다
/// (값을 방금 비웠으므로 믿을 수 있는 상태다). 오염이 있었다는 사실은 이번 호출의 오류로 한 번 알린다.
pub fn clear_crypto_state(crypto: &CryptoStateHandle) -> Result<(), String> {
    let (mut guard, poisoned) = match crypto.lock() {
        Ok(g) => (g, None),
        Err(p) => {
            let msg = p.to_string();
            (p.into_inner(), Some(msg))
        }
    };
    guard.zeroize();
    drop(guard);
    if let Some(msg) = poisoned {
        crypto.clear_poison();
        return Err(format!("암호화 상태 잠금이 손상돼 있어 비웠습니다: {msg}"));
    }
    Ok(())
}

/// 치환 캐시를 비운다. `clear_crypto_state`와 같은 이유로 오염돼도 비운다.
pub fn clear_replace_cache(cache: &ReplaceCacheState) -> Result<(), String> {
    let (mut guard, poisoned) = match cache.lock() {
        Ok(g) => (g, None),
        Err(p) => {
            let msg = p.to_string();
            (p.into_inner(), Some(msg))
        }
    };
    guard.invalidate();
    drop(guard);
    if let Some(msg) = poisoned {
        cache.clear_poison();
        return Err(format!("치환 캐시 잠금이 손상돼 있어 비웠습니다: {msg}"));
    }
    Ok(())
}

/// 치환 결과 캐시.
///
/// `entries`의 key와 value는 모두 **복호화된 평문**이다. 따라서 규칙이 바뀌거나
/// 프로젝트가 바뀌면 반드시 비워야 한다. 남겨두면 암호화 키를 zeroize한 뒤에도,
/// 심지어 다른 프로젝트를 연 뒤에도 이전 학생 기록의 평문이 메모리에 남는다.
pub struct ReplaceCache {
    pub ruleset_version: u64,
    pub entries: HashMap<String, (String, u64)>,
}

/// 캐시에 보관할 최대 항목 수. 넘으면 통째로 비운다.
/// 캐시는 성능 보조 수단일 뿐이라 비워도 정확성에는 영향이 없다.
pub const MAX_CACHE_ENTRIES: usize = 5_000;

impl ReplaceCache {
    /// 규칙 세트 버전을 올리고 보관 중인 평문을 모두 버린다.
    ///
    /// 버전만 올리면 옛 항목은 조회되지 않을 뿐 메모리에는 그대로 남는다.
    pub fn invalidate(&mut self) {
        self.ruleset_version += 1;
        self.entries.clear();
    }
}

pub type ReplaceCacheState = Mutex<ReplaceCache>;

/// SQLite 제약 위반을 한국어 메시지로 바꾼다.
///
/// 번역하지 않으면 "CHECK constraint failed: Student" 같은 영문 원문이 그대로
/// 교사에게 표시된다. CHECK 위반은 커맨드 진입부 검증이 먼저 막는 것이 원칙이고,
/// 이 번역은 검증이 놓친 경우를 위한 방어선이다.
///
/// FOREIGN KEY 위반은 연결 대상(학생·활동·영역)이 화면을 연 뒤 다른 곳에서 삭제된
/// 경우다. 어느 항목인지는 SQLite가 알려주지 않으므로 새로 고침을 안내한다.
pub fn constraint_err(e: &rusqlite::Error, conflict_msg: &str) -> String {
    let text = e.to_string();
    if text.contains("UNIQUE constraint failed") {
        conflict_msg.to_string()
    } else if text.contains("CHECK constraint failed") {
        "입력값이 허용 범위를 벗어났습니다.".to_string()
    } else if text.contains("FOREIGN KEY constraint failed") {
        "삭제된 항목이 포함되어 있습니다. 목록을 새로 고친 뒤 다시 시도하세요.".to_string()
    } else {
        text
    }
}
