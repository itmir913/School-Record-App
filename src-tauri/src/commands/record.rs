use crate::commands::activity::{create_new_activities, taken_activity_names, taken_activity_names_message};
use crate::commands::column_width::get_column_widths_impl;
use crate::commands::crypto::resolve_data_key;
use crate::commands::student::validate_student_identity;
use crate::db::with_transaction;
use crate::crypto::{decrypt_or_damaged, maybe_decrypt, maybe_encrypt};
use crate::state::{constraint_err, CryptoStateHandle, DbState};
use crate::text::{blank_to_empty, is_blank, sort_by_name};
use crate::types::{
    ActivityItem, ActivityRecordItem, AreaGridData, BulkImportResult, HistoryEntry,
    ImportExcludeReason, ImportExcludedStudent, ImportRecordInput, ImportStudentName,
    OverviewActivity, OverviewArea, PreviewImportItem, PreviewImportResult, RecordCell,
    StudentItem, StudentOverview,
};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use tauri::State;

pub fn get_area_grid_impl(
    conn: &Connection,
    area_id: i64,
    key: Option<[u8; 32]>,
) -> Result<AreaGridData, String> {
    let mut stmt = conn
        .prepare(
            "SELECT act.id, act.name
             FROM Activity act
             JOIN AreaActivity aa ON act.id = aa.activity_id
             WHERE aa.area_id = ?1",
        )
        .map_err(|e| e.to_string())?;

    // 열 순서는 영역·활동 목록과 같은 이름순(text::sort_by_name).
    let mut activities = stmt
        .query_map(rusqlite::params![area_id], |row| {
            Ok(ActivityItem {
                id: row.get(0)?,
                name: row.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    sort_by_name(&mut activities, |a| (a.name.as_str(), a.id));

    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.grade, s.class_num, s.number, s.name
             FROM Student s
             JOIN AreaStudent as_ ON s.id = as_.student_id
             WHERE as_.area_id = ?1
             ORDER BY s.grade, s.class_num, s.number",
        )
        .map_err(|e| e.to_string())?;

    let raw_students = stmt
        .query_map(rusqlite::params![area_id], |row| {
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

    let mut students = Vec::with_capacity(raw_students.len());
    for (id, grade, class_num, number, name) in raw_students {
        students.push(StudentItem {
            id,
            grade,
            class_num,
            number,
            name: maybe_decrypt(name, key)?,
        });
    }

    let activity_ids: Vec<i64> = activities.iter().map(|a| a.id).collect();
    let student_ids: Vec<i64> = students.iter().map(|s| s.id).collect();
    let records = if activity_ids.is_empty() || student_ids.is_empty() {
        vec![]
    } else {
        let act_placeholders = activity_ids
            .iter()
            .enumerate()
            .map(|(i, _)| format!("?{}", i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let stu_placeholders = student_ids
            .iter()
            .enumerate()
            .map(|(i, _)| format!("?{}", activity_ids.len() + i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT activity_id, student_id, content
             FROM ActivityRecord
             WHERE activity_id IN ({})
               AND student_id IN ({})",
            act_placeholders, stu_placeholders
        );
        let params: Vec<i64> = activity_ids
            .iter()
            .chain(student_ids.iter())
            .copied()
            .collect();
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let raw_rows = stmt
            .query_map(rusqlite::params_from_iter(params.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;

        let mut rows = Vec::with_capacity(raw_rows.len());
        for (activity_id, student_id, content) in raw_rows {
            rows.push(RecordCell {
                activity_id,
                student_id,
                content: maybe_decrypt(content, key)?,
            });
        }
        rows
    };

    Ok(AreaGridData {
        column_widths: get_column_widths_impl(conn, area_id)?,
        activities,
        students,
        records,
    })
}

#[tauri::command]
pub fn get_area_grid(
    area_id: i64,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<AreaGridData, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    get_area_grid_impl(conn, area_id, key)
}

pub fn upsert_record_impl(
    conn: &Connection,
    activity_id: i64,
    student_id: i64,
    content: &str,
    key: Option<[u8; 32]>,
) -> Result<(), String> {
    // 공백뿐인 내용은 빈 기록으로 저장한다(text::blank_to_empty). 빠른 교체도 이 길로 저장한다.
    let stored = maybe_encrypt(blank_to_empty(content), key)?;
    conn.execute(
        "INSERT INTO ActivityRecord (activity_id, student_id, content, updated_at)
         VALUES (?1, ?2, ?3, datetime('now'))
         ON CONFLICT(activity_id, student_id) DO UPDATE SET
           content = excluded.content,
           updated_at = excluded.updated_at",
        rusqlite::params![activity_id, student_id, stored],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
pub fn upsert_record(
    activity_id: i64,
    student_id: i64,
    content: String,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<(), String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    upsert_record_impl(conn, activity_id, student_id, &content, key)
}

pub fn get_record_history_impl(
    conn: &Connection,
    activity_id: i64,
    student_id: i64,
    limit: i64,
    offset: i64,
    key: Option<[u8; 32]>,
) -> Result<Vec<HistoryEntry>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT h.id, h.content, h.changed_at, h.note
             FROM ActivityRecordHistory h
             JOIN ActivityRecord r ON r.id = h.activity_record_id
             WHERE r.activity_id = ?1 AND r.student_id = ?2
             ORDER BY h.id DESC
             LIMIT ?3 OFFSET ?4",
        )
        .map_err(|e| e.to_string())?;

    let raw = stmt
        .query_map(
            rusqlite::params![activity_id, student_id, limit, offset],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut entries = Vec::with_capacity(raw.len());
    for (id, content, changed_at, note) in raw {
        let (content, content_damaged) = decrypt_or_damaged(Some(content), key);
        // note도 v2부터 암호화 대상이다. content만 풀고 note를 그대로 두면 화면에 암호문이 그대로 찍힌다.
        let (note, note_damaged) = decrypt_or_damaged(note, key);
        entries.push(HistoryEntry { id, content, content_damaged, changed_at, note, note_damaged });
    }
    Ok(entries)
}

#[tauri::command]
pub fn get_record_history(
    activity_id: i64,
    student_id: i64,
    limit: i64,
    offset: i64,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<Vec<HistoryEntry>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    get_record_history_impl(conn, activity_id, student_id, limit, offset, key)
}

/// 암호화 파일에서 기록의 현재 내용을 히스토리에 남기되, 가장 최근 히스토리와
/// **평문이 같으면** 남기지 않는다. 삽입한 행 수(0 또는 1)를 돌려준다.
///
/// 평문 파일은 SQL의 `h.content = r.content`로 충분하지만, 암호문은 매번 다른
/// nonce로 만들어져 같은 평문이라도 저장된 값이 다르다(같은 내용 재저장, 재가져오기,
/// 암호화 전환·비밀번호 변경의 일괄 재암호화). 그래서 복호화해서 비교한다.
/// `stored_note`는 이미 암호화된 값이다.
pub(crate) fn insert_history_if_changed_encrypted(
    conn: &Connection,
    record_id: i64,
    current_raw: &str,
    stored_note: Option<&str>,
    key: [u8; 32],
) -> Result<usize, String> {
    let latest: Option<String> = conn
        .query_row(
            "SELECT content FROM ActivityRecordHistory
             WHERE activity_record_id = ?1
             ORDER BY id DESC LIMIT 1",
            rusqlite::params![record_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;

    if let Some(latest) = latest {
        // 한쪽이라도 풀리지 않으면(손상된 암호문) 같은지 판정할 수 없다. 그 칸 하나로 스냅샷 전체를
        // 실패시키지 않고(#36) "바뀐 것"으로 보아 암호문 그대로 기록한다. 값을 복사할 뿐이라 잃는 것이
        // 없고, 같은 내용이 한 행 더 생길 수 있을 뿐이다. 따로 알리지 않는다 — 손상된 칸은 기록 화면
        // 조회에서 이미 오류로 드러나고, 스냅샷마다 같은 경고를 띄워도 사용자가 할 수 있는 일이 없다.
        let same = latest == current_raw
            || matches!(
                (maybe_decrypt(latest, Some(key)), maybe_decrypt(current_raw.to_string(), Some(key))),
                (Ok(a), Ok(b)) if a == b
            );
        if same {
            return Ok(0);
        }
    }

    conn.execute(
        "INSERT INTO ActivityRecordHistory (activity_record_id, content, changed_at, note)
         SELECT id, content, updated_at, ?2 FROM ActivityRecord WHERE id = ?1",
        rusqlite::params![record_id, stored_note],
    )
    .map_err(|e| e.to_string())
}

/// `insert_history_if_changed_encrypted`를 (활동, 학생) 셀 단위로 부른다.
/// 기록이 아직 없으면 남길 것도 없으므로 0이다.
fn insert_cell_history_if_changed_encrypted(
    conn: &Connection,
    activity_id: i64,
    student_id: i64,
    stored_note: Option<&str>,
    key: [u8; 32],
) -> Result<usize, String> {
    let record: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, content FROM ActivityRecord WHERE activity_id = ?1 AND student_id = ?2",
            rusqlite::params![activity_id, student_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;

    match record {
        None => Ok(0),
        Some((record_id, content)) => {
            insert_history_if_changed_encrypted(conn, record_id, &content, stored_note, key)
        }
    }
}

/// 히스토리에 현재 내용을 남긴다. `note`는 평문으로 받아 저장 직전에 암호화한다.
///
/// 호출부가 넘기는 note는 사용자가 직접 타이핑한 메모이거나 앱이 붙이는 고정 문자열
/// ("가져오기 전" 등)이다. 둘을 구분하지 않고 전부 암호화한다 — 한 컬럼에 평문과
/// 암호문이 섞이면 decrypt_all_data가 실패해 암호화 해제가 막힌다(crypto.rs 참고).
pub fn save_snapshot_internal(
    conn: &Connection,
    activity_id: i64,
    student_id: i64,
    note: Option<&str>,
    key: Option<[u8; 32]>,
) -> Result<(), String> {
    let stored_note = note.map(|n| maybe_encrypt(n, key)).transpose()?;

    let inserted = match key {
        None => conn
            .execute(
                "INSERT INTO ActivityRecordHistory (activity_record_id, content, changed_at, note)
                 SELECT r.id, r.content, r.updated_at, ?3
                 FROM ActivityRecord r
                 WHERE r.activity_id = ?1 AND r.student_id = ?2
                   AND NOT EXISTS (
                       SELECT 1 FROM ActivityRecordHistory h
                       WHERE h.id = (SELECT MAX(h2.id) FROM ActivityRecordHistory h2
                                     WHERE h2.activity_record_id = r.id)
                         AND h.content = r.content
                   )",
                rusqlite::params![activity_id, student_id, stored_note],
            )
            .map_err(|e| e.to_string())?,
        Some(k) => {
            insert_cell_history_if_changed_encrypted(conn, activity_id, student_id, stored_note.as_deref(), k)?
        }
    };

    // **의도된 동작이다(CLAUDE.md).** 내용이 그대로면 같은 내용의 행을 또 쌓지 않고,
    // 가장 최근 행의 note만 이번 작업 이름으로 갱신한다. note는 "이 상태가 마지막으로
    // 어떤 작업 직전에 보존됐는가"를 가리키므로 최신 작업 이름이 맞다. 그 행의 note가
    // 사용자가 직접 쓴 메모였다면 덮인다 — 감사에서 "메모 손실"로 반복 보고되는
    // 지점이지만 바꾸지 말 것. 직접 편집한 메모도 보호하지 않는다(#62에서 확정).
    if inserted == 0 {
        // 트랜잭션 없이 이어 쓰는 경로가 있다(`save_history_snapshot`).
        crate::db::release_journal(conn)?;
        conn.execute(
            "UPDATE ActivityRecordHistory SET note = COALESCE(?3, note)
             WHERE id = (
                 SELECT MAX(h.id) FROM ActivityRecordHistory h
                 JOIN ActivityRecord r ON r.id = h.activity_record_id
                 WHERE r.activity_id = ?1 AND r.student_id = ?2
             )",
            rusqlite::params![activity_id, student_id, stored_note],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn save_history_snapshot(
    activity_id: i64,
    student_id: i64,
    note: Option<String>,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<(), String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    save_snapshot_internal(conn, activity_id, student_id, note.as_deref(), key)
}

/// 히스토리 한 행의 메모(`note`)만 고친다. `content`와 `changed_at`은 그대로 둔다 —
/// 복원이 `changed_at`으로 시점을 가르므로 메모를 고친다고 그 행의 시점이 움직이면 안 된다.
/// `note`는 평문으로 받아 저장 직전에 암호화한다. `None`이면 메모를 지운다(NULL).
pub fn update_history_note_impl(
    conn: &Connection,
    history_id: i64,
    note: Option<String>,
    key: Option<[u8; 32]>,
) -> Result<(), String> {
    let stored_note = note.as_deref().map(|n| maybe_encrypt(n, key)).transpose()?;
    let rows = conn
        .execute(
            "UPDATE ActivityRecordHistory SET note = ?1 WHERE id = ?2",
            rusqlite::params![stored_note, history_id],
        )
        .map_err(|e| e.to_string())?;
    if rows == 0 {
        return Err(format!("히스토리를 찾을 수 없습니다. id={history_id}"));
    }
    Ok(())
}

#[tauri::command]
pub fn update_history_note(
    history_id: i64,
    note: Option<String>,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<(), String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    update_history_note_impl(conn, history_id, note, key)
}

// ── 가져오기 판정 (docs/plans/roster-service.md) ─────────────────
//
// 미리보기와 적용이 **같은 판정**을 쓴다. 순서는 ① 학생 단위로 이름을 정한다(이름이 빈 행은 같은 학생의
// 이름 있는 행에 흡수) → ② 같은 학생·같은 활동의 중복(같은 내용은 하나, 다른 내용은 오류)
// → ③ 이름이 끝내 없는 새 학생. 이름 없이 새 학생을 만들지 않는다.

type StudentKey = (i64, i64, i64);

fn identity_label((g, c, n): StudentKey) -> String {
    format!("{g}학년 {c}반 {n}번")
}

/// '(3행, 7행)'. 행 번호가 없으면(테스트·옛 호출) 빈 문자열.
fn rows_label(rows: &[i64]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let list = rows.iter().map(|r| format!("{r}행")).collect::<Vec<_>>().join(", ");
    format!("({list})")
}

fn sorted_rows(rows: impl IntoIterator<Item = i64>) -> Vec<i64> {
    let mut v: Vec<i64> = rows.into_iter().collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// 중복 판정용 활동 키. 새 활동(id 0)은 모두 id가 같으므로 이름으로 가른다 — id만 보면
/// 같은 학생의 서로 다른 새 활동이 거짓 충돌이 된다.
fn activity_key(r: &ImportRecordInput) -> Result<String, String> {
    if r.activity_id > 0 {
        return Ok(format!("id:{}", r.activity_id));
    }
    match r.activity_name.as_deref().map(str::trim) {
        Some(n) if !n.is_empty() => Ok(format!("new:{n}")),
        _ => Err("새로 만들 활동의 이름이 비어 있습니다. 활동 매칭을 확인한 뒤 다시 시도하세요.".to_string()),
    }
}

/// 새 활동(id 0)의 이름 키. **새 이름은 이 함수 하나로만 정규화한다** — 미리보기 판정, 적용의 이름 모으기·
/// 만들기·찾기가 모두 이것을 쓴다. 한 곳이라도 트림하지 않으면 ' 축제'가 맵에서 빠진다.
fn new_activity_name(r: &ImportRecordInput) -> String {
    r.activity_name.as_deref().map(str::trim).unwrap_or_default().to_string()
}

/// 오류 문구에 보일 활동 이름. 기존 활동은 DB의 이름, 새 활동은 보낸 이름.
fn activity_display_name(conn: &Connection, r: &ImportRecordInput) -> Result<String, String> {
    if r.activity_id > 0 {
        let name: Option<String> = conn
            .query_row("SELECT name FROM Activity WHERE id = ?1", [r.activity_id], |row| row.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(n) = name {
            return Ok(n);
        }
    }
    Ok(r.activity_name.as_deref().map(str::trim).unwrap_or_default().to_string())
}

fn trimmed_name(n: Option<&str>) -> Option<&str> {
    n.map(str::trim).filter(|s| !s.is_empty())
}

/// 가져오기 판정의 실패. `Rejected`는 파일 내용이 가져오기 규칙에 걸린 것(사용자가 파일을 고쳐야 한다),
/// `Failed`는 DB 읽기 같은 작업 자체의 실패다. 미리보기 화면이 둘을 다른 문구로 보인다.
/// 프론트에는 `{kind: 'rejected' | 'failed', message}`로 간다.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "message", rename_all = "lowercase")]
pub enum ImportError {
    Rejected(String),
    Failed(String),
}

impl From<String> for ImportError {
    fn from(message: String) -> Self {
        ImportError::Failed(message)
    }
}

impl From<ImportError> for String {
    fn from(e: ImportError) -> Self {
        match e {
            ImportError::Rejected(m) | ImportError::Failed(m) => m,
        }
    }
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::Rejected(m) | ImportError::Failed(m) => f.write_str(m),
        }
    }
}

struct ImportJudgement {
    /// 기록에 나온 학생(처음 나온 순서)
    order: Vec<StudentKey>,
    /// DB에 있는 학생: id와 복호화한 이름
    existing: HashMap<StudentKey, (i64, String)>,
    /// 파일에서 정한 이름(trim). 저장된 이름이 있는 기존 학생은 파일의 이름을 쓰지 않으므로 넣지 않는다.
    file_names: HashMap<StudentKey, String>,
    /// 새 학생인데 파일 어디에도 이름이 없는 학생
    excluded: Vec<ImportExcludedStudent>,
}

fn judge_import(
    conn: &Connection,
    records: &[ImportRecordInput],
    names: &[ImportStudentName],
    key: Option<[u8; 32]>,
) -> Result<ImportJudgement, ImportError> {
    let mut order: Vec<StudentKey> = Vec::new();
    let mut existing: HashMap<StudentKey, (i64, String)> = HashMap::new();
    let mut record_rows: HashMap<StudentKey, Vec<i64>> = HashMap::new();
    for r in records {
        // 미리보기 단계에서 걸러야 사용자가 적용 직전이 아니라 지금 알 수 있다.
        validate_student_identity(r.grade, r.class_num, r.number).map_err(ImportError::Rejected)?;
        let k = (r.grade, r.class_num, r.number);
        record_rows.entry(k).or_default().extend(r.rows.iter().copied());
        if order.contains(&k) {
            continue;
        }
        order.push(k);
        let found: Option<(i64, String)> = conn
            .query_row(
                "SELECT id, name FROM Student WHERE grade=?1 AND class_num=?2 AND number=?3",
                rusqlite::params![r.grade, r.class_num, r.number],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((id, enc_name)) = found {
            existing.insert(k, (id, maybe_decrypt(enc_name, key)?));
        }
    }

    // ① 이름: 기록의 이름 ∪ names. 학생마다 서로 다른 비지 않은 이름과 그 행 번호를 모은다.
    let mut seen_names: HashMap<StudentKey, Vec<(String, Vec<i64>)>> = HashMap::new();
    let mut add_name = |k: StudentKey, name: &str, rows: &[i64]| {
        let list = seen_names.entry(k).or_default();
        match list.iter_mut().find(|(n, _)| n == name) {
            Some((_, rs)) => rs.extend_from_slice(rows),
            None => list.push((name.to_string(), rows.to_vec())),
        }
    };
    for r in records {
        if let Some(n) = trimmed_name(r.name.as_deref()) {
            add_name((r.grade, r.class_num, r.number), n, &r.rows);
        }
    }
    for n in names {
        if let Some(name) = trimmed_name(Some(&n.name)) {
            add_name((n.grade, n.class_num, n.number), name, &[n.row]);
        }
    }

    let mut file_names: HashMap<StudentKey, String> = HashMap::new();
    let mut name_conflicts: Vec<String> = Vec::new();
    let mut excluded: Vec<ImportExcludedStudent> = Vec::new();
    for &k in &order {
        // 저장된 이름이 있는 기존 학생은 파일의 이름을 쓰지 않는다(달라도 오류가 아니다).
        if existing.get(&k).is_some_and(|(_, n)| !n.trim().is_empty()) {
            continue;
        }
        let list = seen_names.get(&k).map(Vec::as_slice).unwrap_or_default();
        match list {
            [] => {
                if !existing.contains_key(&k) {
                    excluded.push(ImportExcludedStudent {
                        grade: k.0,
                        class_num: k.1,
                        number: k.2,
                        rows: sorted_rows(record_rows.remove(&k).unwrap_or_default()),
                        reason: ImportExcludeReason::NewStudentNameEmpty,
                    });
                }
            }
            [(n, _)] => {
                file_names.insert(k, n.clone());
            }
            many => {
                let rows = sorted_rows(many.iter().flat_map(|(_, rs)| rs.iter().copied()));
                name_conflicts.push(format!("{}{}", identity_label(k), rows_label(&rows)));
            }
        }
    }

    // ② 같은 학생·같은 활동: 내용(trim)이 같으면 하나, 다르면 오류.
    let mut groups: Vec<((StudentKey, String), Vec<usize>)> = Vec::new();
    for (i, r) in records.iter().enumerate() {
        let gk = ((r.grade, r.class_num, r.number), activity_key(r).map_err(ImportError::Rejected)?);
        match groups.iter_mut().find(|(k, _)| *k == gk) {
            Some((_, idx)) => idx.push(i),
            None => groups.push((gk, vec![i])),
        }
    }
    let mut dup_conflicts: Vec<String> = Vec::new();
    for ((sk, _), idx) in &groups {
        let first = records[idx[0]].content.trim();
        if idx.iter().all(|&i| records[i].content.trim() == first) {
            continue;
        }
        let rows = sorted_rows(idx.iter().flat_map(|&i| records[i].rows.iter().copied()));
        let act = activity_display_name(conn, &records[idx[0]])?;
        dup_conflicts.push(format!("{} · {}{}", identity_label(*sk), act, rows_label(&rows)));
    }

    let mut errors: Vec<String> = Vec::new();
    if !dup_conflicts.is_empty() {
        errors.push(format!(
            "파일 안에 같은 학생·같은 활동의 내용이 서로 다른 행이 있습니다: {}. 한 줄만 남기고 다시 시도해주세요.",
            dup_conflicts.join(", ")
        ));
    }
    if !name_conflicts.is_empty() {
        errors.push(format!(
            "파일 안에 같은 학생의 이름이 서로 다른 행이 있습니다: {}. 이름을 하나로 맞춘 뒤 다시 시도해주세요.",
            name_conflicts.join(", ")
        ));
    }
    if !errors.is_empty() {
        return Err(ImportError::Rejected(errors.join("\n")));
    }

    Ok(ImportJudgement { order, existing, file_names, excluded })
}

pub fn bulk_import_records_impl(
    conn: &Connection,
    records: &[ImportRecordInput],
    names: &[ImportStudentName],
    key: Option<[u8; 32]>,
) -> Result<BulkImportResult, String> {
    let mut students_created: i64 = 0;
    let mut students_updated: i64 = 0;
    let mut records_saved: i64 = 0;

    // 새 활동은 id 0 + 이름으로 받아, 판정 뒤 이 트랜잭션 안에서 만든다(아래). 음수 id는 잘못된 값이다.
    if let Some(r) = records.iter().find(|r| r.activity_id < 0) {
        return Err(format!(
            "활동이 정해지지 않은 기록이 있습니다: {}. 활동 매칭을 확인한 뒤 다시 시도하세요.",
            identity_label((r.grade, r.class_num, r.number))
        ));
    }

    // 쓰기 전에 미리보기와 같은 판정으로 방어 검사를 한다. 걸리면 아무것도 쓰지 않는다.
    let judged = judge_import(conn, records, names, key).map_err(String::from)?;
    if !judged.excluded.is_empty() {
        let list = judged
            .excluded
            .iter()
            .map(|e| format!("{}{}", identity_label((e.grade, e.class_num, e.number)), rows_label(&e.rows)))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(format!(
            "이름이 없는 새 학생이 있습니다: {list}. 이름을 채운 뒤 다시 시도해주세요."
        ));
    }

    // 새 활동을 만든다. 같은 트랜잭션이라 뒤의 저장이 실패하면 함께 되돌아간다 — 예전에는 활동을 따로 만든 뒤
    // 저장해, 실패하면 빈 활동이 남았다(2026-12-27 소유자 결정: 가져오기는 실패하면 전부 되돌아가야 한다).
    let mut new_names: Vec<String> = Vec::new();
    for r in records.iter().filter(|r| r.activity_id == 0) {
        let n = new_activity_name(r);
        if !new_names.contains(&n) {
            new_names.push(n);
        }
    }
    let new_ids = create_new_activities(conn, &new_names)?;
    let activity_id_of = |r: &ImportRecordInput| -> Result<i64, String> {
        if r.activity_id > 0 {
            return Ok(r.activity_id);
        }
        new_ids
            .get(&new_activity_name(r))
            .copied()
            .ok_or_else(|| "가져오기 판정 오류: 새 활동을 찾지 못했습니다.".to_string())
    };

    let mut student_ids: HashMap<StudentKey, i64> = HashMap::new();
    for &k in &judged.order {
        let id = match judged.existing.get(&k) {
            Some((id, stored)) => {
                // 저장된 이름이 비어 있으면 파일의 이름으로 채운다.
                if stored.trim().is_empty() {
                    if let Some(n) = judged.file_names.get(&k) {
                        let stored_name = maybe_encrypt(n, key)?;
                        conn.execute(
                            "UPDATE Student SET name = ?1 WHERE id = ?2",
                            rusqlite::params![stored_name, id],
                        )
                        .map_err(|e| e.to_string())?;
                        students_updated += 1;
                    }
                }
                *id
            }
            None => {
                let name = judged
                    .file_names
                    .get(&k)
                    .ok_or_else(|| format!("이름이 없는 새 학생이 있습니다: {}", identity_label(k)))?;
                let stored_name = maybe_encrypt(name, key)?;
                conn.execute(
                    "INSERT INTO Student (grade, class_num, number, name) VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![k.0, k.1, k.2, stored_name],
                )
                .map_err(|e| {
                    constraint_err(&e, &format!("이미 같은 학번의 학생이 있습니다: {}", identity_label(k)))
                })?;
                students_created += 1;
                conn.last_insert_rowid()
            }
        };
        student_ids.insert(k, id);
    }

    // 같은 학생·같은 활동의 같은 내용은 하나로 저장한다(판정이 내용이 같음을 보장한다).
    let mut written: Vec<(StudentKey, i64)> = Vec::new();
    for r in records.iter() {
        let sk = (r.grade, r.class_num, r.number);
        let activity_id = activity_id_of(r)?;
        if written.contains(&(sk, activity_id)) {
            continue;
        }
        written.push((sk, activity_id));
        let &student_id = student_ids
            .get(&sk)
            .ok_or_else(|| "가져오기 판정 오류: 학생을 찾지 못했습니다.".to_string())?;
        // 공백뿐인 칸은 빈 기록으로 저장하고, 히스토리 조건도 같은 값으로 본다.
        let content = blank_to_empty(&r.content);
        let stored_content = maybe_encrypt(content, key)?;

        // 덮어쓰기 **전에** 기존 내용을 히스토리에 남긴다.
        // apply_replace·bulk_quick_replace는 이미 그렇게 하는데 가져오기만 빠져 있었다.
        // 셀 편집은 히스토리를 만들지 않는 설계(CLAUDE.md)이므로, 손으로 고친 뒤
        // 재가져오기를 하면 그 내용이 복구 수단 없이 사라졌다.
        // 해당 기록이 아직 없으면 남길 것도 없으므로 no-op이 된다.
        save_snapshot_internal(conn, activity_id, student_id, Some("가져오기 전"), key)?;

        conn.execute(
            "INSERT INTO ActivityRecord (activity_id, student_id, content, updated_at)
             VALUES (?1, ?2, ?3, datetime('now'))
             ON CONFLICT(activity_id, student_id) DO UPDATE SET
               content = excluded.content,
               updated_at = excluded.updated_at",
            rusqlite::params![activity_id, student_id, stored_content],
        )
        .map_err(|e| constraint_err(&e, "이미 같은 기록이 있습니다."))?;

        if !content.is_empty() {
            // note를 SQL 리터럴로 박아두면 암호화를 거치지 않는다. 바인딩해서 넘긴다.
            let import_note = maybe_encrypt("import", key)?;
            match key {
                None => {
                    conn.execute(
                        "INSERT INTO ActivityRecordHistory (activity_record_id, content, changed_at, note)
                         SELECT r.id, r.content, r.updated_at, ?3
                         FROM ActivityRecord r
                         WHERE r.activity_id = ?1 AND r.student_id = ?2
                           AND NOT EXISTS (
                               SELECT 1 FROM ActivityRecordHistory h
                               WHERE h.id = (SELECT MAX(h2.id) FROM ActivityRecordHistory h2
                                             WHERE h2.activity_record_id = r.id)
                                 AND h.content = r.content
                           )",
                        rusqlite::params![activity_id, student_id, import_note],
                    )
                    .map_err(|e| e.to_string())?;
                }
                Some(k) => {
                    insert_cell_history_if_changed_encrypted(
                        conn,
                        activity_id,
                        student_id,
                        Some(import_note.as_str()),
                        k,
                    )?;
                }
            }
        }
        records_saved += 1;
    }

    Ok(BulkImportResult {
        students_created,
        students_updated,
        records_saved,
    })
}

#[tauri::command]
pub fn bulk_import_records(
    records: Vec<ImportRecordInput>,
    names: Vec<ImportStudentName>,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<BulkImportResult, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;

    with_transaction(conn, |conn| bulk_import_records_impl(conn, &records, &names, key))
}

/// 가져오기 미리보기. `items`는 **보낸 순서 그대로, 제외되지 않은 기록 하나당 한 항목**이고
/// `input_index`가 보낸 기록의 위치다(합치지 않는다 — 프론트가 이미 합쳐 보낸다).
/// 새 활동(id 0 + `activity_name`)도 받는다. 새 학생인데 이름이 없으면 그 학생의 기록을 모두
/// `items`에서 빼고 `excluded`로 돌려준다.
pub fn preview_import_records_impl(
    conn: &Connection,
    records: &[ImportRecordInput],
    names: &[ImportStudentName],
    key: Option<[u8; 32]>,
) -> Result<PreviewImportResult, ImportError> {
    let judged = judge_import(conn, records, names, key)?;
    let excluded_keys: Vec<StudentKey> = judged
        .excluded
        .iter()
        .map(|e| (e.grade, e.class_num, e.number))
        .collect();

    let mut items = Vec::new();
    let mut activity_cache: HashMap<i64, String> = HashMap::new();
    // 새로 만들 활동 이름(트림, 처음 나온 순서). 제외된 학생의 기록은 빼고 모은다 — 화면은 넣을 기록이
    // 있는 새 활동만 만든다.
    let mut new_names: Vec<String> = Vec::new();

    for (input_index, r) in records.iter().enumerate() {
        let sk = (r.grade, r.class_num, r.number);
        if excluded_keys.contains(&sk) {
            continue;
        }
        let activity_name = if r.activity_id == 0 {
            // judge_import(activity_key)가 이름이 비지 않았음을 이미 확인했다.
            let n = new_activity_name(r);
            if !new_names.contains(&n) {
                new_names.push(n.clone());
            }
            n
        } else if let Some(name) = activity_cache.get(&r.activity_id) {
            name.clone()
        } else {
            let name: Option<String> = conn
                .query_row(
                    "SELECT name FROM Activity WHERE id = ?1",
                    rusqlite::params![r.activity_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            // 이름을 지어 내 보여 주면 미리보기는 통과하고 적용에서 FK로 실패한다.
            // 미리보기와 적용이 어긋나면 안 되므로 여기서 오류로 알린다.
            let name = name.ok_or_else(|| {
                format!(
                    "가져올 활동을 찾을 수 없습니다(이미 삭제되었을 수 있습니다). 활동 목록을 새로 고친 뒤 다시 시도하세요. id={}",
                    r.activity_id
                )
            })?;
            activity_cache.insert(r.activity_id, name.clone());
            name
        };

        // 보일 이름: 저장된 이름이 있으면 그것, 없으면 파일에서 정한 이름(적용 때 저장될 값).
        let file_name = judged.file_names.get(&sk).cloned().unwrap_or_default();
        let (student_name, existing_content) = match judged.existing.get(&sk) {
            Some((student_id, name)) => {
                let content: Option<String> = if r.activity_id > 0 {
                    conn.query_row(
                        "SELECT content FROM ActivityRecord WHERE activity_id=?1 AND student_id=?2",
                        rusqlite::params![r.activity_id, student_id],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|e| e.to_string())?
                } else {
                    None
                };
                // 공백뿐인 기존 기록은 빈 칸이다 — 빈 칸을 가져올 때 '변경'으로 뜨지 않게.
                let plain_content = match content {
                    Some(c) => blank_to_empty(&maybe_decrypt(c, key)?).to_string(),
                    None => String::new(),
                };
                let shown = if name.trim().is_empty() { file_name } else { name.clone() };
                (shown, plain_content)
            }
            None => (file_name, String::new()),
        };

        items.push(PreviewImportItem {
            grade: r.grade,
            class_num: r.class_num,
            number: r.number,
            student_name,
            activity_id: r.activity_id,
            activity_name,
            // 적용 때 저장될 값과 같게(bulk_import_records_impl).
            new_content: blank_to_empty(&r.content).to_string(),
            existing_content,
            input_index,
        });
    }

    reject_new_activity_name_collisions(conn, &new_names)?;

    Ok(PreviewImportResult { items, excluded: judged.excluded })
}

/// 새로 만들 활동 이름이 기존 활동과 글자까지 같으면 거부한다.
///
/// 같은 이름을 '새로 만들기'로 보내면 미리보기는 기존 기록을 읽지 않아 그 칸을 '새 기록'으로 보이고,
/// 적용은 기존 기록을 비교 없이 덮어썼다(2026-12-27 재감사). 판정은 이름 기준이다(그 활동에 기록이
/// 있든 없든). 겹친 이름을 모두 알린다. 적용은 `create_new_activities`가 같은 판정을 다시 한다.
fn reject_new_activity_name_collisions(conn: &Connection, new_names: &[String]) -> Result<(), ImportError> {
    let taken = taken_activity_names(conn, new_names)?;
    if taken.is_empty() {
        return Ok(());
    }
    Err(ImportError::Rejected(taken_activity_names_message(&taken)))
}

#[tauri::command]
pub fn preview_import_records(
    records: Vec<ImportRecordInput>,
    names: Vec<ImportStudentName>,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<PreviewImportResult, ImportError> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    preview_import_records_impl(conn, &records, &names, key)
}

pub fn get_activity_records_impl(
    conn: &Connection,
    activity_id: i64,
    key: Option<[u8; 32]>,
) -> Result<Vec<ActivityRecordItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT s.id, s.grade, s.class_num, s.number, s.name, ar.content
             FROM ActivityRecord ar
             JOIN Student s ON s.id = ar.student_id
             WHERE ar.activity_id = ?1
               AND ar.content != ''
             ORDER BY s.grade, s.class_num, s.number",
        )
        .map_err(|e| e.to_string())?;

    let raw = stmt
        .query_map(rusqlite::params![activity_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut items = Vec::with_capacity(raw.len());
    for (student_id, grade, class_num, number, name, content) in raw {
        // 공백뿐인 기록은 빈 기록이다. 암호문은 SQL로 거를 수 없어 복호화한 뒤 거른다.
        let content = maybe_decrypt(content, key)?;
        if is_blank(&content) {
            continue;
        }
        items.push(ActivityRecordItem {
            student_id,
            grade,
            class_num,
            number,
            student_name: maybe_decrypt(name, key)?,
            content,
        });
    }
    Ok(items)
}

#[tauri::command]
pub fn get_activity_records(
    activity_id: i64,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<Vec<ActivityRecordItem>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    get_activity_records_impl(conn, activity_id, key)
}

/// 학생 한 명이 속한 모든 영역과, 각 영역의 모든 활동 기록(#78).
///
/// 영역·활동 순서는 기록 화면(`get_area_grid_impl`, `get_areas`)과 같은 이름순(`text::sort_by_name`)이다.
/// 기록이 없는 활동도 빈 내용으로 넣는다 — 미작성이 보여야 하는 화면이다.
///
/// `unassigned`: 앱의 기록 단위는 `ActivityRecord`이므로, 활동이 "학생이 속한 어떤
/// 영역에도 들어 있지 않은" 기록(영역에 배정되지 않았거나 학생이 속하지 않은 영역의 활동)도 보여야 한다.
/// 비어 있는지는 복호화한 뒤 Rust에서 판정한다(SQL에서 보면 암호문을 보게 된다).
pub fn get_student_overview_impl(
    conn: &Connection,
    student_id: i64,
    key: Option<[u8; 32]>,
) -> Result<StudentOverview, String> {
    let exists: bool = conn
        .query_row("SELECT EXISTS(SELECT 1 FROM Student WHERE id = ?1)", [student_id], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if !exists {
        return Err("학생을 찾을 수 없습니다.".to_string());
    }

    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.name, a.byte_limit, act.id, act.name, ar.content
             FROM AreaStudent as_
             JOIN Area a ON a.id = as_.area_id
             LEFT JOIN AreaActivity aa ON aa.area_id = a.id
             LEFT JOIN Activity act ON act.id = aa.activity_id
             LEFT JOIN ActivityRecord ar ON ar.activity_id = act.id AND ar.student_id = as_.student_id
             WHERE as_.student_id = ?1
             ORDER BY a.id ASC",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([student_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut areas: Vec<OverviewArea> = Vec::new();
    for (area_id, area_name, byte_limit, act_id, act_name, content) in rows {
        if areas.last().map(|a| a.id) != Some(area_id) {
            areas.push(OverviewArea { id: area_id, name: area_name, byte_limit, activities: Vec::new() });
        }
        if let (Some(id), Some(name)) = (act_id, act_name) {
            let content = match content {
                Some(c) => maybe_decrypt(c, key)?,
                None => String::new(),
            };
            areas.last_mut().expect("방금 넣은 영역").activities.push(OverviewActivity { id, name, content });
        }
    }
    sort_by_name(&mut areas, |a| (a.name.as_str(), a.id));
    for area in &mut areas {
        sort_by_name(&mut area.activities, |a| (a.name.as_str(), a.id));
    }

    let mut stmt = conn
        .prepare(
            "SELECT act.id, act.name, ar.content
             FROM ActivityRecord ar
             JOIN Activity act ON act.id = ar.activity_id
             WHERE ar.student_id = ?1
               AND NOT EXISTS (
                   SELECT 1 FROM AreaActivity aa
                   JOIN AreaStudent s ON s.area_id = aa.area_id AND s.student_id = ar.student_id
                   WHERE aa.activity_id = ar.activity_id)",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([student_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let mut unassigned: Vec<OverviewActivity> = Vec::new();
    for (id, name, content) in rows {
        let content = maybe_decrypt(content, key)?;
        if is_blank(&content) {
            continue;
        }
        unassigned.push(OverviewActivity { id, name, content });
    }
    sort_by_name(&mut unassigned, |a| (a.name.as_str(), a.id));

    Ok(StudentOverview { student_id, areas, unassigned })
}

#[tauri::command]
pub fn get_student_overview(
    student_id: i64,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<StudentOverview, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    get_student_overview_impl(conn, student_id, key)
}

pub fn bulk_quick_replace_impl(
    conn: &Connection,
    area_id: i64,
    search_text: &str,
    replace_with: &str,
    key: Option<[u8; 32]>,
) -> Result<i64, String> {
    let mut stmt = conn
        .prepare(
            "SELECT r.activity_id, r.student_id, r.content
             FROM ActivityRecord r
             JOIN AreaActivity  aa  ON aa.activity_id  = r.activity_id
             JOIN AreaStudent   as_ ON as_.student_id  = r.student_id
                                   AND as_.area_id     = aa.area_id
             WHERE aa.area_id = ?1",
        )
        .map_err(|e| e.to_string())?;

    let rows: Vec<(i64, i64, String)> = stmt
        .query_map(rusqlite::params![area_id], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut changed = 0i64;
    for (activity_id, student_id, raw_content) in rows {
        let content = maybe_decrypt(raw_content, key)?;
        if content.contains(search_text) {
            save_snapshot_internal(conn, activity_id, student_id, Some("빠른 텍스트 교체"), key)?;
            let new_content = content.replace(search_text, replace_with);
            upsert_record_impl(conn, activity_id, student_id, &new_content, key)?;
            changed += 1;
        }
    }
    Ok(changed)
}

#[tauri::command]
pub fn bulk_quick_replace(
    area_id: i64,
    search_text: String,
    replace_with: String,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<i64, String> {
    if search_text.trim().is_empty() {
        return Err("찾을 텍스트가 비어 있습니다.".to_string());
    }
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;

    with_transaction(conn, |conn| {
        bulk_quick_replace_impl(conn, area_id, &search_text, &replace_with, key)
    })
}
