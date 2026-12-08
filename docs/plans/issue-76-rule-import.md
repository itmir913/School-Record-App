# #76 치환 규칙·유의어 일괄 추가·내보내기 — 구현 계획

상태: **계획 (Rust 미구현, 승인 대기)**. 프론트엔드(모달·헤더 단추·스토어·내보내기)는 들어가 있다.

## 1. 원칙

- 프론트는 **열만 짝짓는다.** 값 해석·검증·추가/갱신 판정·저장은 전부 Rust.
- 미리보기와 저장은 **같은 판정 함수** 하나를 쓴다. 저장은 판정을 트랜잭션 안에서 다시 계산한 뒤 적용한다
  (미리보기 후 DB가 바뀌었어도 저장 시점의 상태로 판정한다).
- **열은 한곳에서만 정의한다** — `src/data/ruleImport.ts`의 `fields`. 내보내기·샘플·자동 인식이 모두 여기서 머리글을 얻는다.
  샘플 데이터는 실제 데이터와 같은 모양으로 `src/services/ruleExport.ts`에 두고 내보내기와 같은 행 변환·저장 함수를 지난다.
- 오류 행은 건너뛰고 나머지는 한 트랜잭션으로 저장한다. 건너뛴 수를 결과로 돌려준다(조용히 버리지 않는다).

## 2. 커맨드 계약

새 구조체는 모두 `#[serde(rename_all = "camelCase")]` (기존 `ReplaceRule`은 snake_case이므로 섞지 말 것).

| 커맨드 | 입력 | 출력 |
|---|---|---|
| `preview_replace_rule_import` | `rows: Vec<ReplaceImportRow>` | `ImportPreview<ReplacePreviewItem>` |
| `import_replace_rules` | 같음 | `ImportResult { added, updated, skipped }` |
| `preview_synonym_import` | `rows: Vec<SynonymImportRow>` | `ImportPreview<SynonymPreviewItem>` |
| `import_synonyms` | 같음 | `ImportResult` |

- `ReplaceImportRow { row, oldText, newText, isRegex, enabled, priority }` — `row`는 파일 행 번호(머리글 = 1), 나머지는 원문 문자열.
- `SynonymImportRow { row, group, word }`.
- `ImportPreview { items, summary: { add, update, same, error } }`. `add/update/same`은 항목(규칙·그룹) 수, `error`는 **행** 수.
- `ReplacePreviewItem { rowLabel, status, oldText, newText, isRegex, enabled, priority, changes: Vec<String>, message: Option<String> }`
  — `priority`는 **실제로 매겨질 값**.
- `SynonymPreviewItem { rowLabel, status, group, words, added, message }` — `rowLabel`은 그 그룹의 원본 행들(연속이면 `2–4`, 아니면 `2, 5`).
- `status`: `add | update | same | error`.
- 저장 후 목록 다시 읽기는 스토어가 한다. 다시 읽기만 실패하면 "저장은 됐지만 목록을 다시 읽지 못했다"로 따로 알린다(가져오기 실패로 보이지 않게).

## 3. 치환 규칙

### 값 해석
- `oldText`/`newText`: **trim하지 않는다.** 공백 하나로 바꾸는 규칙(`\s{2,}` → `' '`)이 있다.
- `isRegex`/`enabled`: trim 후 대소문자 무시로 `true`/`false`만 받는다. 빈 칸은 `isRegex=false`, `enabled=true`. 그 밖의 값은 행 오류.
  엑셀의 참/거짓 칸은 프론트 `cellValue`를 거쳐 `"true"`/`"false"`가 된다.
- `priority`: trim 후 빈 칸 허용. 값이 있으면 0 이상 정수만(`2.5`, 음수, 글자는 행 오류). 엑셀 숫자 칸 `2`는 `"2"`로 온다.

### 검증
- 기존 `validate_replace_rule_for_save(old, new, is_regex, enabled)`를 그대로 쓴다.
  빈 찾을 텍스트, 찾을 == 바꿀, 켜진 정규식의 문법 오류 → 행 오류. 꺼진 규칙의 깨진 정규식은 허용(내보냈다 다시 넣어도 왕복된다).

### 같은 규칙 판정 — 소유자 결정: **찾을 텍스트가 같으면 같은 규칙**
- 정규식 사용·활성화·바꿀 텍스트·우선순위는 갱신할 속성이다. 파일에서 정규식을 끄면 기존 규칙의 정규식이 꺼진다.
- 파일 안에서 같은 찾을 텍스트가 다시 나오면 뒤 행은 오류(`N행과 찾을 텍스트가 같습니다`).
- DB에 같은 찾을 텍스트의 규칙이 **둘 이상**이면(스키마가 `UNIQUE(old_text, new_text)`라 가능) 갱신 대상을 정할 수 없다.
  **미결정:** (가) 그 행을 오류로 둔다, (나) 찾을·바꿀 텍스트가 둘 다 같은 규칙이 있으면 그것을 대상으로 삼는다.
  (가)는 그런 DB를 내보냈다 다시 넣으면 그 행들이 오류가 된다(왕복 실패). (나)는 왕복이 되지만 "찾을 텍스트만 본다"에 예외가 생긴다.

### 판정
- 대상 없음 → `add`. 대상 하나 → 바꿀 텍스트·정규식 사용·활성화·우선순위 중 다른 것이 있으면 `update`(바뀌는 항목을 `changes`에, 예: `정규식 사용 FALSE → TRUE`), 없으면 `same`.
- 정규식 사용이 바뀌고 바꿀 텍스트에 `$`가 있으면 `changes`에 경고를 붙인다(정규식 경로만 `$1`을 캡처 참조로 해석한다).

### 우선순위
- 갱신 행에서 빈 칸 → 지금 우선순위 유지.
- 새 규칙에서 빈 칸 → **max(DB의 최대 우선순위, 파일에 적힌 우선순위의 최대) + 1**부터 파일 순서대로 1씩 늘린다.

### 저장
- 새 규칙은 `INSERT OR IGNORE`가 아니라 일반 `INSERT`(충돌이 조용히 무시되지 않게).
- 갱신은 `UPDATE ... WHERE id = ?`, 바뀐 행 수가 1이 아니면 오류.
- 저장 후 `ReplaceCache`를 무효화한다(기존 create/update와 같다).

## 4. 유의어

### 값 해석
- 그룹·단어 모두 **trim**. 대소문자는 그대로(정확히 일치, SQLite UNIQUE와 같다).
- 그룹이 비면 행 오류(단어가 있든 없든).
- 그룹은 있고 단어가 비면 **그룹만 보장**한다 — 새 그룹이면 만들고, 있으면 변경 없음. 내보내기가 빈 그룹을 이 모양으로 쓰므로 빈 그룹도 왕복된다.

### 판정
- 같은 그룹 이름의 행을 모은다(첫 등장 순서).
- 파일 안 같은 그룹의 중복 단어, DB에 이미 있는 단어 → 오류 아님, 더할 단어(`added`)에서 뺀다.
- 그룹이 DB에 없음 → `add`(빈 그룹 포함). 있음 → 더할 단어가 있으면 `update`, 없으면 `same`.
- **기존 단어는 지우지 않는다(선택지 없음).** 단어 삭제는 화면에서 한다 — 안내 문구에 적었다.

### 저장
- 새 그룹은 기존 `create_synonym_group_impl`, 단어는 일반 `INSERT`(판정에서 이미 걸렀으므로 충돌은 곧 오류).
- 수동 추가 경로의 trim(지금 `InspectSection.vue`에 있음)도 같은 Rust 정규화 함수로 옮기는 것은 이번 범위 밖으로 둔다(별도 정리).

## 5. 내보내기 ↔ 일괄 추가 일치 잠금

`src/services/ruleExport.test.ts`(vitest):
1. 모든 명세에서 `header`를 자동 인식 규칙(소문자·공백 제거)으로 바꾼 값이 그 필드의 `aliases[0]`과 같다.
2. 별칭이 필드끼리 겹치지 않는다.
3. `buildWorkbook`으로 만든 버퍼를 `loadXlsxRows` → 자동 인식으로 다시 읽으면 모든 필드가 매핑되고 값이 같다
   (`' '`, `'=a'`, 줄바꿈, `false`/`true`, `0`, 빈 그룹 행 포함).

이를 위해 열 자동 인식을 `spreadsheet.ts`의 `detectColumns(headers, fields)`로 뽑아 학생·규칙 모달이 함께 쓴다.

## 6. 프론트엔드 남은 정리

- 손으로 고른 열에 "자동" 배지가 붙는다 → 자동 인식된 열만 "자동", 손으로 고른 열은 "선택됨".
- 이전 미리보기 실패 문구가 다음 미리보기가 성공해도 남는다 → 미리보기 시작 시 지운다.
- 표 머리글 `text-caption`에 예외 사유 주석.

## 7. Rust 테스트 (구현 시)

`src-tauri/src/tests/rule_import_tests.rs`:
- 값 해석: TRUE/true/True/빈 칸/잘못된 값, 우선순위 빈 칸·정수·소수·음수·글자.
- 판정: 추가/갱신/변경 없음, 정규식 끄기 갱신, 파일 안 중복, DB 다중 대상(결정에 따라), 꺼진 규칙의 깨진 정규식 허용.
- 우선순위 매기기: 빈 칸 새 규칙이 max(DB, 파일) + 1부터 순서대로.
- 유의어: trim, 빈 단어 행 = 그룹 보장, 중복·기존 단어 무시, 기존 단어 보존.
- 왕복: 내보내기 모양 그대로 넣으면 전부 `same`.
- 미리보기와 저장의 판정이 같다.
