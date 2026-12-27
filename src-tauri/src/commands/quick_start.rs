//! 빠른 시작: 나이스 엑셀 파일 여러 개로 영역·활동·학생 배정·기록을 한 번에 만든다.
//!
//! 입력은 프론트가 판정을 끝낸 **최종 계획**이다(docs/plans/quick-start.md). 파일을 가로지르는 판정
//! (같은 학번·다른 이름, 같은 학생·같은 활동·다른 내용, 영역 이름 충돌)은 프론트가 먼저 하고,
//! 여기의 검증은 방어용이다 — 여기에 걸리면 프론트 판정의 버그다.
//!
//! 한 트랜잭션으로 쓰고 하나라도 실패하면 전부 되돌린다. 안에서 부르는 함수는 모두 트랜잭션을
//! 열지 않는 것이어야 한다(`with_transaction`은 중첩되지 않는다).

use crate::commands::activity::create_activity_impl;
use crate::commands::area::{create_area_impl, validate_byte_limit};
use crate::commands::crypto::resolve_data_key;
use crate::commands::record::bulk_import_records_impl;
use crate::commands::student::{upsert_students_in_tx, validate_student_identity};
use crate::db::with_transaction;
use crate::state::{CryptoStateHandle, DbState};
use crate::text::is_blank;
use crate::types::{ImportRecordInput, QuickStartInput, QuickStartResult};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use tauri::State;

type StudentKey = (i64, i64, i64);

fn label(k: StudentKey) -> String {
    format!("{}학년 {}반 {}번", k.0, k.1, k.2)
}

fn student_id(conn: &Connection, k: StudentKey) -> Result<Option<i64>, String> {
    conn.query_row(
        "SELECT id FROM Student WHERE grade = ?1 AND class_num = ?2 AND number = ?3",
        rusqlite::params![k.0, k.1, k.2],
        |row| row.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

/// 쓰기 전 검증. 걸리면 아무것도 쓰지 않는다.
fn validate(conn: &Connection, input: &QuickStartInput) -> Result<(), String> {
    // 활동: key는 겹치지 않고, 기존·새 중 정확히 하나.
    let mut activity_keys: HashSet<&str> = HashSet::new();
    let mut new_names: HashSet<String> = HashSet::new();
    for a in &input.activities {
        if !activity_keys.insert(a.key.as_str()) {
            return Err(format!("빠른 시작 계획 오류: 활동 key가 겹칩니다: {}", a.key));
        }
        match (a.existing_id, a.new_name.as_deref().map(str::trim)) {
            (Some(id), None) => {
                let found: Option<i64> = conn
                    .query_row("SELECT id FROM Activity WHERE id = ?1", [id], |row| row.get(0))
                    .optional()
                    .map_err(|e| e.to_string())?;
                if found.is_none() {
                    return Err(
                        "연결할 활동을 찾을 수 없습니다(이미 삭제되었을 수 있습니다). 파일을 다시 확인해 주세요.".to_string(),
                    );
                }
            }
            (None, Some(n)) if !n.is_empty() => {
                if !new_names.insert(n.to_string()) {
                    return Err(format!("빠른 시작 계획 오류: 같은 이름의 새 활동이 두 번 있습니다: {n}"));
                }
            }
            _ => return Err(format!("빠른 시작 계획 오류: 활동이 정해지지 않았습니다: {}", a.key)),
        }
    }

    // 영역: 이름(trim) 비지 않고 목록 안에서 겹치지 않음, 바이트, 활동 참조, 배정 학생의 학번.
    let mut area_names: HashSet<&str> = HashSet::new();
    for area in &input.areas {
        let name = area.name.trim();
        if name.is_empty() {
            return Err("영역 이름을 입력해 주세요.".to_string());
        }
        if !area_names.insert(name) {
            return Err(format!("선택한 파일끼리 영역 이름이 같습니다: {name}"));
        }
        validate_byte_limit(area.byte_limit)?;
        if !activity_keys.contains(area.activity_key.as_str()) {
            return Err(format!("빠른 시작 계획 오류: 영역 '{name}'의 활동이 없습니다."));
        }
        for s in &area.students {
            validate_student_identity(s.grade, s.class_num, s.number)?;
        }
    }

    // 학생: 학번, 빈 이름. 같은 학번·다른 이름은 upsert_students_in_tx가 거부한다.
    let mut listed: HashSet<StudentKey> = HashSet::new();
    for s in &input.students {
        validate_student_identity(s.grade, s.class_num, s.number)?;
        if s.name.trim().is_empty() {
            return Err(format!(
                "이름이 없는 학생은 등록할 수 없습니다: {}",
                label((s.grade, s.class_num, s.number))
            ));
        }
        listed.insert((s.grade, s.class_num, s.number));
    }
    let known = |k: StudentKey| -> Result<bool, String> {
        Ok(listed.contains(&k) || student_id(conn, k)?.is_some())
    };

    // 배정할 학생은 등록 목록이나 DB에 있어야 한다. 없는 학생이 배정에서 조용히 빠지지 않게.
    let mut missing: Vec<StudentKey> = Vec::new();
    for area in &input.areas {
        for s in &area.students {
            let k = (s.grade, s.class_num, s.number);
            if !known(k)? && !missing.contains(&k) {
                missing.push(k);
            }
        }
    }
    if !missing.is_empty() {
        let list = missing.iter().map(|&k| label(k)).collect::<Vec<_>>().join(", ");
        return Err(format!("이름이 없어 등록할 수 없는 학생을 배정하려 했습니다: {list}"));
    }

    // 기록: 활동 참조, 공백뿐인 내용 거부, 학생이 있고 그 활동이 연결된 영역 중 하나에 배정됨,
    // 같은 학생·같은 활동에 다른 내용.
    let mut assigned: HashMap<&str, HashSet<StudentKey>> = HashMap::new();
    for area in &input.areas {
        let set = assigned.entry(area.activity_key.as_str()).or_default();
        for s in &area.students {
            set.insert((s.grade, s.class_num, s.number));
        }
    }
    let mut contents: HashMap<(StudentKey, &str), &str> = HashMap::new();
    for r in &input.records {
        let k = (r.grade, r.class_num, r.number);
        validate_student_identity(k.0, k.1, k.2)?;
        if !activity_keys.contains(r.activity_key.as_str()) {
            return Err(format!("빠른 시작 계획 오류: 기록의 활동이 없습니다: {}", label(k)));
        }
        if is_blank(&r.content) {
            return Err(format!("빠른 시작 계획 오류: 빈 기록은 보내지 않습니다: {}", label(k)));
        }
        if !known(k)? {
            return Err(format!("이름이 없어 등록할 수 없는 학생의 기록이 있습니다: {}", label(k)));
        }
        if !assigned.get(r.activity_key.as_str()).is_some_and(|set| set.contains(&k)) {
            return Err(format!("영역에 배정되지 않은 학생의 기록이 있습니다: {}", label(k)));
        }
        match contents.get(&(k, r.activity_key.as_str())) {
            Some(&c) if c.trim() != r.content.trim() => {
                return Err(format!("같은 학생·같은 활동에 내용이 다른 기록이 있습니다: {}", label(k)));
            }
            Some(_) => {}
            None => {
                contents.insert((k, r.activity_key.as_str()), r.content.as_str());
            }
        }
    }
    Ok(())
}

pub fn quick_start_impl(
    conn: &mut Connection,
    input: &QuickStartInput,
    key: Option<[u8; 32]>,
) -> Result<QuickStartResult, String> {
    with_transaction(conn, |conn| {
        validate(conn, input)?;

        // 학생: 일괄 등록과 같은 규칙(이름은 파일의 이름으로 덮어쓴다).
        let upserted = upsert_students_in_tx(conn, &input.students, key)?;

        // 활동: 새 활동을 만들고 key → id.
        let mut activity_ids: HashMap<&str, i64> = HashMap::new();
        let mut activities_created: i64 = 0;
        for a in &input.activities {
            let id = match (a.existing_id, a.new_name.as_deref()) {
                (Some(id), _) => id,
                (None, Some(n)) => {
                    activities_created += 1;
                    create_activity_impl(conn, n.trim())?
                }
                (None, None) => unreachable!("validate가 확인했다"),
            };
            activity_ids.insert(a.key.as_str(), id);
        }

        // 영역: 만들고 활동을 연결하고 학생을 배정한다.
        let mut area_ids: Vec<i64> = Vec::new();
        let mut assigned: HashSet<i64> = HashSet::new();
        let mut ids_by_key: HashMap<StudentKey, i64> = HashMap::new();
        for area in &input.areas {
            let area_id = create_area_impl(conn, area.name.trim(), area.byte_limit)?;
            let activity_id = activity_ids[area.activity_key.as_str()];
            conn.execute(
                "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
                rusqlite::params![area_id, activity_id],
            )
            .map_err(|e| e.to_string())?;
            let mut stmt = conn
                .prepare_cached("INSERT OR IGNORE INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)")
                .map_err(|e| e.to_string())?;
            for s in &area.students {
                let k = (s.grade, s.class_num, s.number);
                let sid = match ids_by_key.get(&k) {
                    Some(&id) => id,
                    None => {
                        let id = student_id(conn, k)?
                            .ok_or_else(|| format!("배정할 학생을 찾지 못했습니다: {}", label(k)))?;
                        ids_by_key.insert(k, id);
                        id
                    }
                };
                stmt.execute(rusqlite::params![area_id, sid]).map_err(|e| e.to_string())?;
                assigned.insert(sid);
            }
            area_ids.push(area_id);
        }

        // 기록: 가져오기와 같은 함수로 쓴다(히스토리 "가져오기 전", 암호화가 그 안에서).
        // 학생은 위에서 이미 등록·갱신했으므로 이름 목록은 보내지 않는다.
        let records: Vec<ImportRecordInput> = input
            .records
            .iter()
            .map(|r| ImportRecordInput {
                grade: r.grade,
                class_num: r.class_num,
                number: r.number,
                name: None,
                activity_id: activity_ids[r.activity_key.as_str()],
                content: r.content.clone(),
                rows: r.rows.clone(),
                activity_name: None,
            })
            .collect();
        let records_saved = if records.is_empty() {
            0
        } else {
            bulk_import_records_impl(conn, &records, &[], key)?.records_saved
        };

        Ok(QuickStartResult {
            area_ids,
            activities_created,
            students_created: upserted.inserted,
            students_updated: upserted.updated,
            students_assigned: assigned.len() as i64,
            records_saved,
        })
    })
}

#[tauri::command]
pub fn quick_start(
    input: QuickStartInput,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<QuickStartResult, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    // 입력과 관계없이 먼저 부른다(마이그레이션 확인 포함). 잠긴 상태에서 평문을 쓰지 않는다.
    let key = resolve_data_key(conn, &crypto)?;
    quick_start_impl(conn, &input, key)
}
