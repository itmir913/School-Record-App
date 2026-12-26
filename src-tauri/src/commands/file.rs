use crate::engine::{validate_parent_dir_path, write_new_file};

/// 바이트를 파일로 저장한다. 내보내기·체크리스트·예시 양식이 모두 이 경로를 쓴다.
///
/// **기존 파일이 있으면 쓰지 않고 실패한다(#55).** 저장 대화상자에서 덮어쓰기를
/// 확인했더라도 마찬가지다 — 이 앱은 사용자가 이미 가진 파일을 지우지 않는다.
///
/// 쓰기 자체는 `write_new_file`이 맡는다. 임시 이름으로 쓰고 옮기므로 **완성된 내용만
/// 최종 이름으로 나타난다** — 쓰는 도중 죽어도 잘린 엑셀 파일이 남지 않는다.
#[tauri::command]
pub fn write_bytes_file(path: String, data: String) -> Result<(), String> {
    use base64::Engine;
    validate_parent_dir_path(&path, "저장 위치의 디렉토리가 존재하지 않습니다.")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&data)
        .map_err(|e| e.to_string())?;

    write_new_file(std::path::Path::new(&path), &bytes)
}

/// 홈 화면 최근 파일 목록이 한 번에 묻는 경로의 상한. 목록 상한(`src/stores/recentStore.js`의
/// `RECENT_MAX`)보다 넉넉히 잡되, 프론트엔드가 무엇을 보내든 파일 시스템을 끝없이 훑지 않게 한다.
pub(crate) const PATHS_EXIST_MAX: usize = 50;

/// 경로마다 그 자리에 일반 파일이 있는지 같은 순서로 돌려준다.
///
/// 판단만 하고 열거나 만들지 않는다. 디렉터리나 접근할 수 없는 경로는 "없음"으로
/// 본다 — 홈 화면이 그 항목을 열 수 없다고 표시하는 데만 쓰고, 실제로 열 때의
/// 오류는 열기 흐름이 따로 보고한다.
pub(crate) fn paths_exist_impl(paths: &[String]) -> Result<Vec<bool>, String> {
    if paths.len() > PATHS_EXIST_MAX {
        return Err(format!(
            "한 번에 확인할 수 있는 경로는 {}개까지입니다.",
            PATHS_EXIST_MAX
        ));
    }
    Ok(paths
        .iter()
        .map(|p| !p.is_empty() && std::path::Path::new(p).is_file())
        .collect())
}

#[tauri::command]
pub fn paths_exist(paths: Vec<String>) -> Result<Vec<bool>, String> {
    paths_exist_impl(&paths)
}
