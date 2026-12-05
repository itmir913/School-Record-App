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
