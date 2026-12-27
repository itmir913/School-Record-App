use crate::commands::student::replace_area_activities;
use crate::commands::column_width::delete_area_column_widths;
use crate::db::with_transaction;
use crate::state::{DbState, constraint_err};
use crate::text::sort_by_name;
use crate::types::{ActivityItem, AreaItem, DefaultAreaInput};
use rusqlite::Connection;
use std::collections::HashMap;
use tauri::State;

/// 영역 목록. 영역과 각 영역의 활동은 이름순(`text::compare_names`)이다 — 기록 그리드·활동 목록과 같은 순서.
pub fn get_areas_impl(conn: &Connection) -> Result<Vec<AreaItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.name, a.byte_limit,
                    act.id AS act_id, act.name AS act_name
             FROM Area a
             LEFT JOIN AreaActivity aa ON a.id = aa.area_id
             LEFT JOIN Activity act ON aa.activity_id = act.id
             -- 순서는 묶은 뒤 Rust가 정한다(text::sort_by_name). 순서 컬럼은 두지 않는다.
             ORDER BY a.id, act.id",
        )
        .map_err(|e| e.to_string())?;

    let mut areas: Vec<AreaItem> = Vec::new();
    let mut index_map: HashMap<i64, usize> = HashMap::new();

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    for row in rows {
        let (area_id, area_name, byte_limit, act_id, act_name) =
            row.map_err(|e| e.to_string())?;

        let idx = if let Some(&i) = index_map.get(&area_id) {
            i
        } else {
            let i = areas.len();
            areas.push(AreaItem {
                id: area_id,
                name: area_name,
                byte_limit,
                activities: vec![],
            });
            index_map.insert(area_id, i);
            i
        };

        if let (Some(id), Some(name)) = (act_id, act_name) {
            areas[idx].activities.push(ActivityItem { id, name });
        }
    }

    sort_by_name(&mut areas, |a| (a.name.as_str(), a.id));
    for area in &mut areas {
        sort_by_name(&mut area.activities, |a| (a.name.as_str(), a.id));
    }
    Ok(areas)
}

/// byte_limit이 스키마의 CHECK 제약(> 0)을 만족하는지 검사한다.
pub fn validate_byte_limit(byte_limit: i64) -> Result<(), String> {
    if byte_limit < 1 {
        return Err(format!("글자 수 제한은 1 이상이어야 합니다: {byte_limit}"));
    }
    Ok(())
}

pub fn create_area_impl(conn: &Connection, name: &str, byte_limit: i64) -> Result<i64, String> {
    validate_byte_limit(byte_limit)?;
    conn.execute(
        "INSERT INTO Area (name, byte_limit) VALUES (?1, ?2)",
        rusqlite::params![name, byte_limit],
    )
    .map_err(|e| constraint_err(&e, &format!("이미 같은 이름의 영역이 있습니다: {name}")))?;

    Ok(conn.last_insert_rowid())
}

pub fn update_area_impl(conn: &Connection, id: i64, name: &str, byte_limit: i64) -> Result<(), String> {
    validate_byte_limit(byte_limit)?;
    let n = conn
        .execute(
            "UPDATE Area SET name = ?1, byte_limit = ?2 WHERE id = ?3",
            rusqlite::params![name, byte_limit, id],
        )
        .map_err(|e| constraint_err(&e, &format!("이미 같은 이름의 영역이 있습니다: {name}")))?;
    // 값이 같은 UPDATE도 SQLite는 1행으로 센다. 0이면 그 id가 없다는 뜻이다.
    if n == 0 {
        return Err("수정할 영역을 찾을 수 없습니다(이미 삭제되었을 수 있습니다). 목록을 새로 고친 뒤 다시 시도하세요.".to_string());
    }

    Ok(())
}

/// 영역 저장(추가·수정)과 활동 연결을 **한 트랜잭션**으로 처리한다. `id`가 없으면 추가다.
///
/// 따로 부르면 추가는 됐는데 연결에서 실패할 때 활동 없는 영역이 남고, 같은 모달에서
/// 다시 저장하면 이름 UNIQUE에 걸려 되돌릴 방법이 없었다. 저장된 영역 id를 돌려준다.
pub fn save_area_impl(
    conn: &mut Connection,
    id: Option<i64>,
    name: &str,
    byte_limit: i64,
    activity_ids: &[i64],
) -> Result<i64, String> {
    with_transaction(conn, |conn| {
        let area_id = match id {
            Some(id) => {
                update_area_impl(conn, id, name, byte_limit)?;
                id
            }
            None => create_area_impl(conn, name, byte_limit)?,
        };
        replace_area_activities(conn, area_id, activity_ids)?;
        Ok(area_id)
    })
}

/// 기본 영역을 한 트랜잭션으로 넣고, 새로 추가된 개수를 돌려준다.
///
/// 같은 이름(`Area.name` UNIQUE)이 이미 있으면 건너뛴다. 사용자가 바꾼 바이트 수를
/// 덮어쓰지 않기 위해서다. 목록 내용은 프론트엔드 상수(`src/data/defaultAreas.ts`)가 정한다.
///
/// 영역을 새로 만들었고 `activity`가 있으면 그 이름의 활동을 만들어 연결한다. 같은 이름의
/// 활동이 이미 있으면 **만들지도 연결하지도 않는다** — 사용자가 쓰고 있는 활동을 기본 영역에
/// 몰래 끌어오지 않기 위해서다(소유자 결정). 영역·활동·연결은 모두 한 트랜잭션이다.
pub fn apply_default_areas_impl(
    conn: &mut Connection,
    areas: &[DefaultAreaInput],
) -> Result<usize, String> {
    for area in areas {
        validate_byte_limit(area.byte_limit)?;
    }
    with_transaction(conn, |conn| {
        let mut added = 0;
        for area in areas {
            let inserted = conn
                .execute(
                    "INSERT OR IGNORE INTO Area (name, byte_limit) VALUES (?1, ?2)",
                    rusqlite::params![area.name, area.byte_limit],
                )
                .map_err(|e| e.to_string())?;
            if inserted == 0 {
                continue;
            }
            added += 1;
            let area_id = conn.last_insert_rowid();
            let Some(activity) = area.activity.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let created = conn
                .execute(
                    "INSERT OR IGNORE INTO Activity (name) VALUES (?1)",
                    rusqlite::params![activity],
                )
                .map_err(|e| e.to_string())?;
            if created == 0 {
                continue;
            }
            let activity_id = conn.last_insert_rowid();
            conn.execute(
                "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
                rusqlite::params![area_id, activity_id],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(added)
    })
}

pub fn delete_area_impl(conn: &mut Connection, id: i64) -> Result<(), String> {
    // 영역 삭제와 열 너비 키 삭제는 한 트랜잭션이다.
    with_transaction(conn, |conn| {
        conn.execute("DELETE FROM Area WHERE id = ?1", rusqlite::params![id])
            .map_err(|e| e.to_string())?;
        delete_area_column_widths(conn, id)
    })
}

// ── Tauri 커맨드 (얇은 래퍼) ─────────────────────────────────

#[tauri::command]
pub fn get_areas(state: State<DbState>) -> Result<Vec<AreaItem>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    get_areas_impl(conn)
}

#[tauri::command]
pub fn apply_default_areas(
    areas: Vec<DefaultAreaInput>,
    state: State<DbState>,
) -> Result<usize, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    apply_default_areas_impl(conn, &areas)
}

#[tauri::command]
pub fn delete_area(id: i64, state: State<DbState>) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    delete_area_impl(conn, id)
}

#[tauri::command]
pub fn save_area(
    id: Option<i64>,
    name: String,
    byte_limit: i64,
    activity_ids: Vec<i64>,
    state: State<DbState>,
) -> Result<i64, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    save_area_impl(conn, id, &name, byte_limit, &activity_ids)
}
