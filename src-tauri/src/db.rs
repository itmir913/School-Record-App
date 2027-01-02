use rusqlite::{Connection, OptionalExtension, Result};
use std::path::Path;

/// 현재 앱이 지원하는 스키마 버전.
///
/// 정식 출시 이후이므로 사용자 PC에는 이미 특정 구조의 DB 파일이 존재한다.
///
/// ⚠️ **이 값은 소유자의 명시적 승인 없이 올리지 않는다.** 에이전트·AI는 schema.sql
/// 변경이나 테스트 실패를 이유로 스스로 올리지 말고, 사용자에게 사유를 설명해 확정을
/// 받은 뒤에만 아래 절차를 수행한다.
///
/// 승인 후 schema.sql을 고칠 때는 예외 없이 다음을 함께 해야 한다.
///   1. 이 값을 올린다.
///   2. MIGRATIONS에 이전 버전 → 새 버전 SQL을 추가한다.
///   3. tests/schema_history/vN.sql 스냅샷을 추가한다 (기존 파일은 수정 금지).
/// 이를 빠뜨리면 `tests/schema_lock_tests.rs`가 실패한다. 상세 절차는 해당 파일 참고.
///
/// **DDL이 그대로여도 버전을 올려야 하는 경우가 있다.** `ENCRYPTED_COLUMNS`에 컬럼을
/// 넣거나 빼면 테이블 모양은 같은데 그 컬럼에 담긴 값의 표현이 달라진다. 어느 파일이
/// 이미 변환됐는지 구분할 표식이 필요하고, user_version이 그 표식이다. v2가 그 예다.
/// (빼는 쪽은 대응하는 복호화 훅이 아직 없다 — commands/crypto.rs 참고)
///
/// 중요: 스키마 버전을 올릴 때는 반드시 tauri.conf.json의 version(app_version)도 함께 올려야 한다.
/// app_version이 바뀌지 않으면 릴리즈 노트 모달이 표시되지 않는다.
/// (Cargo.toml의 version은 0.0.0 고정 — 실제 앱 버전은 tauri.conf.json이 기준이다)
pub const SCHEMA_VERSION: u32 = 2;

/// 인덱스 i: 버전 i → i+1 로 올리는 SQL.
/// [0] v0→v1: 버전 도입 이전 DB를 v1으로 승격. 스키마는 IF NOT EXISTS로 생성되어 있으므로 SQL 없음.
/// [1] v1→v2: DDL 변경 없음. ActivityRecordHistory.note / Snapshot.memo가 암호화 대상이 된
///            데이터 표현 변경이며, 그 변환은 SQL로 할 수 없어 `migrate`의 data_step으로 간다.
pub(crate) const MIGRATIONS: &[&str] = &[
    "", // v0 → v1
    "", // v1 → v2
];

/// BEGIN ~ COMMIT/ROLLBACK을 감싸 트랜잭션이 열린 채 남지 않도록 보장한다.
///
/// DB Connection은 Mutex로 공유되는 하나뿐이다. 트랜잭션을 연 채 함수를 빠져나가면
/// 세션 내내 그 상태로 남아, 이후 모든 BEGIN이 실패하고 트랜잭션 없는 쓰기(셀 편집 등)가
/// 열린 트랜잭션에 묶인다. 그 상태로 앱을 닫으면 작업이 통째로 롤백된다.
///
/// 따라서 트랜잭션 안에서 조기 반환이 필요하면 반드시 클로저 안에서 `?`를 쓴다.
/// 클로저 밖에서 `?`를 쓰면 ROLLBACK을 건너뛴다.
///
/// **중첩되지 않는다(BEGIN 하나). 그것을 타입으로 막는다.** 여는 쪽은 `&mut Connection`을 받고,
/// 클로저에는 `&Connection`만 넘긴다. 클로저 밖의 연결은 이 호출이 빌려 가 있어 쓸 수 없다.
/// 그래서 트랜잭션을 여는 함수(이것이나 `conn.transaction()`을 부르는 함수는 모두 `&mut Connection`을
/// 받는다)를 트랜잭션 안에서 부르는 코드는 **컴파일되지 않는다.** 트랜잭션 안에서 도는 함수는
/// `&Connection`을 받는다(예: `upsert_students_in_tx`, `bulk_import_records_impl`).
///
/// 아래 예시는 `cargo test`가 문서 테스트로 돌린다. stable rustdoc은 compile_fail의 오류 코드를 확인하지 않으므로,
/// 실패 예시는 통과 예시와 **같은 틀에서 부르는 함수만 다르게** 둔다 — 다른 이유(오타·API 변경)로 실패하면 통과 예시도 깨진다.
///
/// 트랜잭션 안에서 도는 함수(`&Connection`)는 부를 수 있다:
///
/// ```
/// use school_record_app_lib::db::with_transaction;
/// use rusqlite::Connection;
/// fn write(conn: &Connection) -> Result<(), String> {
///     conn.execute_batch("CREATE TABLE t (x)").map_err(|e| e.to_string())
/// }
/// let mut conn = Connection::open_in_memory().unwrap();
/// with_transaction(&mut conn, |conn| write(conn)).unwrap();
/// ```
///
/// 트랜잭션을 여는 함수(`&mut Connection`)를 안에서 부르면 컴파일되지 않는다:
///
/// ```compile_fail
/// use school_record_app_lib::db::with_transaction;
/// use rusqlite::Connection;
/// fn opens(conn: &mut Connection) -> Result<(), String> {
///     with_transaction(conn, |_| Ok(()))
/// }
/// let mut conn = Connection::open_in_memory().unwrap();
/// with_transaction(&mut conn, |conn| opens(conn)).unwrap();
/// ```
///
/// 바깥 연결을 클로저가 잡아 우회하는 것도 컴파일되지 않는다(이 호출이 `&mut`로 빌려 가 있다):
///
/// ```compile_fail
/// use school_record_app_lib::db::with_transaction;
/// use rusqlite::Connection;
/// fn opens(conn: &mut Connection) -> Result<(), String> {
///     with_transaction(conn, |_| Ok(()))
/// }
/// let mut conn = Connection::open_in_memory().unwrap();
/// let outer = &mut conn;
/// with_transaction(outer, |_| opens(outer)).unwrap();
/// ```
pub fn with_transaction<T>(
    conn: &mut Connection,
    action: impl FnOnce(&Connection) -> Result<T, String>,
) -> Result<T, String> {
    let conn: &Connection = conn;
    // 위 타입이 막지만, 트랜잭션이 열린 연결이 `&mut`로 들어오는 길(예: 열린 채 남은 연결)을 위한 방어다.
    if !conn.is_autocommit() {
        return Err("내부 오류: 이미 열린 트랜잭션 안에서 트랜잭션을 열려고 했습니다.".to_string());
    }
    // 앞선 쓰기의 저널을 놓지 못한 채로 이어 쓰지 않는다(`release_journal`).
    release_journal(conn)?;
    conn.execute_batch("BEGIN").map_err(|e| e.to_string())?;
    match action(conn) {
        Ok(value) => {
            if let Err(e) = conn.execute_batch("COMMIT") {
                // COMMIT 실패도 트랜잭션을 열어둔다. 반드시 되돌린다.
                let _ = conn.execute_batch("ROLLBACK");
                let _ = release_journal(conn);
                return Err(e.to_string());
            }
            // 커밋은 끝났다. 여기의 실패를 작업의 실패로 알리지 않는다 — 다음 `lock()`이 다시 시도한다.
            let _ = release_journal(conn);
            Ok(value)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            // 원래 오류를 돌려준다. 정리하지 못했으면 다음 `lock()`이 알린다.
            let _ = release_journal(conn);
            Err(e)
        }
    }
}

// ── 내부 헬퍼 ────────────────────────────────────────────────

fn get_version(conn: &Connection) -> Result<u32> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

/// 마이그레이션 한 단계에서 실행할 데이터 변환.
///
/// 인자는 (그 단계의 트랜잭션, 올라갈 목표 버전)이다. **버전 승격과 같은 트랜잭션 안에서**
/// 호출되므로, Err를 돌려주면 데이터 변환과 user_version 승격이 함께 롤백된다.
///
/// 이 훅이 있는 이유는 SQL만으로 할 수 없는 변환이 있기 때문이다. 암호화 키가 필요한
/// 변환이 그렇다. **키가 필요한 단계에 아무것도 하지 않는 훅을 넘기면, 옛 표현의 데이터를
/// 담은 채 버전만 오른 파일이 만들어진다.** 그 파일은 다음에 열릴 때 새 표현으로 읽히므로
/// 복구가 안 된다. 프로덕션 경로는 commands/project.rs의 migrate_schema_impl 하나뿐이다.
pub type MigrationDataStep<'a> = &'a dyn Fn(&Connection, u32) -> Result<(), String>;

/// 현재 버전에서 SCHEMA_VERSION까지 마이그레이션을 단계별로 실행한다.
/// - 각 단계는 rusqlite Transaction으로 감싸 실패 시 자동 ROLLBACK된다.
/// - DDL → `data_step` → user_version 승격이 **한 트랜잭션**이다.
/// - foreign_keys는 트랜잭션 외부에서만 변경 가능하므로, IIFE 종료 후 복구한다.
/// - 각 단계 커밋 전 PRAGMA foreign_key_check로 무결성을 검증한다.
pub fn migrate(
    conn: &mut Connection,
    from: u32,
    data_step: MigrationDataStep<'_>,
) -> Result<(), String> {
    // foreign_keys 변경은 트랜잭션 외부에서만 유효 (SQLite 공식 권고)
    conn.execute_batch("PRAGMA foreign_keys = OFF;")
        .map_err(|e| e.to_string())?;

    // IIFE로 마이그레이션 실행 — 성공·실패 모두 이후 foreign_keys = ON 복구 보장
    let result: Result<(), String> = (|| {
        for v in from..SCHEMA_VERSION {
            let idx = v as usize;
            let sql = MIGRATIONS
                .get(idx)
                .copied()
                .ok_or_else(|| format!("마이그레이션 스크립트 누락: v{v} → v{}", v + 1))?;

            // 앞 단계의 저널을 놓는다. 커밋 **뒤**에 두면 마지막 단계의 실패가 열기를 막는다.
            release_journal(conn)?;

            // Transaction: 스코프 이탈(에러 포함) 시 자동 ROLLBACK
            let tx = conn.transaction().map_err(|e| e.to_string())?;

            if !sql.is_empty() {
                tx.execute_batch(sql).map_err(|e| e.to_string())?;
            }

            // 지켜야 하는 것은 **이 두 문장이 같은 트랜잭션 안에 있다**는 것이다.
            // (둘의 앞뒤 순서는 상관없다 — 어느 쪽이 먼저든 실패하면 함께 롤백된다.)
            // data_step을 트랜잭션 밖으로 빼는 순간 "새 버전인데 데이터는 옛 표현"인
            // 파일이 만들어지고, 그 파일은 다음에 열릴 때 복구가 안 된다.
            //
            // data_step 쪽은 테스트가 잡는다. **user_version 승격 쪽은 못 잡는다** —
            // 커밋 밖으로 빼도 실패 시에는 승격 자체가 일어나지 않아 기존 단언이
            // 그대로 참이고, 차이는 커밋과 승격 사이의 크래시 창에서만 드러난다.
            // 그래서 구조로 막는다: 승격은 `tx`를 받아야만 쓸 수 있다.
            // (`with_purge_marked_transaction`이 표시를 함수 안에 가둔 것과 같은 이유)
            data_step(&tx, v + 1)?;

            // user_version을 pragma_update API로 설정 (format! 없이 안전하게)
            tx.pragma_update(None, "user_version", v + 1)
                .map_err(|e| e.to_string())?;

            // 커밋 전 외래키 무결성 검증 — 위반 행이 하나라도 있으면 롤백.
            //
            // **DDL을 실제로 실행한 단계에서만 돈다.** 이 검사는 전 DB를 훑으므로,
            // 스키마를 바꾸지 않는 단계에서 돌리면 마이그레이션이 만든 위반이 아니라
            // **원래 파일에 있던** 위반을 잡는다. 그러면 그 파일은 열 때마다 같은
            // 지점에서 멈추고, 데이터는 멀쩡한데 앱 안에 탈출구가 없어진다.
            //
            // v2가 그 경우였다. SCHEMA_VERSION이 줄곧 1이라 db::migrate는 배포된
            // 파일에서 한 번도 실행된 적이 없었고, v1→v2는 DDL이 없는데도 모든
            // 사용자 파일이 이 검사를 난생처음 통과해야 했다.
            //
            // 데이터 변환(data_step)이 FK 컬럼을 건드리는 단계를 새로 만든다면
            // 그때는 이 조건을 함께 손봐야 한다. 지금까지의 변환은 TEXT 컬럼의
            // 값만 바꾼다.
            if !sql.is_empty() {
                let mut stmt = tx
                    .prepare("PRAGMA foreign_key_check;")
                    .map_err(|e| e.to_string())?;
                if stmt.exists([]).map_err(|e| e.to_string())? {
                    return Err(format!(
                        "v{v} → v{} 마이그레이션 후 외래키 무결성 위반",
                        v + 1
                    ));
                }
            }

            tx.commit().map_err(|e| e.to_string())?;
        }
        Ok(())
    })();

    // 트랜잭션이 모두 닫힌 후 복구 — 열린 트랜잭션이 없으므로 PRAGMA가 반드시 적용됨
    // 복구 실패 시 conn이 foreign_keys = OFF 상태로 남으므로 에러로 처리
    let fk_result = conn
        .execute_batch("PRAGMA foreign_keys = ON;")
        .map_err(|e| e.to_string());

    // 둘 다 실패하면 `Result::and`는 복구 실패를 버린다. 그러면 커넥션이 세션 내내
    // foreign_keys = OFF로 남아 CASCADE가 안 도는데 아무도 모른다. 합쳐서 올린다.
    //
    // (Err, Err) 분기는 **테스트로 고정할 수 없다.** rusqlite에서
    // `PRAGMA foreign_keys = ON`은 트랜잭션 안에서도 오류가 아니라 조용히 무시되므로
    // 인위적으로 실패시킬 방법이 없다. 지키는 테스트가 없다는 것을 알고 남긴다.
    match (result, fk_result) {
        (Ok(()), fk) => fk,
        (Err(e), Ok(())) => Err(e),
        (Err(e), Err(fk)) => Err(format!("{e}
외래키 설정 복구에도 실패했습니다: {fk}")),
    }
}

// ── 저널 놓기 (macOS) ────────────────────────────────────────
//
// 맥의 OneDrive 폴더에서는 쉬는 사이에 `-journal` 파일이 새 파일로 바뀐다. 독점 모드는 그 핸들을 계속
// 쥐고 있어, 옛 핸들에 쓰면 `ETIMEDOUT`(SQLite 778)이 난다. 그래서 쓰기가 끝날 때마다 SQLite가 저널을
// 닫고 지우게 한다. 설계와 실측은 `docs/plans/mac-onedrive-journal.md`.

const IOERR_TRUNCATE: i32 = 1546;
const REOPEN: &str = "저장 파일의 임시 기록(-journal)을 정리하지 못했습니다. 파일을 닫고 다시 열어 주세요.";

/// 쓰기가 끝난 연결에서 저널을 놓는다. macOS가 아니면 아무것도 하지 않는다.
pub fn release_journal(conn: &Connection) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        release_journal_now(conn)
    } else {
        Ok(())
    }
}

fn reopen_err(e: impl std::fmt::Display) -> String {
    format!("{REOPEN} ({e})")
}

fn pragma_text(conn: &Connection, pragma: &str) -> rusqlite::Result<String> {
    conn.query_row(&format!("PRAGMA {pragma}"), [], |r| r.get(0))
}

/// 값을 바꾸고 SQLite가 그 값을 받아들였는지 확인한다.
fn set_mode(conn: &Connection, name: &str, value: &str) -> Result<(), String> {
    let got = pragma_text(conn, &format!("{name} = {value}")).map_err(reopen_err)?;
    if got.eq_ignore_ascii_case(value) {
        Ok(())
    } else {
        Err(reopen_err(format!("{name} = {got}")))
    }
}

fn set_journal_limit(conn: &Connection, limit: i64) -> Result<(), String> {
    let got: i64 = conn
        .query_row(&format!("PRAGMA journal_size_limit = {limit}"), [], |r| r.get(0))
        .map_err(reopen_err)?;
    if got == limit {
        Ok(())
    } else {
        Err(reopen_err(format!("journal_size_limit = {got}")))
    }
}

fn read_schema(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM sqlite_master", [], |r| r.get(0))
}

fn extended_code(e: &rusqlite::Error) -> Option<i32> {
    e.sqlite_error().map(|f| f.extended_code.get())
}

/// SQLite가 저널을 닫고 지우게 한다. EXCLUSIVE 잠금을 이미 쥐고 있어 이 사이에 잠금은 풀리지 않는다.
/// **`NORMAL`인 동안 다른 문장을 실행하지 말 것** — 읽으면 잠금이 풀린다.
fn close_and_delete_journal(conn: &Connection) -> Result<(), String> {
    let steps = set_mode(conn, "journal_mode", "truncate")
        .and_then(|()| set_mode(conn, "locking_mode", "normal"))
        .and_then(|()| set_mode(conn, "journal_mode", "delete"));
    // 앞 단계가 실패해도 독점은 반드시 되돌린다.
    let restored = set_mode(conn, "locking_mode", "exclusive");
    steps.and(restored)
}

/// `release_journal`의 본체. 테스트가 모든 OS에서 부른다.
///
/// 트랜잭션 안, 메모리 DB, 독점이 아닌 연결에서는 아무것도 하지 않는다.
///
/// **먼저 읽는 것을 빼지 말 것.** 실패한 큰 트랜잭션이 아직 되돌려지지 않았다면 이 읽기가 **쥐고 있는
/// 핸들로** 되돌리기를 끝낸다. 읽지 않고 닫으면 취소됐다고 알린 변경의 일부가 DB에 남는다. 또 스키마를
/// 미리 올려 두어 `NORMAL`인 동안 SQLite가 다시 읽지 않게 한다.
pub(crate) fn release_journal_now(conn: &Connection) -> Result<(), String> {
    if !conn.is_autocommit() || conn.path().map_or(true, str::is_empty) {
        return Ok(());
    }
    if pragma_text(conn, "locking_mode").map_err(reopen_err)? != "exclusive" {
        return Ok(());
    }
    match read_schema(conn) {
        Ok(_) => close_and_delete_journal(conn),
        // 저널 자르기 실패일 수도, **되돌리기 전의 DB 본체 자르기 실패**일 수도 있다. 크기 제한을 잠시
        // 풀어 저널 자르기를 건너뛰게 한 뒤 다시 읽어 가른다.
        Err(e) if extended_code(&e) == Some(IOERR_TRUNCATE) => {
            set_journal_limit(conn, -1)?;
            let again = read_schema(conn);
            set_journal_limit(conn, 0)?;
            match again {
                Ok(_) => close_and_delete_journal(conn),
                Err(e) if extended_code(&e) == Some(IOERR_TRUNCATE) => Err(reopen_err(e)),
                Err(_) => {
                    // 지우지 않고 핸들만 닫은 뒤 새로 읽는다.
                    set_mode(conn, "journal_mode", "memory")?;
                    set_mode(conn, "journal_mode", "delete")?;
                    read_schema(conn).map_err(reopen_err)?;
                    close_and_delete_journal(conn)
                }
            }
        }
        Err(e) => Err(reopen_err(e)),
    }
}

/// `DbState`의 연결을 내주기 전에 부른다. 앱의 연결은 언제나 독점이어야 하므로, `NORMAL`에 남았으면
/// 되돌리고 잠금을 다시 잡은 뒤 저널을 놓는다.
pub fn reclaim_connection(conn: &mut Connection) -> Result<(), String> {
    if conn.is_autocommit() && conn.path().map_or(false, |p| !p.is_empty()) {
        if pragma_text(conn, "locking_mode").map_err(reopen_err)? != "exclusive" {
            set_mode(conn, "locking_mode", "exclusive")?;
            take_exclusive_lock(conn).map_err(reopen_err)?;
        }
    }
    release_journal_now(conn)
}

// ── 공개 API ─────────────────────────────────────────────────

/// 연결이 파일을 놓지 않게 하는 설정. 열기·만들기 모두 **첫 읽기 전에** 건다.
///
/// **같은 파일을 두 창에서 열지 못하게 한다(2026-12-27 감사).** 두 창이 같은 암호화 파일에 쓰면,
/// 한쪽이 비밀번호를 바꾼 뒤 다른 쪽이 옛 키로 저장해 복호화할 수 없는 행이 생긴다.
/// 독점 모드에서는 처음 잡은 잠금을 연결이 닫힐 때까지 놓지 않는다. 첫 읽기의 SHARED만으로
/// 다른 쪽의 쓰기가 막히고, 이어서 빈 독점 트랜잭션(`take_exclusive_lock`)을 열면 읽기도 막힌다.
/// OS 파일 잠금이라 프로세스가 죽으면 OS가 푼다.
///
/// **`journal_size_limit = 0`을 빼지 말 것.** 독점 모드에서는 커밋할 때 `-journal`을 지우지 않고
/// 머리글만 0으로 덮어, 바뀌기 전 페이지 원본(암호화 전 평문, 옛 키의 암호문)이 그 파일에 남는다.
/// 이 설정이 커밋·VACUUM마다 저널을 0바이트로 자른다. 연결마다 거는 설정이라 파일에 저장되지 않는다.
///
/// 잠금을 기다리지 않는다(`busy_timeout` 0). 기본값 5초면 두 번째 창이 매번 5초 멈춘 뒤 실패한다.
/// 잠금을 쥔 뒤에는 다툴 상대가 없으므로 `take_exclusive_lock`이 기본값으로 되돌린다.
fn apply_lock_pragmas(conn: &Connection) -> Result<()> {
    conn.busy_timeout(std::time::Duration::ZERO)?;
    conn.execute_batch("PRAGMA locking_mode = EXCLUSIVE; PRAGMA journal_size_limit = 0;")
}

/// 빈 독점 트랜잭션으로 EXCLUSIVE 잠금을 잡는다. 독점 모드라 연결이 닫힐 때까지 유지된다.
///
/// **검사를 통과한 파일에만 부른다.** 0바이트 파일에 이것을 걸면 SQLite가 빈 DB 머리글을 써
/// 4096바이트가 된다(실측). 거부할 파일은 1바이트도 건드리지 않는다는 `open_existing`의 약속이 깨진다.
///
/// rusqlite API(`&mut Connection`)로 연다. 트랜잭션 안에서 부를 수 없다는 것이 타입으로 고정되므로
/// `transaction_bypass_tests.rs`에 예외가 필요 없다.
fn take_exclusive_lock(conn: &mut Connection) -> Result<()> {
    conn.transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)?
        .commit()?;
    conn.busy_timeout(std::time::Duration::from_secs(5))
}

fn is_busy(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy) | Some(rusqlite::ErrorCode::DatabaseLocked)
    )
}

/// 잠금 다툼이면 `InUse`, 그 밖은 `Db`.
fn open_err(e: rusqlite::Error) -> OpenError {
    if is_busy(&e) { OpenError::InUse } else { OpenError::Db(e) }
}

/// 새 DB 파일 생성 후 스키마 초기화 및 버전 기록. 이 연결도 파일을 독점한다(`apply_lock_pragmas`).
pub fn create_new(db_path: &Path) -> Result<Connection> {
    let mut conn = Connection::open(db_path)?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    apply_lock_pragmas(&conn)?;
    {
        let tx = conn.transaction()?;
        tx.execute_batch(include_str!("schema.sql"))?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
    }
    take_exclusive_lock(&mut conn)?;
    Ok(conn)
}

/// 어느 버전에서도 이 앱의 파일에 반드시 있는 테이블.
///
/// 파일 대화상자는 확장자만 거르므로 다른 프로그램의 `.db`나 잘려서 0바이트가 된
/// 파일이 들어올 수 있다. 예전에는 `get_encryption_status`가 `APP_CONFIGS`를 찾지
/// 못해 **우연히** 걸러냈는데, 그 조회는 이 앱의 옛 파일(v0)까지 같이 막았다.
/// 우연에 기대지 않고 여기서 판별한다.
///
/// 목록에는 **첫 릴리즈부터 있던 테이블만** 넣는다. 나중에 추가된 것을 넣으면 옛
/// 파일이 거부되고, 그건 사용자가 자기 파일을 잃는 것과 같다. 나중에 추가된
/// 테이블을 메우는 일은 마이그레이션의 몫이다.
const CORE_TABLES: &[&str] = &[
    "Student",
    "Area",
    "Activity",
    "AreaActivity",
    "AreaStudent",
    "ActivityRecord",
    "ActivityRecordHistory",
    "Snapshot",
];

/// 기존 DB 파일 열기 — 이 앱의 파일인지와 버전만 검사한다
/// (마이그레이션은 migrate_schema 커맨드에서 별도 실행).
///
/// **여기서 거부한 파일은 1바이트도 건드리지 않는다.** 통과시키면 그다음 단계들이
/// 남의 DB에 `user_version`을 쓰고 그 옆에 사본까지 만든다.
///
/// 다른 창이 쥐고 있으면 `InUse`로 거부한다(`apply_lock_pragmas`). 잠금은 검사를 모두 통과한 뒤에만
/// 잡는다(`take_exclusive_lock` 참고).
pub fn open_existing(db_path: &Path) -> Result<Connection, OpenError> {
    let mut conn = Connection::open(db_path).map_err(OpenError::Db)?;
    conn.execute_batch("PRAGMA foreign_keys = ON;").map_err(OpenError::Db)?;
    apply_lock_pragmas(&conn).map_err(open_err)?;

    // 조회 실패를 "테이블 없음"으로 뭉개지 않는다. 잠긴 파일을 "남의 DB"라고
    // 잘못 알리면 사용자가 멀쩡한 자기 파일을 의심하게 된다.
    let mut missing: Vec<&str> = Vec::new();
    for table in CORE_TABLES {
        let found = conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1",
                [table],
                |_| Ok(()),
            )
            .optional()
            .map_err(open_err)?
            .is_some();
        if !found {
            missing.push(table);
        }
    }
    if !missing.is_empty() {
        return Err(OpenError::NotAppDatabase { missing: missing.join(", ") });
    }

    let db_version = get_version(&conn).map_err(open_err)?;

    if db_version > SCHEMA_VERSION {
        return Err(OpenError::TooNew { db_version, app_version: SCHEMA_VERSION });
    }

    take_exclusive_lock(&mut conn).map_err(open_err)?;
    Ok(conn)
}

// ── 오류 타입 ─────────────────────────────────────────────────

#[derive(Debug)]
pub enum OpenError {
    Db(rusqlite::Error),
    /// DB 파일이 현재 앱보다 상위 버전
    TooNew { db_version: u32, app_version: u32 },
    /// 이 앱이 만든 학생부 파일이 아니다
    NotAppDatabase { missing: String },
    /// 다른 창(다른 실행)이 이 파일을 열고 있다
    InUse,
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Db(e) => write!(f, "데이터베이스 오류: {e}"),
            OpenError::TooNew { db_version, app_version } => write!(
                f,
                "이 파일은 더 최신 버전의 앱에서 생성되었습니다. \
                 앱을 업데이트해주세요. (파일 버전: v{db_version}, 현재 앱: v{app_version})"
            ),
            OpenError::NotAppDatabase { missing } => write!(
                f,
                "이 프로그램에서 만든 학생부 파일이 아닙니다. \
                 다른 파일을 선택해주세요. (파일 안에 {missing} 정보가 없습니다)"
            ),
            OpenError::InUse => write!(
                f,
                "이 파일은 다른 창에서 열려 있습니다. 그 창에서 파일을 닫거나\
                 (왼쪽 메뉴 파일 이름 옆의 ✕) 프로그램을 종료한 뒤 다시 열어 주세요."
            ),
        }
    }
}
