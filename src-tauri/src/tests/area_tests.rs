use crate::commands::area::{
    create_area_impl, delete_area_impl, get_areas_impl, save_area_impl, update_area_impl,
    validate_byte_limit,
};
use super::{insert_activity, insert_area, insert_student, setup_test_db};

#[test]
fn test_create_area_returns_id() {
    let conn = setup_test_db();
    let id = create_area_impl(&conn, "국어", 500).unwrap();
    assert!(id > 0);
}

#[test]
fn test_create_area_duplicate_name_error() {
    let conn = setup_test_db();
    create_area_impl(&conn, "국어", 500).unwrap();
    let err = create_area_impl(&conn, "국어", 500).unwrap_err();
    assert!(err.contains("이미 같은 이름의 영역"), "에러 메시지: {err}");
}

#[test]
fn test_get_areas_empty_db() {
    let conn = setup_test_db();
    let areas = get_areas_impl(&conn).unwrap();
    assert!(areas.is_empty());
}

#[test]
fn test_get_areas_single_no_activities() {
    let conn = setup_test_db();
    insert_area(&conn, "수학", 400);
    let areas = get_areas_impl(&conn).unwrap();
    assert_eq!(areas.len(), 1);
    assert_eq!(areas[0].name, "수학");
    assert!(areas[0].activities.is_empty());
}

#[test]
fn test_get_areas_with_activities() {
    let conn = setup_test_db();
    let area_id = insert_area(&conn, "과학", 600);
    let act_id = insert_activity(&conn, "실험보고서");

    conn.execute(
        "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, act_id],
    )
    .unwrap();

    let areas = get_areas_impl(&conn).unwrap();
    assert_eq!(areas.len(), 1);
    assert_eq!(areas[0].activities.len(), 1);
    assert_eq!(areas[0].activities[0].name, "실험보고서");
}

#[test]
fn test_update_area_name_and_limit() {
    let conn = setup_test_db();
    let id = create_area_impl(&conn, "영어", 300).unwrap();
    update_area_impl(&conn, id, "영어(개정)", 600).unwrap();

    let areas = get_areas_impl(&conn).unwrap();
    assert_eq!(areas[0].name, "영어(개정)");
    assert_eq!(areas[0].byte_limit, 600);
}

#[test]
fn test_update_area_duplicate_name_error() {
    let conn = setup_test_db();
    let id1 = create_area_impl(&conn, "체육", 200).unwrap();
    let id2 = create_area_impl(&conn, "음악", 200).unwrap();
    let _ = id1;
    let err = update_area_impl(&conn, id2, "체육", 200).unwrap_err();
    assert!(err.contains("이미 같은 이름의 영역"), "에러 메시지: {err}");
}

#[test]
fn test_delete_area_removes_row() {
    let mut conn = setup_test_db();
    let id = create_area_impl(&conn, "미술", 250).unwrap();
    delete_area_impl(&mut conn, id).unwrap();

    let areas = get_areas_impl(&conn).unwrap();
    assert!(areas.is_empty());
}

#[test]
fn test_delete_area_cascades_area_activity() {
    let mut conn = setup_test_db();
    let area_id = insert_area(&conn, "기술", 300);
    let act_id = insert_activity(&conn, "설계도");
    conn.execute(
        "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, act_id],
    )
    .unwrap();

    delete_area_impl(&mut conn, area_id).unwrap();

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM AreaActivity WHERE area_id=?1",
            rusqlite::params![area_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

// ── byte_limit 범위 검증 ───────────────────────────────────────
// 스키마의 CHECK 제약과 같은 기준을 커맨드 진입부에서 먼저 거른다.
// 제약에 그대로 걸리면 영문 SQLite 원문이 사용자에게 노출된다.

#[test]
fn test_create_area_byte_limit_zero_rejected_in_korean() {
    let conn = setup_test_db();
    let err = create_area_impl(&conn, "영역", 0).unwrap_err();
    assert!(err.contains("글자 수"), "byte_limit=0 에러 메시지: {err}");
    assert!(!err.contains("CHECK constraint"), "영문 원문 노출: {err}");
}

#[test]
fn test_create_area_negative_byte_limit_rejected_in_korean() {
    let conn = setup_test_db();
    let err = create_area_impl(&conn, "영역", -100).unwrap_err();
    assert!(err.contains("글자 수"), "byte_limit=-100 에러 메시지: {err}");
    assert!(!err.contains("CHECK constraint"), "영문 원문 노출: {err}");
}

#[test]
fn test_update_area_byte_limit_zero_rejected_in_korean() {
    let conn = setup_test_db();
    let id = create_area_impl(&conn, "영역", 500).unwrap();
    let err = update_area_impl(&conn, id, "영역", 0).unwrap_err();
    assert!(err.contains("글자 수"), "update byte_limit=0 에러 메시지: {err}");
    assert!(!err.contains("CHECK constraint"), "영문 원문 노출: {err}");
}

#[test]
fn test_delete_area_cascades_area_student() {
    let mut conn = setup_test_db();
    let area_id = insert_area(&conn, "가정", 300);
    let student_id = insert_student(&conn, 1, 1, 1, "홍길동");
    conn.execute(
        "INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, student_id],
    )
    .unwrap();

    delete_area_impl(&mut conn, area_id).unwrap();

    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM AreaStudent WHERE area_id=?1",
            rusqlite::params![area_id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

// ── validate_byte_limit ──────────────────────────────────────

#[test]
fn test_validate_byte_limit_accepts_positive() {
    assert!(validate_byte_limit(1).is_ok());
    assert!(validate_byte_limit(1500).is_ok());
}

// ── save_area: 저장과 활동 연결을 한 트랜잭션으로 ─────────────────
// 둘을 따로 부르던 때는 영역만 만들어진 채 연결에서 실패하면 활동 없는 영역이 남았고,
// 같은 모달에서 다시 저장하면 이름 UNIQUE에 걸렸다. 연결이 실패하면 영역 쪽도 되돌려야 한다.

fn area_links(conn: &rusqlite::Connection, area_id: i64) -> Vec<i64> {
    let mut stmt = conn
        .prepare("SELECT activity_id FROM AreaActivity WHERE area_id = ?1 ORDER BY activity_id")
        .unwrap();
    stmt.query_map(rusqlite::params![area_id], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

#[test]
fn test_save_area_add_creates_area_with_activities() {
    let mut conn = setup_test_db();
    let a1 = insert_activity(&conn, "봉사");
    let a2 = insert_activity(&conn, "동아리");

    let id = save_area_impl(&mut conn, None, "자율", 500, &[a1, a2]).unwrap();

    let areas = get_areas_impl(&conn).unwrap();
    assert_eq!(areas.len(), 1);
    assert_eq!(areas[0].id, id);
    assert_eq!(areas[0].byte_limit, 500);
    assert_eq!(area_links(&conn, id), vec![a1, a2]);
}

#[test]
fn test_save_area_edit_updates_and_replaces_links() {
    let mut conn = setup_test_db();
    let a1 = insert_activity(&conn, "봉사");
    let a2 = insert_activity(&conn, "동아리");
    let id = save_area_impl(&mut conn, None, "자율", 500, &[a1]).unwrap();

    let returned = save_area_impl(&mut conn, Some(id), "자율(개정)", 700, &[a2]).unwrap();

    assert_eq!(returned, id);
    let areas = get_areas_impl(&conn).unwrap();
    assert_eq!(areas[0].name, "자율(개정)");
    assert_eq!(areas[0].byte_limit, 700);
    assert_eq!(area_links(&conn, id), vec![a2]);
}

#[test]
fn test_save_area_add_rolls_back_area_when_link_fails() {
    let mut conn = setup_test_db();
    let a1 = insert_activity(&conn, "봉사");

    // 없는 활동 id → 연결 INSERT가 FK에 걸린다. 영역 INSERT는 이미 실행된 뒤다.
    let err = save_area_impl(&mut conn, None, "자율", 500, &[a1, 9999]);
    assert!(err.is_err());

    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM Area", [], |r| r.get(0))
        .unwrap();
    assert_eq!(count, 0, "연결이 실패하면 영역도 남으면 안 된다");
    let links: i64 = conn
        .query_row("SELECT COUNT(*) FROM AreaActivity", [], |r| r.get(0))
        .unwrap();
    assert_eq!(links, 0);

    // 같은 이름으로 다시 저장할 수 있어야 한다(UNIQUE에 걸리지 않는다).
    let id = save_area_impl(&mut conn, None, "자율", 500, &[a1]).unwrap();
    assert_eq!(area_links(&conn, id), vec![a1]);
}

#[test]
fn test_save_area_edit_rolls_back_all_when_link_fails() {
    let mut conn = setup_test_db();
    let a1 = insert_activity(&conn, "봉사");
    let id = save_area_impl(&mut conn, None, "자율", 500, &[a1]).unwrap();

    let err = save_area_impl(&mut conn, Some(id), "자율(개정)", 700, &[9999]);
    assert!(err.is_err());

    let areas = get_areas_impl(&conn).unwrap();
    assert_eq!(areas[0].name, "자율", "이름 변경도 되돌려야 한다");
    assert_eq!(areas[0].byte_limit, 500, "글자 수 변경도 되돌려야 한다");
    assert_eq!(area_links(&conn, id), vec![a1], "기존 연결 삭제도 되돌려야 한다");
}

// ── apply_default_areas_impl ─────────────────────────────────────

fn default_input(name: &str, byte_limit: i64) -> crate::types::DefaultAreaInput {
    crate::types::DefaultAreaInput { name: name.to_string(), byte_limit, activity: None }
}

fn default_with_activity(name: &str, activity: &str) -> crate::types::DefaultAreaInput {
    crate::types::DefaultAreaInput {
        name: name.to_string(),
        byte_limit: 1500,
        activity: Some(activity.to_string()),
    }
}

fn area_id_by_name(conn: &rusqlite::Connection, name: &str) -> i64 {
    conn.query_row("SELECT id FROM Area WHERE name = ?1", [name], |r| r.get(0)).unwrap()
}

fn activity_count(conn: &rusqlite::Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM Activity", [], |r| r.get(0)).unwrap()
}

#[test]
fn test_apply_default_areas_creates_and_links_sample_activity() {
    let mut conn = setup_test_db();
    crate::commands::area::apply_default_areas_impl(
        &mut conn,
        &[default_with_activity("자율활동", "자율활동 - 학급자치회")],
    )
    .unwrap();
    let area = area_id_by_name(&conn, "자율활동");
    let act: i64 = conn
        .query_row("SELECT id FROM Activity WHERE name = '자율활동 - 학급자치회'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(area_links(&conn, area), vec![act]);
}

#[test]
fn test_apply_default_areas_existing_activity_is_neither_created_nor_linked() {
    let mut conn = setup_test_db();
    insert_activity(&conn, "자율활동 - 학급자치회");
    crate::commands::area::apply_default_areas_impl(
        &mut conn,
        &[default_with_activity("자율활동", "자율활동 - 학급자치회")],
    )
    .unwrap();
    assert_eq!(activity_count(&conn), 1, "같은 이름의 활동을 새로 만들면 안 된다");
    let area = area_id_by_name(&conn, "자율활동");
    assert!(area_links(&conn, area).is_empty(), "있던 활동을 연결하면 안 된다");
}

#[test]
fn test_apply_default_areas_skipped_area_creates_no_activity() {
    let mut conn = setup_test_db();
    create_area_impl(&conn, "자율활동", 900).unwrap();
    let added = crate::commands::area::apply_default_areas_impl(
        &mut conn,
        &[default_with_activity("자율활동", "자율활동 - 학급자치회")],
    )
    .unwrap();
    assert_eq!(added, 0);
    assert_eq!(activity_count(&conn), 0, "건너뛴 영역의 활동은 만들지 않는다");
}

#[test]
fn test_apply_default_areas_failure_rolls_back_activities_too() {
    let mut conn = setup_test_db();
    let err = crate::commands::area::apply_default_areas_impl(
        &mut conn,
        &[default_with_activity("자율활동", "자율활동 - 학급자치회"), default_input("잘못", 0)],
    )
    .unwrap_err();
    assert!(err.contains("1 이상"), "에러 메시지: {err}");
    assert_eq!(activity_count(&conn), 0);
}

#[test]
fn test_apply_default_areas_inserts_all_when_empty() {
    let mut conn = setup_test_db();
    let added = crate::commands::area::apply_default_areas_impl(
        &mut conn,
        &[default_input("자율활동", 1500), default_input("진로활동", 2100)],
    )
    .unwrap();
    assert_eq!(added, 2);
    let areas = get_areas_impl(&conn).unwrap();
    let jinro = areas.iter().find(|a| a.name == "진로활동").unwrap();
    assert_eq!(jinro.byte_limit, 2100);
}

#[test]
fn test_apply_default_areas_skips_existing_without_overwriting_limit() {
    let mut conn = setup_test_db();
    create_area_impl(&conn, "자율활동", 900).unwrap();
    let added = crate::commands::area::apply_default_areas_impl(
        &mut conn,
        &[default_input("자율활동", 1500), default_input("동아리활동", 1500)],
    )
    .unwrap();
    assert_eq!(added, 1);
    let areas = get_areas_impl(&conn).unwrap();
    assert_eq!(areas.len(), 2);
    let jayul = areas.iter().find(|a| a.name == "자율활동").unwrap();
    assert_eq!(jayul.byte_limit, 900, "사용자가 바꾼 바이트 수를 덮어쓰면 안 된다");
}

#[test]
fn test_apply_default_areas_rejects_invalid_limit_and_inserts_nothing() {
    let mut conn = setup_test_db();
    let err = crate::commands::area::apply_default_areas_impl(
        &mut conn,
        &[default_input("자율활동", 1500), default_input("잘못", 0)],
    )
    .unwrap_err();
    assert!(err.contains("1 이상"), "에러 메시지: {err}");
    assert!(get_areas_impl(&conn).unwrap().is_empty());
}

// ── #96 없는 id 수정은 조용히 성공하지 않는다 ─────────────────────

#[test]
fn test_update_area_missing_id_errors() {
    let conn = setup_test_db();
    let err = update_area_impl(&conn, 9999, "없는 영역", 500).unwrap_err();
    assert!(err.contains("수정할 영역을 찾을 수 없습니다"), "에러 메시지: {err}");
}

#[test]
fn test_save_area_missing_id_errors_and_creates_no_links() {
    let mut conn = setup_test_db();
    let act = insert_activity(&conn, "봉사");
    let err = save_area_impl(&mut conn, Some(9999), "유령", 500, &[act]).unwrap_err();
    assert!(err.contains("수정할 영역을 찾을 수 없습니다"), "에러 메시지: {err}");
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM AreaActivity", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
}

// ── #97 save_area의 중복·삭제된 활동 ─────────────────────────────

#[test]
fn test_save_area_duplicate_activity_ids_collapse_to_one_row() {
    let mut conn = setup_test_db();
    let act = insert_activity(&conn, "봉사");
    let id = save_area_impl(&mut conn, None, "자율", 500, &[act, act]).unwrap();
    assert_eq!(area_links(&conn, id), vec![act]);
}

#[test]
fn test_save_area_missing_activity_does_not_create_area() {
    let mut conn = setup_test_db();
    let err = save_area_impl(&mut conn, None, "자율", 500, &[9999]).unwrap_err();
    assert!(err.contains("삭제된 항목이 포함되어 있습니다"), "에러 메시지: {err}");
    assert!(get_areas_impl(&conn).unwrap().is_empty());
}

// ── #99 영역 안 활동은 이름순 ───────────────────────────────────

#[test]
fn test_get_areas_activities_sorted_by_name() {
    let mut conn = setup_test_db();
    let da = insert_activity(&conn, "다");
    let ga = insert_activity(&conn, "가");
    let na = insert_activity(&conn, "나");
    save_area_impl(&mut conn, None, "자율", 500, &[da, ga, na]).unwrap();

    let areas = get_areas_impl(&conn).unwrap();
    let names: Vec<&str> = areas[0].activities.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, vec!["가", "나", "다"]);
}
