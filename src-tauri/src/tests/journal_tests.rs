//! 쓰기가 끝나면 저널을 놓는 것(`db::release_journal`). 설계는 `docs/plans/mac-onedrive-journal.md`.
//!
//! 본체(`release_journal_now`)는 모든 OS에서 직접 부른다. `DbState`가 부르는지는 macOS에서만 본다.

use crate::db::{create_new, open_existing, release_journal_now, with_transaction, OpenError};
#[cfg(target_os = "macos")]
use crate::state::DbState;
use rusqlite::Connection;
use std::path::{Path, PathBuf};

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir()
        .join(format!("school_record_journal_{tag}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn journal_path(p: &Path) -> PathBuf {
    let mut name = p.as_os_str().to_os_string();
    name.push("-journal");
    PathBuf::from(name)
}

fn mode(conn: &Connection, name: &str) -> String {
    conn.query_row(&format!("PRAGMA {name}"), [], |r| r.get(0)).unwrap()
}

fn assert_in_use(p: &Path) {
    assert!(matches!(open_existing(p), Err(OpenError::InUse)), "다른 연결이 열 수 있다");
}

#[test]
fn 저널을_지우고도_독점_잠금은_남는다() {
    let dir = temp_dir("release");
    let p = dir.join("a.db");
    let conn = create_new(&p).unwrap();
    conn.execute("INSERT INTO Activity (name) VALUES ('발표')", []).unwrap();

    release_journal_now(&conn).unwrap();

    assert!(!journal_path(&p).exists(), "-journal이 남았다");
    assert_eq!(mode(&conn, "journal_mode"), "delete");
    assert_eq!(mode(&conn, "locking_mode"), "exclusive");
    assert_in_use(&p);
    // 다음 쓰기도 되고, 다시 놓을 수 있다.
    conn.execute("INSERT INTO Activity (name) VALUES ('토론')", []).unwrap();
    release_journal_now(&conn).unwrap();
    assert!(!journal_path(&p).exists());

    conn.close().unwrap();
    assert!(!journal_path(&p).exists());
    open_existing(&p).expect("닫으면 열린다").close().unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 트랜잭션_안_비독점_연결_메모리_db에서는_아무것도_하지_않는다() {
    let dir = temp_dir("skip");
    let p = dir.join("a.db");
    let mut conn = create_new(&p).unwrap();
    with_transaction(&mut conn, |c| {
        c.execute("INSERT INTO Activity (name) VALUES ('발표')", []).map_err(|e| e.to_string())?;
        release_journal_now(c)?;
        assert!(journal_path(&p).exists(), "트랜잭션 중의 저널은 두어야 한다");
        Ok(())
    })
    .unwrap();
    drop(conn);

    let plain = Connection::open(&p).unwrap();
    release_journal_now(&plain).unwrap();
    assert_eq!(mode(&plain, "locking_mode"), "normal", "비독점 연결을 독점으로 바꾸지 않는다");

    let memory = Connection::open_in_memory().unwrap();
    release_journal_now(&memory).unwrap();
    std::fs::remove_dir_all(&dir).ok();
}

#[cfg(target_os = "macos")]
#[test]
fn guard가_놓이면_저널이_없고_normal에_남은_연결은_독점으로_되돌린다() {
    let dir = temp_dir("guard");
    let p = dir.join("a.db");
    let state = DbState::new(Some(create_new(&p).unwrap()));
    {
        let guard = state.0.lock().unwrap();
        let conn = guard.as_ref().unwrap();
        conn.execute("INSERT INTO Activity (name) VALUES ('발표')", []).unwrap();
    }
    assert!(!journal_path(&p).exists(), "guard가 놓였는데 -journal이 남았다");
    assert_in_use(&p);

    {
        let guard = state.0.lock_for_close().unwrap();
        let conn = guard.as_ref().unwrap();
        mode(conn, "locking_mode = NORMAL");
        // lock_for_close의 guard가 놓일 때 비독점 연결은 건너뛴다.
    }
    let guard = state.0.lock().unwrap();
    assert_eq!(mode(guard.as_ref().unwrap(), "locking_mode"), "exclusive");
    assert_in_use(&p);
    drop(guard);
    std::fs::remove_dir_all(&dir).ok();
}

#[cfg(target_os = "macos")]
#[test]
fn with_transaction은_guard_없이도_저널을_남기지_않는다() {
    let dir = temp_dir("tx");
    let p = dir.join("a.db");
    let mut conn = create_new(&p).unwrap();
    conn.execute("INSERT INTO Activity (name) VALUES ('발표')", []).unwrap();
    with_transaction(&mut conn, |c| {
        c.execute("INSERT INTO Activity (name) VALUES ('토론')", []).map_err(|e| e.to_string())?;
        Ok(())
    })
    .unwrap();
    assert!(!journal_path(&p).exists(), "커밋 뒤에 -journal이 남았다");
    assert_in_use(&p);
    drop(conn);
    std::fs::remove_dir_all(&dir).ok();
}

// ── 결함 주입 (macOS) ────────────────────────────────────────
//
// SQLite의 시스템 호출을 바꿔, 저널이 새 파일로 바뀌고 옛 핸들에 쓰지 못하는 상태를 만든다.
// 바꾼 함수는 프로세스 전체에 걸리므로 **대상 파일의 inode가 맞을 때만** 실패시킨다.
#[cfg(target_os = "macos")]
mod fault {
    use super::*;
    use crate::commands::project::close_current;
    use crate::state::{CryptoState, DbPathState, ReplaceCache};
    use rusqlite::ffi;
    use std::ffi::{c_int, c_void};
    use std::os::unix::fs::MetadataExt;
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
    use std::sync::{Mutex, Once};

    static DB_INO: AtomicU64 = AtomicU64::new(0);
    static JOURNAL_INO: AtomicU64 = AtomicU64::new(0);
    static FAIL_DB_TRUNCATE: AtomicU64 = AtomicU64::new(0);
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    extern "C" {
        fn pwrite(fd: c_int, buf: *const c_void, n: usize, offset: i64) -> isize;
        fn ftruncate(fd: c_int, n: i64) -> c_int;
        fn __error() -> *mut c_int;
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    }

    const ETIMEDOUT: c_int = 60;

    /// fd가 가리키는 파일의 inode. **fd를 복제해 닫지 않는다** — 같은 파일의 fd를 하나라도 닫으면 이
    /// 프로세스의 POSIX 잠금이 모두 풀린다. 경로를 물어 그 경로를 본다(`F_GETPATH`).
    fn inode(fd: c_int) -> u64 {
        const F_GETPATH: c_int = 50;
        let mut buf = [0u8; 1024];
        if unsafe { fcntl(fd, F_GETPATH, buf.as_mut_ptr()) } != 0 {
            return 0;
        }
        let path = std::ffi::CStr::from_bytes_until_nul(&buf).ok().and_then(|c| c.to_str().ok());
        path.and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.ino())
    }

    fn fail() -> c_int {
        unsafe { *__error() = ETIMEDOUT };
        -1
    }

    unsafe extern "C" fn faulty_pwrite(fd: c_int, buf: *const c_void, n: usize, offset: i64) -> isize {
        let j = JOURNAL_INO.load(SeqCst);
        if j != 0 && inode(fd) == j {
            return fail() as isize;
        }
        pwrite(fd, buf, n, offset)
    }

    unsafe extern "C" fn faulty_ftruncate(fd: c_int, n: i64) -> c_int {
        let ino = inode(fd);
        let j = JOURNAL_INO.load(SeqCst);
        if j != 0 && ino == j {
            return fail();
        }
        if ino == DB_INO.load(SeqCst)
            && FAIL_DB_TRUNCATE.try_update(SeqCst, SeqCst, |v| v.checked_sub(1)).is_ok()
        {
            return fail();
        }
        ftruncate(fd, n)
    }

    fn install() {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| unsafe {
            let vfs = ffi::sqlite3_vfs_find(std::ptr::null());
            let set = (*vfs).xSetSystemCall.unwrap();
            for (name, f) in [
                (c"pwrite", faulty_pwrite as *const () as usize),
                (c"ftruncate", faulty_ftruncate as *const () as usize),
            ] {
                let f = std::mem::transmute::<usize, ffi::sqlite3_syscall_ptr>(f);
                assert_eq!(set(vfs, name.as_ptr(), f), ffi::SQLITE_OK);
            }
        });
    }

    fn old_and_new(conn: &Connection) -> (i64, i64) {
        let count = |p: &str| {
            conn.query_row("SELECT count(*) FROM Activity WHERE name LIKE ?1", [p], |r| r.get(0))
                .unwrap()
        };
        (count("old%"), count("new%"))
    }

    const ROWS: i64 = 400;

    /// 페이지가 DB로 넘어갈 만큼 큰 트랜잭션 도중에 저널을 바꿔치우고 취소하는 상황을 만든다.
    /// `db_truncate_failures`는 되돌릴 때 DB 본체 자르기를 실패시킬 횟수다. 결함은 켜진 채로 돌아온다.
    fn cancel_with_replaced_journal(tag: &str, db_truncate_failures: u64) -> (PathBuf, PathBuf, Connection) {
        install();
        let dir = temp_dir(tag);
        let p = dir.join("a.db");
        let mut conn = create_new(&p).unwrap();
        let filler = "x".repeat(3000);
        with_transaction(&mut conn, |c| {
            for i in 0..ROWS {
                c.execute("INSERT INTO Activity (name) VALUES (?1)", [format!("old{i} {filler}")])
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        })
        .unwrap();
        conn.execute_batch("PRAGMA cache_size = 10").unwrap();
        DB_INO.store(std::fs::metadata(&p).unwrap().ino(), SeqCst);

        let cancelled: Result<(), String> = with_transaction(&mut conn, |c| {
            let e = |e: rusqlite::Error| e.to_string();
            c.execute("UPDATE Activity SET name = 'new' || substr(name, 4)", []).map_err(e)?;
            for i in 0..ROWS {
                c.execute("INSERT INTO Activity (name) VALUES (?1)", [format!("new-added{i} {filler}")])
                    .map_err(e)?;
            }
            let journal = journal_path(&p);
            JOURNAL_INO.store(std::fs::metadata(&journal).unwrap().ino(), SeqCst);
            std::fs::rename(&journal, dir.join("replaced-journal")).unwrap();
            std::fs::write(&journal, b"").unwrap();
            FAIL_DB_TRUNCATE.store(db_truncate_failures, SeqCst);
            Err("취소".to_string())
        });
        assert!(cancelled.is_err());
        (dir, p, conn)
    }

    fn clear_faults() {
        JOURNAL_INO.store(0, SeqCst);
        FAIL_DB_TRUNCATE.store(0, SeqCst);
        DB_INO.store(0, SeqCst);
    }

    fn assert_old_after_reopen(dir: PathBuf, p: &Path) {
        let conn = open_existing(p).unwrap();
        assert_eq!(old_and_new(&conn), (ROWS, 0), "취소한 변경이 남았다");
        assert_eq!(mode(&conn, "integrity_check"), "ok");
        drop(conn);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 정리가 성공해야 하는 경우. 닫기 **전에도** 옛 값이어야 한다.
    fn cancelled_transaction_stays_cancelled(tag: &str, db_truncate_failures: u64) {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, p, conn) = cancel_with_replaced_journal(tag, db_truncate_failures);
        release_journal_now(&conn).expect("정리가 성공해야 한다");
        clear_faults();
        assert_eq!(old_and_new(&conn), (ROWS, 0), "닫기 전에 취소한 변경이 보인다");
        conn.close().unwrap();
        assert_old_after_reopen(dir, &p);
    }

    #[test]
    fn 저널이_바뀐_채_취소한_트랜잭션은_남지_않는다() {
        cancelled_transaction_stays_cancelled("swap", 0);
    }

    #[test]
    fn db_자르기까지_실패해도_취소한_트랜잭션은_남지_않는다() {
        cancelled_transaction_stays_cancelled("swap_truncate", 2);
    }

    /// DB 자르기가 계속 실패하면 `lock()`은 오류다. 결함이 걷힌 뒤 **`close_current`** 가 마지막으로
    /// 되돌려야 한다 — `Connection::close()`만으로는 취소한 변경이 남는다.
    #[test]
    fn 정리하지_못한_파일도_close_current가_되돌리고_닫는다() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let (dir, p, conn) = cancel_with_replaced_journal("close", 1_000_000);
        let state = DbState::new(Some(conn));
        assert!(state.0.lock().is_err(), "정리하지 못한 연결을 내주면 안 된다");
        clear_faults();

        let path = DbPathState(Mutex::new(Some(p.clone())));
        let crypto = Mutex::new(CryptoState::empty());
        let cache = Mutex::new(ReplaceCache { ruleset_version: 0, entries: Default::default() });
        close_current(&state, &path, &crypto, &cache).unwrap();
        assert_old_after_reopen(dir, &p);
    }
}
