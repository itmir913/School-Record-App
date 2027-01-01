//! 같은 파일을 두 창에서 열지 못하게 하는 독점 잠금과, 그에 딸린 닫기·salt 확인·저널 정리.
//!
//! 2026-12-27 감사: 같은 암호화 파일을 두 창에서 열면, 한쪽이 비밀번호를 바꾼 뒤 다른 쪽이 옛 키로
//! 저장해 복호화할 수 없는 행이 생겼다. 설계는 `docs/plans/same-file-lock.md`.

use crate::commands::crypto::{
    change_encryption_password_impl, disable_encryption_impl, enable_encryption_impl,
    resolve_data_key, resolve_data_key_unchecked, unlock_encryption_impl,
};
use crate::commands::project::{
    close_current, migrate_schema_impl, new_project_impl, open_project_impl,
};
use crate::commands::record::upsert_record_impl;
use crate::db::{open_existing, OpenError};
use crate::state::{
    current_crypto_key, CryptoState, CryptoStateHandle, DbPathState, DbState, ReplaceCache,
    ReplaceCacheState,
};
use rusqlite::Connection;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// 창 하나의 상태.
struct Window {
    db: DbState,
    path: DbPathState,
    crypto: CryptoStateHandle,
    cache: ReplaceCacheState,
}

fn window() -> Window {
    Window {
        db: DbState::new(None),
        path: DbPathState(Mutex::new(None)),
        crypto: Mutex::new(CryptoState::empty()),
        cache: Mutex::new(ReplaceCache { ruleset_version: 0, entries: HashMap::new() }),
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir()
        .join(format!("school_record_lock_{tag}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open(win: &Window, p: &Path) -> Result<(), String> {
    open_project_impl(p.to_str().unwrap(), &win.db, &win.path, &win.crypto, &win.cache)
}

fn create(win: &Window, p: &Path) {
    new_project_impl(p.to_str().unwrap(), "0.4.4", &win.db, &win.path, &win.crypto, &win.cache)
        .unwrap();
}

fn close(win: &Window) -> Result<(), String> {
    close_current(&win.db, &win.path, &win.crypto, &win.cache)
}

fn with_conn<T>(win: &Window, f: impl FnOnce(&mut Connection) -> T) -> T {
    let mut guard = win.db.0.lock().unwrap();
    f(guard.as_mut().unwrap())
}

fn journal_path(p: &Path) -> PathBuf {
    let mut name = p.as_os_str().to_os_string();
    name.push("-journal");
    PathBuf::from(name)
}

fn assert_in_use(p: &Path) {
    match open_existing(p) {
        Err(OpenError::InUse) => {}
        Err(e) => panic!("InUse가 아니라 다른 오류: {e}"),
        Ok(_) => panic!("다른 연결이 쥐고 있는데 열렸다"),
    }
}

fn count(hay: &[u8], needle: &[u8]) -> usize {
    hay.windows(needle.len()).filter(|w| *w == needle).count()
}

// ── 잠금 ─────────────────────────────────────────────────────

#[test]
fn 같은_파일의_두_번째_창은_막히고_닫으면_열린다() {
    let dir = temp_dir("in_use");
    let p = dir.join("a.db");
    let a = window();
    create(&a, &p); // create_new 경로도 잠근다

    let b = window();
    let err = open(&b, &p).unwrap_err();
    assert!(err.contains("다른 창에서 열려 있습니다"), "{err}");
    assert!(b.db.0.lock().unwrap().is_none());

    close(&a).unwrap();
    assert!(a.path.0.lock().unwrap().is_none(), "닫으면 경로도 비운다");
    open(&b, &p).expect("닫은 뒤에는 열려야 한다");
    assert_in_use(&p); // open_existing으로 연 쪽도 잠근다

    close(&b).unwrap();
    close(&b).expect("열린 파일이 없어도 닫기는 성공한다");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 같은_창에서_같은_파일을_다시_열_수_있다() {
    // 먼저 닫고 연다. 그러지 않으면 이 창의 옛 연결에 자기 자신이 막힌다.
    let dir = temp_dir("reopen");
    let p = dir.join("a.db");
    let a = window();
    create(&a, &p);
    open(&a, &p).unwrap();
    open(&a, &p).unwrap();
    close(&a).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 다른_파일은_다른_창이_쥐고_있어도_열린다() {
    let dir = temp_dir("other_file");
    let (p1, p2) = (dir.join("a.db"), dir.join("b.db"));
    let a = window();
    let b = window();
    create(&a, &p1);
    create(&b, &p2);
    open(&a, &p2).unwrap_err(); // b가 쥐고 있다
    close(&b).unwrap();
    open(&a, &p2).unwrap();
    // a가 p2로 옮기면서 p1을 놓았다
    open(&b, &p1).unwrap();
    close(&a).unwrap();
    close(&b).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 다른_파일을_열다_실패하면_창에_열린_파일이_없고_앞_파일도_놓는다() {
    let dir = temp_dir("fail_open");
    let p = dir.join("a.db");
    let bad = dir.join("empty.db");
    std::fs::write(&bad, b"").unwrap();
    let a = window();
    create(&a, &p);

    assert!(open(&a, &bad).is_err());
    assert!(a.db.0.lock().unwrap().is_none());
    assert!(a.path.0.lock().unwrap().is_none());
    assert_eq!(std::fs::metadata(&bad).unwrap().len(), 0, "거부한 0바이트 파일은 그대로여야 한다");

    let b = window();
    open(&b, &p).expect("앞 파일의 잠금이 풀려야 한다");
    close(&b).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 거부한_파일과_잠긴_파일은_바이트가_바뀌지_않는다() {
    let dir = temp_dir("untouched");
    let empty = dir.join("empty.db");
    std::fs::write(&empty, b"").unwrap();
    assert!(matches!(open_existing(&empty), Err(OpenError::NotAppDatabase { .. })));
    assert_eq!(std::fs::metadata(&empty).unwrap().len(), 0);
    assert!(!journal_path(&empty).exists());

    let p = dir.join("a.db");
    let a = window();
    create(&a, &p);
    let before = std::fs::read(&p).unwrap();
    assert_in_use(&p);
    assert_eq!(std::fs::read(&p).unwrap(), before, "InUse로 거부한 열기가 파일을 바꿨다");
    close(&a).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 잠금은_vacuum_오류_롤백_뒤에도_유지된다() {
    let dir = temp_dir("keep_lock");
    let p = dir.join("a.db");
    let a = window();
    create(&a, &p);

    with_conn(&a, |c| c.execute_batch("VACUUM").unwrap());
    assert_in_use(&p);

    let backup = dir.join("copy.db");
    with_conn(&a, |c| {
        c.execute("VACUUM INTO ?1", [backup.to_str().unwrap()]).unwrap();
    });
    assert_in_use(&p);

    // 제약 위반(없는 활동을 가리키는 기록)
    with_conn(&a, |c| {
        assert!(c
            .execute(
                "INSERT INTO ActivityRecord (activity_id, student_id, content) VALUES (9999, 9999, 'x')",
                [],
            )
            .is_err());
    });
    assert_in_use(&p);

    with_conn(&a, |c| {
        let tx = c.transaction().unwrap();
        tx.execute_batch("CREATE TABLE tmp_x (a)").unwrap();
        drop(tx); // ROLLBACK
    });
    assert_in_use(&p);

    close(&a).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 읽기_전용_파일은_두_창_모두_열린다() {
    // 읽기 전용 파일은 잠금을 쥐지 못해 두 창 모두 열린다. 쓰기가 안 되니 결함이 생기지 않는다.
    // 이것을 막는 쪽으로 "고치지" 않게 고정한다(읽기 전용 매체의 파일을 못 열게 된다).
    let dir = temp_dir("readonly");
    let p = dir.join("a.db");
    drop(crate::db::create_new(&p).unwrap());
    let mut perms = std::fs::metadata(&p).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&p, perms.clone()).unwrap();

    let a = window();
    let b = window();
    let ra = open(&a, &p);
    let rb = open(&b, &p);
    close(&a).unwrap();
    close(&b).unwrap();
    perms.set_readonly(false);
    std::fs::set_permissions(&p, perms).unwrap();
    std::fs::remove_dir_all(&dir).ok();

    ra.expect("첫 창");
    rb.expect("둘째 창");
}

// ── 닫기 ─────────────────────────────────────────────────────

#[test]
fn 닫으면_키_캐시_경로가_비워진다() {
    let dir = temp_dir("close_clears");
    let p = dir.join("a.db");
    let a = window();
    create(&a, &p);
    with_conn(&a, |c| {
        enable_encryption_impl(c, &a.crypto, &a.path, "pass1").unwrap();
    });
    a.cache.lock().unwrap().entries.insert("평문".into(), ("평문".into(), 0));
    assert!(current_crypto_key(&a.crypto).unwrap().is_some());

    close(&a).unwrap();
    assert!(current_crypto_key(&a.crypto).unwrap().is_none());
    assert!(a.crypto.lock().unwrap().salt.is_none());
    assert!(a.cache.lock().unwrap().entries.is_empty());
    assert!(a.db.0.lock().unwrap().is_none());
    assert!(a.path.0.lock().unwrap().is_none());
    assert!(!journal_path(&p).exists(), "닫으면 -journal도 사라진다");
    std::fs::remove_dir_all(&dir).ok();
}

// ── 저널에 평문이 남지 않는다 ─────────────────────────────────
//
// 독점 모드에서는 커밋해도 -journal을 지우지 않고 머리글만 덮는다. journal_size_limit = 0이 없으면
// 암호화 전 평문 페이지가 그 파일에 그대로 남았다(실측).

#[test]
fn 암호화를_켠_뒤_저널은_비어_있고_평문이_없다() {
    let dir = temp_dir("journal_plain");
    let p = dir.join("a.db");
    let a = window();
    create(&a, &p);
    with_conn(&a, |c| {
        for i in 1..=100 {
            super::insert_student(c, 1, 1, i, &format!("PLAINMARK_{i}_{}", "가".repeat(60)));
        }
    });
    with_conn(&a, |c| {
        let warns = enable_encryption_impl(c, &a.crypto, &a.path, "pass1").unwrap();
        assert!(warns.is_empty(), "{warns:?}");
    });

    let journal = std::fs::read(journal_path(&p)).unwrap_or_default();
    assert_eq!(journal.len(), 0, "커밋·정리 뒤 저널은 0바이트여야 한다");
    assert_eq!(count(&std::fs::read(&p).unwrap(), b"PLAINMARK"), 0);

    with_conn(&a, |c| {
        change_encryption_password_impl(c, &a.crypto, &a.path, "pass1", "pass2").unwrap();
    });
    assert_eq!(std::fs::read(journal_path(&p)).unwrap_or_default().len(), 0, "비밀번호 변경 뒤에도");

    close(&a).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 쓰기_도중_끊긴_파일은_저널로_되돌려진다() {
    // 쓰기 도중 프로세스가 죽은 상태를 흉내 낸다: 트랜잭션이 열린 채 DB와 -journal을 복사한다.
    // 캐시를 작게 잡아 바뀐 페이지가 이미 DB 파일로 넘어가게 한다.
    let dir = temp_dir("hot_journal");
    let p = dir.join("a.db");
    let a = window();
    create(&a, &p);
    with_conn(&a, |c| {
        super::insert_student(c, 1, 1, 1, "처음");
    });

    let crashed = dir.join("crashed.db");
    with_conn(&a, |c| {
        c.execute_batch("PRAGMA cache_size = 10").unwrap();
        let tx = c.transaction().unwrap();
        for i in 2..=2000 {
            tx.execute(
                "INSERT INTO Student (grade, class_num, number, name) VALUES (1, 2, ?1, ?2)",
                rusqlite::params![i, "x".repeat(200)],
            )
            .unwrap();
        }
        std::fs::copy(&p, &crashed).unwrap();
        std::fs::copy(journal_path(&p), journal_path(&crashed)).unwrap();
        drop(tx);
    });
    close(&a).unwrap();

    let conn = open_existing(&crashed).expect("끊긴 파일도 열려야 한다");
    let ok: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
    assert_eq!(ok, "ok");
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM Student", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1, "끝나지 않은 트랜잭션은 되돌려져야 한다");
    drop(conn);
    std::fs::remove_dir_all(&dir).ok();
}

// ── salt 확인 ────────────────────────────────────────────────
//
// 잠금이 동작하지 않는 저장소를 흉내 낸다: 독점 모드 없이 연 연결 둘로 같은 파일을 쓴다.
// 감사 재현(옛 키 저장)의 회귀 테스트다. 잠금이 동작하는 경우는 위 InUse 테스트가 막는다.

fn plain_conn(p: &Path) -> Connection {
    let c = Connection::open(p).unwrap();
    c.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    c
}

/// 잠금을 흉내 내지 않는 창. 연결을 `DbState`에 넣지 않고 직접 든다 — `DbState::lock()`은 macOS에서
/// 연결을 독점으로 되돌리기 때문이다. 앱의 연결은 `open_existing`·`create_new`만 만들고 둘 다 독점이다.
fn plain_window(p: &Path) -> (Window, Connection) {
    let w = window();
    *w.path.0.lock().unwrap() = Some(p.to_path_buf());
    (w, plain_conn(p))
}

fn on<T>(conn: &mut Connection, f: impl FnOnce(&mut Connection) -> T) -> T {
    f(conn)
}

#[test]
fn 다른_곳에서_비밀번호가_바뀌면_옛_키를_내주지_않는다() {
    let dir = temp_dir("salt");
    let p = dir.join("a.db");
    drop(crate::db::create_new(&p).unwrap());
    let (a, mut ac) = plain_window(&p);
    let (act, stu) = on(&mut ac, |c| (super::insert_activity(c, "발표"), super::insert_student(c, 1, 1, 1, "홍길동")));

    // 켜기 → 저장
    on(&mut ac, |c| {
        enable_encryption_impl(c, &a.crypto, &a.path, "pass1").unwrap();
        let key = resolve_data_key(c, &a.crypto).expect("켠 직후 저장은 된다");
        upsert_record_impl(c, act, stu, "내용", key).unwrap();
    });

    // B가 같은 비밀번호로 잠금 해제 → 저장할 수 있다
    let (b, mut bc) = plain_window(&p);
    on(&mut bc, |c| {
        unlock_encryption_impl(c, &b.crypto, "pass1").unwrap();
        assert!(resolve_data_key(c, &b.crypto).unwrap().is_some());
    });

    // A가 비밀번호를 바꾼다 → A는 계속 저장할 수 있다
    on(&mut ac, |c| {
        change_encryption_password_impl(c, &a.crypto, &a.path, "pass1", "pass2").unwrap();
        assert!(resolve_data_key(c, &a.crypto).unwrap().is_some());
    });

    // B의 옛 키는 두 입구 모두에서 거부된다
    on(&mut bc, |c| {
        let e1 = resolve_data_key(c, &b.crypto).unwrap_err();
        let e2 = resolve_data_key_unchecked(c, &b.crypto).unwrap_err();
        assert!(e1.contains("비밀번호가 바뀌었습니다"), "{e1}");
        assert!(e2.contains("비밀번호가 바뀌었습니다"), "{e2}");
    });

    // 새 비밀번호로 다시 풀면 된다
    on(&mut bc, |c| {
        unlock_encryption_impl(c, &b.crypto, "pass2").unwrap();
        assert!(resolve_data_key(c, &b.crypto).unwrap().is_some());
    });

    // A가 암호화를 끄면 B는 키 없이(평문으로) 쓴다 — 옛 키를 쓰지 않는다
    on(&mut ac, |c| disable_encryption_impl(c, &a.crypto, &a.path).unwrap());
    on(&mut bc, |c| assert_eq!(resolve_data_key(c, &b.crypto).unwrap(), None));

    drop(ac);
    drop(bc);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 키를_쥔_마이그레이션은_salt_확인을_통과한다() {
    let dir = temp_dir("salt_migration");
    let p = dir.join("a.db");
    let a = window();
    create(&a, &p);
    with_conn(&a, |c| {
        enable_encryption_impl(c, &a.crypto, &a.path, "pass1").unwrap();
        c.pragma_update(None, "user_version", 1).unwrap();
    });
    close(&a).unwrap();

    open(&a, &p).unwrap();
    with_conn(&a, |c| {
        unlock_encryption_impl(c, &a.crypto, "pass1").unwrap();
        migrate_schema_impl(c, &a.crypto).unwrap();
        let v: u32 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, crate::db::SCHEMA_VERSION);
    });
    close(&a).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}
