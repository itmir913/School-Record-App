//! 임시 검증 하니스 — PR #29 그룹 4(rusqlite 0.40 / 번들 SQLite 3.53) 확인용.
//!
//! 기존 사용자 파일은 SQLite 3.45로 작성됐다. 기존 테스트는 전부 in-memory DB를
//! schema.sql로 새로 만들기 때문에, "예전 엔진이 쓴 실제 파일"을 여는 경로는
//! 한 번도 실행되지 않는다. 이 하니스가 그 공백을 메운다.
//!
//! 원본은 절대 건드리지 않는다. 항상 사본을 만들어 그 위에서만 작업한다.
//! 개인정보가 들어 있으므로 레코드 내용은 출력하지 않고 개수·검사 결과만 출력한다.
//! (어느 파일이 실패했는지 알아야 하므로 파일명은 출력한다. 파일명 자체에 학교·학급이
//! 드러날 수 있으니 로그를 그대로 남에게 넘기지 말 것.)

use crate::commands::activity::get_activities_impl;
use crate::commands::area::{create_area_impl, delete_area_impl, get_areas_impl};
use crate::commands::crypto::{is_encryption_enabled, resolve_data_key, unlock_encryption_impl};
use crate::commands::project::{migrate_schema_impl, open_project_impl};
use crate::commands::student::get_students_impl;
use crate::state::{
    CryptoState, CryptoStateHandle, DbPathState, DbState, ReplaceCache, ReplaceCacheState,
};
use rusqlite::Connection;
use sha2::{Digest, Sha256};

const PROBE: &str = "__pr29_write_probe__";

/// 현재 `SCHEMA_VERSION`에 해당하는 고정 지문. 값을 복제하지 않고 원본을 참조한다.
/// (복제해 두면 스키마가 v2로 올라갈 때 조용히 낡는다.)
fn expected_fingerprint() -> &'static str {
    super::schema_lock_tests::SCHEMA_FINGERPRINTS[(crate::db::SCHEMA_VERSION - 1) as usize]
}

/// 지정 버전의 고정 지문. 버전 도입 이전(v0) 파일은 기록이 없으므로 None.
fn baseline_fingerprint(version: u32) -> Option<&'static str> {
    if version == 0 {
        return None;
    }
    super::schema_lock_tests::SCHEMA_FINGERPRINTS
        .get((version - 1) as usize)
        .copied()
}

/// 파일 헤더 오프셋 96: 이 파일을 마지막으로 쓴 SQLite 라이브러리 버전
fn sqlite_write_version(path: &std::path::Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("파일 읽기 실패: {e}"))?;
    // SQLite 헤더는 100바이트다. 더 짧으면 DB 파일이 아니다 —
    // 무검사 인덱싱하면 엉뚱한 파일 하나가 전체 검증을 panic으로 중단시킨다.
    let head: [u8; 4] = bytes
        .get(96..100)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| format!("SQLite 헤더가 아닙니다: {} bytes", bytes.len()))?;
    let n = u32::from_be_bytes(head);
    Ok(format!("{}.{}.{}", n / 1_000_000, (n / 1_000) % 1_000, n % 1_000))
}

fn schema_fingerprint(conn: &Connection) -> String {
    let sql = "SELECT type, name, COALESCE(sql, '') FROM sqlite_master \
               WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\' ORDER BY type, name";
    let mut stmt = conn.prepare(sql).unwrap();
    let rows = stmt
        .query_map([], |r| {
            let t: String = r.get(0)?;
            let n: String = r.get(1)?;
            let s: String = r.get(2)?;
            let normalized = s.split_whitespace().collect::<Vec<_>>().join(" ");
            Ok(format!("{t}|{n}|{normalized}"))
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect::<Vec<_>>();
    let mut h = Sha256::new();
    h.update(rows.join("\n").as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 에러를 삼키지 않는다. 예전에는 `unwrap_or(-1)`이라 읽을 수 없는 테이블이
/// 로그에 -1로 찍히고도 전체는 통과했다 — CLAUDE.md가 금지하는 silent failure다.
fn count(conn: &Connection, table: &str) -> Result<i64, String> {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .map_err(|e| format!("{table} 조회 실패: {e}"))
}

fn fresh_states() -> (DbState, DbPathState, CryptoStateHandle, ReplaceCacheState) {
    (
        DbState(std::sync::Mutex::new(None)),
        DbPathState(std::sync::Mutex::new(None)),
        std::sync::Mutex::new(CryptoState { key: None }),
        std::sync::Mutex::new(ReplaceCache {
            ruleset_version: 0,
            entries: std::collections::HashMap::new(),
        }),
    )
}

#[test]
#[ignore = "실제 사용자 파일이 필요하다. REAL_DB_DIR로 경로를 지정해 수동 실행한다."]
fn verify_real_user_files() {
    let src_dir = std::env::var("REAL_DB_DIR").expect("REAL_DB_DIR 미설정");
    let work = std::env::temp_dir().join(format!("real_db_verify_{}", std::process::id()));
    std::fs::create_dir_all(&work).unwrap();

    let mut files: Vec<_> = std::fs::read_dir(&src_dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("db"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "db 파일이 없습니다: {src_dir}");

    let mut failures: Vec<String> = Vec::new();
    // 잠겨 있어 변환까지는 확인하지 못한 파일들. 조용히 넘기면 "전부 통과"로 읽힌다.
    let mut unverified: Vec<String> = Vec::new();
    let mut fail = |name: &str, what: String| failures.push(format!("{name} — {what}"));

    for (i, src) in files.iter().enumerate() {
        let name = src.file_name().unwrap().to_string_lossy().to_string();
        let before = std::fs::read(src).unwrap();

        // 원본 보호: 반드시 사본에서만 작업한다.
        let dst = work.join(format!("case{i}.db"));
        std::fs::copy(src, &dst).unwrap();

        println!("\n=== [{}] {name} ===", i + 1);
        match sqlite_write_version(&dst) {
            Ok(v) => println!("  이 파일을 쓴 SQLite: {v}"),
            Err(e) => {
                println!("  [FAIL] {e}");
                fail(&name, e);
                continue;
            }
        }
        println!("  지금 여는 엔진:      {}", rusqlite::version());

        let (db, path_state, crypto, cache) = fresh_states();

        // 1) 실제 open_project 커맨드 경로
        match open_project_impl(dst.to_str().unwrap(), &db, &path_state, &crypto, &cache) {
            Ok(()) => println!("  [OK]   open_project"),
            Err(e) => {
                println!("  [FAIL] open_project: {e}");
                fail(&name, format!("open: {e}"));
                continue;
            }
        }

        let mut guard = db.0.lock().unwrap();
        let conn = guard.as_mut().unwrap();

        // 2) 무결성
        let integrity: String = conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        println!("  integrity_check: {integrity}");
        if integrity != "ok" {
            fail(&name, format!("integrity: {integrity}"));
        }

        let fk_bad = conn
            .prepare("PRAGMA foreign_key_check")
            .unwrap()
            .query_map([], |_| Ok(()))
            .unwrap()
            .count();
        println!("  foreign_key_check 위반: {fk_bad}");
        if fk_bad != 0 {
            fail(&name, format!("fk 위반 {fk_bad}건"));
        }

        // 3) 열었을 때의 상태 (아직 판정하지 않는다 — 마이그레이션 전이므로
        //    구버전 파일이라면 다를 수 있다. 판정은 5)에서 마이그레이션 후에 한다.)
        let uv_before: u32 = conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        println!(
            "  열었을 때 user_version: {uv_before} (앱 SCHEMA_VERSION: {})",
            crate::db::SCHEMA_VERSION
        );
        let encrypted = match is_encryption_enabled(conn) {
            Ok(v) => {
                println!("  암호화 사용: {v}");
                v
            }
            Err(e) => {
                println!("  [FAIL] 암호화 설정 조회: {e}");
                fail(&name, format!("is_encryption_enabled: {e}"));
                false
            }
        };

        // 암호화된 파일은 키가 있어야 마이그레이션이 돈다(v1→v2는 메모를 암호화한다).
        // REAL_DB_PASSWORD를 주면 잠금을 풀고 변환까지 검증한다. 없으면 아래 5)에서
        // "잠금이라 보류"로 판정하고, 무엇을 검증하지 못했는지 마지막에 알린다.
        let unlocked = if encrypted {
            match std::env::var("REAL_DB_PASSWORD") {
                Ok(pw) => match unlock_encryption_impl(conn, &crypto, &pw) {
                    Ok(()) => {
                        println!("  [OK]   unlock_encryption");
                        true
                    }
                    Err(e) => {
                        println!("  [FAIL] unlock_encryption: {e}");
                        fail(&name, format!("unlock: {e}"));
                        false
                    }
                },
                Err(_) => {
                    println!("  잠금 상태 (REAL_DB_PASSWORD 미설정)");
                    unverified.push(format!(
                        "{name} — 잠금 상태. REAL_DB_PASSWORD를 설정하면 변환까지 검증한다"
                    ));
                    false
                }
            }
        } else {
            false
        };

        // 4) 데이터 규모
        print!("  행 수:");
        for t in ["Student", "Area", "Activity", "ActivityRecord"] {
            match count(conn, t) {
                Ok(n) => print!(" {t}={n}"),
                Err(e) => {
                    print!(" {t}=ERR");
                    fail(&name, e);
                }
            }
        }
        println!();

        // 5) 마이그레이션 → 그 결과를 **판정**한다.
        //
        //    이 하니스의 존재 이유가 여기다: 번들 SQLite가 올라가면서 sqlite_master
        //    텍스트 표기가 달라지면 실제 파일의 지문이 고정 지문과 어긋난다.
        //    이걸 출력만 하고 통과시키면 하니스가 있으나 마나다.
        match migrate_schema_impl(conn, &crypto) {
            Ok(()) => {
                let uv_after: u32 = conn
                    .query_row("PRAGMA user_version", [], |r| r.get(0))
                    .unwrap();
                println!("  [OK]   migrate_schema → user_version {uv_after}");

                if uv_after != crate::db::SCHEMA_VERSION {
                    println!(
                        "  [FAIL] 마이그레이션 후 user_version이 {uv_after} (기대: {})",
                        crate::db::SCHEMA_VERSION
                    );
                    fail(&name, format!("user_version {uv_after}"));
                }

                let fp = schema_fingerprint(conn);
                let expected = expected_fingerprint();
                println!("  스키마 지문 == 고정 지문: {}", fp == expected);
                if fp != expected {
                    println!("    기대: {expected}");
                    println!("    실제: {fp}");
                    fail(&name, "스키마 지문 불일치".into());
                }

                // 이번 변경의 핵심이 여기다. user_version과 지문만 보면 "버전은 올랐는데
                // 메모는 평문"인 결과를 통과시킨다. 실제로 복호화해 본다.
                // 개인정보이므로 내용은 출력하지 않고 실패 건수만 센다.
                if unlocked {
                    match resolve_data_key(conn, &crypto) {
                        Ok(Some(key)) => {
                            let mut bad = 0usize;
                            let mut doubled = 0usize;
                            let mut total = 0usize;

                            // 검사 대상을 손으로 적지 않는다. 적어 두면 다음에 암호화
                            // 컬럼이 늘었을 때 조용히 낡고, 이 하니스는 초록인 채로
                            // 새 컬럼을 한 번도 보지 않는다.
                            for spec in crate::commands::crypto::ENCRYPTED_COLUMNS {
                                let (table, column) = (spec.table, spec.column);
                                let sql =
                                    format!("SELECT {column} FROM {table} WHERE {column} IS NOT NULL");
                                let mut stmt = conn.prepare(&sql).unwrap();
                                let values = stmt
                                    .query_map([], |r| r.get::<_, String>(0))
                                    .unwrap()
                                    .filter_map(|r| r.ok());
                                for v in values {
                                    if v.is_empty() {
                                        continue;
                                    }
                                    total += 1;
                                    match crate::crypto::decrypt(&v, &key) {
                                        Err(_) => bad += 1,
                                        // 이중 암호화는 복호화가 **성공**한다. 한 번 더
                                        // 풀리면 안쪽도 암호문이었다는 뜻이다. 실패 건수만
                                        // 세면 이 사고를 구조적으로 볼 수 없다.
                                        Ok(plain) => {
                                            if crate::crypto::decrypt(&plain, &key).is_ok() {
                                                doubled += 1;
                                            }
                                        }
                                    }
                                }
                            }
                            println!(
                                "  암호화 컬럼 복호화: {}/{total} 성공 (이중 암호화 {doubled}건)",
                                total - bad
                            );
                            if bad != 0 {
                                fail(&name, format!("{bad}건이 복호화되지 않음"));
                            }
                            if doubled != 0 {
                                fail(&name, format!("{doubled}건이 이중으로 암호화됨"));
                            }
                            // 검사할 값이 한 건도 없었으면 통과시킬 근거가 없다.
                            // 그대로 "전 파일 통과"로 세면 그게 거짓말이 된다.
                            if total == 0 {
                                unverified
                                    .push(format!("{name} — 암호화 컬럼에 값이 하나도 없다"));
                            }
                        }
                        Ok(None) => println!("  복호화 검사 건너뜀 (키 없음)"),
                        Err(e) => {
                            println!("  [FAIL] 데이터 키 조회: {e}");
                            fail(&name, format!("resolve_data_key: {e}"));
                        }
                    }
                }
            }
            // 오류 문자열까지 본다. 상태만 보면 PRAGMA 읽기 실패나 unlock 실패 같은
            // 진짜 실패가 "의도된 거부"로 묻힌다.
            Err(e) if encrypted && !unlocked && e.contains("잠금") => {
                // 의도된 거부다. 키 없이 버전을 올리면 "v2인데 메모는 평문"인 파일이
                // 남고 그건 복구가 안 된다. 실패로 세지 않는다.
                println!("  [SKIP] migrate_schema (잠금): {e}");

                // 다만 지문은 키와 무관하다(sqlite_master만 본다). 마이그레이션 전
                // 버전 기준으로 비교하면 이 하니스의 본래 목적 — 번들 SQLite 교체로
                // 실제 파일의 지문이 어긋나는지 — 은 그대로 확인할 수 있다.
                match baseline_fingerprint(uv_before) {
                    Some(expected) => {
                        let fp = schema_fingerprint(conn);
                        println!("  스키마 지문(v{uv_before} 기준) 일치: {}", fp == expected);
                        if fp != expected {
                            println!("    기대: {expected}");
                            println!("    실제: {fp}");
                            fail(&name, format!("스키마 지문 불일치 (v{uv_before})"));
                        }
                    }
                    None => println!("  지문 비교 건너뜀 (v{uv_before}는 고정 지문이 없다)"),
                }
            }
            Err(e) => {
                println!("  [FAIL] migrate_schema: {e}");
                fail(&name, format!("migrate: {e}"));
            }
        }

        // 6) 실제 조회 커맨드 (암호화 파일은 키 없이 = 저장된 원문 컬럼만 확인)
        match get_students_impl(conn, None) {
            Ok(v) => println!("  [OK]   get_students: {}건", v.len()),
            Err(e) => {
                println!("  [FAIL] get_students: {e}");
                fail(&name, format!("get_students: {e}"));
            }
        }
        match get_areas_impl(conn) {
            Ok(v) => println!("  [OK]   get_areas: {}건", v.len()),
            Err(e) => {
                println!("  [FAIL] get_areas: {e}");
                fail(&name, format!("get_areas: {e}"));
            }
        }
        match get_activities_impl(conn, None) {
            Ok(v) => println!("  [OK]   get_activities: {}건", v.len()),
            Err(e) => {
                println!("  [FAIL] get_activities: {e}");
                fail(&name, format!("get_activities: {e}"));
            }
        }

        // 7) 쓰기 → 되읽기 → 되돌리기 (새 엔진이 예전 파일에 쓸 수 있는가)
        match create_area_impl(conn, PROBE, 1500) {
            Ok(id) => {
                let wrote = get_areas_impl(conn).unwrap().iter().any(|a| a.name == PROBE);
                delete_area_impl(conn, id).unwrap();
                let cleaned = !get_areas_impl(conn).unwrap().iter().any(|a| a.name == PROBE);
                println!("  [OK]   쓰기/되읽기/삭제: write={wrote} cleanup={cleaned}");
                if !wrote || !cleaned {
                    fail(&name, "write probe 불일치".into());
                }
            }
            Err(e) => {
                println!("  [FAIL] 쓰기: {e}");
                fail(&name, format!("write: {e}"));
            }
        }

        let integrity2: String = conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap();
        println!("  쓰기 후 integrity_check: {integrity2}");
        if integrity2 != "ok" {
            fail(&name, format!("쓰기 후 integrity: {integrity2}"));
        }

        drop(guard);

        // 8) 닫았다 다시 열기
        let (db2, p2, c2, ca2) = fresh_states();
        match open_project_impl(dst.to_str().unwrap(), &db2, &p2, &c2, &ca2) {
            Ok(()) => println!(
                "  [OK]   쓰기 후 재열기 (이제 {} 기록)",
                sqlite_write_version(&dst).unwrap_or_else(|e| e)
            ),
            Err(e) => {
                println!("  [FAIL] 재열기: {e}");
                fail(&name, format!("reopen: {e}"));
            }
        }

        // 원본이 1바이트도 안 변했는지 확인
        let after = std::fs::read(src).unwrap();
        let untouched = before == after;
        println!("  원본 무변경: {untouched}");
        if !untouched {
            fail(&name, "원본 파일이 변경됨".into());
        }
    }

    std::fs::remove_dir_all(&work).ok();

    println!("\n===== 요약 =====");
    if !unverified.is_empty() {
        // 이 목록을 출력하지 않으면 "전 파일 통과"가 거짓말이 된다.
        // 암호화된 v1 파일의 메모 변환이야말로 이번 변경의 위험 지점이다.
        println!(
            "변환 결과를 검증하지 못한 파일 {}개 — 이 파일들은 통과로 세면 안 된다:",
            unverified.len()
        );
        for f in &unverified {
            println!("  - {f}");
        }
    }
    if failures.is_empty() {
        println!("전 파일 통과 ({}개)", files.len());
    } else {
        for f in &failures {
            println!("실패: {f}");
        }
    }
    assert!(failures.is_empty(), "{}건 실패", failures.len());
}
