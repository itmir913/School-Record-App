//! 가져오기: 기존 활동과 같은 이름의 '새 활동'을 막는다(docs/plans/import-new-activity-collision.md).
//!
//! 예전에는 미리보기가 그 칸을 '새 기록'으로 보이고, 일괄 생성이 기존 활동 id를 돌려줘
//! 기존 기록을 비교 없이 덮어썼다(2026-12-27 재감사).

use crate::commands::activity::create_new_activities;
use crate::commands::record::{bulk_import_records_impl, preview_import_records_impl, ImportError};
use crate::db::with_transaction;
use crate::types::ImportRecordInput;
use super::{insert_activity, insert_record, insert_student, setup_test_db};

fn rec(number: i64, name: &str, activity_id: i64, activity_name: Option<&str>, content: &str) -> ImportRecordInput {
    ImportRecordInput {
        grade: 1,
        class_num: 1,
        number,
        name: Some(name.to_string()),
        activity_id,
        content: content.to_string(),
        rows: vec![],
        activity_name: activity_name.map(str::to_string),
    }
}

fn new_act(number: i64, activity_name: &str, content: &str) -> ImportRecordInput {
    rec(number, "가", 0, Some(activity_name), content)
}

fn rejected(e: ImportError) -> String {
    match e {
        ImportError::Rejected(m) => m,
        other => panic!("판정 거부여야 한다: {other:?}"),
    }
}

fn activity_count(conn: &rusqlite::Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM Activity", [], |r| r.get(0)).unwrap()
}

// ── 미리보기 ──────────────────────────────────────────────────

#[test]
fn 기존_활동과_같은_새_이름은_미리보기가_거부한다() {
    let conn = setup_test_db();
    let sid = insert_student(&conn, 1, 1, 1, "가");
    let act = insert_activity(&conn, "봉사");
    insert_record(&conn, act, sid, "기존 내용");

    let err = rejected(preview_import_records_impl(&conn, &[new_act(1, "봉사", "새 내용")], &[], None).err().expect("거부여야 한다"));
    assert!(err.contains("'봉사'"), "{err}");
    assert!(err.contains("활동 매칭"), "{err}");
}

#[test]
fn 앞뒤_공백이_있어도_거부한다() {
    let conn = setup_test_db();
    insert_activity(&conn, "봉사");
    let err = rejected(preview_import_records_impl(&conn, &[new_act(1, " 봉사 ", "새 내용")], &[], None).err().expect("거부여야 한다"));
    assert!(err.contains("'봉사'"), "{err}");
}

#[test]
fn 기록이_없는_기존_활동이어도_이름이_같으면_거부한다() {
    let conn = setup_test_db();
    insert_activity(&conn, "봉사");
    assert!(preview_import_records_impl(&conn, &[new_act(1, "봉사", "새 내용")], &[], None).is_err());
}

#[test]
fn 겹친_이름만_모두_나열한다() {
    let conn = setup_test_db();
    insert_activity(&conn, "봉사");
    insert_activity(&conn, "독서");

    let one = rejected(
        preview_import_records_impl(&conn, &[new_act(1, "봉사", "a"), new_act(1, "축제", "b")], &[], None)
            .err()
            .expect("거부여야 한다"),
    );
    assert!(one.contains("'봉사'") && !one.contains("'축제'"), "{one}");

    let both = rejected(
        preview_import_records_impl(&conn, &[new_act(1, "봉사", "a"), new_act(1, "독서", "b")], &[], None)
            .err()
            .expect("거부여야 한다"),
    );
    assert!(both.contains("'봉사'") && both.contains("'독서'"), "{both}");
}

#[test]
fn 기존_id와_겹치지_않는_새_이름이_섞이면_통과한다() {
    let conn = setup_test_db();
    let act = insert_activity(&conn, "봉사");
    let res = preview_import_records_impl(
        &conn,
        &[rec(1, "가", act, None, "a"), new_act(1, "축제", "b")],
        &[],
        None,
    )
    .expect("통과해야 한다");
    assert_eq!(res.items.len(), 2);
}

#[test]
fn 제외된_학생의_기록만_가진_새_활동은_판정하지_않는다() {
    // 화면은 넣을 기록이 있는 새 활동만 만든다. 그 기록이 모두 제외되면 거부할 이유가 없다.
    let conn = setup_test_db();
    insert_activity(&conn, "봉사");
    let mut nameless = new_act(2, "봉사", "a");
    nameless.name = None; // 새 학생 + 이름 없음 → 제외
    let res = preview_import_records_impl(&conn, &[nameless, new_act(1, "축제", "b")], &[], None)
        .expect("통과해야 한다");
    assert_eq!(res.excluded.len(), 1);
    assert_eq!(res.items.len(), 1);
}

// ── 적용: 새 활동 만들기와 기록 저장이 한 트랜잭션 ─────────────

fn import(conn: &mut rusqlite::Connection, records: &[ImportRecordInput]) -> Result<i64, String> {
    with_transaction(conn, |c| bulk_import_records_impl(c, records, &[], None)).map(|r| r.records_saved)
}

fn content_of(conn: &rusqlite::Connection, activity: &str, number: i64) -> Option<String> {
    conn.query_row(
        "SELECT r.content FROM ActivityRecord r JOIN Activity a ON a.id = r.activity_id
         JOIN Student s ON s.id = r.student_id WHERE a.name = ?1 AND s.number = ?2",
        rusqlite::params![activity, number],
        |r| r.get(0),
    )
    .ok()
}

#[test]
fn 새_활동으로_가져오면_활동이_생기고_기록이_그_활동에_저장된다() {
    let mut conn = setup_test_db();
    let saved = import(&mut conn, &[new_act(1, "축제", "a"), new_act(2, "축제", "b")]).unwrap();
    assert_eq!(saved, 2);
    assert_eq!(activity_count(&conn), 1, "같은 새 이름은 활동 하나로 모인다");
    assert_eq!(content_of(&conn, "축제", 1).as_deref(), Some("a"));
    assert_eq!(content_of(&conn, "축제", 2).as_deref(), Some("b"));
}

#[test]
fn 앞뒤_공백만_다른_새_이름은_활동_하나로_모인다() {
    // 이름 모으기·만들기·찾기가 같은 키 함수를 써야 한다(재감사 조건).
    let mut conn = setup_test_db();
    import(&mut conn, &[new_act(1, " 축제", "a"), new_act(2, "축제 ", "b")]).unwrap();
    assert_eq!(activity_count(&conn), 1);
    assert_eq!(content_of(&conn, "축제", 1).as_deref(), Some("a"));
    assert_eq!(content_of(&conn, "축제", 2).as_deref(), Some("b"));
}

#[test]
fn 이미_있는_이름이_섞이면_아무것도_남지_않는다() {
    let mut conn = setup_test_db();
    insert_activity(&conn, "봉사");
    let before = activity_count(&conn);

    let err = import(&mut conn, &[new_act(1, "축제", "a"), new_act(1, " 봉사", "b")]).unwrap_err();
    assert!(err.contains("'봉사'") && !err.contains("'축제'"), "{err}");
    assert_eq!(activity_count(&conn), before, "'축제'도 만들어지지 않는다");
    let students: i64 = conn.query_row("SELECT COUNT(*) FROM Student", [], |r| r.get(0)).unwrap();
    assert_eq!(students, 0, "학생도 남지 않는다");
}

#[test]
fn 저장_도중_실패하면_방금_만든_활동도_남지_않는다() {
    // 없는 기존 활동 id가 섞여 FK로 실패한다. 예전 구조에서는 먼저 만든 활동이 빈 채로 남았다.
    let mut conn = setup_test_db();
    let err = import(&mut conn, &[new_act(1, "축제", "a"), rec(1, "가", 9999, None, "b")]).unwrap_err();
    assert!(!err.is_empty());
    assert_eq!(activity_count(&conn), 0);
    let records: i64 = conn.query_row("SELECT COUNT(*) FROM ActivityRecord", [], |r| r.get(0)).unwrap();
    assert_eq!(records, 0);
}

#[test]
fn 음수_활동_id는_거부한다() {
    let mut conn = setup_test_db();
    assert!(import(&mut conn, &[rec(1, "가", -1, None, "a")]).is_err());
}

#[test]
fn create_new_activities는_중복_이름을_하나로_만든다() {
    let conn = setup_test_db();
    let map = create_new_activities(&conn, &["축제".to_string(), "축제".to_string()]).unwrap();
    assert_eq!(activity_count(&conn), 1);
    assert_eq!(map.len(), 1);
}

#[test]
fn 감사_재현_순서가_이제_미리보기와_적용_모두에서_멈춘다() {
    // 기존 내용 → '새로 만들기'로 같은 이름 → 예전에는 덮어썼다.
    let mut conn = setup_test_db();
    let sid = insert_student(&conn, 1, 1, 1, "가");
    let act = insert_activity(&conn, "봉사");
    insert_record(&conn, act, sid, "기존 내용");

    assert!(preview_import_records_impl(&conn, &[new_act(1, "봉사", "새 내용")], &[], None).is_err());
    assert!(import(&mut conn, &[new_act(1, "봉사", "새 내용")]).is_err());
    assert_eq!(content_of(&conn, "봉사", 1).as_deref(), Some("기존 내용"));
}
