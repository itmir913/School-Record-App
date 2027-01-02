/**
 * Rust 명령을 부르는 유일한 관문(#133). 스토어는 `@tauri-apps/api/core` 대신 여기를 쓴다.
 *
 * 쓰기 명령이 끝나면(성공·실패 무관 — 커밋 뒤 마무리에서 실패할 수 있다) 바뀐 영역의 번호를 올린다.
 * 화면은 이 번호로 "내 결과가 낡았는가"를 안다(composables/freshness.js).
 * **새 명령은 `COMMANDS`에 적는다.** 빠지면 freshness-rules.test.js가 실패한다.
 */
import {reactive, ref} from 'vue'
import {invoke as tauriInvoke} from '@tauri-apps/api/core'

export {Channel} from '@tauri-apps/api/core'

export const DOMAINS = ['students', 'areas', 'activities', 'records', 'synonyms', 'replaceRules', 'config', 'snapshots', 'history']

const R = 'read'
const ALL = DOMAINS
const synonyms = ['synonyms']
const rules = ['replaceRules']
const config = ['config']

/** 명령 → 'read' 또는 바꾸는 영역(CASCADE로 함께 지워지는 것까지). */
export const COMMANDS = {
  new_project: ALL,
  open_project: ALL,
  close_project: ALL,
  center_window_buttons: R,
  backup_project: R,
  migrate_schema: ALL,

  get_areas: R,
  delete_area: ['areas', 'activities'],
  apply_default_areas: ['areas', 'activities'],
  save_area: ['areas', 'activities'],
  get_activities: R,
  create_activity: ['activities'],
  delete_activity: ['activities', 'areas', 'records', 'history'],
  save_activity: ['activities', 'areas'],
  get_students: R,
  create_student: ['students'],
  update_student: ['students'],
  delete_student: ['students', 'areas', 'records', 'history'],
  bulk_upsert_students: ['students'],
  get_area_students: R,
  set_area_students: ['areas', 'students'],

  get_area_grid: R,
  set_column_width: config,
  upsert_record: ['records'],
  get_record_history: R,
  save_history_snapshot: ['history'],
  update_history_note: ['history'],
  bulk_import_records: ['students', 'activities', 'areas', 'records'],
  preview_import_records: R,
  quick_start: ['students', 'areas', 'activities', 'records'],
  bulk_quick_replace: ['records', 'history'],
  get_activity_records: R,
  check_similarity: R,
  diff_records: R,
  get_student_overview: R,
  write_bytes_file: R,
  paths_exist: R,

  create_snapshot: ['snapshots'],
  get_snapshots: R,
  update_snapshot_memo: ['snapshots'],
  restore_snapshot: ['records', 'history'],

  get_replace_rules: R,
  create_replace_rule: rules,
  update_replace_rule: rules,
  delete_replace_rule: rules,
  apply_default_replace_rules: rules,
  preview_replace_rule_import: R,
  import_replace_rules: rules,
  preview_replace: R,
  apply_replace: ['records', 'history'],

  get_synonym_groups: R,
  create_synonym_group: synonyms,
  delete_synonym_group: synonyms,
  add_synonym_word: synonyms,
  add_synonym_words_batch: synonyms,
  delete_synonym_word: synonyms,
  apply_default_synonyms: synonyms,
  preview_synonym_import: R,
  import_synonyms: synonyms,
  get_all_records_for_inspect: R,

  get_config: R,
  get_configs: R,
  set_config: config,
  check_and_update_app_version: config,
  get_encryption_status: R,
  unlock_encryption: R,
  enable_encryption: config,
  disable_encryption: config,
  change_encryption_password: config,
  retry_encryption_purge: config,
  can_auto_update: R,
  fetch_app_update: R,
  install_app_update: R,

  spellcheck_status: R,
  spellcheck_install: R,
  spellcheck_prepare: R,
  spellcheck_records: R,
  spellcheck_begin: R,
  spellcheck_check: R,
  spellcheck_stop: R,
  spellcheck_apply: ['records', 'history'],
  spellcheck_dismiss: R,
  spellcheck_filter: R,
  spellcheck_dismissed: R,
  spellcheck_restore: R,
  spellcheck_remove: R,
}

/** 영역별 개정 번호. 값 자체에는 뜻이 없고, 달라졌는지만 본다. */
export const revisions = reactive(Object.fromEntries(DOMAINS.map(d => [d, 0])))

/** 스냅샷 복원이 **성공**할 때마다 오른다. 작업 화면이 보고 화면 캐시를 버린다. */
export const restoreCount = ref(0)

export async function invoke(...args) {
  const command = args[0]
  // 표에 없는 명령은 전 영역을 올린다(안전한 쪽).
  const touched = COMMANDS[command] ?? ALL
  try {
    const result = await tauriInvoke(...args)
    if (command === 'restore_snapshot') restoreCount.value++
    return result
  } finally {
    if (touched !== R) for (const d of touched) revisions[d]++
  }
}
