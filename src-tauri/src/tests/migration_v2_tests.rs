//! v1 → v2 마이그레이션 테스트.
//!
//! v2가 바꾸는 것은 DDL이 아니라 **데이터의 표현**이다 —
//! `ActivityRecordHistory.note`와 `Snapshot.memo`가 암호화 대상이 됐다.
//! 그래서 지문 테스트(schema_lock_tests)가 잡아주는 것이 없고, 여기서 본다.
//!
//! 이 모듈이 지키려는 불변식은 셋이다.
//!   1. 버전 승격과 데이터 변환은 한 커밋이다 (둘 중 하나만 남은 파일은 복구가 안 된다).
//!   2. 이미 암호문인 컬럼은 다시 암호화하지 않는다 (이중 암호화 = 복구 불능).
//!   3. 마이그레이션 이후 새로 쓰는 note/memo도 암호문이다 (평문이 섞이면
//!      decrypt_all_data가 실패해 암호화 해제가 영구히 막힌다).

use super::{insert_activity, insert_area, insert_record, insert_student, setup_temp_db_path_state,
            setup_test_db};
use crate::commands::crypto::{
    change_encryption_password_impl, disable_encryption_impl, enable_encryption_impl,
    encrypt_columns_introduced_in, is_purge_pending, resolve_data_key,
};
use crate::commands::project::{backup_project_impl, migrate_schema_impl};
use crate::commands::record::{
    get_record_history_impl, save_snapshot_internal, update_history_note_impl,
};
use crate::commands::snapshot::{
    create_snapshot_impl, get_snapshots_impl, update_snapshot_memo_impl,
};
use crate::crypto::decrypt;
use crate::db;
use crate::state::{CryptoState, CryptoStateHandle, DbPathState, DbState};
use rusqlite::Connection;
use std::sync::Mutex;

// ── 헬퍼 ─────────────────────────────────────────────────────

fn crypto_state(key: Option<[u8; 32]>) -> CryptoStateHandle {
    Mutex::new(CryptoState { key, salt: key.map(|_| vec![42u8; 16]) })
}

/// 원문(raw) 그대로 읽는다. 암호문인지 평문인지 판정하려면 복호화를 거치면 안 된다.
fn raw_col(conn: &Connection, table: &str, column: &str) -> Vec<(i64, Option<String>)> {
    let sql = format!("SELECT id, {column} FROM {table} ORDER BY id");
    let mut stmt = conn.prepare(&sql).unwrap();
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    rows
}

/// 읽기 경로를 거쳐 나온 note들. 화면에 보이는 값과 같다.
fn plain_notes(conn: &Connection, act: i64, stu: i64, key: Option<[u8; 32]>) -> Vec<String> {
    get_record_history_impl(conn, act, stu, 100, 0, key)
        .unwrap()
        .iter()
        .filter_map(|h| h.note.clone())
        .collect()
}

fn backup_files(dir: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.file_name().to_string_lossy().to_string()))
        .filter(|n| n.contains("backup"))
        .collect()
}

fn user_version(conn: &Connection) -> u32 {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap()
}

/// 기록 하나 + 히스토리 두 줄(note 있는 것/NULL) + 스냅샷 두 개(memo 있는 것/NULL).
/// 전부 평문 상태다.
fn seed_plaintext(conn: &mut Connection) -> (i64, i64) {
    let stu = insert_student(conn, 1, 1, 1, "홍길동");
    let area = insert_area(conn, "자율활동", 500);
    let act = insert_activity(conn, "학급회의");
    conn.execute(
        "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
        rusqlite::params![area, act],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)",
        rusqlite::params![area, stu],
    )
    .unwrap();
    insert_record(conn, act, stu, "학급 회의를 주도함");

    // note가 있는 줄 / NULL인 줄을 섞는다. NULL에서 터지지 않아야 한다.
    save_snapshot_internal(conn, act, stu, Some("첫 메모"), None).unwrap();
    conn.execute(
        "INSERT INTO ActivityRecordHistory (activity_record_id, content, note)
         SELECT id, content, NULL FROM ActivityRecord WHERE activity_id=?1 AND student_id=?2",
        rusqlite::params![act, stu],
    )
    .unwrap();

    create_snapshot_impl(conn, Some("스냅샷 메모".to_string()), None).unwrap();
    create_snapshot_impl(conn, None, None).unwrap();

    (act, stu)
}

/// "v1 시점에 암호화가 켜져 있던 파일"을 만든다.
///
/// 현재 코드의 `enable_encryption_impl`은 note/memo까지 암호화하므로(v2 동작),
/// 그 둘만 평문으로 되돌리고 user_version을 1로 내려 v1 파일을 재현한다.
fn make_v1_encrypted(
    conn: &mut Connection,
    crypto: &CryptoStateHandle,
    path_state: &DbPathState,
    password: &str,
) -> [u8; 32] {
    enable_encryption_impl(conn, crypto, path_state, password).unwrap();
    let key = resolve_data_key(conn, crypto).unwrap().unwrap();

    // v1 파일은 "since_version이 1인 컬럼만 암호문"인 상태다. 목록을 손으로 적으면
    // 다음에 컬럼이 늘었을 때 픽스처가 조용히 낡아, 그 컬럼을 평문으로 되돌리지 않은
    // 채 "v1 파일"이라고 부르게 된다 — 그러면 변환 테스트가 그 컬럼을 보지 않는다.
    for spec in crate::commands::crypto::ENCRYPTED_COLUMNS
        .iter()
        .filter(|c| c.since_version > 1)
    {
        let (table, column) = (spec.table, spec.column);
        for (id, value) in raw_col(conn, table, column) {
            let Some(value) = value else { continue };
            let plain = decrypt(&value, &key).unwrap();
            conn.execute(
                &format!("UPDATE {table} SET {column}=?1 WHERE id=?2"),
                rusqlite::params![plain, id],
            )
            .unwrap();
        }
    }
    conn.pragma_update(None, "user_version", 1u32).unwrap();
    key
}

// ── 시나리오: v1 + 암호화 켜짐 ───────────────────────────────

#[test]
fn test_v1_encrypted_migrates_note_and_memo() {
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    let (act, stu) = seed_plaintext(&mut conn);
    let key = make_v1_encrypted(&mut conn, &crypto, &path_state, "password");

    // since_version=1 컬럼은 마이그레이션이 건드리면 안 된다(이중 암호화 방지).
    // 그 증거는 "바이트가 그대로인가"뿐이다.
    let before_names = raw_col(&conn, "Student", "name");
    let before_contents = raw_col(&conn, "ActivityRecord", "content");
    let before_hist_contents = raw_col(&conn, "ActivityRecordHistory", "content");

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto).unwrap();

    assert_eq!(user_version(&conn), db::SCHEMA_VERSION);
    assert_eq!(raw_col(&conn, "Student", "name"), before_names);
    assert_eq!(raw_col(&conn, "ActivityRecord", "content"), before_contents);
    assert_eq!(
        raw_col(&conn, "ActivityRecordHistory", "content"),
        before_hist_contents,
        "since_version=1 컬럼을 다시 암호화하면 이중 암호화가 된다"
    );

    // note/memo는 암호문이 됐고, 그 키로 복호화하면 원래 값이 나온다.
    for (table, column, expected) in [
        ("ActivityRecordHistory", "note", "첫 메모"),
        ("Snapshot", "memo", "스냅샷 메모"),
    ] {
        let values: Vec<String> = raw_col(&conn, table, column)
            .into_iter()
            .filter_map(|(_, v)| v)
            .collect();
        assert_eq!(values.len(), 1, "{table}.{column}: NULL 줄은 그대로여야 한다");
        assert_ne!(values[0], expected, "{table}.{column}이 평문으로 남아 있다");
        assert_eq!(decrypt(&values[0], &key).unwrap(), expected);
    }

    // 읽기 경로는 평문을 돌려준다.
    let history = get_record_history_impl(&conn, act, stu, 10, 0, Some(key)).unwrap();
    let notes: Vec<_> = history.iter().filter_map(|h| h.note.clone()).collect();
    assert_eq!(notes, vec!["첫 메모".to_string()]);
    let snaps = get_snapshots_impl(&conn, Some(key)).unwrap();
    let memos: Vec<_> = snaps.iter().filter_map(|s| s.memo.clone()).collect();
    assert_eq!(memos, vec!["스냅샷 메모".to_string()]);

    // 마이그레이션은 정리 표시를 남기고, 성공하면 곧바로 정리하고 표시를 지운다.
    // 표시가 남아 있다면 정리가 끝나지 않은 것이고, 설정 화면에 경고가 뜬다.
    assert!(!is_purge_pending(&conn).unwrap());

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_v1_plaintext_file_only_bumps_version() {
    let mut conn = setup_test_db();
    let (_path_state, dir) = setup_temp_db_path_state();
    conn.pragma_update(None, "user_version", 1u32).unwrap();
    seed_plaintext(&mut conn);
    let before_notes = raw_col(&conn, "ActivityRecordHistory", "note");
    let before_memos = raw_col(&conn, "Snapshot", "memo");

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto_state(None)).unwrap();

    assert_eq!(user_version(&conn), db::SCHEMA_VERSION);
    assert_eq!(raw_col(&conn, "ActivityRecordHistory", "note"), before_notes);
    assert_eq!(raw_col(&conn, "Snapshot", "memo"), before_memos);
    assert!(
        !is_purge_pending(&conn).unwrap(),
        "바꾼 행이 없으면 정리 표시도 남기지 않는다"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_v2_file_is_untouched() {
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    seed_plaintext(&mut conn);
    enable_encryption_impl(&mut conn, &crypto, &path_state, "password").unwrap();

    let before_notes = raw_col(&conn, "ActivityRecordHistory", "note");
    let before_memos = raw_col(&conn, "Snapshot", "memo");

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto).unwrap();

    // migrate_schema_impl은 from >= SCHEMA_VERSION에서 곧바로 반환하므로, 위 호출만으로는
    // 변환 로직이 아예 실행되지 않는다. 그것이 no-op이라는 것은 증명하지 못한다.
    // 변환 함수를 직접 돌려 "이미 v2인 데이터에 돌려도 바뀌지 않는다"를 본다.
    let key = resolve_data_key(&conn, &crypto).unwrap();
    assert_eq!(
        encrypt_columns_introduced_in(&conn, key, 2).unwrap(),
        0,
        "이미 암호문이면 바꿀 행이 없어야 한다"
    );

    // 재암호화됐다면 nonce가 달라져 바이트가 바뀐다.
    assert_eq!(raw_col(&conn, "ActivityRecordHistory", "note"), before_notes);
    assert_eq!(raw_col(&conn, "Snapshot", "memo"), before_memos);
    let _ = std::fs::remove_dir_all(dir);
}

// ── 원자성 ───────────────────────────────────────────────────

#[test]
fn test_locked_file_refuses_to_migrate() {
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    seed_plaintext(&mut conn);
    make_v1_encrypted(&mut conn, &crypto, &path_state, "password");

    // 잠금 상태 재현 — 키를 잊은 CryptoState로 마이그레이션을 시도한다.
    let locked = crypto_state(None);
    let before_notes = raw_col(&conn, "ActivityRecordHistory", "note");

    let mut conn = conn;
    let err = migrate_schema_impl(&mut conn, &locked).unwrap_err();

    assert!(err.contains("잠금"), "잠금 상태임을 알려야 한다: {err}");
    assert_eq!(
        user_version(&conn),
        1,
        "키가 없으면 버전을 올리면 안 된다 — v2인데 note가 평문인 파일은 복구가 안 된다"
    );
    assert_eq!(raw_col(&conn, "ActivityRecordHistory", "note"), before_notes);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_existing_orphan_rows_do_not_block_a_no_ddl_migration() {
    // 커밋 전 `PRAGMA foreign_key_check`는 DDL을 실제로 실행한 단계에서만 돈다.
    //
    // 그러지 않으면 이 검사가 마이그레이션이 만든 위반이 아니라 **원래 파일에 있던**
    // 위반을 잡는다. SCHEMA_VERSION이 줄곧 1이라 db::migrate는 배포된 파일에서 한 번도
    // 돈 적이 없었고, DDL이 없는 v1→v2에서 모든 사용자 파일이 이 검사를 난생처음
    // 통과해야 했다. 고아 행이 하나라도 있으면 그 파일은 열 때마다 같은 지점에서
    // 멈추고, 데이터는 멀쩡한데 앱 안에 탈출구가 없어진다.
    //
    // (커밋 후 실패 경로가 이것뿐이었으므로, "user_version 승격이 트랜잭션 안에
    //  있다"는 것을 직접 겨냥하는 테스트는 더 이상 만들 수 없다. db.rs 주석 참고 —
    //  그쪽은 구조로 막는다. 훅이 실패하는 경우는 아래 테스트가 지킨다.)
    let mut conn = setup_test_db();
    conn.pragma_update(None, "user_version", 1u32).unwrap();
    seed_plaintext(&mut conn);

    // 외부 도구로 FK를 끄고 편집한 파일을 흉내낸다.
    conn.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
    conn.execute(
        "INSERT INTO ActivityRecordHistory (activity_record_id, content, note)
         VALUES (999999, '고아 행', '고아 메모')",
        [],
    )
    .unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto_state(None)).unwrap();

    assert_eq!(user_version(&conn), db::SCHEMA_VERSION);
    let fk_on: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fk_on, 1, "끝난 뒤 foreign_keys는 ON으로 복구되어야 한다");
}

#[test]
fn test_migration_is_idempotent_when_already_ciphertext() {
    // 마이그레이션이 실패해 v1에 머무른 파일은 닫히지 않는다. 그 사이에 새 표현으로
    // 쓰인 행이 다음 열기에서 한 번 더 변환되면 이중 암호화가 된다.
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    seed_plaintext(&mut conn);
    let key = make_v1_encrypted(&mut conn, &crypto, &path_state, "password");

    // v1 파일에 이미 암호문인 메모가 섞인 상태를 만든다.
    let already = crate::crypto::encrypt("이미 암호문", &key).unwrap();
    conn.execute(
        "INSERT INTO Snapshot (memo) VALUES (?1)",
        rusqlite::params![already.clone()],
    )
    .unwrap();

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto).unwrap();

    let memos: Vec<String> = raw_col(&conn, "Snapshot", "memo")
        .into_iter()
        .filter_map(|(_, v)| v)
        .collect();
    assert!(
        memos.contains(&already),
        "이미 이 키로 암호화된 값은 그대로 두어야 한다"
    );
    // 한 번의 복호화로 평문이 나와야 한다. 두 번 암호화됐다면 암호문이 나온다.
    for m in &memos {
        let plain = decrypt(m, &key).unwrap();
        assert!(!plain.contains(':'), "이중 암호화된 값이 있다: {plain}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

// ── 마이그레이션 이후의 쓰기 경로 (회귀 방지) ────────────────

/// 이 테스트가 없으면 "암호화를 영영 끌 수 없는 파일"이 그대로 나간다.
///
/// `ENCRYPTED_COLUMNS`에 컬럼만 추가하고 개별 행 쓰기 경로를 고치지 않으면,
/// 마이그레이션 이후 새로 쓰는 note/memo가 평문으로 저장된다. 그러면 한 컬럼에
/// 평문과 암호문이 섞이고, `decrypt_all_data`가 평문 행에서 실패해
/// 암호화 해제와 비밀번호 변경이 **영구히** 막힌다.
///
/// disable_encryption이 성공한다는 것은 곧 ENCRYPTED_COLUMNS의 모든 컬럼이
/// 빠짐없이 암호문이라는 뜻이기도 하다 — decrypt_all_data가 전부를 훑기 때문이다.
#[test]
fn test_writes_after_migration_do_not_block_disable() {
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    let (act, stu) = seed_plaintext(&mut conn);
    make_v1_encrypted(&mut conn, &crypto, &path_state, "password");

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto).unwrap();
    let mut conn = conn;
    let key = resolve_data_key(&conn, &crypto).unwrap();

    // 마이그레이션 이후 새로 쓰는 메모들 — 화면에서 오는 모든 경로를 흉내낸다.
    crate::commands::record::upsert_record_impl(&conn, act, stu, "내용을 고침", key).unwrap();
    save_snapshot_internal(&conn, act, stu, Some("마이그레이션 뒤 메모"), key).unwrap();
    // 반환값도 본다. 프론트엔드는 이 값을 그대로 목록에 꽂으므로, 저장한 암호문을
    // 돌려주면 사용자 화면에 `nonce:cipher`가 그대로 뜬다.
    let created = create_snapshot_impl(&mut conn, Some("마이그레이션 뒤 스냅샷".to_string()), key).unwrap();
    assert_eq!(
        created.memo.as_deref(),
        Some("마이그레이션 뒤 스냅샷"),
        "만든 직후 목록에 보여줄 값은 평문이어야 한다"
    );
    // 편집 경로(#62)도 같은 관문을 지나야 한다. save_snapshot_internal이 넣은 행이 이
    // 셀의 가장 최근 행이고 create_snapshot_impl은 내용이 같아 행을 더하지 않으므로,
    // 가장 최근 행의 note를 고치면 위에서 쓴 note를 덮는다 — 아래 단정이 그에 맞다.
    let latest = get_record_history_impl(&conn, act, stu, 10, 0, key).unwrap()[0].id;
    update_history_note_impl(&conn, latest, Some("편집한 메모".to_string()), key).unwrap();
    update_snapshot_memo_impl(&conn, created.id, Some("편집한 스냅샷 메모".to_string()), key)
        .unwrap();

    // 여기가 핵심 — 평문이 하나라도 섞였다면 복호화가 실패해 Err가 된다.
    disable_encryption_impl(&mut conn, &crypto, &path_state).unwrap();

    let notes: Vec<String> = raw_col(&conn, "ActivityRecordHistory", "note")
        .into_iter()
        .filter_map(|(_, v)| v)
        .collect();
    assert!(notes.contains(&"편집한 메모".to_string()));
    assert!(notes.contains(&"첫 메모".to_string()));
    let memos: Vec<String> = raw_col(&conn, "Snapshot", "memo")
        .into_iter()
        .filter_map(|(_, v)| v)
        .collect();
    assert!(memos.contains(&"편집한 스냅샷 메모".to_string()));
    assert!(memos.contains(&"스냅샷 메모".to_string()));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_change_password_roundtrip_keeps_note_and_memo() {
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    let (act, stu) = seed_plaintext(&mut conn);
    make_v1_encrypted(&mut conn, &crypto, &path_state, "old_password");

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto).unwrap();
    let mut conn = conn;

    change_encryption_password_impl(&mut conn, &crypto, &path_state, "old_password", "new_password")
        .unwrap();

    let new_key = resolve_data_key(&conn, &crypto).unwrap();
    let history = get_record_history_impl(&conn, act, stu, 10, 0, new_key).unwrap();
    assert!(history.iter().any(|h| h.note.as_deref() == Some("첫 메모")));
    let snaps = get_snapshots_impl(&conn, new_key).unwrap();
    assert!(snaps.iter().any(|s| s.memo.as_deref() == Some("스냅샷 메모")));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_import_and_replace_notes_are_encrypted() {
    // 앱이 자동으로 붙이는 note("import", "치환 적용 전" 등)도 암호화 대상이다.
    // 하나라도 평문으로 남으면 위 테스트가 말하는 상태가 된다.
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    let (act, stu) = seed_plaintext(&mut conn);
    enable_encryption_impl(&mut conn, &crypto, &path_state, "password").unwrap();
    let key = resolve_data_key(&conn, &crypto).unwrap();

    crate::commands::record::bulk_import_records_impl(
        &conn,
        &[crate::types::ImportRecordInput {
            grade: 1,
            class_num: 1,
            number: 1,
            name: Some("홍길동".to_string()),
            activity_id: act,
            content: "엑셀에서 가져온 내용".to_string(),
            rows: vec![],
            activity_name: None,
        }],
        &[],
        key,
    )
    .unwrap();

    // 'import'는 SQL 리터럴이었다. 바인딩으로 바꾸지 않으면 여기서 평문으로 남는다.
    // 빠른 교체가 같은 히스토리 행의 note를 덮어쓰므로(중복 제거 설계) 지금 확인한다.
    let notes = plain_notes(&conn, act, stu, key);
    assert!(notes.iter().any(|n| n == "import"), "{notes:?}");
    assert!(notes.iter().any(|n| n == "가져오기 전"), "{notes:?}");

    crate::commands::record::bulk_quick_replace_impl(&conn, 1, "가져온", "들여온", key).unwrap();

    for (_, note) in raw_col(&conn, "ActivityRecordHistory", "note") {
        let Some(note) = note else { continue };
        decrypt(&note, &key.unwrap())
            .unwrap_or_else(|e| panic!("평문으로 저장된 note가 있다: {note} ({e})"));
    }

    // 저장만 맞고 조회가 틀리면 화면에 암호문이 그대로 찍힌다.
    let notes = plain_notes(&conn, act, stu, key);
    assert!(notes.iter().any(|n| n == "빠른 텍스트 교체"), "{notes:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_migration_marks_purge_when_rows_change() {
    // 변환 함수가 **스스로** 정리 표시를 남기는지 본다. 표시가 변경과 같은 커밋에
    // 들어가는 것은 호출부 구조가 보장한다(db::migrate가 트랜잭션을 연다) — 그쪽은
    // test_data_step_error_rolls_back_its_own_writes가 지킨다. 여기서 고정하는 것은
    // "호출부가 따로 표시를 남겨 줘야 하는 게 아니다"라는 사실이다.
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    seed_plaintext(&mut conn);
    let key = make_v1_encrypted(&mut conn, &crypto, &path_state, "password");

    let changed = encrypt_columns_introduced_in(&conn, Some(key), 2).unwrap();
    assert!(changed > 0);
    assert!(
        is_purge_pending(&conn).unwrap(),
        "평문이 프리 페이지에 남으므로 정리 표시를 남겨야 한다"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_encrypt_columns_introduced_in_is_noop_without_key() {
    let mut conn = setup_test_db();
    seed_plaintext(&mut conn);
    let before = raw_col(&conn, "Snapshot", "memo");
    assert_eq!(encrypt_columns_introduced_in(&conn, None, 2).unwrap(), 0);
    assert_eq!(raw_col(&conn, "Snapshot", "memo"), before);
}

// ── 방어 장치를 하나씩 떼어 보는 테스트 ──────────────────────
//
// 이중 암호화는 두 겹으로 막는다: since_version 필터와 시행 복호화.
// 둘이 서로를 가리면 어느 한쪽을 지우는 회귀가 아무 테스트도 빨갛게 만들지 못한다.
// 아래 두 테스트는 각각 한 겹만 지킨다.

#[test]
fn test_v2_step_does_not_touch_v1_columns() {
    // since_version 필터만 지키는 테스트.
    //
    // 시행 복호화는 "이미 이 키로 암호화된 값"을 걸러낸다. 그래서 v1 컬럼이 암호문인
    // 평범한 상태에서는 필터를 지워도 아무 일이 일어나지 않아 회귀가 드러나지 않는다.
    // 시행 복호화가 걸러내지 못하는 상태 — v1 컬럼이 **평문**인 상태 — 를 일부러 만든다.
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    seed_plaintext(&mut conn);
    let key = make_v1_encrypted(&mut conn, &crypto, &path_state, "password");

    for (id, value) in raw_col(&conn, "Student", "name") {
        let plain = decrypt(&value.unwrap(), &key).unwrap();
        conn.execute(
            "UPDATE Student SET name=?1 WHERE id=?2",
            rusqlite::params![plain, id],
        )
        .unwrap();
    }
    let before = raw_col(&conn, "Student", "name");
    assert_eq!(before[0].1.as_deref(), Some("홍길동"));

    encrypt_columns_introduced_in(&conn, Some(key), 2).unwrap();

    assert_eq!(
        raw_col(&conn, "Student", "name"),
        before,
        "v2 단계는 since_version=1 컬럼을 건드리면 안 된다"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_data_key_is_refused_until_migration_finishes() {
    // 마이그레이션이 끝나지 않은 파일에 새 표현으로 쓰는 것을 막는 가드.
    // 암호화 경로 셋과 데이터 키 조회가 **모두** 같은 가드를 지나야 한다 —
    // 하나만 열려 있으면 그 경로로 정확히 "v1인데 메모는 암호문"인 파일이 만들어진다.
    let mut conn = setup_test_db();
    let (path_state, dir) = setup_temp_db_path_state();
    let crypto = crypto_state(None);
    seed_plaintext(&mut conn);
    make_v1_encrypted(&mut conn, &crypto, &path_state, "password");

    const GUARD: &str = "파일 형식 업데이트가 끝나지 않았습니다";
    let err = resolve_data_key(&conn, &crypto).unwrap_err();
    assert!(err.contains(GUARD), "resolve_data_key: {err}");

    let err = disable_encryption_impl(&mut conn, &crypto, &path_state).unwrap_err();
    assert!(err.contains(GUARD), "disable: {err}");

    let err = enable_encryption_impl(&mut conn, &crypto, &path_state, "password").unwrap_err();
    assert!(err.contains(GUARD), "enable: {err}");

    let err =
        change_encryption_password_impl(&mut conn, &crypto, &path_state, "password", "newpassword")
            .unwrap_err();
    assert!(err.contains(GUARD), "change_password: {err}");

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto).unwrap();
    assert!(
        resolve_data_key(&conn, &crypto).unwrap().is_some(),
        "마이그레이션이 끝나면 통과해야 한다"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_data_step_error_rolls_back_its_own_writes() {
    // 훅이 몇 행을 바꾼 뒤 실패하는 경우 — 프로덕션에서 가장 있을 법한 실패다.
    let mut conn = setup_test_db();
    conn.pragma_update(None, "user_version", 1u32).unwrap();
    seed_plaintext(&mut conn);
    let before = raw_col(&conn, "Snapshot", "memo");

    let mut conn = conn;
    let err = db::migrate(&mut conn, 1, &|tx, _| {
        tx.execute("UPDATE Snapshot SET memo='바뀐 메모' WHERE memo IS NOT NULL", [])
            .map_err(|e| e.to_string())?;
        Err("변환 도중 실패".to_string())
    })
    .unwrap_err();

    assert!(err.contains("변환 도중 실패"), "{err}");
    assert_eq!(user_version(&conn), 1);
    assert_eq!(
        raw_col(&conn, "Snapshot", "memo"),
        before,
        "훅이 이미 쓴 행도 함께 롤백되어야 한다"
    );
}

#[test]
fn test_missing_app_configs_does_not_block_version_bump() {
    // 암호화 키를 확보하려고 APP_CONFIGS를 읽는 것이 DDL 단계보다 **먼저**다.
    // 무심코 조회하면 그 테이블이 없는 파일은 버전조차 올라가지 못한다.
    //
    // 주장 범위는 여기까지다. 그런 파일이 **쓸 수 있게 된다**는 뜻이 아니다 —
    // schema.sql은 db::create_new에서만 실행되므로 APP_CONFIGS는 끝내 생기지 않는다.
    let conn = setup_test_db();
    conn.execute_batch("DROP TABLE APP_CONFIGS").unwrap();
    conn.pragma_update(None, "user_version", 0u32).unwrap();

    let (_path_state, dir) = setup_temp_db_path_state();
    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto_state(None)).unwrap();

    assert_eq!(user_version(&conn), db::SCHEMA_VERSION);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_missing_app_configs_does_not_block_opening() {
    // 위 테스트가 지키는 경로에 **도달할 수 있어야** 의미가 있다.
    //
    // 프론트엔드는 잠금 해제 여부를 정하려고 마이그레이션보다 먼저
    // get_encryption_status를 부른다. 그 조회가 `no such table: APP_CONFIGS`로
    // 실패하면, 마이그레이션이 v0 파일을 정식 지원해도 사용자는 거기에 닿지 못한 채
    // 자기 파일을 열 방법을 잃는다. 이 순서는 뒤집을 수 없다 — 키를 쥔 채로 변환해야
    // 하므로 잠금 해제가 먼저여야 한다. 그래서 조회 쪽이 v0를 견뎌야 한다.
    let conn = setup_test_db();
    conn.execute_batch("DROP TABLE APP_CONFIGS").unwrap();
    conn.pragma_update(None, "user_version", 0u32).unwrap();

    let status = crate::commands::crypto::get_encryption_status_impl(&conn, &crypto_state(None))
        .expect("APP_CONFIGS가 없어도 상태 조회는 성공해야 한다");

    assert!(!status.enabled, "암호화 기능이 생기기 전 파일이다");
    assert!(!status.unlocked);
    assert!(!status.purge_pending, "표시를 남긴 적이 없는 파일이다");
}

// ── 실제 파일에 평문이 남는가 ────────────────────────────────
//
// 이 절만 in-memory DB를 벗어난다. 나머지 테스트가 쓰는 `setup_test_db`는
// `Connection::open_in_memory`라, 프리 페이지나 백업 **파일**에 평문이 남는지를
// 원리상 검증할 수 없다.
//
// `freelist_count == 0`은 평문 부재의 증거가 못 된다. 암호문이 평문보다 길어 행이
// 새 페이지로 옮겨가면 옛 이미지는 여전히 **할당된** 페이지의 슬랙에 남고, freelist에는
// 잡히지 않는다. 그래서 파일 바이트를 직접 훑는다.

/// 파일 바이트 안에 이 문자열이 있는가. 내용은 출력하지 않는다.
fn file_contains(path: &std::path::Path, needle: &str) -> bool {
    let bytes = std::fs::read(path).unwrap();
    bytes
        .windows(needle.len())
        .any(|w| w == needle.as_bytes())
}

/// 파일로 된 v1 암호화 DB를 만든다. 반환: (connection, db 경로)
fn file_v1_encrypted(
    dir: &std::path::Path,
    path_state: &DbPathState,
    marker: &str,
) -> (Connection, std::path::PathBuf) {
    let db_path = dir.join("test.db");
    let _ = std::fs::remove_file(&db_path);
    let mut conn = Connection::open(&db_path).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    conn.execute_batch(include_str!("../schema.sql")).unwrap();
    conn.pragma_update(None, "user_version", db::SCHEMA_VERSION)
        .unwrap();

    let stu = insert_student(&conn, 1, 1, 1, "홍길동");
    let act = insert_activity(&conn, "학급회의");
    insert_record(&conn, act, stu, "학급 회의를 주도함");
    save_snapshot_internal(&conn, act, stu, Some(marker), None).unwrap();

    // 메모를 넉넉히 만든다. 한두 줄만 있으면 암호문으로 바꿀 때 같은 페이지 안에서
    // 정리되면서 옛 평문이 그대로 덮어써져, 정리(VACUUM)를 빼도 테스트가 통과한다.
    // 그러면 이 테스트가 이름이 약속한 것을 지키지 못한다.
    for i in 0..200 {
        create_snapshot_impl(&mut conn, Some(format!("{marker}{i}")), None).unwrap();
    }

    let crypto = crypto_state(None);
    make_v1_encrypted(&mut conn, &crypto, path_state, "password");
    (conn, db_path)
}

#[test]
fn test_migration_leaves_no_plaintext_memo_in_the_file() {
    // 변환은 UPDATE다. 옛 페이지에 평문이 남으므로 커밋 뒤 정리(VACUUM)가 돌아야 한다.
    let (path_state, dir) = setup_temp_db_path_state();
    const MARKER: &str = "평문마커_학생이름_홍길동";
    let (conn, db_path) = file_v1_encrypted(&dir, &path_state, MARKER);
    let crypto = crypto_state(None);
    crate::commands::crypto::unlock_encryption_impl(&conn, &crypto, "password").unwrap();

    assert!(
        file_contains(&db_path, MARKER),
        "변환 전에는 파일에 평문이 있어야 한다 (테스트 전제)"
    );

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto).unwrap();
    drop(conn);

    assert!(
        !file_contains(&db_path, MARKER),
        "변환 후 파일 안에 평문 메모가 남아 있다"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_backup_taken_after_migration_has_no_plaintext_memo() {
    // 열 때마다 만드는 백업은 마이그레이션 **뒤에** 떠야 한다(HomeView 참고).
    // 앞에 뜨면 그 사본에 평문 메모가 담긴 채 본 DB만 암호화되고, 앱은 백업을
    // 스캔하지도 지우지도 않으므로 비밀번호 없이 읽히는 파일이 영구히 남는다.
    let (path_state, dir) = setup_temp_db_path_state();
    const MARKER: &str = "평문마커_스냅샷메모";
    let (conn, _db_path) = file_v1_encrypted(&dir, &path_state, MARKER);
    let crypto = crypto_state(None);
    crate::commands::crypto::unlock_encryption_impl(&conn, &crypto, "password").unwrap();

    let db_state = DbState(Mutex::new(Some(conn)));
    {
        let mut guard = db_state.0.lock().unwrap();
        migrate_schema_impl(guard.as_mut().unwrap(), &crypto).unwrap();
    }
    backup_project_impl(&db_state, &path_state).unwrap();

    let backups = backup_files(&dir);
    assert_eq!(backups.len(), 1, "열 때마다 백업 하나는 만들어져야 한다");
    assert!(
        !file_contains(&dir.join(&backups[0]), MARKER),
        "백업 사본에 평문 메모가 들어 있다"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_failed_migration_leaves_no_new_copy() {
    // 변환이 실패하면 백업도 만들어지지 않는다(프론트엔드가 migrate 실패 시
    // backup을 부르지 않는다). 반복 실패해도 평문 사본이 쌓이지 않는다.
    let (path_state, dir) = setup_temp_db_path_state();
    const MARKER: &str = "평문마커_실패";
    let (conn, _) = file_v1_encrypted(&dir, &path_state, MARKER);
    let crypto = crypto_state(None);
    crate::commands::crypto::unlock_encryption_impl(&conn, &crypto, "password").unwrap();
    conn.execute_batch(
        "CREATE TRIGGER block BEFORE UPDATE ON Snapshot
         BEGIN SELECT RAISE(ABORT, '테스트'); END;",
    )
    .unwrap();

    let mut conn = conn;
    for _ in 0..3 {
        migrate_schema_impl(&mut conn, &crypto).unwrap_err();
    }
    assert_eq!(user_version(&conn), 1);
    assert!(
        backup_files(&dir).is_empty(),
        "실패가 반복돼도 사본이 쌓이면 안 된다: {:?}",
        backup_files(&dir)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_backup_is_refused_before_migration() {
    // 백업이 마이그레이션보다 먼저 돌면 평문 메모 사본이 만들어진다. 호출 순서를
    // 프론트엔드의 약속으로만 두면 되돌려도 아무것도 걸리지 않으므로 여기서 막는다.
    let (path_state, dir) = setup_temp_db_path_state();
    let (conn, _) = file_v1_encrypted(&dir, &path_state, "평문마커");

    let db_state = DbState(Mutex::new(Some(conn)));
    let err = backup_project_impl(&db_state, &path_state).unwrap_err();
    assert!(err.contains("파일 형식 업데이트가 끝나지 않았습니다"), "{err}");
    assert!(backup_files(&dir).is_empty());

    {
        let mut guard = db_state.0.lock().unwrap();
        let conn = guard.as_mut().unwrap();
        let crypto = crypto_state(None);
        crate::commands::crypto::unlock_encryption_impl(conn, &crypto, "password").unwrap();
        migrate_schema_impl(conn, &crypto).unwrap();
    }
    backup_project_impl(&db_state, &path_state).unwrap();
    assert_eq!(backup_files(&dir).len(), 1);

    let _ = std::fs::remove_dir_all(dir);
}

// ── 암호화를 쓰지 않던 파일의 생애 ───────────────────────────
//
// 배포된 파일의 다수가 이 경로다. v1 평문 → v2 → (나중에) 암호화 켜기.
// 마이그레이션 자체는 버전만 올리므로 조용히 지나가지만, **그 뒤에 암호화를 켜는
// 시점에야** note/memo가 처음으로 암호화된다. 그 지점이 깨지면 사용자는 암호화를
// 켠 줄 알지만 메모만 평문으로 남는다.

#[test]
fn test_plaintext_v1_migrates_then_encrypts_when_enabled_later() {
    let mut conn = setup_test_db();
    conn.pragma_update(None, "user_version", 1u32).unwrap();
    let (path_state, dir) = setup_temp_db_path_state();
    let (act, stu) = seed_plaintext(&mut conn);

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto_state(None)).unwrap();
    let mut conn = conn;

    // 1) 마이그레이션은 버전만 올린다. 암호화를 안 쓰니 바꿀 것이 없다.
    assert_eq!(user_version(&conn), db::SCHEMA_VERSION);
    let notes_after_migrate = raw_col(&conn, "ActivityRecordHistory", "note");
    assert!(
        notes_after_migrate.iter().any(|(_, v)| v.as_deref() == Some("첫 메모")),
        "암호화를 쓰지 않는 파일의 메모는 평문 그대로여야 한다"
    );

    // 2) 사용자가 이제 암호화를 켠다. 이때 note/memo도 함께 암호화되어야 한다.
    let crypto = crypto_state(None);
    enable_encryption_impl(&mut conn, &crypto, &path_state, "password").unwrap();
    let key = resolve_data_key(&conn, &crypto).unwrap();

    for (table, column, plain) in [
        ("ActivityRecordHistory", "note", "첫 메모"),
        ("Snapshot", "memo", "스냅샷 메모"),
    ] {
        let stored: Vec<String> = raw_col(&conn, table, column)
            .into_iter()
            .filter_map(|(_, v)| v)
            .collect();
        assert!(
            !stored.iter().any(|v| v == plain),
            "{table}.{column}이 평문으로 남아 있다"
        );
        assert!(
            stored.iter().any(|v| decrypt(v, &key.unwrap()).ok().as_deref() == Some(plain)),
            "{table}.{column}이 이 키로 복호화되지 않는다"
        );
    }

    // 3) 읽기 경로는 평문을 돌려준다.
    assert!(plain_notes(&conn, act, stu, key).iter().any(|n| n == "첫 메모"));
    let snaps = get_snapshots_impl(&conn, key).unwrap();
    assert!(snaps.iter().any(|s| s.memo.as_deref() == Some("스냅샷 메모")));

    // 4) 켠 뒤에 새로 쓰는 메모도 암호문이라 암호화 해제가 막히지 않는다.
    save_snapshot_internal(&conn, act, stu, Some("켠 뒤 메모"), key).unwrap();
    create_snapshot_impl(&mut conn, Some("켠 뒤 스냅샷".to_string()), key).unwrap();
    disable_encryption_impl(&mut conn, &crypto, &path_state).unwrap();

    let notes: Vec<String> = raw_col(&conn, "ActivityRecordHistory", "note")
        .into_iter()
        .filter_map(|(_, v)| v)
        .collect();
    assert!(notes.contains(&"첫 메모".to_string()));
    assert!(notes.contains(&"켠 뒤 메모".to_string()));
    let memos: Vec<String> = raw_col(&conn, "Snapshot", "memo")
        .into_iter()
        .filter_map(|(_, v)| v)
        .collect();
    assert!(memos.contains(&"스냅샷 메모".to_string()));
    assert!(memos.contains(&"켠 뒤 스냅샷".to_string()));

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_enabling_encryption_after_migration_leaves_no_plaintext_in_the_file() {
    // 위 경로의 파일 버전. 암호화를 켤 때 옛 페이지에 남는 평문 메모가 실제로
    // 지워지는지는 파일 바이트로만 확인할 수 있다.
    let (path_state, dir) = setup_temp_db_path_state();
    const MARKER: &str = "평문마커_나중에암호화";
    let db_path = dir.join("test.db");
    let mut conn = Connection::open(&db_path).unwrap();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    conn.execute_batch(include_str!("../schema.sql")).unwrap();
    conn.pragma_update(None, "user_version", 1u32).unwrap();

    let stu = insert_student(&conn, 1, 1, 1, "홍길동");
    let act = insert_activity(&conn, "학급회의");
    insert_record(&conn, act, stu, "학급 회의를 주도함");
    save_snapshot_internal(&conn, act, stu, Some(MARKER), None).unwrap();
    for i in 0..200 {
        create_snapshot_impl(&mut conn, Some(format!("{MARKER}{i}")), None).unwrap();
    }

    let mut conn = conn;
    migrate_schema_impl(&mut conn, &crypto_state(None)).unwrap();
    let mut conn = conn;
    assert!(
        file_contains(&db_path, MARKER),
        "아직 암호화 전이므로 평문이 있어야 한다 (테스트 전제)"
    );

    let crypto = crypto_state(None);
    enable_encryption_impl(&mut conn, &crypto, &path_state, "password").unwrap();
    drop(conn);

    assert!(
        !file_contains(&db_path, MARKER),
        "암호화를 켠 뒤에도 파일 안에 평문 메모가 남아 있다"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn test_data_step_runs_with_foreign_keys_off_and_restores_it() {
    // 마이그레이션은 외래키를 끈 채로 돈다. 테이블을 새로 만들어 옮기는 단계가 처음
    // 생기는 순간, 켜져 있으면 옮기는 중간 상태에서 걸려 넘어진다.
    //
    // 지금은 DDL 단계가 없어 `PRAGMA foreign_keys = OFF`를 지워도 아무 테스트가
    // 실패하지 않는다. 복구(`= ON`)만 단언돼 있고 끄는 쪽은 무방비였다.
    let mut conn = setup_test_db();
    conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
    conn.pragma_update(None, "user_version", 0u32).unwrap();

    let steps = std::cell::Cell::new(0u32);
    db::migrate(&mut conn, 0, &|tx, _to| {
        let on: i64 = tx.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).unwrap();
        assert_eq!(on, 0, "마이그레이션 중에는 외래키가 꺼져 있어야 한다");
        steps.set(steps.get() + 1);
        Ok(())
    })
    .unwrap();

    assert_eq!(
        steps.get(),
        db::SCHEMA_VERSION,
        "버전 단계마다 훅이 한 번씩 돌아야 한다"
    );
    let restored: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(restored, 1, "끝나면 외래키를 다시 켜야 한다");
}
