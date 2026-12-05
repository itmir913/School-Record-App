use regex::Regex;
use rusqlite::Connection;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use crate::crypto::maybe_decrypt;
use crate::state::{ReplaceCache, MAX_CACHE_ENTRIES};
use crate::types::{RecordCell, ReplaceRule};

fn validate_absolute_path_without_parent_dir(path: &str) -> Result<&Path, String> {
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err("절대 경로만 허용됩니다.".to_string());
    }
    for component in p.components() {
        if component == Component::ParentDir {
            return Err("경로에 '..'이 포함될 수 없습니다.".to_string());
        }
    }
    Ok(p)
}

pub fn validate_existing_path(path: &str, not_found_message: &str) -> Result<(), String> {
    let p = validate_absolute_path_without_parent_dir(path)?;
    p.canonicalize()
        .map_err(|_| not_found_message.to_string())?;
    Ok(())
}

/// 기존 파일을 절대 덮지 않고 새 파일을 만든다(#55).
///
/// **존재 여부를 먼저 보고 쓰는 방식(check-then-write)을 쓰지 않는다.** 그 사이에 다른
/// 프로세스나 사용자가 파일을 만들면 그대로 덮어쓴다. `create_new`는 "없을 때만 만든다"를
/// 운영체제의 한 번의 호출로 처리하므로 그 틈이 없다.
///
/// 저장 대화상자에서 사용자가 덮어쓰기를 확인했더라도 여기서 막는다 — 그 확인은 OS가
/// 받은 것이고, 이 앱은 기존 파일을 지우지 않는다는 약속이 더 위다.
/// 실패 원인을 사용자가 할 수 있는 일로 번역한다. 원문 오류는 Windows에서
/// "액세스가 거부되었습니다 (os error 5)"처럼 나와, 무엇을 해야 할지 알려 주지 못한다.
///
/// 메시지는 한 줄이다 — `.msg-error`에 `white-space: pre-line`이 없어 개행은 화면에서
/// 공백으로 접힌다.
pub fn create_file_exclusive(path: &Path) -> Result<std::fs::File, String> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => exists_message(path),
            // 같은 이름의 **폴더**가 있을 때 Windows는 AlreadyExists가 아니라 이쪽을 준다.
            std::io::ErrorKind::PermissionDenied if path.is_dir() => folder_message(path),
            std::io::ErrorKind::PermissionDenied => format!(
                "이 위치에 저장할 권한이 없습니다: {}. 다른 위치를 선택해 주세요.",
                path.display()
            ),
            std::io::ErrorKind::NotFound => format!(
                "저장 위치를 찾을 수 없습니다: {}. 폴더가 지워졌거나 드라이브가 분리되었는지 확인해 주세요.",
                path.display()
            ),
            _ => format!("파일을 만들지 못했습니다: {e}"),
        })
}

/// 이미 그 이름이 있다는 신호. 부르는 쪽이 다음 후보로 넘어갈지 판단하는 데 쓴다.
///
/// **오류를 문자열로 판별하는 유일한 자리다.** 문구와 판별을 한 곳에 두므로, 문구를
/// 바꾸면 `백업_이름_선점_오류는_재시도_신호로_인식된다` 테스트가 먼저 깨진다.
const NAME_TAKEN: &str = "같은 이름의 파일이 이미 있습니다";

pub fn is_name_taken(err: &str) -> bool {
    err.contains(NAME_TAKEN)
}

/// 완성 전 이름. 같은 초에 같은 대상을 노리는 다른 인스턴스와 부딪히지 않게 PID를 넣는다.
pub fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_os_string();
    name.push(format!(".{}.part", std::process::id()));
    PathBuf::from(name)
}

/// 완성된 임시 파일을 최종 이름으로 옮긴다. **기존 파일은 어떤 경우에도 덮지 않는다(#55).**
///
/// `rename`은 대상이 있으면 덮어쓴다(Windows `MoveFileEx` 동작). 그래서 먼저 `hard_link`를
/// 쓴다 — 대상이 있으면 `AlreadyExists`로 거절하는 한 번의 호출이라, 확인과 쓰기 사이의
/// 틈이 없다. 링크가 걸린 뒤 임시 이름을 지우면 결과는 rename과 같다.
///
/// **하드링크는 파일 시스템 기능이다.** exFAT·FAT32(USB 메모리·SD카드)나 동기화 폴더에서는
/// 지원되지 않는다. 교사가 생기부 파일을 USB에 두는 것은 흔하고, 백업 실패는 배너로 끝나지
/// 않는다 — 암호화 켜기·끄기·비밀번호 변경이 그 실패로 중단된다. 그래서 링크를 못 걸면
/// 존재를 확인하고 `rename`으로 옮긴다.
///
/// 폴백에는 확인과 옮김 사이의 틈이 남는다. **그 틈은 `AlreadyExists`가 아닌 모든 링크
/// 실패에서 열린다** — 파일 시스템 미지원만이 아니라 백신·동기화 클라이언트의 일시적 공유
/// 위반, 링크 수 한도 같은 것도 여기로 온다. 실제 피해는 그 마이크로초 사이에 다른 쓰기가
/// 같은 이름을 만들어야 생기므로 사실상 없지만, "미지원 파일 시스템에서만"이라고 적으면
/// 다음 사람이 틈의 범위를 잘못 안다. 틈을 아주 없애려면 플랫폼의 원자적 no-replace
/// rename(Windows `MoveFileExW`)이 필요하고, 그것은 별도 작업이다.
///
/// 실패하면 임시 파일을 치운다. 지우는 것은 언제나 **자기가 만든 것**뿐이다.
pub fn place_no_overwrite(temp: &Path, dest: &Path) -> Result<(), String> {
    place_with_linker(temp, dest, |t, d| std::fs::hard_link(t, d))
}

/// 링크 시도를 주입받는 본체. **폴백 경로를 테스트하기 위해 나눠 두었다** — 하드링크가
/// 되는 파일 시스템(NTFS·ext4)에서는 1단이 늘 성공해서 폴백이 한 번도 실행되지 않고,
/// 그러면 "기존 파일을 덮지 않는다"는 약속이 그 경로에서는 검증되지 않은 채 남는다.
pub(crate) fn place_with_linker<F>(temp: &Path, dest: &Path, link: F) -> Result<(), String>
where
    F: Fn(&Path, &Path) -> std::io::Result<()>,
{
    let taken = || format!("{NAME_TAKEN}: {}", dest.display());

    match link(temp, dest) {
        Ok(()) => {
            std::fs::remove_file(temp).ok();
            return Ok(());
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            std::fs::remove_file(temp).ok();
            return Err(taken());
        }
        Err(_) => {
            if dest.exists() {
                std::fs::remove_file(temp).ok();
                return Err(taken());
            }
        }
    }

    std::fs::rename(temp, dest).map_err(|e| {
        std::fs::remove_file(temp).ok();
        format!("파일 이름을 바꾸지 못했습니다: {e}")
    })
}

/// 바이트를 새 파일로 쓴다. **완성된 내용만 최종 이름으로 나타난다(#55).**
///
/// 최종 이름에 바로 쓰면, 쓰는 도중 프로세스가 죽었을 때 잘린 파일이 정상 이름으로
/// 남는다. 사용자는 그것을 완성된 내보내기로 믿고 열어 봐야 깨진 것을 안다. 앱이 자기
/// 백업에만 이 조심을 적용하고 사용자의 내보내기에는 적용하지 않을 이유가 없다.
///
/// 임시 이름으로 쓰고 `sync_all`로 내용을 디스크에 내린 뒤 옮긴다.
pub fn write_new_file(dest: &Path, bytes: &[u8]) -> Result<(), String> {
    // 최종 이름을 먼저 확인한다. 임시 파일을 다 쓰고 나서 "이미 있다"고 돌려보내면
    // 큰 파일에서 헛일이 된다. 틈이 있어도 place_no_overwrite가 최종 판정을 한다.
    if dest.is_dir() {
        return Err(folder_message(dest));
    }
    if dest.exists() {
        return Err(exists_message(dest));
    }

    let temp = part_path(dest);
    // 임시 이름은 앱 내부 사정이다. 사용자에게는 자기가 고른 이름으로 알린다.
    let mut file = create_file_exclusive(&temp).map_err(|e| e.replace(
        temp.display().to_string().as_str(),
        dest.display().to_string().as_str(),
    ))?;
    use std::io::Write;
    if let Err(e) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        std::fs::remove_file(&temp).ok();
        return Err(format!("파일을 저장하지 못했습니다: {e}"));
    }
    drop(file);

    place_no_overwrite(&temp, dest)
}

/// 같은 이름이 이미 있을 때의 안내. `is_name_taken`이 알아볼 수 있는 문구여야 한다.
fn folder_message(path: &Path) -> String {
    format!(
        "같은 이름의 폴더가 있습니다: {}. 다른 이름으로 저장해 주세요.",
        path.display()
    )
}

fn exists_message(path: &Path) -> String {
    format!(
        "{NAME_TAKEN}: {}. 기존 파일을 덮어쓰지 않으니 다른 이름으로 저장해 주세요.",
        path.display()
    )
}

/// 아직 존재하지 않는 백업 파일 경로를 만든다.
///
/// 예전에는 파일명이 분 단위(`%y%m%d-%H%M`)였고 `fs::copy`가 기존 파일을 덮어썼다.
/// 잘못된 가져오기나 복원을 한 뒤 1분 안에 다시 열면, 사고 직전의 백업이 사고 이후
/// 상태로 조용히 교체됐다 — 앱의 유일한 안전망이 사라지는 것이다.
///
/// 초 단위로 낮추고, 그래도 겹치면 일련번호를 붙여 **절대 덮어쓰지 않는다.**
pub fn unique_backup_path(src: &Path, suffix: &str) -> Result<PathBuf, String> {
    let parent = src
        .parent()
        .ok_or("DB 파일의 상위 디렉토리를 찾을 수 없습니다.")?;
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("backup");
    let ts = chrono::Local::now().format("%y%m%d-%H%M%S").to_string();

    let first = parent.join(format!("{stem}.{ts}{suffix}.db.backup"));
    if !first.exists() {
        return Ok(first);
    }
    // 같은 초에 두 번 이상 여는 경우. 무한정 시도하지 않고 상한을 둔다.
    for n in 2..=99 {
        let candidate = parent.join(format!("{stem}.{ts}-{n}{suffix}.db.backup"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err("백업 파일 이름을 만들지 못했습니다. 같은 이름의 백업이 너무 많습니다.".to_string())
}

pub fn validate_parent_dir_path(path: &str, missing_parent_message: &str) -> Result<(), String> {
    let p = validate_absolute_path_without_parent_dir(path)?;
    p.parent()
        .ok_or_else(|| "유효하지 않은 경로입니다.".to_string())?
        .canonicalize()
        .map_err(|_| missing_parent_message.to_string())?;
    Ok(())
}

pub fn apply_rules(content: &str, rules: &[ReplaceRule]) -> String {
    let mut result = content.to_string();
    for rule in rules.iter().filter(|r| r.enabled) {
        if rule.is_regex {
            if let Ok(re) = Regex::new(&rule.old_text) {
                result = re.replace_all(&result, rule.new_text.as_str()).to_string();
            }
        } else {
            result = result.replace(&rule.old_text, &rule.new_text);
        }
    }
    result
}

/// 규칙 목록의 정규식이 모두 컴파일되는지 검사한다.
///
/// `apply_rules`는 컴파일에 실패한 규칙을 조용히 건너뛴다. 그대로 두면 사용자는
/// 치환이 적용된 줄 알게 되므로, 실제로 적용하기 전에 여기서 걸러 알린다.
pub fn validate_rules(rules: &[ReplaceRule]) -> Result<(), String> {
    for rule in rules.iter().filter(|r| r.enabled && r.is_regex) {
        Regex::new(&rule.old_text).map_err(|e| {
            format!(
                "정규식 규칙이 올바르지 않습니다 (패턴 '{}'): {e}",
                rule.old_text
            )
        })?;
    }
    Ok(())
}

pub fn apply_rules_cached(content: &str, rules: &[ReplaceRule], cache: &mut ReplaceCache) -> String {
    if content.is_empty() {
        return String::new();
    }
    let version = cache.ruleset_version;
    if let Some((result, v)) = cache.entries.get(content) {
        if *v == version {
            return result.clone();
        }
    }
    let result = apply_rules(content, rules);
    // 상한을 넘으면 통째로 비운다. 캐시는 복호화된 평문을 그대로 담고 있어서
    // 그냥 두면 작업량에 비례해 평문이 메모리에 계속 쌓인다.
    if cache.entries.len() >= MAX_CACHE_ENTRIES {
        cache.entries.clear();
    }
    cache.entries.insert(content.to_string(), (result.clone(), version));
    result
}

pub fn detect_conflicts(rules: &[ReplaceRule]) -> HashMap<i64, Vec<i64>> {
    let mut conflicts: HashMap<i64, Vec<i64>> = HashMap::new();
    let n = rules.len();
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            let ri = &rules[i];
            let rj = &rules[j];
            if !ri.enabled || !rj.enabled {
                continue;
            }
            if ri.is_regex || rj.is_regex {
                continue;
            }
            let is_cycle = ri.old_text == rj.new_text && ri.new_text == rj.old_text;
            let is_cascade =
                !rj.old_text.is_empty() && ri.new_text.contains(rj.old_text.as_str());
            if is_cycle || is_cascade {
                conflicts.entry(ri.id).or_default().push(rj.id);
            }
        }
    }
    conflicts
}

pub fn fetch_rules_from_db(conn: &Connection) -> Result<Vec<ReplaceRule>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, old_text, new_text, is_regex, enabled, priority, created_at, updated_at
             FROM ReplaceRule ORDER BY priority ASC, old_text ASC, new_text ASC",
        )
        .map_err(|e| e.to_string())?;

    let rules = stmt
        .query_map([], |row| {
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
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(rules)
}

pub fn get_records_for_scope(
    conn: &Connection,
    scope_type: &str,
    area_ids: &[i64],
    key: Option<[u8; 32]>,
) -> Result<Vec<RecordCell>, String> {
    match scope_type {
        "all" => {
            let mut stmt = conn
                .prepare(
                    "SELECT activity_id, student_id, content
                     FROM ActivityRecord WHERE content != ''",
                )
                .map_err(|e| e.to_string())?;
            let raw = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?))
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let mut result = Vec::with_capacity(raw.len());
            for (activity_id, student_id, content) in raw {
                result.push(RecordCell {
                    activity_id,
                    student_id,
                    content: maybe_decrypt(content, key)?,
                });
            }
            Ok(result)
        }
        "areas" => {
            if area_ids.is_empty() {
                return Ok(vec![]);
            }
            let placeholders = area_ids.iter().map(|_| "?").collect::<Vec<_>>().join(", ");
            // 영역에 등록된 학생의 기록만 대상이다. 점검·빠른 교체·기록 그리드와 같은
            // 기준이어야 한다 — 활동만으로 거르면 같은 활동을 쓰는 다른 영역 학생이나
            // 영역에서 뺀 학생의 기록까지 치환된다.
            let sql = format!(
                "SELECT ar.activity_id, ar.student_id, ar.content
                 FROM ActivityRecord ar
                 JOIN AreaActivity aa ON aa.activity_id = ar.activity_id
                 JOIN AreaStudent ast ON ast.student_id = ar.student_id AND ast.area_id = aa.area_id
                 WHERE aa.area_id IN ({placeholders}) AND ar.content != ''
                 GROUP BY ar.activity_id, ar.student_id"
            );
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let raw = stmt
                .query_map(rusqlite::params_from_iter(area_ids.iter()), |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?))
                })
                .map_err(|e| e.to_string())?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let mut result = Vec::with_capacity(raw.len());
            for (activity_id, student_id, content) in raw {
                result.push(RecordCell {
                    activity_id,
                    student_id,
                    content: maybe_decrypt(content, key)?,
                });
            }
            Ok(result)
        }
        _ => Err(format!("알 수 없는 scope_type: {scope_type}")),
    }
}
