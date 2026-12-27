use crate::commands::crypto::resolve_data_key;
use crate::crypto::{maybe_decrypt, maybe_encrypt};
use crate::db::with_transaction;
use crate::state::{constraint_err, CryptoStateHandle, DbState};
use crate::types::{BulkUpsertResult, StudentInput, StudentItem};
use rusqlite::{Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use tauri::State;

pub fn get_students_impl(
    conn: &Connection,
    key: Option<[u8; 32]>,
) -> Result<Vec<StudentItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, grade, class_num, number, name
             FROM Student
             ORDER BY grade, class_num, number",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut students = Vec::with_capacity(rows.len());
    for (id, grade, class_num, number, name) in rows {
        students.push(StudentItem {
            id,
            grade,
            class_num,
            number,
            name: maybe_decrypt(name, key)?,
        });
    }
    Ok(students)
}

/// 학번 구성 요소가 스키마의 CHECK 제약을 만족하는지 검사한다.
///
/// 검증 없이 INSERT하면 "CHECK constraint failed: Student"라는 영문 SQLite
/// 원문이 그대로 사용자에게 표시된다. 어떤 값이 왜 잘못되었는지 알려준다.
pub fn validate_student_identity(grade: i64, class_num: i64, number: i64) -> Result<(), String> {
    if grade < 1 {
        return Err(format!("학년은 1 이상이어야 합니다: {grade}"));
    }
    if class_num < 1 {
        return Err(format!("반은 1 이상이어야 합니다: {class_num}"));
    }
    if number < 1 {
        return Err(format!("번호는 1 이상이어야 합니다: {number}"));
    }
    Ok(())
}

pub fn create_student_impl(
    conn: &Connection,
    grade: i64,
    class_num: i64,
    number: i64,
    name: &str,
    key: Option<[u8; 32]>,
) -> Result<i64, String> {
    validate_student_identity(grade, class_num, number)?;
    let stored_name = maybe_encrypt(name, key)?;
    conn.execute(
        "INSERT INTO Student (grade, class_num, number, name) VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![grade, class_num, number, stored_name],
    )
    .map_err(|e| {
        constraint_err(
            &e,
            &format!("이미 같은 학번의 학생이 있습니다: {grade}학년 {class_num}반 {number}번"),
        )
    })?;
    Ok(conn.last_insert_rowid())
}

pub fn update_student_impl(
    conn: &Connection,
    id: i64,
    grade: i64,
    class_num: i64,
    number: i64,
    name: &str,
    key: Option<[u8; 32]>,
) -> Result<(), String> {
    validate_student_identity(grade, class_num, number)?;
    let stored_name = maybe_encrypt(name, key)?;
    let n = conn
        .execute(
            "UPDATE Student SET grade = ?1, class_num = ?2, number = ?3, name = ?4 WHERE id = ?5",
            rusqlite::params![grade, class_num, number, stored_name, id],
        )
        .map_err(|e| {
            constraint_err(
                &e,
                &format!("이미 같은 학번의 학생이 있습니다: {grade}학년 {class_num}반 {number}번"),
            )
        })?;
    // 값이 같은 UPDATE도 SQLite는 1행으로 센다. 0이면 그 id가 없다는 뜻이다.
    if n == 0 {
        return Err("수정할 학생을 찾을 수 없습니다(이미 삭제되었을 수 있습니다). 목록을 새로 고친 뒤 다시 시도하세요.".to_string());
    }
    Ok(())
}

pub fn delete_student_impl(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM Student WHERE id = ?1", rusqlite::params![id])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn bulk_upsert_students_impl(
    conn: &mut Connection,
    students: &[StudentInput],
    key: Option<[u8; 32]>,
) -> Result<BulkUpsertResult, String> {
    with_transaction(conn, |conn| upsert_students_in_tx(conn, students, key))
}

/// 학생 일괄 등록의 본체. 트랜잭션을 열지 않는다 — 부르는 쪽이 감싼다(`with_transaction`은 중첩되지 않는다).
/// 빠른 시작(`quick_start_impl`)이 자기 트랜잭션 안에서 같은 규칙으로 학생을 쓰려고 나눴다.
pub(crate) fn upsert_students_in_tx(
    conn: &Connection,
    students: &[StudentInput],
    key: Option<[u8; 32]>,
) -> Result<BulkUpsertResult, String> {
    // 쓰기 전에 전부 검사한다. 같은 학번·같은 이름(앞뒤 공백 무시)은 하나로 친다. 같은 학번에
    // 이름이 다르면 뒤 줄이 앞 줄을 조용히 덮어쓰고 '수정됨'으로 집계되므로, 아무것도 쓰지 않고
    // 학번을 알려준다(docs/plans/roster-service.md 규칙 2). 이름은 암호화 전의 평문을 trim해 비교·저장한다.
    let mut first_name: HashMap<(i64, i64, i64), &str> = HashMap::new();
    let mut unique: Vec<&StudentInput> = Vec::new();
    let mut dups: Vec<(i64, i64, i64)> = Vec::new();
    for s in students.iter() {
        validate_student_identity(s.grade, s.class_num, s.number)?;
        let id = (s.grade, s.class_num, s.number);
        match first_name.get(&id) {
            None => {
                first_name.insert(id, s.name.trim());
                unique.push(s);
            }
            Some(&n) if n == s.name.trim() => {}
            Some(_) => {
                if !dups.contains(&id) {
                    dups.push(id);
                }
            }
        }
    }
    if !dups.is_empty() {
        let list = dups
            .iter()
            .map(|(g, c, n)| format!("{g}학년 {c}반 {n}번"))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "파일 안에 같은 학번이 두 번 이상 있습니다: {list}. 한 줄만 남기고 다시 시도해주세요."
        ));
    }

    {
        let mut inserted: i64 = 0;
        let mut updated: i64 = 0;
        let mut unchanged: i64 = 0;
        for s in unique.iter() {
            let name = s.name.trim();
            let stored_name = maybe_encrypt(name, key)?;
            let existing: Option<(i64, String)> = conn
                .query_row(
                    "SELECT id, name FROM Student WHERE grade = ?1 AND class_num = ?2 AND number = ?3",
                    rusqlite::params![s.grade, s.class_num, s.number],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;

            match existing {
                None => {
                    conn.execute(
                        "INSERT INTO Student (grade, class_num, number, name)
                         VALUES (?1, ?2, ?3, ?4)",
                        rusqlite::params![s.grade, s.class_num, s.number, stored_name],
                    )
                    .map_err(|e| {
                        constraint_err(
                            &e,
                            &format!(
                                "이미 같은 학번의 학생이 있습니다: {}학년 {}반 {}번",
                                s.grade, s.class_num, s.number
                            ),
                        )
                    })?;
                    inserted += 1;
                }
                Some((id, old_name)) => {
                    // 암호문은 nonce 때문에 매번 달라지므로 평문끼리 비교한다.
                    if maybe_decrypt(old_name, key)?.trim() == name {
                        unchanged += 1;
                    } else {
                        conn.execute(
                            "UPDATE Student SET name = ?1 WHERE id = ?2",
                            rusqlite::params![stored_name, id],
                        )
                        .map_err(|e| e.to_string())?;
                        updated += 1;
                    }
                }
            }
        }
        Ok(BulkUpsertResult { inserted, updated, unchanged })
    }
}

pub fn get_area_students_impl(conn: &Connection, area_id: i64) -> Result<Vec<i64>, String> {
    let mut stmt = conn
        .prepare("SELECT student_id FROM AreaStudent WHERE area_id = ?1")
        .map_err(|e| e.to_string())?;

    let ids = stmt
        .query_map(rusqlite::params![area_id], |row| row.get(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<i64>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(ids)
}

pub fn set_area_students_impl(
    conn: &mut Connection,
    area_id: i64,
    student_ids: &[i64],
) -> Result<(), String> {
    with_transaction(conn, |conn| {
        // 목록이 비어 있으면 INSERT가 없어 FK가 영역 부재를 잡지 못한다. 먼저 확인한다.
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM Area WHERE id = ?1)",
                rusqlite::params![area_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if !exists {
            return Err("영역을 찾을 수 없습니다(이미 삭제되었을 수 있습니다). 목록을 새로 고친 뒤 다시 시도하세요.".to_string());
        }

        conn.execute(
            "DELETE FROM AreaStudent WHERE area_id = ?1",
            rusqlite::params![area_id],
        )
        .map_err(|e| e.to_string())?;

        // 같은 학생을 두 번 연결하는 요청은 "연결하겠다"는 뜻이 한 번이므로 오류가 아니라
        // 하나로 합친다(순서는 처음 나온 대로).
        let mut seen = HashSet::new();
        for student_id in student_ids.iter().filter(|id| seen.insert(**id)) {
            conn.execute(
                "INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)",
                rusqlite::params![area_id, student_id],
            )
            .map_err(|e| constraint_err(&e, "같은 항목이 두 번 연결되었습니다."))?;
        }
        Ok(())
    })
}

/// 영역의 활동 연결을 통째로 바꾼다. **트랜잭션을 열지 않는다** — 호출하는 쪽이
/// `with_transaction` 안에서 불러야 한다(`save_area_impl`이 영역 저장과 한 트랜잭션으로 묶는다).
pub(crate) fn replace_area_activities(
    conn: &Connection,
    area_id: i64,
    activity_ids: &[i64],
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM AreaActivity WHERE area_id = ?1",
        rusqlite::params![area_id],
    )
    .map_err(|e| e.to_string())?;

    // 같은 활동을 두 번 연결하는 요청은 "연결하겠다"는 뜻이 한 번이므로 오류가 아니라
    // 하나로 합친다(순서는 처음 나온 대로).
    let mut seen = HashSet::new();
    for act_id in activity_ids.iter().filter(|id| seen.insert(**id)) {
        conn.execute(
            "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
            rusqlite::params![area_id, act_id],
        )
        .map_err(|e| constraint_err(&e, "같은 항목이 두 번 연결되었습니다."))?;
    }
    Ok(())
}

// ── Tauri 커맨드 (얇은 래퍼) ─────────────────────────────────

#[tauri::command]
pub fn get_students(
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<Vec<StudentItem>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    get_students_impl(conn, key)
}

#[tauri::command]
pub fn create_student(
    grade: i64,
    class_num: i64,
    number: i64,
    name: String,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<i64, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    create_student_impl(conn, grade, class_num, number, &name, key)
}

#[tauri::command]
pub fn update_student(
    id: i64,
    grade: i64,
    class_num: i64,
    number: i64,
    name: String,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<(), String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    update_student_impl(conn, id, grade, class_num, number, &name, key)
}

#[tauri::command]
pub fn delete_student(id: i64, state: State<DbState>) -> Result<(), String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    delete_student_impl(conn, id)
}

#[tauri::command]
pub fn bulk_upsert_students(
    students: Vec<StudentInput>,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<BulkUpsertResult, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    bulk_upsert_students_impl(conn, &students, key)
}

#[tauri::command]
pub fn get_area_students(area_id: i64, state: State<DbState>) -> Result<Vec<i64>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    get_area_students_impl(conn, area_id)
}

#[tauri::command]
pub fn set_area_students(
    area_id: i64,
    student_ids: Vec<i64>,
    state: State<DbState>,
) -> Result<(), String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    set_area_students_impl(conn, area_id, &student_ids)
}
