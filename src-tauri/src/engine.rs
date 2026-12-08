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
/// `std::fs::rename`은 대상이 있으면 덮어쓴다. 그래서 먼저 `atomic_link`를 쓴다 — 대상이
/// 있으면 거절하는 한 번의 호출이라 확인과 쓰기 사이의 틈이 없다(Windows는
/// `MoveFileExW` 무치환, 그 밖은 `hard_link`).
///
/// 1단이 실패하면 존재를 확인하고 `rename`으로 옮기는 폴백이 받는다. **그 폴백에는
/// 확인과 옮김 사이의 틈이 남는다** — `AlreadyExists`가 아닌 모든 1단 실패에서 열리므로,
/// 파일 시스템 미지원만이 아니라 백신·동기화 클라이언트의 일시적 공유 위반 같은 것도
/// 여기로 온다. 실제 피해는 그 마이크로초 사이에 다른 쓰기가 같은 이름을 만들어야 생기므로
/// 사실상 없다.
///
/// 폴백을 없애지 않는 이유는 **백업 실패가 배너로 끝나지 않기 때문이다** — 암호화 켜기·
/// 끄기·비밀번호 변경이 백업 실패로 중단된다. 1단이 거절되는 환경에서 그대로 포기하면
/// 그 환경에서는 암호화 기능을 아예 쓸 수 없게 된다(#55에서 실제로 그랬다).
///
/// 실패하면 임시 파일을 치운다. 지우는 것은 언제나 **자기가 만든 것**뿐이다.
pub fn place_no_overwrite(temp: &Path, dest: &Path) -> Result<(), String> {
    place_with_linker(temp, dest, atomic_link)
}

/// 임시 이름을 최종 이름으로 올리는 1단. **대상이 있으면 반드시 실패해야 한다.**
///
/// Windows에서는 `MoveFileExW`를 `MOVEFILE_REPLACE_EXISTING` **없이** 부른다(#65).
/// 한 번의 호출로 끝나는 원자적 이동이라
/// - 옮긴 뒤 지울 두 번째 이름이 없다. 하드링크 방식은 링크를 건 뒤 `.part`를 지워야
///   했고, 그 삭제가 실패하면(백신·동기화 클라이언트가 방금 쓴 파일을 쥐는 일) 링크 쌍이
///   사용자 폴더에 영구히 남았다.
/// - FAT·exFAT에서도 성립한다. 하드링크는 파일 시스템 기능이라 USB·SD카드에서 실패했고,
///   그때마다 확인 후 rename하는 폴백(틈이 있는 경로)으로 내려갔다.
///
/// 그 밖의 플랫폼은 `hard_link`가 같은 성질을 준다(APFS·HFS+·ext4). 어느 쪽이든 실패하면
/// 부르는 쪽이 폴백으로 내려간다 — 새 경로가 거절돼도 동작이 전보다 나빠지지 않는다.
fn atomic_link(temp: &Path, dest: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        match move_file_no_replace(temp, dest) {
            Ok(()) => Ok(()),
            // 이름이 선점된 것은 그대로 올린다. 다른 방법으로 다시 시도할 일이 아니다.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
            // 그 밖의 실패에는 하드링크로 한 번 더 간다. **긴 경로가 그 경우다** —
            // `MoveFileExW`를 직접 부르면 MAX_PATH(260)를 넘는 경로에서
            // ERROR_PATH_NOT_FOUND로 떨어지지만, std는 내부에서 `\\?\` 접두를 붙여
            // 성공한다. 이 단이 없으면 긴 경로가 #55보다 나빠진다(원자적 1단 →
            // 틈 있는 폴백). 하드링크도 '대상이 있으면 실패'라 약속은 그대로다.
            Err(_) => std::fs::hard_link(temp, dest),
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        match move_file_no_replace_unix(temp, dest) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
            // 커널·파일 시스템이 이 호출을 모르면(오래된 리눅스, 일부 FS) 하드링크로 간다.
            Err(_) => std::fs::hard_link(temp, dest),
        }
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        std::fs::hard_link(temp, dest)
    }
}

/// 맥·리눅스의 "대상이 있으면 실패하는" 이동.
///
/// 하드링크로 올리면 **두 이름이 생겨 하나를 지워야 한다.** 그 삭제가 실패하면(백신·동기화
/// 클라이언트가 방금 쓴 파일을 쥐는 일) 사용자 폴더에 `.part`가 영구히 남고 아무도 알려
/// 주지 않는다 — CLAUDE.md가 금지한 조용한 실패다. 한 번의 호출로 옮기면 **지울 두 번째
/// 이름이 애초에 없다.**
///
/// macOS는 `renamex_np(RENAME_EXCL)`(10.12+), 리눅스는 `renameat2(RENAME_NOREPLACE)`
/// (커널 3.15+, glibc 2.28+)를 쓴다. 둘 다 없으면 호출이 실패하고 부르는 쪽이 하드링크로
/// 내려간다 — 동작이 전보다 나빠지지 않는다.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn move_file_no_replace_unix(temp: &Path, dest: &Path) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let to_c = |p: &Path| {
        CString::new(p.as_os_str().as_bytes())
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))
    };
    let from = to_c(temp)?;
    let to = to_c(dest)?;

    // SAFETY: 두 CString은 널로 끝나는 유효한 경로이고 호출이 끝날 때까지 살아 있다.
    let rc = unsafe {
        #[cfg(target_os = "macos")]
        {
            libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL)
        }
        #[cfg(target_os = "linux")]
        {
            libc::renameat2(
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        }
    };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// `MoveFileExW`를 `MOVEFILE_REPLACE_EXISTING` **없이** 부른다. 대상이 있으면
/// `ERROR_ALREADY_EXISTS`(183)로 실패하고, 그 코드는 `AlreadyExists`로 매핑된다.
///
/// `temp`와 `dest`는 `part_path`가 같은 디렉터리에 만들므로 볼륨을 넘지 않는다
/// (`MOVEFILE_COPY_ALLOWED`가 필요 없다).
#[cfg(windows)]
fn move_file_no_replace(temp: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;

    let wide = |p: &Path| -> Vec<u16> {
        p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    };
    let (from, to) = (wide(temp), wide(dest));

    // SAFETY: 두 버퍼는 널로 끝나는 유효한 UTF-16이고 호출이 끝날 때까지 살아 있다.
    let ok = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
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
            // 1단이 '옮기는' 방식이면 임시 이름은 이미 없다(Windows MoveFileExW,
            // macOS renamex_np, 리눅스 renameat2). 하드링크로 내려간 경우에만 남으므로
            // 그때만 치운다. 지우지 못해도 최종 파일은 정상이다.
            if temp.exists() {
                std::fs::remove_file(temp).ok();
            }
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

/// 정규식 규칙의 바꿀 텍스트가 찾을 텍스트에 없는 캡처 그룹을 참조하는지 검사한다.
///
/// regex 크레이트는 없는 그룹 참조(`$2`, `$abc`)를 빈 문자열로 바꾼다. 그대로 두면
/// 치환은 "성공"하면서 해당 부분이 조용히 지워진다. `$1은`은 `$1`이 아니라 이름
/// `1은`으로 읽히는 것이 대표적인 함정이다.
///
/// 크레이트의 확장 규칙을 그대로 따른다: `$$`는 리터럴 `$`, `${이름}`은 닫는 `}`가
/// 없으면 리터럴, 그 외에는 `[0-9A-Za-z_]`로 이어지는 가장 긴 이름이며 비어 있으면
/// 리터럴이다. 이름이 숫자면 그룹 번호, 아니면 그룹 이름이다.
pub fn validate_replacement_refs(re: &Regex, replacement: &str) -> Result<(), String> {
    let bytes = replacement.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'$' {
            i += 1;
            continue;
        }
        let rest = &bytes[i + 1..];
        // `$$`: 리터럴 `$`
        if rest.first() == Some(&b'$') {
            i += 2;
            continue;
        }
        let (name, end) = if rest.first() == Some(&b'{') {
            match rest.iter().position(|&b| b == b'}') {
                // 닫는 `}`가 없으면 참조가 아니라 리터럴이다.
                None => {
                    i += 1;
                    continue;
                }
                // `{`와 `}`는 ASCII라 이 경계에서 자른 문자열은 항상 유효한 UTF-8이다.
                Some(close) => (&replacement[i + 2..i + 1 + close], i + 1 + close + 1),
            }
        } else {
            let len = rest
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                .count();
            if len == 0 {
                i += 1;
                continue;
            }
            (&replacement[i + 1..i + 1 + len], i + 1 + len)
        };

        let exists = match name.parse::<usize>() {
            Ok(idx) => idx < re.captures_len(),
            Err(_) => re.capture_names().flatten().any(|n| n == name),
        };
        if !exists {
            return Err(format!(
                "바꿀 텍스트의 '{}'에 해당하는 캡처 그룹이 찾을 텍스트에 없습니다. \
                 그룹 번호 뒤에 글자를 바로 붙이려면 '${{1}}글자'처럼, 문자 그대로의 $는 '$$'로 적어주세요.",
                &replacement[i..end]
            ));
        }
        i = end;
    }
    Ok(())
}

/// 규칙 목록의 정규식이 모두 컴파일되는지, 바꿀 텍스트의 그룹 참조가 유효한지 검사한다.
///
/// `apply_rules`는 컴파일에 실패한 규칙을 조용히 건너뛴다. 그대로 두면 사용자는
/// 치환이 적용된 줄 알게 되므로, 실제로 적용하기 전에 여기서 걸러 알린다.
/// 꺼진 규칙은 적용되지 않으므로 검사하지 않는다.
pub fn validate_rules(rules: &[ReplaceRule]) -> Result<(), String> {
    for rule in rules.iter().filter(|r| r.enabled && r.is_regex) {
        let prefix = format!("정규식 규칙 (패턴 '{}'): ", rule.old_text);
        let re = Regex::new(&rule.old_text).map_err(|e| {
            format!(
                "정규식 규칙이 올바르지 않습니다 (패턴 '{}'): {e}",
                rule.old_text
            )
        })?;
        validate_replacement_refs(&re, &rule.new_text).map_err(|e| format!("{prefix}{e}"))?;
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
