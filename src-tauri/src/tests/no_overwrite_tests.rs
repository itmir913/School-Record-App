//! 기존 파일은 절대 덮어쓰지 않는다(#55).
//!
//! 앱이 디스크에 파일을 쓰는 경로마다, **이미 그 이름의 파일이 있으면 실패하고 기존 내용이
//! 그대로여야 한다.** 내보내기·체크리스트·예시 양식은 전부 `write_bytes_file`을 지나므로
//! 그 하나를 막으면 함께 막힌다. 나머지 둘은 앱이 이름을 정하는 경로(새 프로젝트, 백업)다.
//!
//! 존재 확인을 먼저 하고 쓰는 방식은 그 사이에 파일이 생기면 덮어쓰므로, 구현이
//! `create_new`를 쓰는지까지 함께 본다 — 여기서는 "실패했고 내용이 그대로"로 확인한다.

use crate::commands::crypto::vacuum_into_backup;
use crate::commands::file::write_bytes_file;
use crate::commands::project::new_project_impl;
use crate::state::{CryptoState, CryptoStateHandle, DbPathState, DbState, ReplaceCache, ReplaceCacheState};
use rusqlite::Connection;
use std::collections::HashMap;
use std::sync::Mutex;

const EXISTING: &str = "먼저 있던 내용 — 덮이면 안 된다";

/// 테스트용 임시 디렉토리. 같은 실행 안에서 겹치지 않게 프로세스 번호와 이름을 쓴다.
fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sra-no-overwrite-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_existing(path: &std::path::Path) {
    std::fs::write(path, EXISTING).unwrap();
}

fn assert_untouched(path: &std::path::Path) {
    let got = std::fs::read_to_string(path).unwrap();
    assert_eq!(got, EXISTING, "기존 파일 내용이 바뀌었다: {}", path.display());
}

#[test]
fn write_bytes_file_기존_파일이_있으면_실패하고_내용이_그대로다() {
    let dir = temp_dir("write-bytes");
    let path = dir.join("내보내기.xlsx");
    write_existing(&path);

    // 아무 바이트나. base64("새 내용")
    let data = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode("새 내용")
    };
    let err = write_bytes_file(path.to_string_lossy().into_owned(), data)
        .expect_err("기존 파일이 있으면 저장은 실패해야 한다");

    assert!(
        err.contains("이미 있습니다"),
        "사용자가 무엇을 해야 할지 알 수 있는 메시지여야 한다: {err}"
    );
    assert_untouched(&path);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn write_bytes_file_없는_경로에는_정상_저장된다() {
    let dir = temp_dir("write-bytes-ok");
    let path = dir.join("새 파일.xlsx");

    let data = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode("내용")
    };
    write_bytes_file(path.to_string_lossy().into_owned(), data).expect("빈 자리에는 저장돼야 한다");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "내용");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn new_project_기존_파일이_있으면_실패하고_내용이_그대로다() {
    let dir = temp_dir("new-project");
    let path = dir.join("기존.db");
    write_existing(&path);

    let db = DbState(Mutex::new(None));
    let db_path = DbPathState(Mutex::new(None));
    let crypto: CryptoStateHandle = Mutex::new(CryptoState { key: None });
    let cache: ReplaceCacheState = Mutex::new(ReplaceCache { ruleset_version: 0, entries: HashMap::new() });

    let err = new_project_impl(
        &path.to_string_lossy(),
        "0.0.0",
        &db,
        &db_path,
        &crypto,
        &cache,
    )
    .expect_err("기존 파일 자리에는 새 프로젝트를 만들 수 없어야 한다");

    assert!(err.contains("이미 있습니다"), "메시지: {err}");
    assert_untouched(&path);
    // 열린 프로젝트도 바뀌지 않아야 한다 — 실패한 생성이 상태를 건드리면 안 된다.
    assert!(db.0.lock().unwrap().is_none());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 백업은_같은_이름이_있으면_실패하고_그_파일을_덮지_않는다() {
    let dir = temp_dir("backup");
    let dest = dir.join("이미-있는-백업.db.backup");
    write_existing(&dest);

    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE t (a INTEGER); INSERT INTO t VALUES (1);")
        .unwrap();

    let err = vacuum_into_backup(&conn, &dest).expect_err("기존 파일이 있으면 백업은 실패해야 한다");

    assert!(err.contains("이미 있습니다"), "메시지: {err}");
    assert_untouched(&dest);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 백업은_빈_자리에는_만들어지고_실패하면_빈_파일을_남기지_않는다() {
    let dir = temp_dir("backup-ok");
    let dest = dir.join("새-백업.db.backup");

    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE t (a INTEGER); INSERT INTO t VALUES (1);")
        .unwrap();

    vacuum_into_backup(&conn, &dest).expect("빈 자리에는 백업이 만들어져야 한다");
    assert!(dest.exists());
    // VACUUM INTO 결과는 SQLite 파일이다. 0바이트 자리가 그대로 남은 것이 아니어야 한다.
    assert!(std::fs::metadata(&dest).unwrap().len() > 0);
    std::fs::remove_dir_all(&dir).ok();
}
