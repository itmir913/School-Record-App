use crate::commands::config::{get_config_impl, set_config_impl};
use crate::commands::crypto::resolve_data_key;
use crate::commands::record::insert_history_if_changed_encrypted;
use crate::crypto::{decrypt_or_damaged, maybe_decrypt, maybe_encrypt};
use crate::db::with_transaction;
use crate::state::{CryptoStateHandle, DbState};
use crate::types::SnapshotItem;
use rusqlite::Connection;
use tauri::State;

/// 스냅샷이 만들어진 시점의 히스토리 경계(그때까지의 `ActivityRecordHistory.id` 최댓값)를
/// 담는 `APP_CONFIGS` 키. 스키마 변경 없이 키-값 테이블을 쓴다(`record_col_width:{area_id}`와 같은 방식).
///
/// 근거: `ActivityRecordHistory.id`는 AUTOINCREMENT라 단조 증가하고 재사용되지 않으며,
/// `create_snapshot_impl`은 한 트랜잭션에서 히스토리를 기록한 **뒤에** 이 경계를 적는다.
/// 따라서 "스냅샷 시점의 상태"는 기록마다 이 경계 이하의 가장 최신 히스토리다.
/// 시각(`changed_at`)으로 거르면 초 단위 해상도 때문에 같은 초에 일어난 이후 변경이 섞인다.
/// 암호화 재작성은 UPDATE라 id가 보존되고, 복원은 히스토리를 쓰지 않으며, 스냅샷을 지우는 경로는 없다.
fn history_upto_key(snapshot_id: i64) -> String {
    format!("snapshot_history_upto:{snapshot_id}")
}

/// `memo`는 평문으로 받는다. 저장은 암호화해서 하고, 반환하는 SnapshotItem에는
/// 평문을 그대로 담는다 — 프론트엔드가 이 값을 목록에 바로 꽂기 때문이다.
pub fn create_snapshot_impl(
    conn: &mut Connection,
    memo: Option<String>,
    key: Option<[u8; 32]>,
) -> Result<SnapshotItem, String> {
    let stored_memo = memo.as_deref().map(|m| maybe_encrypt(m, key)).transpose()?;

    with_transaction(conn, |conn| {
        match key {
            None => {
                conn.execute(
                    "INSERT INTO ActivityRecordHistory (activity_record_id, content, changed_at, note)
                     SELECT r.id, r.content, r.updated_at, NULL
                     FROM ActivityRecord r
                     WHERE NOT EXISTS (
                         SELECT 1 FROM ActivityRecordHistory h
                         WHERE h.id = (SELECT MAX(h2.id) FROM ActivityRecordHistory h2
                                       WHERE h2.activity_record_id = r.id)
                           AND h.content = r.content
                     )",
                    [],
                )
                .map_err(|e| e.to_string())?;
            }
            // 암호문은 nonce가 매번 달라 SQL로는 같은 내용을 가려내지 못한다.
            // 기록마다 복호화해서 비교한다(insert_history_if_changed_encrypted 참고).
            Some(k) => {
                let records: Vec<(i64, String)> = {
                    let mut stmt = conn
                        .prepare("SELECT id, content FROM ActivityRecord")
                        .map_err(|e| e.to_string())?;
                    let rows = stmt
                        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                        .map_err(|e| e.to_string())?
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|e| e.to_string())?;
                    rows
                };
                for (record_id, content) in records {
                    insert_history_if_changed_encrypted(conn, record_id, &content, None, k)?;
                }
            }
        }

        conn.execute(
            "INSERT INTO Snapshot (memo) VALUES (?1)",
            rusqlite::params![stored_memo],
        )
        .map_err(|e| e.to_string())?;

        let snapshot_id = conn.last_insert_rowid();

        // 경계 기록은 Snapshot INSERT와 같은 트랜잭션이다. 실패하면 스냅샷째 되돌아가므로,
        // 경계 없는 (시각 기준으로만 복원되는) 새 스냅샷이 생기지 않는다.
        let upto: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(id), 0) FROM ActivityRecordHistory",
                [],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        set_config_impl(conn, &history_upto_key(snapshot_id), &upto.to_string())?;

        let created_at: String = conn
            .query_row(
                "SELECT created_at FROM Snapshot WHERE id = ?1",
                rusqlite::params![snapshot_id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;

        Ok(SnapshotItem { id: snapshot_id, memo, memo_damaged: false, created_at })
    })
}

pub fn get_snapshots_impl(
    conn: &Connection,
    key: Option<[u8; 32]>,
) -> Result<Vec<SnapshotItem>, String> {
    let mut stmt = conn
        .prepare("SELECT id, memo, created_at FROM Snapshot ORDER BY created_at DESC")
        .map_err(|e| e.to_string())?;

    // 복호화는 query_map 클로저 밖에서 한다. 그 안은 rusqlite::Error만 돌려줄 수 있어
    // 복호화 실패를 그대로 올릴 수 없다.
    let raw = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let mut items = Vec::with_capacity(raw.len());
    for (id, memo, created_at) in raw {
        let (memo, memo_damaged) = decrypt_or_damaged(memo, key);
        items.push(SnapshotItem { id, memo, memo_damaged, created_at });
    }
    Ok(items)
}

/// 스냅샷의 메모만 고친다. `created_at`은 그대로 둔다 — 복원이 이 시각 또는 경계 id로
/// 히스토리를 거르므로 메모를 고친다고 시점이 움직이면 안 된다. 복원은 `ActivityRecord.content`만
/// 되돌리고 메모는 건드리지 않으므로, 고친 메모는 복원으로 사라지지 않는다.
/// `memo`는 평문으로 받아 저장 직전에 암호화한다. `None`이면 메모를 지운다(NULL).
pub fn update_snapshot_memo_impl(
    conn: &Connection,
    snapshot_id: i64,
    memo: Option<String>,
    key: Option<[u8; 32]>,
) -> Result<(), String> {
    let stored_memo = memo.as_deref().map(|m| maybe_encrypt(m, key)).transpose()?;
    let rows = conn
        .execute(
            "UPDATE Snapshot SET memo = ?1 WHERE id = ?2",
            rusqlite::params![stored_memo, snapshot_id],
        )
        .map_err(|e| e.to_string())?;
    if rows == 0 {
        return Err(format!("스냅샷을 찾을 수 없습니다. id={snapshot_id}"));
    }
    Ok(())
}

/// 복원이 한 기록에 옮길 히스토리 본문. 확인과 복원이 **같은 문장**을 써야 하므로 여기 하나만 둔다.
/// `?1`은 스냅샷 시각, `?2`는 히스토리 id 경계(없으면 NULL). 바깥 표는 별칭 없는 `ActivityRecord`다.
const PICKED_HISTORY: &str = "(SELECT h.content
      FROM ActivityRecordHistory h
      WHERE h.activity_record_id = ActivityRecord.id
        AND (CASE WHEN ?2 IS NULL THEN h.changed_at <= ?1 ELSE h.id <= ?2 END)
      ORDER BY h.id DESC LIMIT 1)";

/// 거부 문구에 이름을 적을 칸 수. 넘는 것은 "외 N건"으로 줄인다.
const DAMAGED_SHOWN: usize = 5;

/// 복원이 옮길 본문이 모두 풀리는지 본다. 하나라도 손상됐으면 아무것도 바꾸지 않고 거부한다 —
/// 암호문을 그대로 옮기면 멀쩡한 기록이 덮이고 그 영역의 그리드가 열리지 않는다.
fn ensure_restorable(conn: &Connection, snapshot_at: &str, upto: Option<i64>, key: [u8; 32]) -> Result<(), String> {
    let sql = format!(
        "SELECT s.grade, s.class_num, s.number, s.name, a.name, {PICKED_HISTORY}
         FROM ActivityRecord
         JOIN Student s ON s.id = ActivityRecord.student_id
         JOIN Activity a ON a.id = ActivityRecord.activity_id
         ORDER BY s.grade, s.class_num, s.number, a.id"
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(rusqlite::params![snapshot_at, upto], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut damaged = Vec::new();
    for row in rows {
        let (grade, class_num, number, name, activity, content) = row.map_err(|e| e.to_string())?;
        let Some(content) = content else { continue };
        if maybe_decrypt(content, Some(key)).is_err() {
            let name = maybe_decrypt(name, Some(key)).map(|n| format!(" {n}")).unwrap_or_default();
            damaged.push(format!("{grade}학년 {class_num}반 {number}번{name}({activity})"));
        }
    }
    if damaged.is_empty() {
        return Ok(());
    }
    let rest = damaged.len().saturating_sub(DAMAGED_SHOWN);
    let rest = if rest > 0 { format!(" 외 {rest}건") } else { String::new() };
    damaged.truncate(DAMAGED_SHOWN);
    Err(format!(
        "손상되어 읽을 수 없는 이력이 있어 복원하지 않았습니다: {}{rest}. 손상되기 전의 스냅샷을 골라 주세요.",
        damaged.join(", ")
    ))
}

pub fn restore_snapshot_impl(conn: &mut Connection, snapshot_id: i64, key: Option<[u8; 32]>) -> Result<i64, String> {
    // 암호화 컬럼(ActivityRecord.content)에 암호문을 그대로 옮겨 쓴다. 다른 쓰기 경로와 같은 선에 세워 둔다.
    crate::commands::crypto::ensure_migrated(conn)?;

    let snapshot_at: String = conn
        .query_row(
            "SELECT created_at FROM Snapshot WHERE id = ?1",
            rusqlite::params![snapshot_id],
            |row| row.get(0),
        )
        .map_err(|_| format!("스냅샷을 찾을 수 없습니다. id={snapshot_id}"))?;

    // 시점 필터는 **히스토리 id 경계**다(`history_upto_key`). id는 단조 증가라 시계에
    // 기대지 않고, 같은 초에 일어난 이후 변경도 섞이지 않는다.
    // 경계가 없는 스냅샷(이 기능 이전에 만든 것)만 옛 방식인 `changed_at <= 스냅샷 시각`으로
    // 거른다. 그 방식은 레코드별로 changed_at이 id 순서와 함께 증가한다는, 즉 **시계가
    // 뒤로 가지 않는다는 전제**에 기댄다. PC 시계를 과거로 되돌리면 더 큰 id가 더 이른
    // 시각을 가질 수 있고, 그러면 필터 안에서 id가 가장 큰 행이 스냅샷 이후에 쓴 내용일
    // 수 있다. 되돌린 내용은 히스토리 모달에 그대로 남으므로 영구 손실은 아니다.
    // 아래 `COALESCE(..., '')`의 `''`는 **의도된 값이다(CLAUDE.md).** 스냅샷 시점에
    // 그 기록이 비어 있었다는 뜻이다. 셀 편집은 히스토리를 남기지 않으므로 스냅샷
    // 이후에 입력한 내용은 되찾을 수 없지만, 그것이 스냅샷의 정의다 — 남겨 두면
    // 복원 결과가 그 시점의 상태가 아니게 된다. 감사에서 "데이터 손실"로 반복
    // 보고되는 지점이지만 바꾸지 말 것.
    let upto: Option<i64> = get_config_impl(conn, &history_upto_key(snapshot_id))?
        .map(|v| {
            v.parse::<i64>()
                .map_err(|_| format!("스냅샷 기준 정보가 손상되었습니다. id={snapshot_id}"))
        })
        .transpose()?;

    with_transaction(conn, |conn| {
        if let Some(key) = key {
            ensure_restorable(conn, &snapshot_at, upto, key)?;
        }
        let rows = conn
            .execute(
                &format!(
                    "UPDATE ActivityRecord SET
                       content = COALESCE({PICKED_HISTORY}, ''),
                       updated_at = datetime('now')"
                ),
                rusqlite::params![snapshot_at, upto],
            )
            .map_err(|e| e.to_string())?;
        Ok(rows as i64)
    })
}

#[tauri::command]
pub fn create_snapshot(
    memo: Option<String>,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<SnapshotItem, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    create_snapshot_impl(conn, memo, key)
}

#[tauri::command]
pub fn get_snapshots(
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<Vec<SnapshotItem>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    get_snapshots_impl(conn, key)
}

#[tauri::command]
pub fn update_snapshot_memo(
    snapshot_id: i64,
    memo: Option<String>,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<(), String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_ref()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    update_snapshot_memo_impl(conn, snapshot_id, memo, key)
}

#[tauri::command]
pub fn restore_snapshot(
    snapshot_id: i64,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<i64, String> {
    let mut guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard
        .as_mut()
        .ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    restore_snapshot_impl(conn, snapshot_id, key)
}
