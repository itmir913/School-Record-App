//! 기존 파일은 절대 덮어쓰지 않는다(#55).
//!
//! 앱이 디스크에 파일을 쓰는 경로마다, **이미 그 이름의 파일이 있으면 실패하고 기존 내용이
//! 그대로여야 한다.** 내보내기·체크리스트·예시 양식은 전부 `write_bytes_file`을 지나므로
//! 그 하나를 막으면 함께 막힌다. 나머지 둘은 앱이 이름을 정하는 경로(새 프로젝트, 백업)다.
//!
//! 존재 확인을 먼저 하고 쓰는 방식은 그 사이에 파일이 생기면 덮어쓰므로, 구현이
//! `create_new`를 쓰는지까지 함께 본다 — 여기서는 "실패했고 내용이 그대로"로 확인한다.

use crate::commands::crypto::{backup_to_unique_path, is_name_taken, vacuum_into_backup};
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
    let crypto: CryptoStateHandle = Mutex::new(CryptoState::empty());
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

#[test]
fn 백업이_실패하면_최종_이름의_빈_파일을_남기지_않는다() {
    // VACUUM을 실패시키려고 상위 디렉토리가 없는 경로를 준다. 실패한 뒤 그 디렉토리에
    // 백업처럼 보이는 파일이 하나도 없어야 한다 — 최종 이름을 미리 잡아 두는 구현이면
    // 0바이트 파일이 남아 정상 백업과 구별되지 않는다.
    let dir = temp_dir("backup-no-stub");
    let missing = dir.join("없는폴더");
    let dest = missing.join("백업.db.backup");

    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE t (a INTEGER);").unwrap();

    vacuum_into_backup(&conn, &dest).expect_err("쓸 수 없는 경로면 실패해야 한다");
    assert!(!missing.exists(), "없던 폴더가 생겼다");

    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(left.is_empty(), "실패했는데 남은 파일이 있다: {left:?}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 같은_이름의_폴더가_있으면_폴더라고_알린다() {
    // Windows는 이 경우 AlreadyExists가 아니라 PermissionDenied를 준다. 원문 그대로
    // 내보내면 "액세스가 거부되었습니다"가 되어 무엇을 해야 할지 알 수 없다.
    let dir = temp_dir("dir-in-the-way");
    let path = dir.join("이름이겹치는대상");
    std::fs::create_dir(&path).unwrap();

    let data = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode("내용")
    };
    let err = write_bytes_file(path.to_string_lossy().into_owned(), data)
        .expect_err("폴더 자리에는 저장할 수 없어야 한다");

    // Windows는 이 경우 PermissionDenied를 주므로 '폴더'라고 말해야 한다. '|| 이미
    // 있습니다'로 느슨하게 두면 폴더 분기를 통째로 지워도 테스트가 통과한다.
    #[cfg(windows)]
    assert!(err.contains("폴더"), "폴더라고 알려야 한다: {err}");
    #[cfg(not(windows))]
    assert!(
        err.contains("폴더") || err.contains("이미 있습니다"),
        "사용자가 이해할 수 있는 메시지여야 한다: {err}"
    );
    assert!(path.is_dir(), "폴더가 사라졌다");
    std::fs::remove_dir_all(&dir).ok();
}

/// **설계 변경으로 뒤집은 테스트(2026-12-27).** 예전에는 실패한 만들기가 캐시도 건드리지 않는다고
/// 단정했다. 독점 잠금을 쓰면서 만들기도 먼저 닫으므로(`close_current`) 캐시는 비워지고 이전 파일은
/// 닫힌다. 원래 목적인 "남의 파일을 건드리지 않고, 새 파일도 열지 않는다"는 그대로 단정한다.
#[test]
fn new_project_실패하면_이전_파일은_닫히고_기존_파일은_그대로다() {
    let dir = temp_dir("new-project-state");
    let path = dir.join("기존2.db");
    write_existing(&path);

    let db = DbState(Mutex::new(None));
    let db_path = DbPathState(Mutex::new(None));
    let crypto: CryptoStateHandle = Mutex::new(CryptoState::empty());
    let cache: ReplaceCacheState = Mutex::new(ReplaceCache { ruleset_version: 7, entries: HashMap::new() });

    new_project_impl(&path.to_string_lossy(), "0.0.0", &db, &db_path, &crypto, &cache)
        .expect_err("기존 파일 자리에는 만들 수 없어야 한다");

    assert!(db.0.lock().unwrap().is_none(), "DbState가 바뀌었다");
    assert!(db_path.0.lock().unwrap().is_none(), "DbPathState가 바뀌었다");
    assert!(crypto.lock().unwrap().key.is_none(), "CryptoState가 바뀌었다");
    assert_ne!(cache.lock().unwrap().ruleset_version, 7, "먼저 닫으면서 캐시가 비워져야 한다");
    assert_untouched(&path);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 백업_이름_선점_오류는_재시도_신호로_인식된다() {
    // vacuum_into_backup이 내는 '이미 있다' 오류와 backup_to_unique_path의 재시도 판별이
    // 같은 문구에 묶여 있다. 한쪽만 고치면 재시도가 조용히 멈추므로 여기서 결속한다.
    let dir = temp_dir("name-taken-signal");
    let dest = dir.join("선점된.db.backup");
    write_existing(&dest);

    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE t (a INTEGER);").unwrap();

    let err = vacuum_into_backup(&conn, &dest).expect_err("이미 있으면 실패해야 한다");
    assert!(is_name_taken(&err), "재시도 신호로 인식되지 않는다: {err}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 백업을_연달아_두_번_하면_이름이_갈리고_둘_다_남는다() {
    // 같은 초에 두 번이면 unique_backup_path가 -2를 붙인다. 앱이 정하는 이름이므로
    // 사용자에게 오류를 보일 일이 아니다 — 둘 다 성공해야 한다.
    let dir = temp_dir("backup-twice");
    let src = dir.join("프로젝트.db");
    let conn = Connection::open(&src).unwrap();
    conn.execute_batch("CREATE TABLE t (a INTEGER); INSERT INTO t VALUES (1);")
        .unwrap();

    let first = backup_to_unique_path(&conn, &src, "").expect("첫 백업");
    let second = backup_to_unique_path(&conn, &src, "").expect("둘째 백업도 성공해야 한다");

    assert_ne!(first, second, "같은 이름을 두 번 쓰면 하나가 덮인다");
    assert!(first.exists() && second.exists(), "둘 다 남아야 한다");
    assert!(std::fs::metadata(&first).unwrap().len() > 0);
    assert!(std::fs::metadata(&second).unwrap().len() > 0);

    // 임시 파일이 남지 않아야 한다.
    let parts: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".part"))
        .collect();
    assert!(parts.is_empty(), "임시 파일이 남았다: {parts:?}");

    drop(conn);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 내보내기는_임시_이름을_거쳐_쓰고_잔재를_남기지_않는다() {
    // 최종 이름에 바로 쓰면 쓰는 도중 죽었을 때 잘린 엑셀이 정상 이름으로 남는다.
    // 성공했을 때 .part가 남지 않는 것까지 함께 본다.
    let dir = temp_dir("export-atomic");
    let path = dir.join("내보내기.xlsx");

    let data = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode("완성된 내용")
    };
    write_bytes_file(path.to_string_lossy().into_owned(), data).expect("저장돼야 한다");

    assert_eq!(std::fs::read_to_string(&path).unwrap(), "완성된 내용");
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".part"))
        .collect();
    assert!(left.is_empty(), "임시 파일이 남았다: {left:?}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn place_no_overwrite는_기존_파일을_덮지_않고_임시만_치운다() {
    use crate::engine::{is_name_taken, place_no_overwrite};

    let dir = temp_dir("place");
    let dest = dir.join("최종.bin");
    let temp = dir.join("최종.bin.tmp");
    write_existing(&dest);
    std::fs::write(&temp, "새 내용").unwrap();

    let err = place_no_overwrite(&temp, &dest).expect_err("대상이 있으면 거절해야 한다");
    assert!(is_name_taken(&err), "재시도 신호로 인식되지 않는다: {err}");
    assert_untouched(&dest);
    assert!(!temp.exists(), "실패하면 자기가 만든 임시 파일은 치워야 한다");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn place_no_overwrite는_빈_자리로는_옮기고_임시를_지운다() {
    use crate::engine::place_no_overwrite;

    let dir = temp_dir("place-ok");
    let dest = dir.join("최종2.bin");
    let temp = dir.join("최종2.bin.tmp");
    std::fs::write(&temp, "내용").unwrap();

    place_no_overwrite(&temp, &dest).expect("빈 자리에는 옮겨져야 한다");
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), "내용");
    assert!(!temp.exists(), "옮긴 뒤 임시 이름은 남지 않아야 한다");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 이름이_아주_긴_파일도_내보내진다() {
    // write_new_file은 최종 이름에 ".<pid>.part"를 덧붙인 임시 이름을 쓴다. 그만큼
    // 경로가 길어지므로, 긴 이름에서 임시 파일 생성이 막히면 내보내기 자체가 실패한다
    // (이전 구현에는 없던 실패 모드다). 파일 이름 상한(255자)에 가까운 이름으로 확인한다.
    // 길이 단위가 플랫폼마다 다르다 — 리눅스는 파일 이름이 **255바이트**, Windows는
    // 255 UTF-16 단위다. 한글은 UTF-8로 3바이트라 100자(300바이트)면 리눅스에서
    // ENAMETOOLONG으로 떨어진다(실제로 CI가 그렇게 깨졌다). 두 상한 모두에 들어가면서
    // 임시 이름(".<pid>.part", 11자 남짓)을 붙여도 넘지 않는 길이로 잡는다.
    let dir = temp_dir("long-name");
    let stem = "가".repeat(70); // UTF-8로 210바이트
    let path = dir.join(format!("{stem}.xlsx")); // 215바이트, 임시 이름까지 약 226바이트

    let data = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode("내용")
    };
    let result = write_bytes_file(path.to_string_lossy().into_owned(), data);

    assert!(result.is_ok(), "긴 이름에서 실패했다: {:?}", result.err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "내용");
    std::fs::remove_dir_all(&dir).ok();
}

/// 하드링크를 못 거는 파일 시스템(exFAT USB·동기화 폴더)을 시늉한다.
///
/// NTFS·ext4에서는 1단 하드링크가 늘 성공해 폴백이 한 번도 실행되지 않는다. 그 경로가
/// 바로 '백업이 아예 안 되던' 블로커를 고친 부분이므로, 링크 시도를 주입해 CI에서도
/// 돌게 한다 — 지원되지 않는다는 오류를 돌려주면 폴백이 탄다.
fn 링크_미지원() -> impl Fn(&std::path::Path, &std::path::Path) -> std::io::Result<()> {
    |_, _| {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "이 파일 시스템은 하드링크를 지원하지 않는다(시늉)",
        ))
    }
}

#[test]
fn 폴백도_기존_파일을_덮지_않는다() {
    use crate::engine::{is_name_taken, place_with_linker};

    let dir = temp_dir("fallback-guard");
    let dest = dir.join("최종.bin");
    let temp = dir.join("최종.bin.tmp");
    write_existing(&dest);
    std::fs::write(&temp, "새 내용").unwrap();

    let err = place_with_linker(&temp, &dest, 링크_미지원())
        .expect_err("폴백에서도 기존 파일이 있으면 거절해야 한다");

    assert!(is_name_taken(&err), "재시도 신호로 인식되지 않는다: {err}");
    assert_untouched(&dest);
    assert!(!temp.exists(), "실패하면 자기가 만든 임시 파일은 치워야 한다");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 폴백은_링크를_못_걸어도_빈_자리로는_옮긴다() {
    use crate::engine::place_with_linker;

    let dir = temp_dir("fallback-ok");
    let dest = dir.join("최종.bin");
    let temp = dir.join("최종.bin.tmp");
    std::fs::write(&temp, "내용").unwrap();

    place_with_linker(&temp, &dest, 링크_미지원()).expect("폴백으로라도 옮겨져야 한다");

    assert_eq!(std::fs::read_to_string(&dest).unwrap(), "내용");
    assert!(!temp.exists(), "옮긴 뒤 임시 이름은 남지 않아야 한다");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 저장_실패_메시지에_임시_경로가_새지_않는다() {
    // 사용자는 .part라는 이름을 모른다. 자기가 고른 이름으로 알려야 한다.
    let dir = temp_dir("no-temp-leak");
    let path = dir.join("이름이겹치는폴더");
    std::fs::create_dir(&path).unwrap();

    let data = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode("내용")
    };
    let err = write_bytes_file(path.to_string_lossy().into_owned(), data).expect_err("실패해야 한다");

    assert!(!err.contains(".part"), "임시 경로가 메시지에 샜다: {err}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 옮기는_방식이면_임시_이름이_남지_않는다() {
    use crate::engine::place_with_linker;

    // Windows의 MoveFileExW처럼 '링크'가 아니라 '이동'하는 1단을 시늉한다. 그 경로에서는
    // 임시 이름이 이미 없으므로 호출부가 지울 것이 없어야 한다. Windows 로컬에서만 돌던
    // 분기를 주입으로 끌어와 리눅스 CI에서도 지킨다.
    let dir = temp_dir("mover");
    let dest = dir.join("최종.bin");
    let temp = dir.join("최종.bin.tmp");
    std::fs::write(&temp, "내용").unwrap();

    let 옮기는_린커 = |t: &std::path::Path, d: &std::path::Path| -> std::io::Result<()> {
        std::fs::rename(t, d)
    };

    place_with_linker(&temp, &dest, 옮기는_린커).expect("옮겨져야 한다");

    assert_eq!(std::fs::read_to_string(&dest).unwrap(), "내용");
    assert!(!temp.exists(), "임시 이름이 남았다");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn 경로가_아주_깊어도_내보내진다() {
    // Windows의 MAX_PATH(260)를 넘는 경로. MoveFileExW를 직접 부르면 거기서
    // ERROR_PATH_NOT_FOUND로 떨어진다 — std는 내부에서 \\?\ 접두를 붙여 성공하지만
    // 직접 호출은 그 처리를 받지 못한다. 1단이 거기서 실패해도 하드링크 단이 받아
    // 내보내기가 되고 임시 이름이 남지 않아야 한다.
    let dir = temp_dir("maxpath");
    // 깊이를 **길이를 보고** 정한다. 임시 폴더의 길이가 플랫폼마다 달라서
    // (리눅스 /tmp/… 는 짧고 Windows C:\Users\…\AppData\Local\Temp\… 는 길다)
    // 고정 횟수로 쌓으면 한쪽에서만 260자를 넘는다 — 실제로 리눅스에서 252자로
    // 모자라 이 테스트가 깨졌다.
    let mut deep = dir.clone();
    let mut i = 0;
    while deep.to_string_lossy().chars().count() < 280 {
        deep = deep.join(format!("깊은폴더{i}{}", "_".repeat(20)));
        i += 1;
        assert!(i < 40, "경로를 충분히 길게 만들지 못했다");
    }
    std::fs::create_dir_all(&deep).unwrap();
    let path = deep.join("내보내기.xlsx");
    assert!(
        path.to_string_lossy().chars().count() > 260,
        "경로가 MAX_PATH를 넘지 않으면 이 테스트는 아무것도 보지 않는다: {}",
        path.to_string_lossy().chars().count()
    );

    let data = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode("내용")
    };
    let result = write_bytes_file(path.to_string_lossy().into_owned(), data);
    assert!(result.is_ok(), "긴 경로에서 실패했다: {:?}", result.err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "내용");

    let parts: Vec<_> = std::fs::read_dir(&deep)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".part"))
        .collect();
    assert!(parts.is_empty(), "임시 파일이 남았다: {parts:?}");

    std::fs::remove_dir_all(&dir).ok();
}
