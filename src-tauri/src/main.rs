// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// 열린 WebDriver 포트로는 학생 기록까지 읽을 수 있다. 개발 실행(`tauri dev`)이 아닌 빌드는 막는다.
// `dev`는 tauri-build가 정의하는 cfg라 `tauri build --debug`도 걸린다.
#[cfg(all(feature = "webdriver", not(all(dev, debug_assertions))))]
compile_error!("`webdriver` 기능은 개발 실행에서만 켭니다. 배포 빌드에 넣지 마세요.");

mod close_guard;
mod commands;
mod crypto;
mod db;
mod engine;
mod install_dir;
mod similarity;
mod state;
mod text;
mod types;
mod window_buttons;
#[cfg(test)]
mod tests;

use commands::*;
use state::{CryptoState, CryptoStateHandle, DbPathState, DbState, ReplaceCache};
use std::collections::HashMap;
use std::sync::Mutex;
use tauri::Manager;

fn main() {
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    let builder = tauri::Builder::default();
    #[cfg(feature = "webdriver")]
    let builder = {
        // 시험 창은 저장값(최근 파일 등)을 남기지 않는다. JS로 여는 창은 따르지 않으므로
        // scripts/webdriver.mjs가 홈 폴더도 임시 폴더로 돌린다.
        for window in &mut context.config_mut().app.windows {
            window.incognito = true;
        }
        // `TAURI_WEBDRIVER_PORT`를 줄 때만 127.0.0.1에 연다.
        builder.plugin(tauri_plugin_wdio_webdriver::init())
    };
    builder
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(DbState::new(None))
        .manage(DbPathState(Mutex::new(None)))
        .manage(Mutex::new(ReplaceCache {
            ruleset_version: 0,
            entries: HashMap::new(),
        }))
        .manage(CryptoStateHandle::new(CryptoState::empty()))
        .manage(commands::update::PendingUpdate::default())
        .manage(window_buttons::BarHeight::default())
        .manage(SpellEngine::default())
        .on_window_event(window_buttons::on_window_event)
        .on_window_event(close_guard::on_window_event)
        .setup(|app| {
            #[cfg(target_os = "macos")]
            close_guard::install_quit_menu(app)?;
            // 지난 자동 업데이트가 남긴 설치 파일을 치운다. 경로를 얻지 못해도 앱은 켠다(#120).
            if let Ok(local_data) = app.path().app_local_data_dir() {
                install_dir::start_cleanup(&local_data);
            }
            match commands::spellcheck_cache::cache_dir(app.handle()) {
                Ok(dir) => commands::spellcheck_cache::remove_unused(&dir, std::time::SystemTime::now()),
                Err(e) => eprintln!("맞춤법 검사 캐시 폴더를 알 수 없습니다: {e}"),
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            new_project,
            open_project,
            close_project,
            window_buttons::center_window_buttons,
            backup_project,
            migrate_schema,
            get_areas,
            delete_area,
            apply_default_areas,
            save_area,
            get_activities,
            create_activity,
            delete_activity,
            save_activity,
            get_students,
            create_student,
            update_student,
            delete_student,
            bulk_upsert_students,
            get_area_students,
            set_area_students,
            get_area_grid,
            set_column_width,
            upsert_record,
            get_record_history,
            save_history_snapshot,
            update_history_note,
            bulk_import_records,
            preview_import_records,
            quick_start,
            bulk_quick_replace,
            get_activity_records,
            check_similarity,
            diff_records,
            get_student_overview,
            write_bytes_file,
            paths_exist,
            create_snapshot,
            get_snapshots,
            update_snapshot_memo,
            restore_snapshot,
            get_replace_rules,
            create_replace_rule,
            update_replace_rule,
            delete_replace_rule,
            apply_default_replace_rules,
            preview_replace_rule_import,
            import_replace_rules,
            preview_replace,
            apply_replace,
            get_synonym_groups,
            create_synonym_group,
            delete_synonym_group,
            add_synonym_word,
            add_synonym_words_batch,
            delete_synonym_word,
            apply_default_synonyms,
            preview_synonym_import,
            import_synonyms,
            get_all_records_for_inspect,
            get_config,
            get_configs,
            set_config,
            check_and_update_app_version,
            get_encryption_status,
            unlock_encryption,
            enable_encryption,
            disable_encryption,
            change_encryption_password,
            retry_encryption_purge,
            can_auto_update,
            fetch_app_update,
            install_app_update,
            spellcheck_status,
            spellcheck_install,
            spellcheck_records,
            spellcheck_begin,
            spellcheck_check,
            spellcheck_prepare,
            spellcheck_stop,
            spellcheck_apply,
            spellcheck_dismiss,
            spellcheck_filter,
            spellcheck_dismissed,
            spellcheck_restore,
            spellcheck_remove,
        ])
        .run(context)
        .expect("error while running tauri application");
}
