use crate::commands::student::{
    bulk_upsert_students_impl, create_student_impl, delete_student_impl, get_area_students_impl,
    get_students_impl, replace_area_activities, set_area_students_impl, update_student_impl,
    validate_student_identity,
};
use crate::types::StudentInput;
use super::{insert_activity, insert_area, insert_record, insert_student, setup_test_db};

#[test]
fn test_create_student_returns_id() {
    let conn = setup_test_db();
    let id = create_student_impl(&conn, 1, 1, 1, "홍길동", None).unwrap();
    assert!(id > 0);
}

#[test]
fn test_create_student_duplicate_key_error() {
    let conn = setup_test_db();
    create_student_impl(&conn, 1, 1, 1, "홍길동", None).unwrap();
    let err = create_student_impl(&conn, 1, 1, 1, "홍길동", None).unwrap_err();
    assert!(err.contains("이미 같은 학번의 학생"), "에러 메시지: {err}");
}

#[test]
fn test_get_students_ordered_by_grade_class_number() {
    let conn = setup_test_db();
    insert_student(&conn, 2, 1, 3, "다");
    insert_student(&conn, 1, 2, 1, "나");
    insert_student(&conn, 1, 1, 5, "가");

    let students = get_students_impl(&conn, None).unwrap();
    assert_eq!(students[0].name, "가");
    assert_eq!(students[1].name, "나");
    assert_eq!(students[2].name, "다");
}

#[test]
fn test_update_student() {
    let conn = setup_test_db();
    let id = create_student_impl(&conn, 1, 1, 1, "홍길동", None).unwrap();
    update_student_impl(&conn, id, 2, 3, 10, "김철수", None).unwrap();

    let students = get_students_impl(&conn, None).unwrap();
    assert_eq!(students[0].name, "김철수");
    assert_eq!(students[0].grade, 2);
    assert_eq!(students[0].class_num, 3);
    assert_eq!(students[0].number, 10);
}

#[test]
fn test_update_student_duplicate_key_error() {
    let conn = setup_test_db();
    let id1 = create_student_impl(&conn, 1, 1, 1, "홍길동", None).unwrap();
    let id2 = create_student_impl(&conn, 1, 1, 2, "김철수", None).unwrap();
    let _ = id1;
    let err = update_student_impl(&conn, id2, 1, 1, 1, "김철수", None).unwrap_err();
    assert!(err.contains("이미 같은 학번의 학생"), "에러 메시지: {err}");
}

#[test]
fn test_delete_student() {
    let conn = setup_test_db();
    let id = create_student_impl(&conn, 1, 1, 1, "홍길동", None).unwrap();
    delete_student_impl(&conn, id).unwrap();

    let students = get_students_impl(&conn, None).unwrap();
    assert!(students.is_empty());
}

#[test]
fn test_delete_student_cascades_activity_records() {
    let conn = setup_test_db();
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");
    let act_id = insert_activity(&conn, "수행평가");
    insert_record(&conn, act_id, stu_id, "내용");

    delete_student_impl(&conn, stu_id).unwrap();

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM ActivityRecord WHERE student_id=?1",
            rusqlite::params![stu_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn test_bulk_upsert_all_new() {
    let mut conn = setup_test_db();
    let students = vec![
        StudentInput { grade: 1, class_num: 1, number: 1, name: "가".to_string() },
        StudentInput { grade: 1, class_num: 1, number: 2, name: "나".to_string() },
    ];
    let result = bulk_upsert_students_impl(&mut conn, &students, None).unwrap();
    assert_eq!(result.inserted, 2);
    assert_eq!(result.updated, 0);
}

#[test]
fn test_bulk_upsert_all_existing() {
    let mut conn = setup_test_db();
    insert_student(&conn, 1, 1, 1, "홍길동");
    insert_student(&conn, 1, 1, 2, "김철수");

    let students = vec![
        StudentInput { grade: 1, class_num: 1, number: 1, name: "홍길동(변경)".to_string() },
        StudentInput { grade: 1, class_num: 1, number: 2, name: "김철수(변경)".to_string() },
    ];
    let result = bulk_upsert_students_impl(&mut conn, &students, None).unwrap();
    assert_eq!(result.inserted, 0);
    assert_eq!(result.updated, 2);

    let list = get_students_impl(&conn, None).unwrap();
    assert_eq!(list[0].name, "홍길동(변경)");
    assert_eq!(list[1].name, "김철수(변경)");
}

#[test]
fn test_bulk_upsert_mixed() {
    let mut conn = setup_test_db();
    insert_student(&conn, 1, 1, 1, "기존");

    let students = vec![
        StudentInput { grade: 1, class_num: 1, number: 1, name: "기존(갱신)".to_string() },
        StudentInput { grade: 1, class_num: 1, number: 2, name: "신규".to_string() },
    ];
    let result = bulk_upsert_students_impl(&mut conn, &students, None).unwrap();
    assert_eq!(result.inserted, 1);
    assert_eq!(result.updated, 1);
}

#[test]
fn test_bulk_upsert_empty_list() {
    let mut conn = setup_test_db();
    let result = bulk_upsert_students_impl(&mut conn, &[], None).unwrap();
    assert_eq!(result.inserted, 0);
    assert_eq!(result.updated, 0);
}

#[test]
fn test_get_area_students_returns_ids() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "수학", 500);
    let stu1 = insert_student(&conn, 1, 1, 1, "가");
    let stu2 = insert_student(&conn, 1, 1, 2, "나");
    conn.execute(
        "INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, stu1],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, stu2],
    )
    .unwrap();

    let ids = get_area_students_impl(&conn, area_id).unwrap();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&stu1));
    assert!(ids.contains(&stu2));
}

#[test]
fn test_get_area_students_empty_area() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "과학", 400);
    let ids = get_area_students_impl(&conn, area_id).unwrap();
    assert!(ids.is_empty());
}

#[test]
fn test_set_area_students_replaces() {
    let mut conn = setup_test_db();
    let area_id = insert_area(&conn, "영어", 400);
    let stu1 = insert_student(&conn, 1, 1, 1, "가");
    let stu2 = insert_student(&conn, 1, 1, 2, "나");

    set_area_students_impl(&mut conn, area_id, &[stu1]).unwrap();
    set_area_students_impl(&mut conn, area_id, &[stu2]).unwrap();

    let ids = get_area_students_impl(&conn, area_id).unwrap();
    assert_eq!(ids, vec![stu2]);
}

#[test]
fn test_set_area_students_rolls_back_on_insert_failure() {
    // 기존 목록을 지운 뒤 새 목록을 넣다 실패하면 지운 것도 되돌려야 한다.
    // 따로 커밋되면 영역의 학생 목록이 통째로 사라진다.
    let mut conn = setup_test_db();
    let area_id = insert_area(&conn, "영어", 400);
    let stu1 = insert_student(&conn, 1, 1, 1, "가");
    let stu2 = insert_student(&conn, 1, 1, 2, "나");
    set_area_students_impl(&mut conn, area_id, &[stu1]).unwrap();

    let missing_student = 99_999;
    assert!(set_area_students_impl(&mut conn, area_id, &[stu2, missing_student]).is_err());

    let ids = get_area_students_impl(&conn, area_id).unwrap();
    assert_eq!(ids, vec![stu1]);
}

#[test]
fn test_set_area_students_empty_clears_all() {
    let mut conn = setup_test_db();
    let area_id = insert_area(&conn, "체육", 300);
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");
    set_area_students_impl(&mut conn, area_id, &[stu_id]).unwrap();

    set_area_students_impl(&mut conn, area_id, &[]).unwrap();

    let ids = get_area_students_impl(&conn, area_id).unwrap();
    assert!(ids.is_empty());
}

#[test]
fn test_set_area_activities_replaces() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "미술", 300);
    let act1 = insert_activity(&conn, "소묘");
    let act2 = insert_activity(&conn, "채색");

    replace_area_activities(&conn, area_id, &[act1]).unwrap();
    replace_area_activities(&conn, area_id, &[act2]).unwrap();

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM AreaActivity WHERE area_id=?1",
            rusqlite::params![area_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);

    let linked: i64 = conn
        .query_row(
            "SELECT activity_id FROM AreaActivity WHERE area_id=?1",
            rusqlite::params![area_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(linked, act2);
}

#[test]
fn test_set_area_activities_empty_clears_all() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "음악", 300);
    let act_id = insert_activity(&conn, "합창");
    replace_area_activities(&conn, area_id, &[act_id]).unwrap();

    replace_area_activities(&conn, area_id, &[]).unwrap();

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM AreaActivity WHERE area_id=?1",
            rusqlite::params![area_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn test_delete_student_cascades_area_student() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "수학", 500);
    let stu_id = insert_student(&conn, 1, 1, 1, "홍길동");
    conn.execute(
        "INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, stu_id],
    ).unwrap();

    delete_student_impl(&conn, stu_id).unwrap();

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM AreaStudent WHERE student_id=?1",
            rusqlite::params![stu_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn test_get_students_empty() {
    let conn = setup_test_db();
    let students = get_students_impl(&conn, None).unwrap();
    assert!(students.is_empty());
}

// ── CHECK 제약 검증 ────────────────────────────────────────────

#[test]
fn test_create_student_grade_zero_rejected_in_korean() {
    let conn = setup_test_db();
    let err = create_student_impl(&conn, 0, 1, 1, "홍길동", None).unwrap_err();
    assert!(err.contains("학년"), "grade=0 에러 메시지: {err}");
    assert!(!err.contains("CHECK constraint"), "영문 원문 노출: {err}");
}

#[test]
fn test_create_student_class_num_zero_rejected_in_korean() {
    let conn = setup_test_db();
    let err = create_student_impl(&conn, 1, 0, 1, "홍길동", None).unwrap_err();
    assert!(err.contains("반"), "class_num=0 에러 메시지: {err}");
    assert!(!err.contains("CHECK constraint"), "영문 원문 노출: {err}");
}

#[test]
fn test_create_student_number_zero_rejected_in_korean() {
    let conn = setup_test_db();
    let err = create_student_impl(&conn, 1, 1, 0, "홍길동", None).unwrap_err();
    assert!(err.contains("번호"), "number=0 에러 메시지: {err}");
    assert!(!err.contains("CHECK constraint"), "영문 원문 노출: {err}");
}

#[test]
fn test_update_student_negative_grade_rejected_in_korean() {
    let conn = setup_test_db();
    let id = create_student_impl(&conn, 1, 1, 1, "홍길동", None).unwrap();
    let err = update_student_impl(&conn, id, -1, 1, 1, "홍길동", None).unwrap_err();
    assert!(err.contains("학년"), "grade=-1 에러 메시지: {err}");
    assert!(!err.contains("CHECK constraint"), "영문 원문 노출: {err}");
}

// ── validate_student_identity ────────────────────────────────

#[test]
fn test_validate_student_identity_accepts_valid_values() {
    assert!(validate_student_identity(1, 1, 1).is_ok());
    assert!(validate_student_identity(3, 12, 35).is_ok());
}

#[test]
fn test_validate_student_identity_rejects_zero_and_negative() {
    // 스키마의 CHECK 제약과 같은 기준이다. 검증이 없으면 영문 SQLite 원문이 노출된다.
    for (g, c, n, keyword) in [
        (0, 1, 1, "학년"),
        (-1, 1, 1, "학년"),
        (1, 0, 1, "반"),
        (1, -2, 1, "반"),
        (1, 1, 0, "번호"),
        (1, 1, -3, "번호"),
    ] {
        let err = validate_student_identity(g, c, n).unwrap_err();
        assert!(err.contains(keyword), "({g},{c},{n}) 에러 메시지: {err}");
    }
}


#[test]
fn test_bulk_upsert_students_rejects_invalid_identity_and_rolls_back() {
    let mut conn = setup_test_db();
    let students = vec![
        StudentInput { grade: 1, class_num: 1, number: 1, name: "홍길동".to_string() },
        StudentInput { grade: 0, class_num: 1, number: 2, name: "김철수".to_string() },
    ];

    let result = bulk_upsert_students_impl(&mut conn, &students, None);
    assert!(result.is_err());

    // 트랜잭션 안에서 검증하므로 앞선 학생도 남으면 안 된다.
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM Student", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

// ── #96 없는 id 수정은 조용히 성공하지 않는다 ─────────────────────

#[test]
fn test_update_student_missing_id_errors() {
    let conn = setup_test_db();
    let err = update_student_impl(&conn, 9999, 1, 1, 1, "없는 학생", None).unwrap_err();
    assert!(err.contains("수정할 학생을 찾을 수 없습니다"), "에러 메시지: {err}");
}

#[test]
fn test_update_student_same_values_still_ok() {
    let conn = setup_test_db();
    let id = insert_student(&conn, 1, 1, 1, "홍길동");
    update_student_impl(&conn, id, 1, 1, 1, "홍길동", None).unwrap();
}

// ── #97 연결 목록의 중복·삭제된 항목 ─────────────────────────────

fn area_student_count(conn: &rusqlite::Connection, area_id: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM AreaStudent WHERE area_id = ?1",
        rusqlite::params![area_id],
        |r| r.get(0),
    )
    .unwrap()
}

#[test]
fn test_set_area_students_duplicate_ids_collapse_to_one_row() {
    let mut conn = setup_test_db();
    let area = insert_area(&conn, "자율", 500);
    let s = insert_student(&conn, 1, 1, 1, "가");
    set_area_students_impl(&mut conn, area, &[s, s]).unwrap();
    assert_eq!(area_student_count(&conn, area), 1);
}

#[test]
fn test_set_area_students_missing_student_errors_and_keeps_links() {
    let mut conn = setup_test_db();
    let area = insert_area(&conn, "자율", 500);
    let s = insert_student(&conn, 1, 1, 1, "가");
    set_area_students_impl(&mut conn, area, &[s]).unwrap();

    let err = set_area_students_impl(&mut conn, area, &[s, 9999]).unwrap_err();
    assert!(err.contains("삭제된 항목이 포함되어 있습니다"), "에러 메시지: {err}");
    assert_eq!(get_area_students_impl(&conn, area).unwrap(), vec![s]);
}

#[test]
fn test_set_area_students_missing_area_with_empty_list_errors() {
    let mut conn = setup_test_db();
    let err = set_area_students_impl(&mut conn, 9999, &[]).unwrap_err();
    assert!(err.contains("영역을 찾을 수 없습니다"), "에러 메시지: {err}");
}

#[test]
fn test_replace_area_activities_duplicate_ids_collapse_to_one_row() {
    let conn = setup_test_db();
    let area = insert_area(&conn, "자율", 500);
    let act = insert_activity(&conn, "봉사");
    replace_area_activities(&conn, area, &[act, act]).unwrap();
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM AreaActivity WHERE area_id = ?1", rusqlite::params![area], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn test_replace_area_activities_missing_activity_is_korean_error() {
    let conn = setup_test_db();
    let area = insert_area(&conn, "자율", 500);
    let err = replace_area_activities(&conn, area, &[9999]).unwrap_err();
    assert!(err.contains("삭제된 항목이 포함되어 있습니다"), "에러 메시지: {err}");
}

// ── #98 일괄 가져오기 집계 ──────────────────────────────────────

fn input(grade: i64, class_num: i64, number: i64, name: &str) -> StudentInput {
    StudentInput { grade, class_num, number, name: name.to_string() }
}

#[test]
fn test_bulk_upsert_same_list_twice_second_is_all_unchanged() {
    let mut conn = setup_test_db();
    let students = vec![input(1, 1, 1, "가"), input(1, 1, 2, "나")];
    let first = bulk_upsert_students_impl(&mut conn, &students, None).unwrap();
    assert_eq!((first.inserted, first.updated, first.unchanged), (2, 0, 0));
    let second = bulk_upsert_students_impl(&mut conn, &students, None).unwrap();
    assert_eq!((second.inserted, second.updated, second.unchanged), (0, 0, 2));
}

#[test]
fn test_bulk_upsert_name_change_counts_as_updated() {
    let mut conn = setup_test_db();
    insert_student(&conn, 1, 1, 1, "가");
    let r = bulk_upsert_students_impl(&mut conn, &[input(1, 1, 1, "가나")], None).unwrap();
    assert_eq!((r.inserted, r.updated, r.unchanged), (0, 1, 0));
    assert_eq!(get_students_impl(&conn, None).unwrap()[0].name, "가나");
}

#[test]
fn test_bulk_upsert_duplicate_identity_in_input_errors_and_writes_nothing() {
    let mut conn = setup_test_db();
    let students = vec![
        input(1, 1, 1, "가"),
        input(1, 1, 2, "나"),
        input(1, 1, 1, "다"),
        input(1, 1, 1, "라"),
    ];
    let err = bulk_upsert_students_impl(&mut conn, &students, None).err().expect("오류여야 한다");
    assert!(err.contains("1학년 1반 1번"), "에러 메시지: {err}");
    assert_eq!(err.matches("1학년 1반 1번").count(), 1, "중복 없이 한 번만: {err}");
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM Student", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
}

#[test]
fn test_bulk_upsert_same_identity_same_name_counts_once() {
    // 규칙 2(docs/plans/roster-service.md): 같은 학번·같은 이름(앞뒤 공백만 다른 것 포함)은 하나다.
    let mut conn = setup_test_db();
    let students = vec![input(1, 1, 1, "가"), input(1, 1, 1, " 가 "), input(1, 1, 2, "나")];
    let r = bulk_upsert_students_impl(&mut conn, &students, None).unwrap();
    assert_eq!((r.inserted, r.updated, r.unchanged), (2, 0, 0));
    assert_eq!(get_students_impl(&conn, None).unwrap()[0].name, "가");
}

#[test]
fn test_bulk_upsert_trims_name_and_compares_trimmed_with_existing() {
    let mut conn = setup_test_db();
    let key = Some([7u8; 32]);
    bulk_upsert_students_impl(&mut conn, &[input(1, 1, 1, " 가 ")], key).unwrap();
    assert_eq!(get_students_impl(&conn, key).unwrap()[0].name, "가", "저장하는 이름은 trim한 값");
    let again = bulk_upsert_students_impl(&mut conn, &[input(1, 1, 1, "가  ")], key).unwrap();
    assert_eq!((again.inserted, again.updated, again.unchanged), (0, 0, 1));
}

#[test]
fn test_bulk_upsert_with_key_same_name_is_unchanged() {
    let mut conn = setup_test_db();
    let key = Some([7u8; 32]);
    let students = vec![input(1, 1, 1, "가")];
    bulk_upsert_students_impl(&mut conn, &students, key).unwrap();
    let again = bulk_upsert_students_impl(&mut conn, &students, key).unwrap();
    assert_eq!((again.inserted, again.updated, again.unchanged), (0, 0, 1));
}
