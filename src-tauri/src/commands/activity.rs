use crate::commands::column_width::prune_activity_column_widths;
use crate::commands::crypto::resolve_data_key;
use crate::crypto::maybe_decrypt;
use crate::db::with_transaction;
use crate::state::{constraint_err, CryptoStateHandle, DbState};
use crate::text::{is_blank, sort_by_name};
use crate::types::{ActivityDetail, AreaRef};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use tauri::State;

/// 활동마다 비지 않은 기록 수. 공백뿐인 기록은 세지 않는다(`is_blank`).
///
/// 암호화 파일에서는 공백뿐인 기록도 암호문이라 SQL로 거를 수 없어, 내용을 읽어 복호화한 뒤 판정한다.
/// 풀리지 않는 암호문은 '작성'으로 센다 — 손상된 한 행 때문에 활동 목록 전체가 열리지 않으면 안 된다.
fn non_blank_record_counts(conn: &Connection, key: Option<[u8; 32]>) -> Result<HashMap<i64, i64>, String> {
    let mut stmt = conn
        .prepare("SELECT activity_id, content FROM ActivityRecord WHERE content != ''")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    let mut counts: HashMap<i64, i64> = HashMap::new();
    for row in rows {
        let (activity_id, content) = row.map_err(|e| e.to_string())?;
        let blank = match maybe_decrypt(content, key) {
            Ok(plain) => is_blank(&plain),
            Err(_) => false,
        };
        if !blank {
            *counts.entry(activity_id).or_insert(0) += 1;
        }
    }
    Ok(counts)
}

/// 활동 목록. 활동과 각 활동의 영역은 이름순(`text::compare_names`)이다.
pub fn get_activities_impl(conn: &Connection, key: Option<[u8; 32]>) -> Result<Vec<ActivityDetail>, String> {
    let counts = non_blank_record_counts(conn, key)?;
    let mut stmt = conn
        .prepare(
            "SELECT act.id, act.name, a.id AS area_id, a.name AS area_name
             FROM Activity act
             LEFT JOIN AreaActivity aa ON act.id = aa.activity_id
             LEFT JOIN Area a ON aa.area_id = a.id
             ORDER BY act.id, a.id",
        )
        .map_err(|e| e.to_string())?;

    let mut activities: Vec<ActivityDetail> = Vec::new();
    let mut index_map: HashMap<i64, usize> = HashMap::new();

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<i64>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    for row in rows {
        let (act_id, act_name, area_id, area_name) = row.map_err(|e| e.to_string())?;

        let idx = if let Some(&i) = index_map.get(&act_id) {
            i
        } else {
            let i = activities.len();
            activities.push(ActivityDetail {
                id: act_id,
                name: act_name,
                areas: vec![],
                record_count: counts.get(&act_id).copied().unwrap_or(0),
            });
            index_map.insert(act_id, i);
            i
        };

        if let (Some(id), Some(name)) = (area_id, area_name) {
            activities[idx].areas.push(AreaRef { id, name });
        }
    }

    sort_by_name(&mut activities, |a| (a.name.as_str(), a.id));
    for act in &mut activities {
        sort_by_name(&mut act.areas, |a| (a.name.as_str(), a.id));
    }
    Ok(activities)
}

pub fn create_activity_impl(conn: &Connection, name: &str) -> Result<i64, String> {
    conn.execute(
        "INSERT INTO Activity (name) VALUES (?1)",
        rusqlite::params![name],
    )
    .map_err(|e| constraint_err(&e, &format!("이미 같은 이름의 활동이 있습니다: {name}")))?;

    Ok(conn.last_insert_rowid())
}

pub fn update_activity_impl(conn: &Connection, id: i64, name: &str) -> Result<(), String> {
    let n = conn
        .execute(
            "UPDATE Activity SET name = ?1 WHERE id = ?2",
            rusqlite::params![name, id],
        )
        .map_err(|e| constraint_err(&e, &format!("이미 같은 이름의 활동이 있습니다: {name}")))?;
    // 값이 같은 UPDATE도 SQLite는 1행으로 센다. 0이면 그 id가 없다는 뜻이다.
    if n == 0 {
        return Err("수정할 활동을 찾을 수 없습니다(이미 삭제되었을 수 있습니다). 목록을 새로 고친 뒤 다시 시도하세요.".to_string());
    }

    Ok(())
}

pub fn delete_activity_impl(conn: &mut Connection, id: i64) -> Result<(), String> {
    // 활동 삭제와 영역별 열 너비 항목 정리는 한 트랜잭션이다.
    with_transaction(conn, |conn| {
        prune_activity_column_widths(conn, id)?;
        conn.execute(
            "DELETE FROM Activity WHERE id = ?1",
            rusqlite::params![id],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })
}

/// 이름 중 이미 활동으로 있는 것(글자까지 같음)을 처음 나온 순서로 돌려준다. 이름은 이미 정규화(트림)된 값이어야 한다.
pub fn taken_activity_names(conn: &Connection, names: &[String]) -> Result<Vec<String>, String> {
    let mut taken = Vec::new();
    for name in names {
        let exists: Option<i64> = conn
            .query_row("SELECT id FROM Activity WHERE name = ?1", [name], |row| row.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        if exists.is_some() && !taken.contains(name) {
            taken.push(name.clone());
        }
    }
    Ok(taken)
}

/// 새로 만들 활동 이름이 기존 활동과 겹칠 때의 문구. 미리보기와 적용이 같은 문구를 쓴다.
pub fn taken_activity_names_message(taken: &[String]) -> String {
    let list = taken.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", ");
    format!("새로 만들 활동과 같은 이름의 활동이 이미 있습니다: {list}. 활동 매칭에서 그 활동에 연결하거나 가져오지 않음을 고르세요.")
}

/// 가져오기의 새 활동을 만든다. **트랜잭션을 열지 않는다** — 가져오기 적용(`bulk_import_records_impl`)이
/// 자기 트랜잭션 안에서 부른다. 그래서 뒤의 기록 저장이 실패하면 여기서 만든 활동도 함께 되돌아간다.
///
/// `names`는 정규화된(트림한) 이름이고, 돌려주는 맵의 키도 그 이름이다. **이미 있는 이름은 오류다.**
/// 예전 일괄 생성은 `INSERT OR IGNORE` 뒤 기존 활동의 id를 돌려줘, 가져오기가 기존 기록을 비교 없이
/// 덮어썼다(2026-12-27 재감사).
pub fn create_new_activities(conn: &Connection, names: &[String]) -> Result<HashMap<String, i64>, String> {
    let taken = taken_activity_names(conn, names)?;
    if !taken.is_empty() {
        return Err(taken_activity_names_message(&taken));
    }
    let mut map = HashMap::new();
    for name in names {
        if name.is_empty() {
            return Err("새로 만들 활동의 이름이 비어 있습니다. 활동 매칭을 확인한 뒤 다시 시도하세요.".to_string());
        }
        if map.contains_key(name) {
            continue;
        }
        conn.execute("INSERT INTO Activity (name) VALUES (?1)", rusqlite::params![name])
            .map_err(|e| constraint_err(&e, &taken_activity_names_message(std::slice::from_ref(name))))?;
        map.insert(name.clone(), conn.last_insert_rowid());
    }
    Ok(map)
}

/// 활동의 영역 연결을 통째로 바꾼다. **트랜잭션을 열지 않는다** — 호출하는 쪽이
/// `with_transaction` 안에서 불러야 한다(`save_activity_impl`이 활동 저장과 한 트랜잭션으로 묶는다).
pub(crate) fn replace_activity_areas(
    conn: &Connection,
    activity_id: i64,
    area_ids: &[i64],
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM AreaActivity WHERE activity_id = ?1",
        rusqlite::params![activity_id],
    )
    .map_err(|e| e.to_string())?;

    // 같은 영역을 두 번 연결하는 요청은 "연결하겠다"는 뜻이 한 번이므로 오류가 아니라
    // 하나로 합친다(순서는 처음 나온 대로).
    let mut seen = HashSet::new();
    for area_id in area_ids.iter().filter(|id| seen.insert(**id)) {
        conn.execute(
            "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
            rusqlite::params![area_id, activity_id],
        )
        .map_err(|e| constraint_err(&e, "같은 항목이 두 번 연결되었습니다."))?;
    }
    Ok(())
}

/// 활동 저장(추가·수정)과 영역 연결을 **한 트랜잭션**으로 처리한다. `id`가 없으면 추가다.
///
/// 따로 부르면 추가는 됐는데 연결에서 실패할 때 영역 없는 활동이 남고, 같은 모달에서
/// 다시 저장하면 이름 UNIQUE에 걸려 되돌릴 방법이 없었다. 저장된 활동 id를 돌려준다.
pub fn save_activity_impl(
    conn: &mut Connection,
    id: Option<i64>,
    name: &str,
    area_ids: &[i64],
) -> Result<i64, String> {
    with_transaction(conn, |conn| {
        let activity_id = match id {
            Some(id) => {
                update_activity_impl(conn, id, name)?;
                id
            }
            None => create_activity_impl(conn, name)?,
        };
        replace_activity_areas(conn, activity_id, area_ids)?;
        Ok(activity_id)
    })
}

// ── Tauri 커맨드 (얇은 래퍼) ─────────────────────────────────

#[tauri::command]
pub fn get_activities(
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<Vec<ActivityDetail>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    // 기록 수를 세려면 내용을 복호화해야 한다(공백뿐인 기록 판정).
    let key = resolve_data_key(conn, &crypto)?;
    get_activities_impl(conn, key)
}

#[tauri::command]
pub fn create_activity(name: String, state: State<DbState>) -> Result<i64, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    create_activity_impl(conn, &name)
}


#[tauri::command]
pub fn delete_activity(id: i64, state: State<DbState>) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    delete_activity_impl(conn, id)
}


#[tauri::command]
pub fn save_activity(
    id: Option<i64>,
    name: String,
    area_ids: Vec<i64>,
    state: State<DbState>,
) -> Result<i64, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    save_activity_impl(conn, id, &name, &area_ids)
}
