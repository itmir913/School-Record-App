// 앱 본체는 바이너리(main.rs)다. 라이브러리에는 db 모듈만 싣는다 — `with_transaction`의 "중첩 호출은
// 컴파일되지 않는다"를 문서 테스트(compile_fail)로 고정하려면 라이브러리 대상이 필요하다(문서 테스트는
// 바이너리에서 돌지 않는다). db.rs는 crate 안의 다른 모듈을 쓰지 않는다.
#[doc(hidden)]
#[path = "db.rs"]
pub mod db;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
