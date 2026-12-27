//! 기록 화면 열 너비(단계) 저장. APP_CONFIGS에 영역별로 키 하나를 둔다.
//!
//! 키: `record_col_width:{area_id}`, 값: JSON `{"preview": 3, "activities": {"<activity_id>": 1}}`.
//! 저장하는 것은 px가 아니라 단계 번호(0..=MAX_WIDTH_STEP)다. px는 프론트엔드 CSS의 몫이다.
//!
//! **저장값이 깨졌을 때는 조용히 기본값으로 둔다(소유자 결정, 2026-12-08).** 너비는 표시
//! 선호일 뿐이라 잃어도 기본값이 곧 정답이고, 오류를 띄우면 기록 화면 전체가 열리지 않는다.
//! CLAUDE.md의 "무음 실패 금지"에 대한 의도적 예외다. DB 조회 자체의 실패는 그대로 Err다.

use crate::db::with_transaction;
use crate::state::DbState;
use crate::types::{ColumnWidthTarget, ColumnWidths};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use tauri::State;

pub const MAX_WIDTH_STEP: i64 = 4;
pub const DEFAULT_WIDTH_STEP: i64 = 2;

fn config_key(area_id: i64) -> String {
    format!("record_col_width:{area_id}")
}

fn valid_step(v: &Value) -> Option<i64> {
    v.as_i64().filter(|s| (0..=MAX_WIDTH_STEP).contains(s))
}

/// 저장된 값에서 쓸 수 있는 항목만 건져 낸다. 항목 단위로 버린다(깨진 항목만 기본값).
#[derive(Default)]
struct Stored {
    preview: Option<i64>,
    activities: BTreeMap<i64, i64>,
}

fn parse_stored(raw: Option<&str>) -> Stored {
    let mut out = Stored::default();
    let Some(Ok(Value::Object(obj))) = raw.map(serde_json::from_str::<Value>) else {
        return out;
    };
    out.preview = obj.get("preview").and_then(valid_step);
    if let Some(Value::Object(acts)) = obj.get("activities") {
        for (k, v) in acts {
            if let (Ok(id), Some(step)) = (k.parse::<i64>(), valid_step(v)) {
                out.activities.insert(id, step);
            }
        }
    }
    out
}

fn read_stored(conn: &Connection, area_id: i64) -> Result<Stored, String> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT config_value FROM APP_CONFIGS WHERE config_key = ?1",
            rusqlite::params![config_key(area_id)],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(parse_stored(raw.as_deref()))
}

fn linked_activity_ids(conn: &Connection, area_id: i64) -> Result<BTreeSet<i64>, String> {
    let mut stmt = conn
        .prepare("SELECT activity_id FROM AreaActivity WHERE area_id = ?1")
        .map_err(|e| e.to_string())?;
    let ids = stmt
        .query_map(rusqlite::params![area_id], |row| row.get::<_, i64>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<BTreeSet<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(ids)
}

/// 저장값에 기본값을 채우고, 지금 영역에 연결된 활동만 남겨 돌려준다.
fn resolve(stored: &Stored, linked: &BTreeSet<i64>) -> ColumnWidths {
    ColumnWidths {
        preview: stored.preview.unwrap_or(DEFAULT_WIDTH_STEP),
        activities: linked
            .iter()
            .map(|id| (*id, stored.activities.get(id).copied().unwrap_or(DEFAULT_WIDTH_STEP)))
            .collect(),
    }
}

/// `get_area_grid`가 싣는 값. 저장값이 깨져 있어도 Err를 내지 않는다.
pub fn get_column_widths_impl(conn: &Connection, area_id: i64) -> Result<ColumnWidths, String> {
    let stored = read_stored(conn, area_id)?;
    let linked = linked_activity_ids(conn, area_id)?;
    Ok(resolve(&stored, &linked))
}

fn write_stored(conn: &Connection, area_id: i64, stored: &Stored) -> Result<(), String> {
    let acts: serde_json::Map<String, Value> = stored
        .activities
        .iter()
        .map(|(id, step)| (id.to_string(), json!(step)))
        .collect();
    let mut obj = serde_json::Map::new();
    if let Some(p) = stored.preview {
        obj.insert("preview".to_string(), json!(p));
    }
    obj.insert("activities".to_string(), Value::Object(acts));
    conn.execute(
        "INSERT OR REPLACE INTO APP_CONFIGS (config_key, config_value) VALUES (?1, ?2)",
        rusqlite::params![config_key(area_id), Value::Object(obj).to_string()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 한 열의 너비를 바꾸고 그 영역의 전체 너비를 돌려준다. 읽기-수정-쓰기는 한 트랜잭션이다.
pub fn set_column_width_impl(
    conn: &mut Connection,
    area_id: i64,
    target: &ColumnWidthTarget,
    step: i64,
) -> Result<ColumnWidths, String> {
    if !(0..=MAX_WIDTH_STEP).contains(&step) {
        return Err(format!(
            "열 너비 단계는 0 이상 {MAX_WIDTH_STEP} 이하여야 합니다: {step}"
        ));
    }
    with_transaction(conn, |conn| {
        let area_exists: bool = conn
            .query_row("SELECT 1 FROM Area WHERE id = ?1", rusqlite::params![area_id], |_| Ok(()))
            .optional()
            .map_err(|e| e.to_string())?
            .is_some();
        if !area_exists {
            return Err(format!("존재하지 않는 영역입니다: {area_id}"));
        }
        let linked = linked_activity_ids(conn, area_id)?;
        let mut stored = read_stored(conn, area_id)?;
        match target {
            ColumnWidthTarget::Preview => stored.preview = Some(step),
            ColumnWidthTarget::Activity { id } => {
                if !linked.contains(id) {
                    return Err(format!("영역에 연결되지 않은 활동입니다: {id}"));
                }
                stored.activities.insert(*id, step);
            }
        }
        // 연결이 끊긴 활동의 항목은 저장하면서 함께 정리한다.
        stored.activities.retain(|id, _| linked.contains(id));
        write_stored(conn, area_id, &stored)?;
        Ok(resolve(&stored, &linked))
    })
}

/// 영역을 지울 때 그 영역의 너비 키를 지운다. 호출하는 쪽의 트랜잭션 안에서 부른다.
pub(crate) fn delete_area_column_widths(conn: &Connection, area_id: i64) -> Result<(), String> {
    conn.execute(
        "DELETE FROM APP_CONFIGS WHERE config_key = ?1",
        rusqlite::params![config_key(area_id)],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// 활동을 지울 때 그 활동이 연결돼 있던 영역들의 너비 항목에서 활동을 뺀다.
/// **지우기 전에** 불러야 한다(연결 정보가 사라지기 전에 영역을 알아내야 하므로).
/// 호출하는 쪽의 트랜잭션 안에서 부른다.
pub(crate) fn prune_activity_column_widths(conn: &Connection, activity_id: i64) -> Result<(), String> {
    let mut stmt = conn
        .prepare("SELECT area_id FROM AreaActivity WHERE activity_id = ?1")
        .map_err(|e| e.to_string())?;
    let area_ids = stmt
        .query_map(rusqlite::params![activity_id], |row| row.get::<_, i64>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for area_id in area_ids {
        let has_key: bool = conn
            .query_row(
                "SELECT 1 FROM APP_CONFIGS WHERE config_key = ?1",
                rusqlite::params![config_key(area_id)],
                |_| Ok(()),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .is_some();
        if !has_key {
            continue;
        }
        let mut stored = read_stored(conn, area_id)?;
        if stored.activities.remove(&activity_id).is_some() {
            write_stored(conn, area_id, &stored)?;
        }
    }
    Ok(())
}

// ── Tauri 커맨드 (얇은 래퍼) ─────────────────────────────────

#[tauri::command]
pub fn set_column_width(
    area_id: i64,
    target: ColumnWidthTarget,
    step: i64,
    state: State<DbState>,
) -> Result<ColumnWidths, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    set_column_width_impl(conn, area_id, &target, step)
}
