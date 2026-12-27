use crate::commands::activity::delete_activity_impl;
use crate::commands::area::delete_area_impl;
use crate::commands::column_width::{get_column_widths_impl, set_column_width_impl};
use crate::commands::record::get_area_grid_impl;
use crate::types::ColumnWidthTarget;
use super::{insert_activity, insert_area, setup_test_db};
use rusqlite::Connection;

fn link(conn: &Connection, area_id: i64, activity_id: i64) {
    conn.execute(
        "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, activity_id],
    )
    .unwrap();
}

fn put_raw(conn: &Connection, area_id: i64, raw: &str) {
    conn.execute(
        "INSERT OR REPLACE INTO APP_CONFIGS (config_key, config_value) VALUES (?1, ?2)",
        rusqlite::params![format!("record_col_width:{area_id}"), raw],
    )
    .unwrap();
}

fn key_count(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM APP_CONFIGS WHERE config_key LIKE 'record_col_width:%'",
        [],
        |r| r.get(0),
    )
    .unwrap()
}

fn act(id: i64) -> ColumnWidthTarget {
    ColumnWidthTarget::Activity { id }
}

#[test]
fn test_column_width_default_when_absent() {
    let conn = setup_test_db();
    let area = insert_area(&conn, "창체", 500);
    let a = insert_activity(&conn, "자율");
    link(&conn, area, a);

    let w = get_column_widths_impl(&conn, area).unwrap();
    assert_eq!(w.preview, 2);
    assert_eq!(w.activities.get(&a), Some(&2));
}

#[test]
fn test_column_width_set_get_round_trip() {
    let mut conn = setup_test_db();
    let area = insert_area(&conn, "창체", 500);
    let a = insert_activity(&conn, "자율");
    let b = insert_activity(&conn, "동아리");
    link(&conn, area, a);
    link(&conn, area, b);

    let w = set_column_width_impl(&mut conn, area, &act(a), 4).unwrap();
    assert_eq!(w.activities.get(&a), Some(&4));
    assert_eq!(w.activities.get(&b), Some(&2));
    let w = set_column_width_impl(&mut conn, area, &ColumnWidthTarget::Preview, 0).unwrap();
    assert_eq!(w.preview, 0);
    assert_eq!(w.activities.get(&a), Some(&4));

    assert_eq!(get_column_widths_impl(&conn, area).unwrap(), w);
    let grid = get_area_grid_impl(&conn, area, None).unwrap();
    assert_eq!(grid.column_widths, w);
}

#[test]
fn test_column_width_area_isolation() {
    let mut conn = setup_test_db();
    let a1 = insert_area(&conn, "A", 500);
    let a2 = insert_area(&conn, "B", 500);
    let act_id = insert_activity(&conn, "공용");
    link(&conn, a1, act_id);
    link(&conn, a2, act_id);

    set_column_width_impl(&mut conn, a1, &act(act_id), 0).unwrap();
    set_column_width_impl(&mut conn, a1, &ColumnWidthTarget::Preview, 4).unwrap();

    let w2 = get_column_widths_impl(&conn, a2).unwrap();
    assert_eq!(w2.preview, 2);
    assert_eq!(w2.activities.get(&act_id), Some(&2));
    let w1 = get_column_widths_impl(&conn, a1).unwrap();
    assert_eq!(w1.activities.get(&act_id), Some(&0));
}

#[test]
fn test_column_width_invalid_stored_values_fall_back_to_default() {
    let mut conn = setup_test_db();
    let area = insert_area(&conn, "창체", 500);
    let a = insert_activity(&conn, "자율");
    let b = insert_activity(&conn, "동아리");
    link(&conn, area, a);
    link(&conn, area, b);

    // 항목 단위: preview 범위 밖, a 범위 밖, b 유효, 숫자 아닌 id, 연결 안 된 id.
    put_raw(
        &conn,
        area,
        &format!(r#"{{"preview": 9, "activities": {{"{a}": -1, "{b}": 3, "x": 1, "99999": 1}}}}"#),
    );
    let w = get_column_widths_impl(&conn, area).unwrap();
    assert_eq!(w.preview, 2);
    assert_eq!(w.activities.get(&a), Some(&2));
    assert_eq!(w.activities.get(&b), Some(&3));
    assert_eq!(w.activities.len(), 2);

    // JSON 자체가 깨졌으면 전부 기본값이고, get_area_grid도 Err를 내지 않는다.
    for raw in ["not json", "[1,2]", "null", r#"{"preview":"3","activities":5}"#] {
        put_raw(&conn, area, raw);
        let grid = get_area_grid_impl(&conn, area, None).unwrap();
        assert_eq!(grid.column_widths.preview, 2, "raw={raw}");
        assert_eq!(grid.column_widths.activities.get(&a), Some(&2), "raw={raw}");
    }

    // 깨진 값 위에 저장해도 성공하고 기본값에서 시작한다.
    put_raw(&conn, area, "not json");
    let w = set_column_width_impl(&mut conn, area, &act(a), 1).unwrap();
    assert_eq!(w.activities.get(&a), Some(&1));
    assert_eq!(w.activities.get(&b), Some(&2));
}

#[test]
fn test_column_width_out_of_range_step_rejected() {
    let mut conn = setup_test_db();
    let area = insert_area(&conn, "창체", 500);
    let a = insert_activity(&conn, "자율");
    link(&conn, area, a);

    for step in [-1, 5, 100] {
        let err = set_column_width_impl(&mut conn, area, &act(a), step).unwrap_err();
        assert!(err.contains("단계"), "에러 메시지: {err}");
    }
    assert_eq!(key_count(&conn), 0);
}

#[test]
fn test_column_width_unlinked_activity_or_missing_area_rejected() {
    let mut conn = setup_test_db();
    let area = insert_area(&conn, "창체", 500);
    let other = insert_activity(&conn, "미연결");

    assert!(set_column_width_impl(&mut conn, area, &act(other), 1).is_err());
    assert!(set_column_width_impl(&mut conn, 9999, &ColumnWidthTarget::Preview, 1).is_err());
    assert_eq!(key_count(&conn), 0);
}

#[test]
fn test_column_width_save_prunes_unlinked_activities() {
    let mut conn = setup_test_db();
    let area = insert_area(&conn, "창체", 500);
    let a = insert_activity(&conn, "자율");
    let b = insert_activity(&conn, "동아리");
    link(&conn, area, a);
    link(&conn, area, b);
    set_column_width_impl(&mut conn, area, &act(a), 0).unwrap();

    conn.execute("DELETE FROM AreaActivity WHERE activity_id = ?1", [a]).unwrap();
    // 읽을 때 걸러진다.
    assert!(!get_column_widths_impl(&conn, area).unwrap().activities.contains_key(&a));
    // 저장할 때 저장소에서도 정리된다.
    set_column_width_impl(&mut conn, area, &act(b), 1).unwrap();
    let raw: String = conn
        .query_row(
            "SELECT config_value FROM APP_CONFIGS WHERE config_key = ?1",
            [format!("record_col_width:{area}")],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!raw.contains(&format!("\"{a}\"")), "저장값: {raw}");
}

#[test]
fn test_column_width_deleted_with_area_only() {
    let mut conn = setup_test_db();
    let a1 = insert_area(&conn, "A", 500);
    let a2 = insert_area(&conn, "B", 500);
    set_column_width_impl(&mut conn, a1, &ColumnWidthTarget::Preview, 1).unwrap();
    set_column_width_impl(&mut conn, a2, &ColumnWidthTarget::Preview, 3).unwrap();
    assert_eq!(key_count(&conn), 2);

    delete_area_impl(&mut conn, a1).unwrap();
    assert_eq!(key_count(&conn), 1);
    assert_eq!(get_column_widths_impl(&conn, a2).unwrap().preview, 3);
}

#[test]
fn test_column_width_entry_removed_when_activity_deleted() {
    let mut conn = setup_test_db();
    let area = insert_area(&conn, "창체", 500);
    let a = insert_activity(&conn, "자율");
    let b = insert_activity(&conn, "동아리");
    link(&conn, area, a);
    link(&conn, area, b);
    set_column_width_impl(&mut conn, area, &act(a), 0).unwrap();
    set_column_width_impl(&mut conn, area, &act(b), 4).unwrap();

    delete_activity_impl(&mut conn, a).unwrap();
    let raw: String = conn
        .query_row(
            "SELECT config_value FROM APP_CONFIGS WHERE config_key = ?1",
            [format!("record_col_width:{area}")],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!raw.contains(&format!("\"{a}\"")), "저장값: {raw}");
    let w = get_column_widths_impl(&conn, area).unwrap();
    assert_eq!(w.activities.len(), 1);
    assert_eq!(w.activities.get(&b), Some(&4));
}

#[test]
fn test_column_width_target_json_shape() {
    let p: ColumnWidthTarget = serde_json::from_str(r#"{"kind":"preview"}"#).unwrap();
    assert_eq!(p, ColumnWidthTarget::Preview);
    let a: ColumnWidthTarget = serde_json::from_str(r#"{"kind":"activity","id":12}"#).unwrap();
    assert_eq!(a, ColumnWidthTarget::Activity { id: 12 });
}
