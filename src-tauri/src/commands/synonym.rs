use crate::commands::crypto::resolve_data_key;
use crate::crypto::maybe_decrypt;
use crate::db::with_transaction;
use crate::state::{constraint_err, CryptoStateHandle, DbState};
use crate::text::{is_blank, name_key, sort_by_name};
use crate::types::{InspectRecord, SeedGroupInput, SynonymGroupFull, SynonymWordItem};
use rusqlite::{Connection, OptionalExtension};
use std::collections::HashMap;
use tauri::State;

pub fn get_synonym_groups_impl(conn: &Connection) -> Result<Vec<SynonymGroupFull>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT sg.id, sg.name, sg.created_at, si.id, si.word
             FROM SynonymGroup sg
             LEFT JOIN SynonymItem si ON sg.id = si.group_id
             ORDER BY sg.name, sg.id, si.word",
        )
        .map_err(|e| e.to_string())?;

    let mut groups: Vec<SynonymGroupFull> = Vec::new();
    let mut index_map: HashMap<i64, usize> = HashMap::new();

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    for row in rows {
        let (gid, gname, created_at, item_id, word) = row.map_err(|e| e.to_string())?;
        let idx = if let Some(&i) = index_map.get(&gid) {
            i
        } else {
            let i = groups.len();
            groups.push(SynonymGroupFull {
                id: gid,
                name: gname,
                created_at,
                items: vec![],
            });
            index_map.insert(gid, i);
            i
        };
        if let (Some(id), Some(w)) = (item_id, word) {
            groups[idx].items.push(SynonymWordItem {
                id,
                group_id: gid,
                word: w,
            });
        }
    }

    Ok(groups)
}

pub fn create_synonym_group_impl(conn: &Connection, name: &str) -> Result<i64, String> {
    conn.execute("INSERT INTO SynonymGroup (name) VALUES (?1)", [name])
        .map_err(|e| constraint_err(&e, "이미 존재하는 그룹명입니다."))?;
    Ok(conn.last_insert_rowid())
}

pub fn delete_synonym_group_impl(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM SynonymGroup WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn add_synonym_word_impl(conn: &Connection, group_id: i64, word: &str) -> Result<i64, String> {
    conn.execute(
        "INSERT OR IGNORE INTO SynonymItem (group_id, word) VALUES (?1, ?2)",
        rusqlite::params![group_id, word],
    )
    .map_err(|e| e.to_string())?;

    if conn.changes() > 0 {
        return Ok(conn.last_insert_rowid());
    }

    conn.query_row(
        "SELECT id FROM SynonymItem WHERE group_id = ?1 AND word = ?2",
        rusqlite::params![group_id, word],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

pub fn add_synonym_words_batch_impl(
    conn: &mut Connection,
    group_id: i64,
    words: &[String],
) -> Result<(), String> {
    with_transaction(conn, |conn| {
        for word in words {
            conn.execute(
                "INSERT OR IGNORE INTO SynonymItem (group_id, word) VALUES (?1, ?2)",
                rusqlite::params![group_id, word],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

pub fn delete_synonym_word_impl(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM SynonymItem WHERE id = ?1", [id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn apply_default_synonyms_impl(
    conn: &mut Connection,
    groups: &[SeedGroupInput],
) -> Result<(), String> {
    with_transaction(conn, |conn| {
        for group in groups {
            let existing_id: Option<i64> = conn
                .query_row(
                    "SELECT id FROM SynonymGroup WHERE name = ?1",
                    [&group.name],
                    |r| r.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;

            let gid = match existing_id {
                Some(id) => id,
                None => {
                    conn.execute("INSERT INTO SynonymGroup (name) VALUES (?1)", [&group.name])
                        .map_err(|e| e.to_string())?;
                    conn.last_insert_rowid()
                }
            };

            for word in &group.words {
                conn.execute(
                    "INSERT OR IGNORE INTO SynonymItem (group_id, word) VALUES (?1, ?2)",
                    rusqlite::params![gid, word],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })
}

/// 유의어 점검 대상 기록.
///
/// 순서: (첫 영역 이름순, 활동 이름순, 학년, 반, 번호). 영역·활동 순서는 `text::sort_by_name`과 같다.
/// - `all`: 활동에 연결된 영역 중 학생이 배정된 영역만 이름순으로 `,`로 잇는다. 그런 영역이 없는 기록이 맨 앞이다.
/// - `areas`: 고른 영역 중 이름순 첫 영역 하나로 한 번만 넣는다.
///
/// 공백뿐인 기록은 빈 기록이라 넣지 않는다. 암호문은 SQL로 거를 수 없어 복호화한 뒤 거른다.
pub fn get_all_records_for_inspect_impl(
    conn: &Connection,
    scope_type: &str,
    area_ids: Vec<i64>,
    key: Option<[u8; 32]>,
) -> Result<Vec<InspectRecord>, String> {
    // 기록 id, 활동 id, 활동 이름, 학생 이름, 영역 id, 영역 이름, 학년, 반, 번호, 내용, 학생 id
    type RawRow = (i64, i64, String, String, Option<i64>, Option<String>, i64, i64, i64, String, i64);
    let map_row = |row: &rusqlite::Row| -> rusqlite::Result<RawRow> {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
            row.get(6)?,
            row.get(7)?,
            row.get(8)?,
            row.get(9)?,
            row.get(10)?,
        ))
    };

    /// 한 기록과 그 기록이 속한 영역들(영역 이름순).
    struct Grouped {
        row: RawRow,
        areas: Vec<(String, i64)>,
    }

    // 학생 순서로 읽고, 기록 하나당 한 항목으로 모은다(영역은 항목 안에 모은다).
    let read_grouped = |sql: &str, params: &[i64]| -> Result<Vec<Grouped>, String> {
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(params.iter()), map_row)
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let mut out: Vec<Grouped> = Vec::new();
        let mut index: HashMap<i64, usize> = HashMap::new();
        for row in rows {
            let area = match (row.4, row.5.clone()) {
                (Some(id), Some(name)) => Some((name, id)),
                _ => None,
            };
            let i = *index.entry(row.0).or_insert_with(|| {
                out.push(Grouped { row: row.clone(), areas: Vec::new() });
                out.len() - 1
            });
            if let Some(a) = area {
                if !out[i].areas.contains(&a) {
                    out[i].areas.push(a);
                }
            }
        }
        for g in &mut out {
            sort_by_name(&mut g.areas, |a| (a.0.as_str(), a.1));
        }
        // 안정 정렬이라 같은 (영역, 활동) 안에서는 학생 순서가 남는다. 영역 없는 항목(None)이 맨 앞.
        out.sort_by_cached_key(|g| {
            (
                g.areas.first().map(|a| name_key(&a.0, a.1)),
                name_key(&g.row.2, g.row.1),
            )
        });
        Ok(out)
    };

    let grouped: Vec<Grouped> = match scope_type {
        "all" => {
            let grouped = read_grouped(
                "SELECT ar.id, act.id, act.name, s.name, a.id, a.name,
                        s.grade, s.class_num, s.number, ar.content, s.id
                 FROM ActivityRecord ar
                 JOIN Activity act ON ar.activity_id = act.id
                 JOIN Student s ON ar.student_id = s.id
                 LEFT JOIN AreaActivity aa ON act.id = aa.activity_id
                     AND EXISTS (SELECT 1 FROM AreaStudent ast
                                 WHERE ast.area_id = aa.area_id AND ast.student_id = ar.student_id)
                 LEFT JOIN Area a ON aa.area_id = a.id
                 WHERE ar.content != ''
                 ORDER BY s.grade, s.class_num, s.number",
                &[],
            )?;
            grouped
        }
        "areas" => {
            if area_ids.is_empty() {
                return Ok(vec![]);
            }
            let placeholders = area_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
            let sql = format!(
                "SELECT ar.id, act.id, act.name, s.name, a.id, a.name,
                        s.grade, s.class_num, s.number, ar.content, s.id
                 FROM AreaActivity aa
                 JOIN Area a ON a.id = aa.area_id
                 JOIN Activity act ON act.id = aa.activity_id
                 JOIN ActivityRecord ar ON ar.activity_id = aa.activity_id
                 JOIN Student s ON s.id = ar.student_id
                 JOIN AreaStudent ast ON ast.student_id = ar.student_id AND ast.area_id = aa.area_id
                 WHERE ar.content != '' AND aa.area_id IN ({placeholders})
                 ORDER BY s.grade, s.class_num, s.number"
            );
            let mut grouped = read_grouped(&sql, &area_ids)?;
            // 이름순 첫 영역 하나로만 넣는다.
            for g in &mut grouped {
                g.areas.truncate(1);
            }
            grouped
        }
        _ => return Err(format!("알 수 없는 scope_type: {scope_type}")),
    };

    let mut result = Vec::with_capacity(grouped.len());
    for Grouped { row, areas } in grouped {
        let (id, activity_id, activity_name, student_name, _, _, grade, class_num, number, content, student_id) = row;
        let content = maybe_decrypt(content, key)?;
        if is_blank(&content) {
            continue;
        }
        result.push(InspectRecord {
            id,
            activity_name,
            student_name: maybe_decrypt(student_name, key)?,
            area_name: areas.iter().map(|a| a.0.as_str()).collect::<Vec<_>>().join(","),
            grade,
            class_num,
            number,
            content,
            activity_id,
            student_id,
            open_area_id: areas.first().map(|a| a.1),
        });
    }
    Ok(result)
}

// ── Tauri 명령어 래퍼 ──────────────────────────────────────────

#[tauri::command]
pub fn get_synonym_groups(state: State<DbState>) -> Result<Vec<SynonymGroupFull>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    get_synonym_groups_impl(conn)
}

#[tauri::command]
pub fn create_synonym_group(name: String, state: State<DbState>) -> Result<i64, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    create_synonym_group_impl(conn, &name)
}

#[tauri::command]
pub fn delete_synonym_group(id: i64, state: State<DbState>) -> Result<(), String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    delete_synonym_group_impl(conn, id)
}

#[tauri::command]
pub fn add_synonym_word(group_id: i64, word: String, state: State<DbState>) -> Result<i64, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    add_synonym_word_impl(conn, group_id, &word)
}

#[tauri::command]
pub fn add_synonym_words_batch(
    group_id: i64,
    words: Vec<String>,
    state: State<DbState>,
) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    add_synonym_words_batch_impl(conn, group_id, &words)
}

#[tauri::command]
pub fn delete_synonym_word(id: i64, state: State<DbState>) -> Result<(), String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    delete_synonym_word_impl(conn, id)
}

#[tauri::command]
pub fn apply_default_synonyms(
    groups: Vec<SeedGroupInput>,
    state: State<DbState>,
) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    apply_default_synonyms_impl(conn, &groups)
}

#[tauri::command]
pub fn get_all_records_for_inspect(
    scope_type: String,
    area_ids: Vec<i64>,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<Vec<InspectRecord>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    get_all_records_for_inspect_impl(conn, &scope_type, area_ids, key)
}
