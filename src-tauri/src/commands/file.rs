use crate::engine::{create_file_exclusive, validate_parent_dir_path};
use std::io::Write;

/// 바이트를 파일로 저장한다. 내보내기·체크리스트·예시 양식이 모두 이 경로를 쓴다.
///
/// **기존 파일이 있으면 쓰지 않고 실패한다(#55).** 저장 대화상자에서 덮어쓰기를
/// 확인했더라도 마찬가지다 — 이 앱은 사용자가 이미 가진 파일을 지우지 않는다.
///
/// 쓰다가 실패하면 자기가 만든 파일을 지운다. 남겨 두면 내용이 반쯤 든 파일이
/// 정상 파일과 같은 이름으로 남아, 다음 저장은 "이미 있다"로 막히고 사용자는
/// 그 파일이 성한 것인지 알 수 없다.
#[tauri::command]
pub fn write_bytes_file(path: String, data: String) -> Result<(), String> {
    use base64::Engine;
    validate_parent_dir_path(&path, "저장 위치의 디렉토리가 존재하지 않습니다.")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&data)
        .map_err(|e| e.to_string())?;

    let p = std::path::Path::new(&path);
    let mut file = create_file_exclusive(p)?;
    match file.write_all(&bytes).and_then(|_| file.sync_all()) {
        Ok(()) => Ok(()),
        Err(e) => {
            drop(file);
            std::fs::remove_file(p).ok();
            Err(format!("파일을 저장하지 못했습니다: {e}"))
        }
    }
}
