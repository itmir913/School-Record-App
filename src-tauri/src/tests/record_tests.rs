use crate::commands::record::{
    bulk_import_records_impl, bulk_quick_replace_impl, get_area_grid_impl, get_record_history_impl,
    get_student_overview_impl, preview_import_records_impl, save_snapshot_internal, update_history_note_impl,
    upsert_record_impl, ImportError,
};
use crate::types::{ImportExcludeReason, ImportRecordInput, ImportStudentName};
use rusqlite::OptionalExtension;
use super::{insert_activity, insert_area, insert_record, insert_student, setup_test_db};

/// 미리보기의 판정 거부(파일이 규칙에 걸림) 문구. 작업 실패면 테스트를 깬다 — 화면 문구가 갈린다.
fn rejected(e: ImportError) -> String {
    match e {
        ImportError::Rejected(m) => m,
        other => panic!("판정 거부여야 한다: {other:?}"),
    }
}

#[test]
fn test_import_error_serializes_with_kind() {
    // 프론트(ImportSection)가 kind로 문구를 고른다.
    let v = serde_json::to_value(ImportError::Rejected("거부".into())).unwrap();
    assert_eq!(v, serde_json::json!({"kind": "rejected", "message": "거부"}));
    let v = serde_json::to_value(ImportError::Failed("실패".into())).unwrap();
    assert_eq!(v, serde_json::json!({"kind": "failed", "message": "실패"}));
}

#[test]
fn test_preview_invalid_identity_is_rejected() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let r = make_import(0, 1, 1, Some("가"), act_id, "내용");
    let err = rejected(preview_import_records_impl(&conn, &[r], &[], None).err().expect("오류여야 한다"));
    assert!(err.contains("학년은 1 이상"), "에러 메시지: {err}");
}

// ── upsert_record ──────────────────────────────────────────────

#[test]
fn test_upsert_record_creates_new() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "훌륭한 발표", None).unwrap();

    let content: String = conn
        .query_row(
            "SELECT content FROM ActivityRecord WHERE activity_id=?1 AND student_id=?2",
            rusqlite::params![act_id, stu_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(content, "훌륭한 발표");
}

#[test]
fn test_upsert_record_updates_existing() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "초기 내용", None).unwrap();
    upsert_record_impl(&conn, act_id, stu_id, "수정된 내용", None).unwrap();

    let content: String = conn
        .query_row(
            "SELECT content FROM ActivityRecord WHERE activity_id=?1 AND student_id=?2",
            rusqlite::params![act_id, stu_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(content, "수정된 내용");

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM ActivityRecord", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

// ── get_area_grid ──────────────────────────────────────────────

#[test]
fn test_get_area_grid_activities_and_students() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "국어", 500);
    let act_id = insert_activity(&conn, "독서");
    let stu_id = insert_student(&conn, 1, 1, 1, "김철수");

    conn.execute(
        "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, act_id],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, stu_id],
    )
    .unwrap();
    upsert_record_impl(&conn, act_id, stu_id, "독후감", None).unwrap();

    let grid = get_area_grid_impl(&conn, area_id, None).unwrap();
    assert_eq!(grid.activities.len(), 1);
    assert_eq!(grid.activities[0].name, "독서");
    assert_eq!(grid.students.len(), 1);
    assert_eq!(grid.students[0].name, "김철수");
    assert_eq!(grid.records.len(), 1);
    assert_eq!(grid.records[0].content, "독후감");
}

#[test]
fn test_get_area_grid_empty_returns_empty_records() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "수학", 300);

    let grid = get_area_grid_impl(&conn, area_id, None).unwrap();
    assert!(grid.activities.is_empty());
    assert!(grid.students.is_empty());
    assert!(grid.records.is_empty());
}

#[test]
fn test_get_area_grid_activities_only_empty_records() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "국어", 500);
    let act_id = insert_activity(&conn, "독서");
    conn.execute(
        "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, act_id],
    )
    .unwrap();

    let grid = get_area_grid_impl(&conn, area_id, None).unwrap();

    assert_eq!(grid.activities.len(), 1);
    assert_eq!(grid.activities[0].name, "독서");
    assert!(grid.students.is_empty());
    assert!(grid.records.is_empty(), "학생 없음 → records 조회 분기 스킵 → 빈 Vec");
}

#[test]
fn test_get_area_grid_activities_sorted_by_name() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "수학", 300);
    let act_z = insert_activity(&conn, "Z발표");
    let act_a = insert_activity(&conn, "A발표");
    for act_id in [act_z, act_a] {
        conn.execute(
            "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
            rusqlite::params![area_id, act_id],
        )
        .unwrap();
    }

    let grid = get_area_grid_impl(&conn, area_id, None).unwrap();

    assert_eq!(grid.activities.len(), 2);
    assert_eq!(grid.activities[0].name, "A발표");
    assert_eq!(grid.activities[1].name, "Z발표");
}

#[test]
fn test_get_area_grid_students_sorted() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "영어", 400);
    let stu_c = insert_student(&conn, 2, 2, 3, "다학생");
    let stu_a = insert_student(&conn, 1, 1, 2, "가학생");
    let stu_b = insert_student(&conn, 1, 2, 1, "나학생");
    for stu_id in [stu_c, stu_a, stu_b] {
        conn.execute(
            "INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)",
            rusqlite::params![area_id, stu_id],
        )
        .unwrap();
    }

    let grid = get_area_grid_impl(&conn, area_id, None).unwrap();

    assert_eq!(grid.students.len(), 3);
    assert_eq!(grid.students[0].name, "가학생"); // (1,1,2)
    assert_eq!(grid.students[1].name, "나학생"); // (1,2,1)
    assert_eq!(grid.students[2].name, "다학생"); // (2,2,3)
}

// ── get_record_history ─────────────────────────────────────────

#[test]
fn test_get_record_history_empty() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    let entries = get_record_history_impl(&conn, act_id, stu_id, 10, 0, None).unwrap();
    assert!(entries.is_empty());
}

#[test]
fn test_get_record_history_ordered_desc() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "첫 번째", None).unwrap();
    conn.execute(
        "INSERT INTO ActivityRecordHistory (activity_record_id, content, changed_at, note)
         SELECT id, content, '2024-01-01 10:00:00', NULL FROM ActivityRecord
         WHERE activity_id=?1 AND student_id=?2",
        rusqlite::params![act_id, stu_id],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ActivityRecordHistory (activity_record_id, content, changed_at, note)
         SELECT id, content, '2024-01-02 10:00:00', NULL FROM ActivityRecord
         WHERE activity_id=?1 AND student_id=?2",
        rusqlite::params![act_id, stu_id],
    )
    .unwrap();

    let entries = get_record_history_impl(&conn, act_id, stu_id, 10, 0, None).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(entries[0].changed_at > entries[1].changed_at, "최신 항목이 먼저여야 한다");
}

#[test]
fn test_get_record_history_limit_offset() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "내용", None).unwrap();
    for ts in &["2024-01-01 10:00:00", "2024-01-02 10:00:00", "2024-01-03 10:00:00"] {
        conn.execute(
            "INSERT INTO ActivityRecordHistory (activity_record_id, content, changed_at, note)
             SELECT id, content, ?3, NULL FROM ActivityRecord
             WHERE activity_id=?1 AND student_id=?2",
            rusqlite::params![act_id, stu_id, ts],
        )
        .unwrap();
    }

    let page1 = get_record_history_impl(&conn, act_id, stu_id, 1, 0, None).unwrap();
    let page2 = get_record_history_impl(&conn, act_id, stu_id, 1, 1, None).unwrap();
    assert_eq!(page1.len(), 1);
    assert_eq!(page2.len(), 1);
    assert_ne!(page1[0].id, page2[0].id);
}

#[test]
fn test_get_record_history_note_optional() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "내용", None).unwrap();
    conn.execute(
        "INSERT INTO ActivityRecordHistory (activity_record_id, content, changed_at, note)
         SELECT id, content, '2024-01-01 10:00:00', 'snapshot' FROM ActivityRecord
         WHERE activity_id=?1 AND student_id=?2",
        rusqlite::params![act_id, stu_id],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ActivityRecordHistory (activity_record_id, content, changed_at, note)
         SELECT id, content, '2024-01-02 10:00:00', NULL FROM ActivityRecord
         WHERE activity_id=?1 AND student_id=?2",
        rusqlite::params![act_id, stu_id],
    )
    .unwrap();

    let entries = get_record_history_impl(&conn, act_id, stu_id, 10, 0, None).unwrap();
    assert_eq!(entries.len(), 2);
    let notes: Vec<Option<String>> = entries.iter().map(|e| e.note.clone()).collect();
    assert!(notes.iter().any(|n| n.is_some()), "note=Some 항목이 있어야 한다");
    assert!(notes.iter().any(|n| n.is_none()), "note=None 항목이 있어야 한다");
}

// ── save_snapshot_internal ─────────────────────────────────────

#[test]
fn test_save_snapshot_creates_history_entry() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "발표 내용", None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, Some("스냅샷"), None).unwrap();

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM ActivityRecordHistory h
             JOIN ActivityRecord r ON r.id = h.activity_record_id
             WHERE r.activity_id=?1 AND r.student_id=?2",
            rusqlite::params![act_id, stu_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn test_save_snapshot_no_duplicate_same_updated_at() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "발표 내용", None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, None, None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, None, None).unwrap();

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM ActivityRecordHistory h
             JOIN ActivityRecord r ON r.id = h.activity_record_id
             WHERE r.activity_id=?1 AND r.student_id=?2",
            rusqlite::params![act_id, stu_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 1, "동일 updated_at에 중복 히스토리가 생성되면 안 된다");
}

#[test]
fn test_save_snapshot_updates_note_when_exists() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "발표 내용", None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, Some("초기 노트"), None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, Some("수정 노트"), None).unwrap();

    let note: Option<String> = conn
        .query_row(
            "SELECT h.note FROM ActivityRecordHistory h
             JOIN ActivityRecord r ON r.id = h.activity_record_id
             WHERE r.activity_id=?1 AND r.student_id=?2",
            rusqlite::params![act_id, stu_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(note.as_deref(), Some("수정 노트"));
}

#[test]
fn test_save_snapshot_no_record_is_noop() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");
    // ActivityRecord 미삽입 — 의도적

    let result = save_snapshot_internal(&conn, act_id, stu_id, Some("노트"), None);

    assert!(result.is_ok());
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM ActivityRecordHistory", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0, "ActivityRecord 없으면 히스토리 0행");
}

// ── bulk_import_records ────────────────────────────────────────

fn make_import(grade: i64, class_num: i64, number: i64, name: Option<&str>, activity_id: i64, content: &str) -> ImportRecordInput {
    ImportRecordInput {
        grade,
        class_num,
        number,
        name: name.map(|s| s.to_string()),
        activity_id,
        content: content.to_string(),
        rows: vec![],
        activity_name: None,
    }
}

#[test]
fn test_bulk_import_creates_new_student() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");

    bulk_import_records_impl(&conn, &[make_import(1, 1, 1, Some("홍길동"), act_id, "내용")], &[], None).unwrap();

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM Student", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn test_bulk_import_updates_name_when_existing_is_blank() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    insert_student(&conn, 1, 1, 1, "");

    bulk_import_records_impl(&conn, &[make_import(1, 1, 1, Some("홍길동"), act_id, "내용")], &[], None).unwrap();

    let name: String = conn
        .query_row(
            "SELECT name FROM Student WHERE grade=1 AND class_num=1 AND number=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(name, "홍길동");
}

#[test]
fn test_bulk_import_skips_name_update_when_existing_nonempty() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    insert_student(&conn, 1, 1, 1, "기존이름");

    bulk_import_records_impl(&conn, &[make_import(1, 1, 1, Some("새이름"), act_id, "내용")], &[], None).unwrap();

    let name: String = conn
        .query_row(
            "SELECT name FROM Student WHERE grade=1 AND class_num=1 AND number=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(name, "기존이름");
}

#[test]
fn test_bulk_import_upserts_record() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");

    bulk_import_records_impl(&conn, &[make_import(1, 1, 1, Some("홍길동"), act_id, "처음")], &[], None).unwrap();
    bulk_import_records_impl(&conn, &[make_import(1, 1, 1, Some("홍길동"), act_id, "갱신")], &[], None).unwrap();

    let content: String = conn
        .query_row(
            "SELECT content FROM ActivityRecord WHERE activity_id=?1",
            rusqlite::params![act_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(content, "갱신");

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM ActivityRecord", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn test_bulk_import_creates_history_for_nonempty_content() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");

    bulk_import_records_impl(&conn, &[make_import(1, 1, 1, Some("홍길동"), act_id, "내용")], &[], None).unwrap();

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM ActivityRecordHistory", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn test_bulk_import_no_history_for_empty_content() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");

    bulk_import_records_impl(&conn, &[make_import(1, 1, 1, Some("홍길동"), act_id, "")], &[], None).unwrap();

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM ActivityRecordHistory", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn test_bulk_import_student_cache_deduplication() {
    let conn = setup_test_db();
    let act_id1 = insert_activity(&conn, "발표1");
    let act_id2 = insert_activity(&conn, "발표2");

    bulk_import_records_impl(
        &conn,
        &[
            make_import(1, 1, 1, Some("홍길동"), act_id1, "내용1"),
            make_import(1, 1, 1, Some("홍길동"), act_id2, "내용2"),
        ],
        &[],
        None,
    )
    .unwrap();

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM Student", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 1, "동일 학생은 한 번만 삽입되어야 한다");
}

#[test]
fn test_bulk_import_result_counts() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    insert_student(&conn, 2, 1, 1, ""); // 이름 없는 기존 학생

    let result = bulk_import_records_impl(
        &conn,
        &[
            make_import(1, 1, 1, Some("신규1"), act_id, "내용A"),
            make_import(1, 1, 2, Some("신규2"), act_id, "내용B"),
            make_import(2, 1, 1, Some("이름채움"), act_id, "내용C"),
        ],
        &[],
        None,
    )
    .unwrap();

    assert_eq!(result.students_created, 2);
    assert_eq!(result.students_updated, 1);
    assert_eq!(result.records_saved, 3);
}

// 예전에는 이름 없는 새 학생을 "이름 없음"으로 만들었다. 이름 없이 새 학생을 만들지 않는다
// (docs/plans/roster-service.md 규칙 1) — 적용은 거부하고 아무것도 쓰지 않는다.
#[test]
fn test_bulk_import_rejects_new_student_without_name() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");

    let mut rec = make_import(1, 1, 1, None, act_id, "내용");
    rec.rows = vec![3, 7];
    let err = bulk_import_records_impl(&conn, &[rec], &[], None).err().expect("오류여야 한다");
    assert!(err.contains("이름이 없는 새 학생"), "에러 메시지: {err}");
    assert!(err.contains("1학년 1반 1번(3행, 7행)"), "에러 메시지: {err}");

    let n: i64 = conn.query_row("SELECT COUNT(*) FROM Student", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0, "\"이름 없음\" 학생이 생기면 안 된다");
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM ActivityRecord", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
}

// ── 가져오기 통일 규칙 (docs/plans/roster-service.md) ───────────

fn rec(number: i64, name: Option<&str>, activity_id: i64, content: &str, rows: &[i64]) -> ImportRecordInput {
    let mut r = make_import(1, 1, number, name, activity_id, content);
    r.rows = rows.to_vec();
    r
}

fn new_act(number: i64, name: Option<&str>, activity_name: &str, content: &str, rows: &[i64]) -> ImportRecordInput {
    let mut r = rec(number, name, 0, content, rows);
    r.activity_name = Some(activity_name.to_string());
    r
}

fn name_row(number: i64, name: &str, row: i64) -> ImportStudentName {
    ImportStudentName { grade: 1, class_num: 1, number, name: name.to_string(), row }
}

fn student_name(conn: &rusqlite::Connection, number: i64) -> Option<String> {
    conn.query_row(
        "SELECT name FROM Student WHERE grade=1 AND class_num=1 AND number=?1",
        [number],
        |r| r.get(0),
    )
    .optional()
    .unwrap()
}

#[test]
fn test_preview_excludes_new_student_without_name_with_all_rows() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let act2 = insert_activity(&conn, "독서");

    let res = preview_import_records_impl(
        &conn,
        &[
            rec(1, None, act_id, "내용", &[3]),
            rec(2, Some("나"), act_id, "내용", &[4]),
            rec(1, Some("  "), act2, "내용", &[5, 8]),
        ],
        &[],
        None,
    )
    .unwrap();

    // 공백만 있는 이름도 이름 없음이다. 제외는 학생 단위이고 그 학생의 행 번호를 모두 담는다.
    assert_eq!(res.excluded.len(), 1);
    let e = &res.excluded[0];
    assert_eq!((e.grade, e.class_num, e.number), (1, 1, 1));
    assert_eq!(e.rows, vec![3, 5, 8]);
    assert_eq!(e.reason, ImportExcludeReason::NewStudentNameEmpty);
    assert_eq!(serde_json::to_value(e.reason).unwrap(), "newStudentNameEmpty");
    // items는 제외되지 않은 기록만, input_index는 보낸 위치
    assert_eq!(res.items.len(), 1);
    assert_eq!(res.items[0].input_index, 1);
}

#[test]
fn test_import_name_from_later_row_creates_student() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let act2 = insert_activity(&conn, "독서");

    let records = [rec(1, None, act_id, "내용", &[2]), rec(1, Some(" 가 "), act2, "내용2", &[3])];
    let res = preview_import_records_impl(&conn, &records, &[], None).unwrap();
    assert!(res.excluded.is_empty());
    assert!(res.items.iter().all(|i| i.student_name == "가"));

    bulk_import_records_impl(&conn, &records, &[], None).unwrap();
    assert_eq!(student_name(&conn, 1).as_deref(), Some("가"));
}

#[test]
fn test_import_name_only_in_names_creates_student() {
    // 이름이 기록이 되지 않는 행(내용이 빈 행·가져오지 않는 활동)에만 있어도 그 이름을 쓴다.
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let records = [rec(1, None, act_id, "내용", &[2])];
    let names = [name_row(1, "가", 5)];

    let res = preview_import_records_impl(&conn, &records, &names, None).unwrap();
    assert!(res.excluded.is_empty());
    assert_eq!(res.items[0].student_name, "가");

    let r = bulk_import_records_impl(&conn, &records, &names, None).unwrap();
    assert_eq!(r.students_created, 1);
    assert_eq!(student_name(&conn, 1).as_deref(), Some("가"));
}

#[test]
fn test_import_new_student_different_names_is_error_with_rows() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let records = [rec(1, Some("가"), act_id, "내용", &[3])];
    let names = [name_row(1, "나", 7)];

    for err in [
        rejected(preview_import_records_impl(&conn, &records, &names, None).err().expect("미리보기 오류")),
        bulk_import_records_impl(&conn, &records, &names, None).err().expect("적용 오류"),
    ] {
        assert!(err.contains("이름이 서로 다른 행"), "에러 메시지: {err}");
        assert!(err.contains("1학년 1반 1번(3행, 7행)"), "에러 메시지: {err}");
    }
    assert_eq!(student_name(&conn, 1), None);
}

#[test]
fn test_import_existing_blank_name_student_different_names_is_error() {
    // 저장된 이름이 빈 기존 학생은 파일의 이름을 저장하게 되므로 새 학생과 같은 규칙이다.
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    insert_student(&conn, 1, 1, 1, "");
    let records = [rec(1, Some("가"), act_id, "내용", &[3]), rec(1, Some("나"), act_id, "내용", &[4])];

    let err = bulk_import_records_impl(&conn, &records, &[], None).err().expect("오류여야 한다");
    assert!(err.contains("1학년 1반 1번(3행, 4행)"), "에러 메시지: {err}");
    assert_eq!(student_name(&conn, 1).as_deref(), Some(""));
}

#[test]
fn test_import_existing_named_student_ignores_file_names() {
    // 저장된 이름이 있으면 파일의 이름을 쓰지 않는다. 파일 안에서 이름이 달라도 오류가 아니다.
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let act2 = insert_activity(&conn, "독서");
    insert_student(&conn, 1, 1, 1, "기존");
    let records = [rec(1, Some("가"), act_id, "내용", &[3]), rec(1, None, act2, "내용", &[4])];
    let names = [name_row(1, "나", 9)];

    let res = preview_import_records_impl(&conn, &records, &names, None).unwrap();
    assert!(res.items.iter().all(|i| i.student_name == "기존"));
    bulk_import_records_impl(&conn, &records, &names, None).unwrap();
    assert_eq!(student_name(&conn, 1).as_deref(), Some("기존"));
}

#[test]
fn test_import_same_student_activity_same_content_saved_once() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let records = [rec(1, Some("가"), act_id, "같은 내용", &[2]), rec(1, Some("가"), act_id, " 같은 내용 ", &[5])];

    let res = preview_import_records_impl(&conn, &records, &[], None).unwrap();
    assert_eq!(res.items.len(), 2, "미리보기는 합치지 않는다(프론트가 합쳐 보낸다)");

    let r = bulk_import_records_impl(&conn, &records, &[], None).unwrap();
    assert_eq!(r.records_saved, 1);
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM ActivityRecord", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
}

#[test]
fn test_import_same_student_activity_different_content_is_error_and_writes_nothing() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let records = [
        rec(1, Some("가"), act_id, "앞", &[3]),
        rec(2, Some("나"), act_id, "다른 학생", &[4]),
        rec(1, Some("가"), act_id, "뒤", &[7]),
    ];

    for err in [
        rejected(preview_import_records_impl(&conn, &records, &[], None).err().expect("미리보기 오류")),
        bulk_import_records_impl(&conn, &records, &[], None).err().expect("적용 오류"),
    ] {
        assert_eq!(
            err,
            "파일 안에 같은 학생·같은 활동의 내용이 서로 다른 행이 있습니다: 1학년 1반 1번 · 발표(3행, 7행). 한 줄만 남기고 다시 시도해주세요."
        );
    }
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM Student", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM ActivityRecord", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn test_preview_new_activity_items() {
    let conn = setup_test_db();
    insert_student(&conn, 1, 1, 1, "가");
    // 같은 학생 + 서로 다른 새 활동 둘은 id가 모두 0이어도 충돌이 아니다.
    let records = [new_act(1, None, " 새활동1 ", "내용1", &[2]), new_act(1, None, "새활동2", "내용2", &[2])];

    let res = preview_import_records_impl(&conn, &records, &[], None).unwrap();
    assert_eq!(res.items.len(), 2);
    assert_eq!(res.items[0].activity_id, 0);
    assert_eq!(res.items[0].activity_name, "새활동1");
    assert_eq!(res.items[0].existing_content, "");
    assert_eq!(res.items[0].student_name, "가");
    assert_eq!(res.items[1].input_index, 1);
}

#[test]
fn test_preview_new_activity_same_name_different_content_is_conflict() {
    let conn = setup_test_db();
    let records = [new_act(1, Some("가"), "새활동", "a", &[2]), new_act(1, Some("가"), "새활동 ", "b", &[3])];
    let err = rejected(preview_import_records_impl(&conn, &records, &[], None).err().expect("오류여야 한다"));
    assert!(err.contains("1학년 1반 1번 · 새활동(2행, 3행)"), "에러 메시지: {err}");
}

#[test]
fn test_preview_new_student_without_name_on_new_activity_is_excluded() {
    let conn = setup_test_db();
    let res = preview_import_records_impl(&conn, &[new_act(1, None, "새활동", "내용", &[4])], &[], None).unwrap();
    assert!(res.items.is_empty());
    assert_eq!(res.excluded[0].rows, vec![4]);
}

#[test]
fn test_preview_new_activity_without_name_is_error() {
    let conn = setup_test_db();
    for name in [None, Some("   ")] {
        let mut r = rec(1, Some("가"), 0, "내용", &[2]);
        r.activity_name = name.map(str::to_string);
        let err = rejected(preview_import_records_impl(&conn, &[r], &[], None).err().expect("오류여야 한다"));
        assert!(err.contains("새로 만들 활동의 이름이 비어 있습니다"), "에러 메시지: {err}");
    }
}

// 2026-12-27 설계 변경으로 뒤집었다: 적용이 새 활동(id 0 + 이름)을 받아 같은 트랜잭션 안에서 만든다
// (docs/plans/import-new-activity-collision.md). 이름이 빈 새 활동은 여전히 거부한다.
#[test]
fn test_bulk_import_creates_named_new_activity_and_rejects_nameless() {
    let conn = setup_test_db();
    bulk_import_records_impl(&conn, &[new_act(1, Some("가"), "새활동", "내용", &[2])], &[], None)
        .expect("이름이 있는 새 활동은 만들어진다");
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM Activity WHERE name='새활동'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);

    let mut r = rec(2, Some("나"), 0, "내용", &[3]);
    r.activity_name = Some("   ".to_string());
    let err = bulk_import_records_impl(&conn, &[r], &[], None).err().expect("오류여야 한다");
    assert!(err.contains("새로 만들 활동의 이름이 비어 있습니다"), "에러 메시지: {err}");
}

#[test]
fn test_import_existing_student_blank_name_keeps_existing_name() {
    // 있는 학생 + 파일의 이름도 비어 있으면 기존 이름을 그대로 둔다(제외 아님).
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    insert_student(&conn, 1, 1, 1, "기존");
    let res = preview_import_records_impl(&conn, &[rec(1, None, act_id, "내용", &[2])], &[], None).unwrap();
    assert!(res.excluded.is_empty());
    let r = bulk_import_records_impl(&conn, &[rec(1, None, act_id, "내용", &[2])], &[], None).unwrap();
    assert_eq!((r.students_created, r.students_updated), (0, 0));
    assert_eq!(student_name(&conn, 1).as_deref(), Some("기존"));
}

// ── preview_import_records ─────────────────────────────────────

#[test]
fn test_preview_existing_student_shows_existing_content() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");
    insert_record(&conn, act_id, stu_id, "기존 내용");

    let items = preview_import_records_impl(
        &conn,
        &[make_import(1, 1, 1, Some("홍길동"), act_id, "새 내용")],
        &[],
        None,
    )
    .unwrap()
    .items;

    assert_eq!(items.len(), 1);
    assert_eq!(items[0].existing_content, "기존 내용");
    assert_eq!(items[0].new_content, "새 내용");
}

#[test]
fn test_preview_new_student_shows_empty_existing_content() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");

    let items = preview_import_records_impl(
        &conn,
        &[make_import(1, 1, 99, Some("신규학생"), act_id, "새 내용")],
        &[],
        None,
    )
    .unwrap()
    .items;

    assert_eq!(items.len(), 1);
    assert_eq!(items[0].existing_content, "");
    assert_eq!(items[0].student_name, "신규학생");
}

#[test]
fn test_preview_missing_activity_is_error() {
    // 없는 활동 이름을 지어 내 보여 주면 미리보기는 통과하고 적용에서 실패한다.
    let conn = setup_test_db();
    let fake_act_id: i64 = 9999;

    let err = preview_import_records_impl(
        &conn,
        &[make_import(1, 1, 1, Some("홍길동"), fake_act_id, "내용")],
        &[],
        None,
    )
    .err().expect("오류여야 한다");
    let err = match err {
        ImportError::Failed(m) => m,
        other => panic!("작업 실패여야 한다: {other:?}"),
    };

    assert!(err.contains("가져올 활동을 찾을 수 없습니다"), "에러 메시지: {err}");
    assert!(err.contains("id=9999"), "에러 메시지: {err}");
}

#[test]
fn test_bulk_import_missing_activity_is_korean_error() {
    let conn = setup_test_db();
    let err = bulk_import_records_impl(
        &conn,
        &[make_import(1, 1, 1, Some("홍길동"), 9999, "내용")],
        &[],
        None,
    )
    .err().expect("오류여야 한다");
    assert!(err.contains("삭제된 항목이 포함되어 있습니다"), "에러 메시지: {err}");
}

// ── import 엣지 케이스 ─────────────────────────────────────────

#[test]
fn test_bulk_import_empty_input_returns_zeros() {
    let conn = setup_test_db();

    let result = bulk_import_records_impl(&conn, &[], &[], None).unwrap();

    assert_eq!(result.students_created, 0);
    assert_eq!(result.students_updated, 0);
    assert_eq!(result.records_saved, 0);
}

#[test]
fn test_preview_import_empty_input_returns_empty() {
    let conn = setup_test_db();

    let items = preview_import_records_impl(&conn, &[], &[], None).unwrap().items;

    assert!(items.is_empty());
}

// ── 트랜잭션 롤백 검증 ─────────────────────────────────────────

#[test]
fn test_bulk_import_rollback_on_fk_violation() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");

    // 첫 번째: 유효한 레코드 / 두 번째: 존재하지 않는 activity_id → FK 위반
    let records = vec![
        make_import(1, 1, 1, Some("홍길동"), act_id, "내용A"),
        make_import(1, 1, 2, Some("김철수"), 9999, "내용B"),
    ];

    conn.execute_batch("BEGIN").unwrap();
    let result = bulk_import_records_impl(&conn, &records, &[], None);
    match result {
        Ok(_) => { conn.execute_batch("COMMIT").unwrap(); }
        Err(_) => { let _ = conn.execute_batch("ROLLBACK"); }
    }

    let student_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM Student", [], |row| row.get(0))
        .unwrap();
    assert_eq!(student_count, 0, "FK 위반으로 전체 트랜잭션 롤백 시 Student도 0이어야 함");

    let record_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM ActivityRecord", [], |row| row.get(0))
        .unwrap();
    assert_eq!(record_count, 0, "FK 위반으로 전체 트랜잭션 롤백 시 ActivityRecord도 0이어야 함");
}

#[test]
fn test_bulk_import_same_student_multiple_activities_records_saved() {
    // test_bulk_import_student_cache_deduplication 은 Student COUNT만 검증하므로
    // 이 테스트는 ActivityRecord 가 2개 모두 생성되는지를 추가 검증한다.
    let conn = setup_test_db();
    let act_id1 = insert_activity(&conn, "독서");
    let act_id2 = insert_activity(&conn, "발표");

    let result = bulk_import_records_impl(
        &conn,
        &[
            make_import(1, 1, 1, Some("홍길동"), act_id1, "독서 내용"),
            make_import(1, 1, 1, Some("홍길동"), act_id2, "발표 내용"),
        ],
        &[],
        None,
    )
    .unwrap();

    assert_eq!(result.students_created, 1, "동일 학생은 한 번만 생성되어야 한다");
    assert_eq!(result.records_saved, 2, "활동이 2개이므로 기록 2건이어야 한다");

    let record_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM ActivityRecord", [], |row| row.get(0))
        .unwrap();
    assert_eq!(record_count, 2);
}

#[test]
fn test_save_snapshot_without_note_stores_null() {
    // 메모는 선택 사항이다. UI에서 빈 값을 보내면 note가 NULL로 남는다.
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "발표 내용", None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, None, None).unwrap();

    let note: Option<String> = conn
        .query_row(
            "SELECT h.note FROM ActivityRecordHistory h
             JOIN ActivityRecord r ON r.id = h.activity_record_id
             WHERE r.activity_id=?1 AND r.student_id=?2",
            rusqlite::params![act_id, stu_id],
            |row| row.get(0),
        )
        .unwrap();
    assert!(note.is_none(), "메모 없이 저장하면 note는 NULL이어야 한다");
}

// ── 가져오기 전 원본 보존 (감사 F4) ───────────────────────────
//
// apply_replace·bulk_quick_replace는 덮어쓰기 전 원본을 히스토리에 남기는데
// 가져오기만 빠져 있었다. 셀 편집은 히스토리를 만들지 않는 설계이므로,
// 손으로 고친 뒤 재가져오기를 하면 복구 수단 없이 사라졌다.

#[test]
fn test_bulk_import_preserves_overwritten_content_in_history() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    // 선생님이 손으로 쓴 내용 (셀 편집은 히스토리를 만들지 않는다)
    upsert_record_impl(&conn, act_id, stu_id, "손으로 고친 내용", None).unwrap();

    // 엑셀에서 다시 가져오기 → 덮어씀
    bulk_import_records_impl(
        &conn,
        &[make_import(1, 1, 1, Some("홍길동"), act_id, "엑셀에서 가져온 내용")],
        &[],
        None,
    )
    .unwrap();

    // 현재 내용은 가져온 것
    let current: String = conn
        .query_row(
            "SELECT content FROM ActivityRecord WHERE activity_id=?1 AND student_id=?2",
            rusqlite::params![act_id, stu_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(current, "엑셀에서 가져온 내용");

    // 덮어쓰인 내용이 히스토리에 남아 되돌릴 수 있어야 한다
    let preserved: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM ActivityRecordHistory WHERE content = '손으로 고친 내용'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(
        preserved, 1,
        "덮어쓰기 전 내용이 히스토리에 없으면 되돌릴 방법이 없다"
    );
}

#[test]
fn test_bulk_import_new_record_creates_no_pre_image() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");

    // 기존 기록이 없으면 남길 원본도 없다 — 빈 히스토리가 생기면 안 된다.
    bulk_import_records_impl(
        &conn,
        &[make_import(1, 1, 1, Some("신규"), act_id, "처음 가져온 내용")],
        &[],
        None,
    )
    .unwrap();

    let empty_rows: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM ActivityRecordHistory WHERE note = '가져오기 전'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(empty_rows, 0, "새 기록에는 보존할 원본이 없다");
}

// ── 암호화 파일의 히스토리 중복 방지 ─────────────────────────────
//
// 암호문은 매번 다른 nonce로 만들어져 같은 평문이라도 값이 달라진다. 저장된
// 문자열끼리 비교하면 같은 내용이 다시 저장될 때마다 히스토리 행이 쌓인다.
// 평문 파일과 같은 결과가 나와야 한다.

fn enc_key() -> [u8; 32] {
    crate::crypto::derive_key("password", &[42u8; 16])
}

fn history_count(conn: &rusqlite::Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM ActivityRecordHistory", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn test_encrypted_reimport_same_content_adds_no_history() {
    let conn = setup_test_db();
    let key = Some(enc_key());
    let act_id = insert_activity(&conn, "발표");
    let rows = [make_import(1, 1, 1, Some("홍길동"), act_id, "같은 내용")];

    bulk_import_records_impl(&conn, &rows, &[], key).unwrap();
    let after_first = history_count(&conn);
    assert_eq!(after_first, 1, "첫 가져오기는 import 행 하나를 남긴다");

    bulk_import_records_impl(&conn, &rows, &[], key).unwrap();
    assert_eq!(
        history_count(&conn),
        after_first,
        "같은 CSV를 다시 가져와도 히스토리 행이 늘면 안 된다"
    );
}

#[test]
fn test_encrypted_save_snapshot_same_plaintext_updates_note_only() {
    let conn = setup_test_db();
    let key = Some(enc_key());
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "같은 내용", key).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, Some("첫 메모"), key).unwrap();
    assert_eq!(history_count(&conn), 1);

    // 같은 평문을 다시 저장하면 암호문이 새로 만들어진다
    upsert_record_impl(&conn, act_id, stu_id, "같은 내용", key).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, Some("두 번째"), key).unwrap();
    assert_eq!(history_count(&conn), 1, "내용이 같으면 새 행을 만들지 않는다");

    // 의도된 동작(CLAUDE.md): 가장 최근 행의 note가 이번 작업 이름으로 갱신된다
    let entries = get_record_history_impl(&conn, act_id, stu_id, 10, 0, key).unwrap();
    assert_eq!(entries[0].note.as_deref(), Some("두 번째"));
    assert_eq!(entries[0].content.as_deref().unwrap(), "같은 내용");
}

#[test]
fn test_encrypted_save_snapshot_changed_content_adds_row() {
    let conn = setup_test_db();
    let key = Some(enc_key());
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "처음", key).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, None, key).unwrap();
    upsert_record_impl(&conn, act_id, stu_id, "바뀜", key).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, None, key).unwrap();

    let entries = get_record_history_impl(&conn, act_id, stu_id, 10, 0, key).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].content.as_deref().unwrap(), "바뀜");
    assert_eq!(entries[1].content.as_deref().unwrap(), "처음");
}

#[test]
fn test_encrypted_save_snapshot_compares_latest_not_oldest() {
    // A → B → A로 되돌린 경우 세 번째 A는 가장 최근 행(B)과 달라 새 행이 된다.
    // 가장 오래된 행(A)과 비교하면 "변경 없음"으로 보고 B 행의 note까지 덮는다.
    let conn = setup_test_db();
    let key = Some(enc_key());
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    for content in ["A", "B", "A"] {
        upsert_record_impl(&conn, act_id, stu_id, content, key).unwrap();
        save_snapshot_internal(&conn, act_id, stu_id, Some(content), key).unwrap();
    }

    let entries = get_record_history_impl(&conn, act_id, stu_id, 10, 0, key).unwrap();
    let contents: Vec<&str> = entries.iter().map(|e| e.content.as_deref().unwrap()).collect();
    assert_eq!(contents, ["A", "B", "A"]);
    assert_eq!(entries[1].note.as_deref(), Some("B"));
}

/// 저장된 암호문의 가운데 한 글자를 바꿔 GCM 인증이 실패하게 만든다.
fn corrupt_record(conn: &rusqlite::Connection, act_id: i64, stu_id: i64) {
    let raw: String = conn
        .query_row(
            "SELECT content FROM ActivityRecord WHERE activity_id = ?1 AND student_id = ?2",
            rusqlite::params![act_id, stu_id],
            |r| r.get(0),
        )
        .unwrap();
    let mut chars: Vec<char> = raw.chars().collect();
    let mid = chars.len() / 2;
    chars[mid] = if chars[mid] == 'A' { 'B' } else { 'A' };
    let bad: String = chars.into_iter().collect();
    conn.execute(
        "UPDATE ActivityRecord SET content = ?1 WHERE activity_id = ?2 AND student_id = ?3",
        rusqlite::params![bad, act_id, stu_id],
    )
    .unwrap();
    assert!(crate::crypto::maybe_decrypt(bad, Some(enc_key())).is_err(), "손상이 재현돼야 한다");
}

#[test]
fn test_encrypted_snapshot_survives_corrupt_record() {
    // #36: 손상된 암호문 하나가 스냅샷 전체를 실패시키면 안 된다. 그 칸은 같은지 판정할 수
    // 없으므로 암호문 그대로 히스토리에 남기고, 멀쩡한 칸은 평소처럼 중복을 거른다.
    let mut conn = setup_test_db();
    let key = Some(enc_key());
    let act_id = insert_activity(&conn, "발표");
    let ok_id = insert_student(&conn, 1, 1, 1, "홍길동");
    let bad_id = insert_student(&conn, 1, 1, 2, "김철수");

    upsert_record_impl(&conn, act_id, ok_id, "멀쩡한 기록", key).unwrap();
    upsert_record_impl(&conn, act_id, bad_id, "손상될 기록", key).unwrap();
    crate::commands::snapshot::create_snapshot_impl(&mut conn, None, key).unwrap();
    assert_eq!(history_count(&conn), 2);

    corrupt_record(&conn, act_id, bad_id);
    crate::commands::snapshot::create_snapshot_impl(&mut conn, None, key)
        .expect("손상된 칸이 있어도 스냅샷은 만들어져야 한다");
    assert_eq!(history_count(&conn), 3, "손상된 칸만 한 행 더 남고, 멀쩡한 칸은 중복을 거른다");

    // 셀 단위 보존(치환·가져오기 직전)도 같은 경로라 실패하지 않는다
    save_snapshot_internal(&conn, act_id, bad_id, Some("치환 적용 전"), key)
        .expect("셀 단위 보존도 손상된 칸에서 실패하면 안 된다");
}

#[test]
fn test_save_snapshot_without_note_keeps_existing_note_on_dedup() {
    // 내용이 같을 때 note는 **이번 작업 이름으로** 갱신된다(CLAUDE.md). 이번 작업에
    // 이름이 없으면 갱신할 것이 없으므로 기존 note를 그대로 둔다 — 지우지 않는다.
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");

    upsert_record_impl(&conn, act_id, stu_id, "발표 내용", None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, Some("메모"), None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, None, None).unwrap();

    let entries = get_record_history_impl(&conn, act_id, stu_id, 10, 0, None).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].note.as_deref(), Some("메모"));
}

// ── 영역 범위 ────────────────────────────────────────────────

#[test]
fn test_bulk_quick_replace_skips_students_not_in_area() {
    // 활동이 영역에 속해도, 영역에 등록되지 않은 학생의 기록은 바꾸면 안 된다.
    // outsider는 같은 활동을 가진 **다른 영역**에 등록해 둔다 — 그래야 JOIN 자체가
    // 빠진 경우뿐 아니라 `as_.area_id = aa.area_id` 조건만 빠진 경우도 잡힌다.
    let conn = setup_test_db();
    let area = insert_area(&conn, "영역", 500);
    let other_area = insert_area(&conn, "다른 영역", 500);
    let act = insert_activity(&conn, "활동");
    let member = insert_student(&conn, 1, 1, 1, "등록");
    let outsider = insert_student(&conn, 1, 1, 2, "미등록");
    conn.execute_batch(&format!(
        "INSERT INTO AreaActivity (area_id, activity_id) VALUES ({area}, {act});
         INSERT INTO AreaActivity (area_id, activity_id) VALUES ({other_area}, {act});
         INSERT INTO AreaStudent (area_id, student_id) VALUES ({area}, {member});
         INSERT INTO AreaStudent (area_id, student_id) VALUES ({other_area}, {outsider});"
    ))
    .unwrap();
    insert_record(&conn, act, member, "사과");
    insert_record(&conn, act, outsider, "사과");

    let changed = bulk_quick_replace_impl(&conn, area, "사과", "배", None).unwrap();

    assert_eq!(changed, 1);
    let outsider_content: String = conn
        .query_row(
            "SELECT content FROM ActivityRecord WHERE student_id = ?1",
            [outsider],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(outsider_content, "사과");
}

#[test]
fn test_area_grid_returns_only_area_activity_student_pairs() {
    // 그리드에는 (영역 활동 × 영역 학생)의 기록만 와야 한다. 한쪽만 맞는 기록이 섞이면
    // 다른 영역의 내용(암호화 파일이면 복호화된 평문)까지 화면으로 넘어간다.
    let conn = setup_test_db();
    let area = insert_area(&conn, "영역", 500);
    let in_act = insert_activity(&conn, "영역 활동");
    let out_act = insert_activity(&conn, "다른 활동");
    let member = insert_student(&conn, 1, 1, 1, "등록");
    let outsider = insert_student(&conn, 1, 1, 2, "미등록");
    conn.execute_batch(&format!(
        "INSERT INTO AreaActivity (area_id, activity_id) VALUES ({area}, {in_act});
         INSERT INTO AreaStudent (area_id, student_id) VALUES ({area}, {member});"
    ))
    .unwrap();
    insert_record(&conn, in_act, member, "보여야 함");
    insert_record(&conn, out_act, member, "다른 활동 기록");
    insert_record(&conn, in_act, outsider, "다른 학생 기록");

    let grid = get_area_grid_impl(&conn, area, None).unwrap();

    let pairs: Vec<(i64, i64)> = grid.records.iter().map(|r| (r.activity_id, r.student_id)).collect();
    assert_eq!(pairs, [(in_act, member)]);
}

#[test]
fn test_bulk_import_existing_named_student_not_counted_as_updated() {
    // 이미 이름이 있는 학생은 이름을 바꾸지 않는다. 바꾸지 않았으면 갱신 수에도 들지 않는다.
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    insert_student(&conn, 1, 1, 1, "홍길동");

    let result =
        bulk_import_records_impl(&conn, &[make_import(1, 1, 1, Some("다른이름"), act_id, "내용")], &[], None)
            .unwrap();

    assert_eq!(result.students_created, 0);
    assert_eq!(result.students_updated, 0);
}

// ── update_history_note ────────────────────────────────────────

fn raw_note(conn: &rusqlite::Connection, id: i64) -> Option<String> {
    conn.query_row(
        "SELECT note FROM ActivityRecordHistory WHERE id = ?1",
        [id],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn test_update_history_note_changes_note_only() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");
    upsert_record_impl(&conn, act_id, stu_id, "내용", None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, Some("처음 메모"), None).unwrap();
    let id = get_record_history_impl(&conn, act_id, stu_id, 10, 0, None).unwrap()[0].id;
    // changed_at의 기본값은 datetime('now')(초 단위)라 같은 초 안에서는 편집이 이 값을
    // 다시 써도 눈에 띄지 않는다. 과거 리터럴로 고정해 두고 비교해야 단정이 의미가 있다.
    conn.execute(
        "UPDATE ActivityRecordHistory SET changed_at = '2020-01-02 03:04:05' WHERE id = ?1",
        [id],
    )
    .unwrap();

    update_history_note_impl(&conn, id, Some("고친 메모".into()), None).unwrap();

    let after = get_record_history_impl(&conn, act_id, stu_id, 10, 0, None).unwrap();
    assert_eq!(after.len(), 1, "메모 편집은 행을 늘리지 않는다");
    assert_eq!(after[0].note.as_deref(), Some("고친 메모"));
    assert_eq!(after[0].content.as_deref().unwrap(), "내용");
    // 복원이 changed_at으로 시점을 가르므로 이 값이 움직이면 안 된다.
    assert_eq!(after[0].changed_at, "2020-01-02 03:04:05");
}

#[test]
fn test_update_history_note_can_add_note_to_automatic_entry() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");
    upsert_record_impl(&conn, act_id, stu_id, "내용", None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, None, None).unwrap();
    let entries = get_record_history_impl(&conn, act_id, stu_id, 10, 0, None).unwrap();
    assert_eq!(entries[0].note, None, "자동 항목은 메모가 없다");

    update_history_note_impl(&conn, entries[0].id, Some("새로 붙인 메모".into()), None).unwrap();

    assert_eq!(raw_note(&conn, entries[0].id).as_deref(), Some("새로 붙인 메모"));
}

#[test]
fn test_update_history_note_none_clears_to_null() {
    let conn = setup_test_db();
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");
    upsert_record_impl(&conn, act_id, stu_id, "내용", None).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, Some("지울 메모"), None).unwrap();
    let id = get_record_history_impl(&conn, act_id, stu_id, 10, 0, None).unwrap()[0].id;

    update_history_note_impl(&conn, id, None, None).unwrap();

    assert_eq!(raw_note(&conn, id), None, "빈 입력은 NULL로 저장된다");
}

#[test]
fn test_update_history_note_nonexistent_id_is_error() {
    let conn = setup_test_db();
    let err = update_history_note_impl(&conn, 9999, Some("메모".into()), None).unwrap_err();
    assert!(err.contains("히스토리를 찾을 수 없습니다"), "got: {err}");
    assert!(err.contains("9999"), "got: {err}");
}

#[test]
fn test_update_history_note_encrypted_stores_ciphertext_reads_plaintext() {
    let conn = setup_test_db();
    let key = Some(enc_key());
    let act_id = insert_activity(&conn, "발표");
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");
    upsert_record_impl(&conn, act_id, stu_id, "내용", key).unwrap();
    save_snapshot_internal(&conn, act_id, stu_id, Some("처음"), key).unwrap();
    let id = get_record_history_impl(&conn, act_id, stu_id, 10, 0, key).unwrap()[0].id;

    update_history_note_impl(&conn, id, Some("고친 평문 메모".into()), key).unwrap();

    let stored = raw_note(&conn, id).expect("메모가 저장돼 있어야 한다");
    assert_ne!(stored, "고친 평문 메모", "DB에는 암호문이 들어가야 한다");
    assert!(!stored.contains("고친"), "암호문에 평문이 비치면 안 된다");
    let entries = get_record_history_impl(&conn, act_id, stu_id, 10, 0, key).unwrap();
    assert_eq!(entries[0].note.as_deref(), Some("고친 평문 메모"));
    assert_eq!(entries[0].content.as_deref().unwrap(), "내용");
}

// ── get_student_overview (#78) ────────────────────────────────

fn link_area(conn: &rusqlite::Connection, area_id: i64, activity_ids: &[i64], student_ids: &[i64]) {
    for a in activity_ids {
        conn.execute("INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)", [area_id, *a]).unwrap();
    }
    for s in student_ids {
        conn.execute("INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)", [area_id, *s]).unwrap();
    }
}

#[test]
fn overview_lists_member_areas_by_name_with_empty_activities() {
    let conn = setup_test_db();
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let other = insert_student(&conn, 1, 1, 2, "김철수");
    let jin = insert_area(&conn, "진로활동", 2100);
    let ja = insert_area(&conn, "자율활동", 1500);
    let not_mine = insert_area(&conn, "동아리활동", 1500);
    let b = insert_activity(&conn, "학급 회의");
    let a = insert_activity(&conn, "캠페인");
    let c = insert_activity(&conn, "특강");
    link_area(&conn, ja, &[b, a], &[me, other]);
    link_area(&conn, jin, &[c], &[me]);
    link_area(&conn, not_mine, &[a], &[other]);
    insert_record(&conn, a, me, "캠페인 기록");
    insert_record(&conn, b, other, "남의 기록");

    let ov = get_student_overview_impl(&conn, me, None).unwrap();
    let names: Vec<_> = ov.areas.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["자율활동", "진로활동"], "소속 영역만, 이름순");
    let ja_acts: Vec<_> = ov.areas[0].activities.iter().map(|x| (x.name.as_str(), x.content.as_str())).collect();
    assert_eq!(ja_acts, [("캠페인", "캠페인 기록"), ("학급 회의", "")], "미작성 활동은 빈 내용, 남의 기록은 섞이지 않는다");
    assert_eq!(ov.areas[1].byte_limit, 2100);
    assert_eq!(ov.areas[1].activities[0].content, "");
}

#[test]
fn overview_keeps_area_without_activities() {
    let conn = setup_test_db();
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let area = insert_area(&conn, "빈 영역", 500);
    link_area(&conn, area, &[], &[me]);
    let ov = get_student_overview_impl(&conn, me, None).unwrap();
    assert_eq!(ov.areas.len(), 1);
    assert!(ov.areas[0].activities.is_empty());
}

#[test]
fn overview_unknown_student_is_error() {
    let conn = setup_test_db();
    assert!(get_student_overview_impl(&conn, 999, None).is_err());
}

#[test]
fn overview_decrypts_content() {
    let conn = setup_test_db();
    let key = Some(enc_key());
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let area = insert_area(&conn, "자율활동", 1500);
    let act = insert_activity(&conn, "발표");
    link_area(&conn, area, &[act], &[me]);
    upsert_record_impl(&conn, act, me, "비밀 기록", key).unwrap();
    let ov = get_student_overview_impl(&conn, me, key).unwrap();
    assert_eq!(ov.areas[0].activities[0].content, "비밀 기록");
}

#[test]
fn overview_unassigned_includes_activity_in_no_area() {
    let conn = setup_test_db();
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let act = insert_activity(&conn, "고아 활동");
    insert_record(&conn, act, me, "내용");
    let ov = get_student_overview_impl(&conn, me, None).unwrap();
    assert_eq!(ov.unassigned.len(), 1);
    assert_eq!(ov.unassigned[0].name, "고아 활동");
    assert_eq!(ov.unassigned[0].content, "내용");
}

#[test]
fn overview_unassigned_includes_activity_of_non_member_area() {
    let conn = setup_test_db();
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let other = insert_student(&conn, 1, 1, 2, "김철수");
    let area = insert_area(&conn, "남의 영역", 1500);
    let act = insert_activity(&conn, "남의 활동");
    link_area(&conn, area, &[act], &[other]);
    insert_record(&conn, act, me, "내용");
    let ov = get_student_overview_impl(&conn, me, None).unwrap();
    assert_eq!(ov.unassigned.len(), 1);
    assert!(ov.areas.is_empty());
}

#[test]
fn overview_unassigned_hides_empty_and_whitespace_content() {
    let conn = setup_test_db();
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let a = insert_activity(&conn, "빈 활동");
    let b = insert_activity(&conn, "공백 활동");
    insert_record(&conn, a, me, "");
    insert_record(&conn, b, me, " \n\t ");
    let ov = get_student_overview_impl(&conn, me, None).unwrap();
    assert!(ov.unassigned.is_empty());
}

#[test]
fn overview_unassigned_excludes_activity_in_member_area() {
    let conn = setup_test_db();
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let area = insert_area(&conn, "자율활동", 1500);
    let act = insert_activity(&conn, "발표");
    link_area(&conn, area, &[act], &[me]);
    insert_record(&conn, act, me, "내용");
    let ov = get_student_overview_impl(&conn, me, None).unwrap();
    assert_eq!(ov.areas[0].activities[0].content, "내용");
    assert!(ov.unassigned.is_empty(), "영역에 이미 나온 기록은 중복해서 넣지 않는다");
}

#[test]
fn overview_unassigned_excludes_activity_shared_with_other_area() {
    let conn = setup_test_db();
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let other = insert_student(&conn, 1, 1, 2, "김철수");
    let mine = insert_area(&conn, "내 영역", 1500);
    let theirs = insert_area(&conn, "남의 영역", 1500);
    let act = insert_activity(&conn, "공유 활동");
    link_area(&conn, mine, &[act], &[me]);
    link_area(&conn, theirs, &[act], &[other]);
    insert_record(&conn, act, me, "내용");
    let ov = get_student_overview_impl(&conn, me, None).unwrap();
    assert!(ov.unassigned.is_empty());
}

#[test]
fn overview_unassigned_for_student_with_no_areas() {
    let conn = setup_test_db();
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let act = insert_activity(&conn, "활동");
    insert_record(&conn, act, me, "내용");
    let ov = get_student_overview_impl(&conn, me, None).unwrap();
    assert!(ov.areas.is_empty());
    assert_eq!(ov.unassigned.len(), 1);
}

#[test]
fn overview_unassigned_decrypts_content() {
    let conn = setup_test_db();
    let key = Some(enc_key());
    let me = insert_student(&conn, 1, 1, 1, "홍길동");
    let act = insert_activity(&conn, "활동");
    upsert_record_impl(&conn, act, me, "비밀 기록", key).unwrap();
    let ov = get_student_overview_impl(&conn, me, key).unwrap();
    assert_eq!(ov.unassigned[0].content, "비밀 기록");
}
