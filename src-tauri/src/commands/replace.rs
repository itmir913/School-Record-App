use crate::commands::crypto::resolve_data_key;
use crate::db::with_transaction;
use crate::commands::record::save_snapshot_internal;
use crate::crypto::{maybe_decrypt, maybe_encrypt};
use crate::engine::{
    apply_rules_cached, detect_conflicts, fetch_rules_from_db, get_records_for_scope,
    validate_replacement_refs, validate_rules,
};
use crate::state::{CryptoStateHandle, DbState, ReplaceCache, ReplaceCacheState};
use crate::text::{blank_to_empty, compare_names};
use crate::types::{ReplaceApplyResult, ReplacePreviewItem, ReplaceRule};
use regex::Regex;
use rusqlite::Connection;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use tauri::State;

pub fn validate_replace_rule(old_text: &str, new_text: &str, is_regex: bool) -> Result<(), String> {
    // 공백류 문자만 찾는 일반 규칙(전각 공백·탭·두 칸 공백 등)도 여기서 막힌다. 의도된 제한이다
    // (2026-12-26 소유자 결정). 그런 치환은 정규식 규칙(`[\u3000]` 등)으로 만든다. 감사에서 다시 보고하지 말 것.
    if old_text.trim().is_empty() {
        return Err("찾을 텍스트를 입력해주세요.".to_string());
    }
    if old_text == new_text {
        return Err("찾을 텍스트와 바꿀 텍스트가 동일합니다.".to_string());
    }
    if is_regex {
        let re = Regex::new(old_text).map_err(|e| format!("정규식 오류: {}", e))?;
        validate_replacement_refs(&re, new_text)?;
    }
    Ok(())
}

/// 규칙을 저장하기 전 검사.
///
/// 꺼진 규칙은 apply_rules가 건너뛰므로 정규식이 컴파일되지 않아도 무방하다.
/// 여기서 막으면 구버전에서 저장된 잘못된 정규식 규칙을 **끄는 것조차** 불가능해지고,
/// 사용자에게 남는 선택지가 삭제뿐이 된다.
pub fn validate_replace_rule_for_save(
    old_text: &str,
    new_text: &str,
    is_regex: bool,
    enabled: bool,
) -> Result<(), String> {
    validate_replace_rule(old_text, new_text, is_regex && enabled)
}

pub fn get_replace_rules_impl(conn: &Connection) -> Result<Vec<ReplaceRule>, String> {
    let mut rules = fetch_rules_from_db(conn)?;
    let conflicts = detect_conflicts(&rules);
    for rule in rules.iter_mut() {
        if let Some(ids) = conflicts.get(&rule.id) {
            rule.conflicts = ids.clone();
        }
    }
    Ok(rules)
}

pub fn create_replace_rule_db(
    conn: &Connection,
    old_text: &str,
    new_text: &str,
    is_regex: bool,
    priority: i64,
) -> Result<ReplaceRule, String> {
    let is_regex_int: i64 = if is_regex { 1 } else { 0 };
    conn.execute(
        "INSERT OR IGNORE INTO ReplaceRule (old_text, new_text, is_regex, priority) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![old_text, new_text, is_regex_int, priority],
    )
    .map_err(|e| e.to_string())?;

    if conn.changes() == 0 {
        return Err("이미 동일한 규칙이 존재합니다.".to_string());
    }

    let id = conn.last_insert_rowid();
    conn.query_row(
        "SELECT id, old_text, new_text, is_regex, enabled, priority, created_at, updated_at
         FROM ReplaceRule WHERE id = ?1",
        rusqlite::params![id],
        |row| {
            Ok(ReplaceRule {
                id: row.get(0)?,
                old_text: row.get(1)?,
                new_text: row.get(2)?,
                is_regex: row.get::<_, i64>(3)? != 0,
                enabled: row.get::<_, i64>(4)? != 0,
                priority: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
                conflicts: vec![],
            })
        },
    )
    .map_err(|e| e.to_string())
}

pub fn update_replace_rule_db(
    conn: &Connection,
    id: i64,
    old_text: &str,
    new_text: &str,
    is_regex: bool,
    enabled: bool,
    priority: i64,
) -> Result<ReplaceRule, String> {
    let enabled_int: i64 = if enabled { 1 } else { 0 };
    let is_regex_int: i64 = if is_regex { 1 } else { 0 };
    conn.execute(
        "UPDATE ReplaceRule
         SET old_text=?1, new_text=?2, is_regex=?3, enabled=?4, priority=?5,
             updated_at=datetime('now')
         WHERE id=?6",
        rusqlite::params![old_text, new_text, is_regex_int, enabled_int, priority, id],
    )
    .map_err(|e| e.to_string())?;

    conn.query_row(
        "SELECT id, old_text, new_text, is_regex, enabled, priority, created_at, updated_at
         FROM ReplaceRule WHERE id = ?1",
        rusqlite::params![id],
        |row| {
            Ok(ReplaceRule {
                id: row.get(0)?,
                old_text: row.get(1)?,
                new_text: row.get(2)?,
                is_regex: row.get::<_, i64>(3)? != 0,
                enabled: row.get::<_, i64>(4)? != 0,
                priority: row.get(5)?,
                created_at: row.get(6)?,
                updated_at: row.get(7)?,
                conflicts: vec![],
            })
        },
    )
    .map_err(|e| e.to_string())
}

pub fn delete_replace_rule_impl(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute(
        "DELETE FROM ReplaceRule WHERE id = ?1",
        rusqlite::params![id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn apply_default_replace_rules_impl(
    conn: &mut Connection,
    rules: &[serde_json::Value],
) -> Result<(), String> {
    with_transaction(conn, |conn| {
        for rule in rules {
            let old_text = rule["oldText"].as_str().ok_or("oldText 누락")?;
            let new_text = rule["newText"].as_str().ok_or("newText 누락")?;
            let priority = rule["priority"].as_i64().ok_or("priority 누락")?;
            let is_regex: i64 = if rule["isRegex"].as_bool().unwrap_or(false) {
                1
            } else {
                0
            };
            // 일반 텍스트 규칙도 사용자가 만든 규칙과 같은 검사를 거친다. 빈 찾을 텍스트나
            // 찾을 == 바꿀 규칙이 DB에 들어가면 조용히 무시되거나 모든 위치에 매치된다.
            // 정규식 규칙은 여기에 컴파일과 그룹 참조 검사가 더해진다.
            validate_replace_rule(old_text, new_text, is_regex == 1).map_err(|e| {
                format!("기본 규칙이 올바르지 않습니다 (찾을 텍스트 '{old_text}'): {e}")
            })?;
            conn.execute(
                "INSERT OR IGNORE INTO ReplaceRule (old_text, new_text, is_regex, priority) VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![old_text, new_text, is_regex, priority],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    })
}

#[tauri::command]
pub fn get_replace_rules(state: State<DbState>) -> Result<Vec<ReplaceRule>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    get_replace_rules_impl(conn)
}

#[tauri::command]
pub fn create_replace_rule(
    old_text: String,
    new_text: String,
    is_regex: bool,
    priority: i64,
    state: State<DbState>,
    cache: State<ReplaceCacheState>,
) -> Result<ReplaceRule, String> {
    validate_replace_rule(&old_text, &new_text, is_regex)?;

    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;

    let rule = create_replace_rule_db(conn, &old_text, &new_text, is_regex, priority)?;
    drop(guard);
    cache.lock().map_err(|e| e.to_string())?.invalidate();
    Ok(rule)
}

#[tauri::command]
pub fn update_replace_rule(
    id: i64,
    old_text: String,
    new_text: String,
    is_regex: bool,
    enabled: bool,
    priority: i64,
    state: State<DbState>,
    cache: State<ReplaceCacheState>,
) -> Result<ReplaceRule, String> {
    validate_replace_rule_for_save(&old_text, &new_text, is_regex, enabled)?;

    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;

    let rule = update_replace_rule_db(conn, id, &old_text, &new_text, is_regex, enabled, priority)?;
    drop(guard);
    cache.lock().map_err(|e| e.to_string())?.invalidate();
    Ok(rule)
}

#[tauri::command]
pub fn delete_replace_rule(
    id: i64,
    state: State<DbState>,
    cache: State<ReplaceCacheState>,
) -> Result<(), String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;

    delete_replace_rule_impl(conn, id)?;
    drop(guard);
    cache.lock().map_err(|e| e.to_string())?.invalidate();
    Ok(())
}

#[tauri::command]
pub fn apply_default_replace_rules(
    rules: Vec<serde_json::Value>,
    state: State<DbState>,
    cache: State<ReplaceCacheState>,
) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;

    apply_default_replace_rules_impl(conn, &rules)?;
    drop(guard);
    cache.lock().map_err(|e| e.to_string())?.invalidate();
    Ok(())
}

/// 치환한 글. 공백뿐인 결과는 빈 기록이다(`text::blank_to_empty`). 미리보기와 적용이 이 하나를 쓴다.
fn replaced_content(content: &str, rules: &[ReplaceRule], cache: &mut ReplaceCache) -> String {
    blank_to_empty(&apply_rules_cached(content, rules, cache)).to_string()
}

/// 치환 미리보기. 순서는 (활동 이름순, 학년, 반, 번호)다.
pub fn preview_replace_impl(
    conn: &Connection,
    scope_type: &str,
    area_ids: &[i64],
    key: Option<[u8; 32]>,
    cache: &mut ReplaceCache,
) -> Result<Vec<ReplacePreviewItem>, String> {
    let rules = fetch_rules_from_db(conn)?;
    // 잘못된 정규식은 apply_rules가 조용히 건너뛴다. 적용 전에 먼저 알린다.
    validate_rules(&rules)?;
    let records = get_records_for_scope(conn, scope_type, area_ids, key)?;

    let mut act_names: HashMap<i64, String> = HashMap::new();
    // 학생 id → (이름, 학년, 반, 번호)
    let mut stu_names: HashMap<i64, (String, i64, i64, i64)> = HashMap::new();
    // 이름 조회 실패를 "활동#5" 같은 문자열로 덮어쓰지 않는다. 레코드는 외래키로
    // Activity·Student를 참조하므로 행이 없다는 것 자체가 무결성 문제이고,
    // 암호화가 켜져 있으면 그 placeholder가 maybe_decrypt로 넘어가 더 엉뚱한
    // 오류가 된다.
    for rec in &records {
        if let Entry::Vacant(slot) = act_names.entry(rec.activity_id) {
            let name: String = conn
                .query_row(
                    "SELECT name FROM Activity WHERE id=?1",
                    rusqlite::params![rec.activity_id],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            slot.insert(name);
        }
        if let Entry::Vacant(slot) = stu_names.entry(rec.student_id) {
            let (raw_name, grade, class_num, number): (String, i64, i64, i64) = conn
                .query_row(
                    "SELECT name, grade, class_num, number FROM Student WHERE id=?1",
                    rusqlite::params![rec.student_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .map_err(|e| e.to_string())?;
            slot.insert((maybe_decrypt(raw_name, key)?, grade, class_num, number));
        }
    }

    let mut items = Vec::new();
    for rec in &records {
        let result = replaced_content(&rec.content, &rules, cache);
        if result == rec.content {
            continue;
        }
        let activity_name = act_names.get(&rec.activity_id).cloned().unwrap_or_default();
        let student_name = stu_names.get(&rec.student_id).map(|s| s.0.clone()).unwrap_or_default();
        items.push(ReplacePreviewItem {
            activity_id: rec.activity_id,
            student_id: rec.student_id,
            activity_name,
            student_name,
            original: rec.content.clone(),
            result,
        });
    }
    let student_order = |id: i64| stu_names.get(&id).map(|s| (s.1, s.2, s.3)).unwrap_or_default();
    items.sort_by(|a, b| {
        compare_names((&a.activity_name, a.activity_id), (&b.activity_name, b.activity_id))
            .then_with(|| student_order(a.student_id).cmp(&student_order(b.student_id)))
    });
    Ok(items)
}

pub fn apply_replace_impl(
    conn: &mut Connection,
    scope_type: &str,
    area_ids: &[i64],
    key: Option<[u8; 32]>,
    cache: &mut ReplaceCache,
) -> Result<ReplaceApplyResult, String> {
    let rules = fetch_rules_from_db(conn)?;
    // 잘못된 정규식은 apply_rules가 조용히 건너뛴다. 적용 전에 먼저 알린다.
    validate_rules(&rules)?;
    let records = get_records_for_scope(conn, scope_type, area_ids, key)?;
    let total_count = records.len() as i64;

    let changes: Vec<(i64, i64, String)> = records
        .iter()
        .filter_map(|rec| {
            let result = replaced_content(&rec.content, &rules, cache);
            if result != rec.content {
                Some((rec.activity_id, rec.student_id, result))
            } else {
                None
            }
        })
        .collect();

    let changed_count = changes.len() as i64;
    if changes.is_empty() {
        return Ok(ReplaceApplyResult { changed_count: 0, total_count });
    }

    with_transaction(conn, |conn| {
        for (activity_id, student_id, plain_content) in &changes {
            save_snapshot_internal(conn, *activity_id, *student_id, Some("치환 적용 전"), key)?;

            let stored = maybe_encrypt(plain_content, key)?;
            conn.execute(
                "INSERT INTO ActivityRecord (activity_id, student_id, content, updated_at)
                 VALUES (?1, ?2, ?3, datetime('now'))
                 ON CONFLICT(activity_id, student_id) DO UPDATE SET
                   content = excluded.content,
                   updated_at = excluded.updated_at",
                rusqlite::params![activity_id, student_id, stored],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(ReplaceApplyResult { changed_count, total_count })
    })
}

#[tauri::command]
pub fn preview_replace(
    scope_type: String,
    area_ids: Vec<i64>,
    state: State<DbState>,
    cache: State<ReplaceCacheState>,
    crypto: State<CryptoStateHandle>,
) -> Result<Vec<ReplacePreviewItem>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    let mut cache_guard = cache.lock().map_err(|e| e.to_string())?;
    preview_replace_impl(conn, &scope_type, &area_ids, key, &mut cache_guard)
}

#[tauri::command]
pub fn apply_replace(
    scope_type: String,
    area_ids: Vec<i64>,
    state: State<DbState>,
    cache: State<ReplaceCacheState>,
    crypto: State<CryptoStateHandle>,
) -> Result<ReplaceApplyResult, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    let mut cache_guard = cache.lock().map_err(|e| e.to_string())?;
    apply_replace_impl(conn, &scope_type, &area_ids, key, &mut cache_guard)
}
