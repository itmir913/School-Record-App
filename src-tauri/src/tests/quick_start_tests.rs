use crate::commands::quick_start::quick_start_impl;
use crate::commands::student::bulk_upsert_students_impl;
use crate::crypto::maybe_decrypt;
use crate::types::{
    QuickStartActivity, QuickStartArea, QuickStartInput, QuickStartRecord, QuickStartStudentKey, StudentInput,
};
use super::{insert_activity, insert_area, insert_record, insert_student, setup_test_db};
use rusqlite::Connection;

fn stu(g: i64, c: i64, n: i64, name: &str) -> StudentInput {
    StudentInput { grade: g, class_num: c, number: n, name: name.to_string() }
}

fn key(g: i64, c: i64, n: i64) -> QuickStartStudentKey {
    QuickStartStudentKey { grade: g, class_num: c, number: n }
}

fn new_act(k: &str, name: &str) -> QuickStartActivity {
    QuickStartActivity { key: k.to_string(), existing_id: None, new_name: Some(name.to_string()) }
}

fn old_act(k: &str, id: i64) -> QuickStartActivity {
    QuickStartActivity { key: k.to_string(), existing_id: Some(id), new_name: None }
}

fn area(name: &str, act: &str, students: Vec<QuickStartStudentKey>) -> QuickStartArea {
    QuickStartArea { name: name.to_string(), byte_limit: 1500, activity_key: act.to_string(), students }
}

fn rec(g: i64, c: i64, n: i64, act: &str, content: &str) -> QuickStartRecord {
    QuickStartRecord { grade: g, class_num: c, number: n, activity_key: act.to_string(), content: content.to_string(), rows: vec![2] }
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

fn content_of(conn: &Connection, activity: &str, number: i64) -> Option<String> {
    conn.query_row(
        "SELECT r.content FROM ActivityRecord r JOIN Activity a ON a.id = r.activity_id
         JOIN Student s ON s.id = r.student_id WHERE a.name = ?1 AND s.number = ?2",
        rusqlite::params![activity, number],
        |r| r.get(0),
    )
    .ok()
}

#[test]
fn test_quick_start_creates_areas_activities_students_records() {
    let mut conn = setup_test_db();
    let input = QuickStartInput {
        students: vec![stu(2, 1, 1, "가"), stu(2, 1, 2, "나"), stu(2, 2, 1, "다")],
        activities: vec![new_act("a", "인공지능 기초"), new_act("b", "확률과 통계")],
        areas: vec![
            area("인공지능 기초", "a", vec![key(2, 1, 1), key(2, 1, 2)]),
            area("확률과 통계", "b", vec![key(2, 1, 1), key(2, 2, 1)]),
        ],
        records: vec![rec(2, 1, 1, "a", "기록1"), rec(2, 2, 1, "b", "기록2")],
    };
    let r = quick_start_impl(&mut conn, &input, None).unwrap();
    assert_eq!(r.area_ids.len(), 2);
    assert_eq!(r.activities_created, 2);
    assert_eq!(r.students_created, 3);
    assert_eq!(r.students_updated, 0);
    assert_eq!(r.students_assigned, 3, "두 영역에 배정된 학생은 한 명으로 센다");
    assert_eq!(r.records_saved, 2);
    assert_eq!(count(&conn, "AreaActivity"), 2);
    assert_eq!(count(&conn, "AreaStudent"), 4);
    assert_eq!(content_of(&conn, "인공지능 기초", 1).as_deref(), Some("기록1"));
}

#[test]
fn test_quick_start_without_records_only_assigns() {
    let mut conn = setup_test_db();
    let input = QuickStartInput {
        students: vec![stu(1, 1, 1, "가")],
        activities: vec![new_act("a", "자율·자치활동")],
        areas: vec![area("자율", "a", vec![key(1, 1, 1)])],
        records: vec![],
    };
    let r = quick_start_impl(&mut conn, &input, None).unwrap();
    assert_eq!(r.records_saved, 0);
    assert_eq!(count(&conn, "AreaStudent"), 1);
    assert_eq!(count(&conn, "ActivityRecord"), 0);
}

#[test]
fn test_quick_start_existing_area_name_rolls_back_everything() {
    let mut conn = setup_test_db();
    insert_area(&conn, "자율", 1500);
    let input = QuickStartInput {
        students: vec![stu(1, 1, 1, "가")],
        activities: vec![new_act("a", "새 활동")],
        areas: vec![area("자율", "a", vec![key(1, 1, 1)])],
        records: vec![rec(1, 1, 1, "a", "내용")],
    };
    let err = quick_start_impl(&mut conn, &input, None).unwrap_err();
    assert!(err.contains("이미 같은 이름의 영역"), "에러 메시지: {err}");
    assert_eq!(count(&conn, "Student"), 0, "학생도 남지 않는다");
    assert_eq!(count(&conn, "Activity"), 0);
    assert_eq!(count(&conn, "ActivityRecord"), 0);
}

#[test]
fn test_quick_start_new_activity_with_existing_name_rolls_back() {
    let mut conn = setup_test_db();
    insert_activity(&conn, "발표");
    let input = QuickStartInput {
        students: vec![stu(1, 1, 1, "가")],
        activities: vec![new_act("a", "발표")],
        areas: vec![area("영역", "a", vec![key(1, 1, 1)])],
        records: vec![],
    };
    let err = quick_start_impl(&mut conn, &input, None).unwrap_err();
    assert!(err.contains("이미 같은 이름의 활동"), "에러 메시지: {err}");
    assert_eq!(count(&conn, "Area"), 0);
    assert_eq!(count(&conn, "Student"), 0);
}

#[test]
fn test_quick_start_links_existing_activity_and_overwrites_with_history() {
    let mut conn = setup_test_db();
    let act = insert_activity(&conn, "확률과 통계");
    let sid = insert_student(&conn, 2, 1, 1, "가");
    insert_record(&conn, act, sid, "예전 기록");
    let input = QuickStartInput {
        students: vec![stu(2, 1, 1, "가")],
        activities: vec![old_act("a", act)],
        areas: vec![area("확통", "a", vec![key(2, 1, 1)])],
        records: vec![rec(2, 1, 1, "a", "새 기록")],
    };
    let r = quick_start_impl(&mut conn, &input, None).unwrap();
    assert_eq!(r.activities_created, 0);
    assert_eq!(r.students_created, 0);
    assert_eq!(content_of(&conn, "확률과 통계", 1).as_deref(), Some("새 기록"));
    let note: String = conn
        .query_row("SELECT note FROM ActivityRecordHistory WHERE content = '예전 기록'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(note, "가져오기 전");
}

#[test]
fn test_quick_start_two_areas_share_new_activity() {
    let mut conn = setup_test_db();
    let input = QuickStartInput {
        students: vec![stu(2, 1, 1, "가"), stu(2, 2, 1, "나")],
        activities: vec![new_act("a", "진로활동")],
        areas: vec![area("진로 1반", "a", vec![key(2, 1, 1)]), area("진로 2반", "a", vec![key(2, 2, 1)])],
        records: vec![rec(2, 1, 1, "a", "1반 기록"), rec(2, 2, 1, "a", "2반 기록")],
    };
    let r = quick_start_impl(&mut conn, &input, None).unwrap();
    assert_eq!(r.activities_created, 1);
    assert_eq!(count(&conn, "AreaActivity"), 2);
    assert_eq!(r.records_saved, 2);
}

#[test]
fn test_quick_start_overwrites_name_and_keeps_nameless_existing_student() {
    let mut conn = setup_test_db();
    insert_student(&conn, 1, 1, 1, "옛이름");
    insert_student(&conn, 1, 1, 2, "그대로");
    let input = QuickStartInput {
        students: vec![stu(1, 1, 1, "새이름")],
        activities: vec![new_act("a", "활동")],
        // 1번 2반은 파일에 이름이 없지만 DB에 있어 배정만 한다.
        areas: vec![area("영역", "a", vec![key(1, 1, 1), key(1, 1, 2)])],
        records: vec![rec(1, 1, 2, "a", "기록")],
    };
    let r = quick_start_impl(&mut conn, &input, None).unwrap();
    assert_eq!(r.students_updated, 1);
    assert_eq!(r.students_assigned, 2);
    let names: Vec<String> = conn
        .prepare("SELECT name FROM Student ORDER BY number")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(names, vec!["새이름", "그대로"]);
}

#[test]
fn test_quick_start_rejects_unknown_assigned_student() {
    let mut conn = setup_test_db();
    let input = QuickStartInput {
        students: vec![],
        activities: vec![new_act("a", "활동")],
        areas: vec![area("영역", "a", vec![key(1, 1, 9)])],
        records: vec![],
    };
    let err = quick_start_impl(&mut conn, &input, None).unwrap_err();
    assert!(err.contains("1학년 1반 9번"), "에러 메시지: {err}");
    assert_eq!(count(&conn, "Area"), 0);
}

#[test]
fn test_quick_start_rejects_record_of_unassigned_student() {
    let mut conn = setup_test_db();
    let input = QuickStartInput {
        students: vec![stu(1, 1, 1, "가"), stu(1, 1, 2, "나")],
        activities: vec![new_act("a", "활동")],
        areas: vec![area("영역", "a", vec![key(1, 1, 1)])],
        records: vec![rec(1, 1, 2, "a", "기록")],
    };
    let err = quick_start_impl(&mut conn, &input, None).unwrap_err();
    assert!(err.contains("배정되지 않은"), "에러 메시지: {err}");
    assert_eq!(count(&conn, "Student"), 0);
}

#[test]
fn test_quick_start_rejects_blank_record_and_conflicts() {
    let mut conn = setup_test_db();
    let base = || QuickStartInput {
        students: vec![stu(1, 1, 1, "가")],
        activities: vec![new_act("a", "활동")],
        areas: vec![area("영역", "a", vec![key(1, 1, 1)])],
        records: vec![],
    };
    let mut blank = base();
    blank.records = vec![rec(1, 1, 1, "a", " \n\u{FEFF}")];
    assert!(quick_start_impl(&mut conn, &blank, None).unwrap_err().contains("빈 기록"));

    let mut conflict = base();
    conflict.records = vec![rec(1, 1, 1, "a", "하나"), rec(1, 1, 1, "a", "둘")];
    assert!(quick_start_impl(&mut conn, &conflict, None).unwrap_err().contains("내용이 다른"));

    let mut same_id = base();
    same_id.students.push(stu(1, 1, 1, "다른 이름"));
    assert!(quick_start_impl(&mut conn, &same_id, None).unwrap_err().contains("같은 학번"));

    let mut nameless = base();
    nameless.students = vec![stu(1, 1, 1, "  ")];
    assert!(quick_start_impl(&mut conn, &nameless, None).unwrap_err().contains("이름이 없는"));

    let mut dup_area = base();
    dup_area.areas.push(area(" 영역 ", "a", vec![]));
    assert!(quick_start_impl(&mut conn, &dup_area, None).unwrap_err().contains("영역 이름이 같습니다"));

    assert_eq!(count(&conn, "Student"), 0);
    assert_eq!(count(&conn, "Area"), 0);
}

#[test]
fn test_quick_start_encrypts_names_and_records() {
    let mut conn = setup_test_db();
    let k = [7u8; 32];
    let input = QuickStartInput {
        students: vec![stu(1, 1, 1, "홍길동")],
        activities: vec![new_act("a", "활동")],
        areas: vec![area("영역", "a", vec![key(1, 1, 1)])],
        records: vec![rec(1, 1, 1, "a", "활동 기록")],
    };
    quick_start_impl(&mut conn, &input, Some(k)).unwrap();
    let raw_name: String = conn.query_row("SELECT name FROM Student", [], |r| r.get(0)).unwrap();
    let raw_content: String = conn.query_row("SELECT content FROM ActivityRecord", [], |r| r.get(0)).unwrap();
    assert_ne!(raw_name, "홍길동");
    assert_ne!(raw_content, "활동 기록");
    assert_eq!(maybe_decrypt(raw_name, Some(k)).unwrap(), "홍길동");
    assert_eq!(maybe_decrypt(raw_content, Some(k)).unwrap(), "활동 기록");
}

#[test]
fn test_bulk_upsert_students_unchanged_after_split() {
    // 내부 함수로 나눈 뒤에도 일괄 등록의 결과와 중복 거부는 같다.
    let mut conn = setup_test_db();
    insert_student(&conn, 1, 1, 1, "가");
    let r = bulk_upsert_students_impl(&mut conn, &[stu(1, 1, 1, "가"), stu(1, 1, 2, "나")], None).unwrap();
    assert_eq!((r.inserted, r.updated, r.unchanged), (1, 0, 1));
    let err = bulk_upsert_students_impl(&mut conn, &[stu(1, 1, 3, "다"), stu(1, 1, 3, "라")], None).err().expect("오류여야 한다");
    assert!(err.contains("같은 학번"), "에러 메시지: {err}");
    assert_eq!(count(&conn, "Student"), 2);
}
