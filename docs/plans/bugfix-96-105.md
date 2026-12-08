# 버그 수정 계획: #96~#105

스키마(`schema.sql`, `SCHEMA_VERSION`, `MIGRATIONS`, `ENCRYPTED_COLUMNS`, `schema_history`, 지문)는 건드리지 않는다. 줄 번호는 작성 시점 기준.

| # | 판정 | 묶음 |
|---|---|---|
| 96 | 수정 | A |
| 97 | 수정 | A |
| 98 | 수정 | A |
| 99 | 수정(ORDER BY 키 명시, 스키마 없음) | A |
| 100 | 수정(Rust+프론트) | B |
| 101 | 수정 | C |
| 102 | 수정(APP_CONFIGS 경계 id, DDL 변경 없음) | D |
| 103 | 수정 | E |
| 104 | 수정 | E |
| 105 | 수정 | F |

## 묶음 A — student.rs / area.rs / activity.rs / state.rs

### #96 없는 id 수정이 조용히 성공
- 원인: `student.rs` `update_student_impl`, `area.rs` `update_area_impl`, `activity.rs` `update_activity_impl`이 `execute`의 행 수를 버린다.
- 변경: `let n = conn.execute(...)?;` → `n == 0`이면 Err. (값이 같은 UPDATE도 SQLite는 1로 센다.) `save_area_impl`/`save_activity_impl`은 트랜잭션 안이라 실패 시 롤백된다.
- 문구: `수정할 학생을 찾을 수 없습니다(이미 삭제되었을 수 있습니다). 목록을 새로 고친 뒤 다시 시도하세요.` (영역/활동도 같은 형식)
- 테스트: student/area/activity_tests에 없는 id → Err. `save_area_impl(Some(9999))` → Err이고 AreaActivity 0행. `save_activity_impl(Some(9999))` → Err.

### #97 연결 목록 중복·FK 위반이 영문 오류
- 원인: `set_area_students_impl`, `replace_area_activities`(student.rs), `replace_activity_areas`(activity.rs)의 INSERT가 `e.to_string()`. `state.rs::constraint_err`가 FK를 번역하지 않음.
- 변경:
  1. `constraint_err`에 `FOREIGN KEY constraint failed` → `삭제된 항목이 포함되어 있습니다. 목록을 새로 고친 뒤 다시 시도하세요.` 분기와 문서 주석.
  2. 세 루프 전 입력 id를 순서 유지 중복 제거(HashSet). 같은 항목 두 번 연결은 의도가 한 번이므로 오류 아님 — 주석으로 적는다.
  3. INSERT 오류는 `constraint_err(&e, "같은 항목이 두 번 연결되었습니다.")`.
  4. `set_area_students_impl`은 트랜잭션 맨 앞에서 영역 존재 확인. 없으면 `영역을 찾을 수 없습니다(이미 삭제되었을 수 있습니다). 목록을 새로 고친 뒤 다시 시도하세요.`
- 테스트: `[s, s]` → Ok, 1행. 없는 학생 id 섞임 → "삭제된 항목" Err + 기존 연결 유지. 없는 area_id+빈 목록 → Err. save_area/save_activity 대칭 확인(중복 1행, 없는 id면 생성 안 됨). FK 번역 단위 테스트.

### #98 일괄 가져오기 '수정됨' 집계
- 원인: `bulk_upsert_students_impl`이 INSERT OR IGNORE 무시 시 무조건 UPDATE + `updated += 1`, 입력 내 중복 학번 미검사.
- Rust:
  1. `types.rs` `BulkUpsertResult`에 `pub unchanged: i64` (반환 구조체, 스키마 무관).
  2. 트랜잭션 전 모든 행 `validate_student_identity`, 중복 학번 수집 → 있으면 아무것도 쓰지 않고 Err: `파일 안에 같은 학번이 두 번 이상 있습니다: {g}학년 {c}반 {n}번[, …]. 한 줄만 남기고 다시 시도해주세요.` (처음 나온 순서, 중복 없이)
  3. 루프: `SELECT id, name ... WHERE grade,class_num,number` optional → 없으면 INSERT(`constraint_err`) `inserted+=1`; 있으면 `maybe_decrypt` 후 비교, 같으면 `unchanged+=1`, 다르면 UPDATE `updated+=1`.
- 프론트(표시만): `StudentBulkImportModal.vue` 결과에 unchanged 포함, 0이 아닌 항목만 `·`로 잇는 computed (`{n}명 추가` / `{n}명 이름 변경` / `{n}명 변경 없음`). catch는 `err?.message ?? String(err)`.
- (감사 반영) `src/components/AreaStudentModal.vue`도 같은 명령을 부른다: catch를 `err?.message ?? String(err)`로, 결과 표시에 unchanged 반영. 결과 문구 생성은 두 모달이 공유하는 함수 하나(예: `src/utils/` 아래 상대경로 import)로 두어 중복을 없앤다.
- 테스트: 같은 명단 두 번 → 두 번째 `0/0/N`. 이름 변경 → `updated 1`. 입력 중복 → Err에 학번, Student 0행. 키 있을 때도 같은 이름이면 unchanged.

### #99 영역 안 활동 순서
- 원인: `area.rs` get_areas의 `ORDER BY a.name ASC`에 활동 키 없음. 그리드(`record.rs`)는 `act.name ASC`.
- 변경: `ORDER BY a.name ASC, act.name ASC, act.id ASC` + 주석 `-- 활동 순서는 기록 그리드(record.rs)와 같은 이름순. 순서 컬럼은 두지 않는다.`
- 테스트: "다","가","나" 순 생성·연결 → `["가","나","다"]`.

커밋: `fix: 학생·영역·활동 저장 경로의 조용한 성공과 영문 오류 정리` + closes #96 #97 #98 #99

## 묶음 B — crypto.rs, configStore.js, SettingsSection.vue (#100)
- 원인: `enable_encryption_impl`, `change_encryption_password_impl`이 커밋 뒤 후처리(`set_crypto_state`, `remove_backup_after_success`, `purge_and_clear_pending`)를 `combine_all`로 Err 합침. 프론트는 실패로 보여 모달을 닫지 않음.
- Rust:
  1. `pub(crate) fn post_commit_warnings(results) -> Vec<String>` (Err만 모음). 주석: 커밋 이후 실패는 작업 실패가 아니라 경고 — 실패로 돌려주면 사용자가 옛 비밀번호가 유효하다고 믿는다.
  2. 두 impl과 커맨드 반환형 `Result<Vec<String>, String>`, 끝은 `Ok(post_commit_warnings([...]))`. 커밋 전 실패는 Err 유지.
  3. `set_crypto_state` 실패 문구: `{what}는 완료했지만 이번 실행에 새 키를 적용하지 못했습니다. 새 비밀번호로 잠금을 해제해주세요. ({e})`
  4. `combine_all`은 다른 호출처가 없으면 제거하고 테스트를 `post_commit_warnings` 테스트로 교체.
- 프론트: configStore의 두 액션은 invoke 결과(`?? []`)를 반환, finally 상태 갱신 유지. SettingsSection은 성공 시 모달 닫고 기존 성공 문구 + `statusEncryptWarning` ref(`작업은 완료됐지만 마무리 단계 일부가 실패했습니다.\n` + 경고 join). 표시 `<p class="text-base text-amber m-0 whitespace-pre-line">`. 제출 시작 시 비움.
- 테스트: `post_commit_warnings` 단위. CryptoState 뮤텍스 오염(thread::scope 안 panic) 후 enable → Ok(비어 있지 않은 경고, "완료했지만"), 암호화 켜짐. change도 동일 + 새 비밀번호 검증 통과. 정상 경로 하나에 `assert!(w.is_empty())`. TS: `src/stores/configStore.test.js` — 경고 반환, 거부 시에도 상태 갱신 후 재throw.

커밋: `fix: 암호화 켜기·비밀번호 변경의 커밋 후 실패를 성공+경고로 돌려준다` closes #100

## 묶음 C — project.rs (#101)
1. 키 초기화 순서: `open_project_impl`은 `clear_crypto_state`와 캐시 invalidate를 DbState 교체 앞으로. `new_project_impl`은 `set_config_impl` 성공 직후 `clear_crypto_state` 실패 시 conn drop + cleanup 후 Err. 주석: 이전 파일 키를 단 채 새 파일이 열리는 창을 없앤다. 키 제거 후 잠금 실패 시 이전 파일이 키 없이 남아 이후 "잠김" 오류로 크게 실패 — 조용하지 않아 수용.
   - 테스트: crypto 뮤텍스 오염 후 open → Err, db_path는 첫 파일 그대로. new도 Err, 파일 남지 않음.
2. 마이그레이션 실패 문구(`.unwrap_or(from)` 제거):
   - `Ok(now) if now == from` → `파일은 이전 상태 그대로입니다.`
   - `Ok(now)` → `파일은 v{now}까지 적용된 상태입니다.`
   - `Err(_)` → `파일이 어느 단계까지 적용됐는지 확인하지 못했습니다.`
   - PRAGMA 실패는 재현 불가 — 코드 검토로 확인, 커밋 본문에 명시.

커밋: `fix: 프로젝트 열기에서 키를 먼저 지우고, 마이그레이션 실패 안내를 단정하지 않는다` closes #101

## 묶음 D — snapshot.rs (#102)
- 근거: `ActivityRecordHistory.id`는 `INTEGER PRIMARY KEY AUTOINCREMENT` → 단조, 재사용 없음. `create_snapshot_impl`은 한 트랜잭션에서 히스토리 기록 후 Snapshot INSERT. 따라서 "스냅샷 시점 상태" = 기록마다 그 시점 히스토리 MAX(id) 이하의 최신 행. 암호화 재작성은 UPDATE라 id 보존, 복원은 히스토리를 쓰지 않음, Snapshot 삭제 경로 없음.
- 경계 저장: 기존 키-값 테이블 `APP_CONFIGS`에 `snapshot_history_upto:{snapshot_id}` (선례 `record_col_width:{area_id}`). DDL·암호화 컬럼 불변 → 버전 bump 조건 아님.
- 변경:
  1. `fn history_upto_key(id) -> String`.
  2. `create_snapshot_impl`: Snapshot INSERT 뒤 같은 트랜잭션에서 `SELECT COALESCE(MAX(id),0) FROM ActivityRecordHistory` → `set_config_impl`.
  3. `restore_snapshot_impl`: 키 있으면 i64 파싱(실패 시 `스냅샷 기준 정보가 손상되었습니다. id={snapshot_id}` Err), 없으면 옛 스냅샷으로 시각 기준. 조건 `AND (CASE WHEN ?2 IS NULL THEN h.changed_at <= ?1 ELSE h.id <= ?2 END)`. `COALESCE(..., '')`는 유지(DESIGN DECISIONS).
  4. 주석 갱신(시각 필터 주석, `update_snapshot_memo_impl`의 "시각으로 거른다" → "시각 또는 경계 id").
- 테스트: 같은 초 이후 변경 무시, 경계 키 없는 옛 스냅샷은 시각 기준, 손상 경계 Err, 생성 시 경계 = MAX(id). (감사 반영) 경계 키 쓰기 실패는 트랜잭션째 Err — 스냅샷이 남지 않음을 단언하는 테스트.

커밋: `fix: 스냅샷 복원을 히스토리 id 경계로 거른다` closes #102

## 묶음 E — engine.rs / replace.rs (#103, #104)
### #103
- `engine.rs`에 `pub fn validate_replacement_refs(re: &Regex, replacement: &str) -> Result<(), String>` — regex 크레이트 확장 규칙 모사: `$$` 리터럴, `${name}`(닫는 `}` 없으면 리터럴), 그 외 `[0-9A-Za-z_]` 최장 이름(비면 리터럴). 숫자면 `idx < captures_len()`, 아니면 `capture_names`에 존재.
- 문구: `바꿀 텍스트의 '{원문 참조}'에 해당하는 캡처 그룹이 찾을 텍스트에 없습니다. 그룹 번호 뒤에 글자를 바로 붙이려면 '${1}글자'처럼, 문자 그대로의 $는 '$$'로 적어주세요.`
- `validate_replace_rule`(is_regex) 와 `validate_rules`(켜진 정규식 규칙, 접두 `정규식 규칙 (패턴 '{old_text}'): `)에 적용. 꺼진 규칙은 검사 안 함.
- 테스트: 통과 `$1`,`${1}`,`$$5`,`$1은`,`$y`,`${y}x` / 실패 `$2`(그룹 1개),`$abc`,`$1a`,`${5}`. validate_rules, replace_tests, rule_import_tests.
### #104
- `apply_default_replace_rules_impl`의 정규식 블록을 `validate_replace_rule(...).map_err(|e| format!("기본 규칙이 올바르지 않습니다 (찾을 텍스트 '{old_text}'): {e}"))?`로.
- 테스트: 빈/공백 찾을 텍스트 → Err, ReplaceRule 0행. 기존 문구 단언 갱신. 실제 기본 규칙(`src/data/defaultReplaceRules.ts`)이 새 검사를 통과하는지 확인.

커밋: `fix: 치환 규칙의 없는 캡처 그룹 참조와 기본 규칙의 빈 찾을 텍스트를 막는다` closes #103 #104

## 묶음 F — record.rs (#105)
- `preview_import_records_impl`의 `"활동 #{}"` 대체 → `가져올 활동을 찾을 수 없습니다(이미 삭제되었을 수 있습니다). 활동 목록을 새로 고친 뒤 다시 시도하세요. id={}` Err. 주석: 미리보기와 적용이 어긋나면 안 된다.
- `bulk_import_records_impl` INSERT 오류도 `constraint_err`로 (A의 FK 번역 재사용).
- 테스트: 없는 activity_id 미리보기 → Err.

커밋: `fix: 가져오기 미리보기에서 없는 활동을 오류로 알린다` closes #105

## 순서
A → F → E → B → C → D. 커밋은 `git commit -S`, Claude·Co-Authored-By 문구 금지.
