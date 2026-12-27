# 계획: 명단 해석 공용 서비스 (`src/services/roster.ts`)

상태: **계획 (구현 전) — 개정 5 (2026-12-26)**. 소유자 결정 → Opus 감사 승인 → 구현 순서로 진행한다.
선행 작업: [빠른 시작](quick-start.md)이 같은 해석을 네 번째로 복제하지 않도록 먼저 공용화한다.

## 목적
학생 명단(학년·반·번호·이름) 해석이 세 화면에 따로 있다. 같은 파일이 화면마다 다르게 받아들여지고,
빠른 시작이 붙으면 네 번째 사본이 생긴다. 열 인식·값 검증·빈 행·중복·행 번호·제외 사유를 **순수 함수**로 모으고,
**모든 가져오기 화면에 같은 규칙**을 적용한다. 화면마다 다른 것은 "한 행이 무엇을 쓰는가"뿐이고, 행을 판정하는 방법은 같다.

## 범위
- 프론트엔드 공용화 + 통일 규칙에 필요한 Rust 변경(`commands/record.rs`의 기록 가져오기·미리보기, `commands/student.rs`의 중복 판정, `types.rs`).
  `schema.sql`·`SCHEMA_VERSION` 변경 없음.
- 파일 읽기(`useSheetFile`, `spreadsheet.ts`의 CSV 인코딩·BOM·xlsx 폴백)는 이미 공용이라 건드리지 않는다.
- 기록 가져오기의 기록 부분(A/B 타입, 미리보기 표시)은 아래 규칙에 필요한 만큼만 고친다(행 번호, 중복, 제외, 새 활동 미리보기).

## 현재 동작 비교 (커밋 1이 이 동작을 테스트로 고정한다)

파일 약칭: **IS** = `src/sections/ImportSection.vue`(기록 가져오기), **SB** = `src/components/StudentBulkImportModal.vue`(학생 일괄 추가),
**AS** = `src/components/AreaStudentModal.vue`(영역 일괄 배정). 줄 번호는 2026-12-26 master(a25a0e0) 기준.
**[차이]** 표시는 화면끼리 동작이 다른 곳.

| 항목 | IS | SB | AS |
|---|---|---|---|
| 별칭표 | `STUDENT_COL_ALIASES` + `RECORD_COL_ALIASES`(학번 포함) (IS:36, `data/columnAliases.ts`) | `STUDENT_COL_ALIASES` | `STUDENT_COL_ALIASES` |
| 열 인식 | `detectColumns`(`spreadsheet.ts`) | 같음 | 같음 |
| 못 찾은 열 **[차이]** | Step 3에서 직접 지정, 필수 열 없으면 다음 막힘 | 수동 지정 드롭다운 | 즉시 오류 "열 자동 감지 실패", 수동 지정 없음 |
| 같은 열 중복 지정 **[차이]** | 다음 막힘 | 검사 없음 | 해당 없음(자동만) |
| 학번 한 열 **[차이]** | 지원(`parseStudentId`. 학번 열이 있고 학년·반·번호 열이 하나도 없으면 자동 전환) | 미지원 | 미지원 |
| 학년·반·번호 변환 | `Number(cell)` + `isValidIdentityPart` | 같음 | 같음 |
| `Number` 특이값 | `"1e0"`·`"0x1"`·`" 1 "` → 1로 통과. 공통 | 공통 | 공통 |
| 빈 이름 **[차이]** | 허용(`null`). 이미 있는 학생이면 기존 이름 유지(저장된 이름이 비어 있으면 채움), **없는 학생이면 Rust가 "이름 없음"이라는 이름으로 새로 만든다**(`record.rs`의 `bulk_import_records_impl`, 미리보기도 같은 이름 표시) | "이름 없음" 사유로 오류 행 | 조용히 제외(개수만) |
| 빈 행 **[차이]** | 모든 칸이 빈 행 제외(`isBlankRow`) | 식별 네 칸이 모두 빈 행 제외(다른 칸에 값이 있어도) | 식별 네 칸 기준 |
| 제외 행 안내 **[차이]** | 일반 파일은 개수만. **나이스 양식은 이미 파일 행 번호 + 사유**(`neisSkipLines`, `NEIS_SKIP_LABELS`, IS ~190-200) | 파일 행 번호 + 사유 | 개수만 |
| 파일 행 번호 | 나이스 제외 행만. 일반 파일은 빈 행을 거르면서 잃는다 | `dataFirstRow`/`neisRowNumbers`로 파일 그대로 | 없음 |
| 파일 안 같은 대상 중복 **[차이]** | 같은 학생·같은 활동은 **뒤 행이 대신하고 경고**(345572e) | 프론트는 거르지 않지만 **Rust `bulk_upsert_students_impl`이 거부**하고 학번 목록을 보인다(`commands/student.rs:129-148`). 아무것도 쓰지 않는다 | 같음(Rust 거부). 오류 문구가 그대로 뜬다 |
| 나이스 양식 | `detectNeisForm(...,'recordImport')` → `toTypeB` | `'studentRoster'` → `toRosterTable` | 같음 |
| 나이스 중복 | `toTypeB`가 같은 학생·활동 행 모두 제외(`neisImport.ts` ~188-197) | `toRosterTable`이 네 값 동일 행 첫 행만 남긴다(~128-130, Rust까지 가지 않음) | 같음 |
| 저장 시점 | 미리보기 후 | 미리보기 후 버튼 | **파일을 넣는 즉시** upsert |

## 결정됨 — 2026-12-26 소유자: 하나의 규칙

1. **이름.** 학생을 등록하는 화면(학생 일괄 추가·영역 일괄 배정·빠른 시작)은 빈 이름 = 그 행 오류(등록 불가).
   기록 가져오기는 빈 이름을 허용하고, 이미 있는 학생이면 기존 이름을 유지한다. 단 **모든 화면 공통으로 이름 없이 새 학생을 만들지 않는다.**
   새 학생인지는 DB를 봐야 알므로 **Rust가 판정·보고한다**. `"이름 없음"` 자동 생성은 제거한다.
   - 이것은 화면별 옵션이 아니다. 규칙은 "새 학생은 이름이 있어야 한다" 하나이고, 등록 화면은 모든 행이 새 학생 후보라 프론트에서 바로 오류가 된다.
   - **이름 판정은 행이 아니라 학생 단위이고 파일 전체를 본다.** 어떤 행은 이름이 비고 다른 행에 이름이 있으면 그 학생은 이름이 있는 것이다
     (행 순서와 무관). 파일 어디에도 이름이 없는 새 학생만 그 학생의 모든 행을 사유와 함께 제외한다(등록 화면에서는 오류).
   - 이름은 앞뒤 공백을 지운 값으로 판정하고, 지우고 나서 비면 이름이 없는 것이다. 프론트와 Rust가 같다.
   - **판정 순서**(등록 화면·기록 가져오기 공통): ① 학생 단위로 이름을 정한다(이름이 빈 행은 같은 학생의 이름 있는 행에 흡수)
     → ② 규칙 2로 중복을 합친다(빈 이름은 비교에서 빠진다. 서로 다른 비지 않은 이름은 오류) → ③ 이름이 끝내 없는 학생을 규칙 1로 처리한다.
     행 단위로 먼저 합치거나 거르면 "빈 이름 행 + 이름 있는 행"이 충돌이나 오류로 잘못 보인다.
2. **같은 내용은 하나, 다른 내용은 오류**(모든 화면 공통, 규칙 B). "한 행이 쓰는 대상"(명단 = 학생, 기록 = 학생+활동)이 여러 번 나올 때,
   **그 화면이 쓰는 값이 완전히 같으면 하나로 친다**(충돌 아님). 하나라도 다르면 **오류로 막고 행 번호를 보인다.**
   - 비교하는 값: 명단은 해석한 학년·반·번호와 trim한 이름, 기록은 학생·활동과 trim한 내용. 기록의 이름은 학생 단위 규칙(1·3)이 따로 본다.
   - `toRosterTable`의 동일 행 합치기를 이 공용 규칙으로 정식화한 것이며, 기록 가져오기에도 똑같이 적용한다.
   - 기록 가져오기의 "뒤 행으로 대신 + 경고"와 나이스 경로의 "중복 행 모두 제외"는 둘 다 이 규칙으로 바뀐다.
3. **새 학생의 이름이 행마다 다르면 오류**(규칙 C, 행 번호 표시).
   저장된 이름이 있는 기존 학생은 파일의 이름을 쓰지 않으므로 오류가 아니다.
   저장된 이름이 **빈** 기존 학생은 아래 "추가 결정" 참고.
4. **빈 행** = 모든 칸이 빈 행뿐(`isBlankRow`). 값이 일부라도 있는데 학생을 읽을 수 없는 행은 **제외**(사유 포함). 비고만 있는 행도 제외로 보인다.
5. **제외 안내**: 모든 화면에서 파일 행 번호 + 사유. 앞 몇 행 + "외 N행"(N은 실행 시 값).
   `formatExcluded`가 IS의 `neisSkipLines`·`NEIS_SKIP_LABELS`를 흡수한다(`활동 이름 칸이 빈 행` 사유 포함).
6. **학번 한 열**(현행 `parseStudentId` 형식)을 모든 화면에서 읽는다(이번 범위). 학번 열과 학년/반/번호 열이 함께 있으면 **학년·반·번호가 우선**한다
   (학년·반·번호 열이 일부만 있는 경우도 현행처럼 학년·반·번호 방식이고, 빠진 열을 안내한다).
7. **열 자동 감지 실패 시 수동 지정**을 IS·SB에서 제공. **AS는 예외**: 파일을 넣으면 바로 처리하는 간이 경로라
   열 지정 UI를 두지 않고, 빠진 열 이름을 담은 오류로 끝낸다(2026-12-26 소유자 결정, 나중에 바꿀 수 있음. CLAUDE.md 의도된 설계).
8. **같은 열을 두 필드에 지정 금지**(모든 화면).
9. `Number("1e0")`·`Number("0x1")` 특이값은 이번엔 유지. 공용화 뒤 `roster.ts` 한곳에서 고친다(후속).

## 추가 결정 (2026-12-26 소유자)

- **저장된 이름이 빈 기존 학생**인데 파일의 행마다 서로 다른 비지 않은 이름이 있으면 **오류로 막고 행 번호를 보인다**
  (파일의 이름을 저장하게 되므로 규칙 3과 같은 경우). Rust 테스트에 이 경우를 넣는다.

## API — `src/services/roster.ts` (순수 함수, DB·Store 접근 없음)

```ts
export type RosterIssue = 'gradeInvalid' | 'classInvalid' | 'numberInvalid' | 'nameEmpty'
  | 'studentIdUnreadable' | 'activityNameEmpty' | 'newStudentNameEmpty'
export interface RosterColumns { grade: number|null; classNum: number|null; number: number|null; name: number|null; studentId: number|null }
export interface RosterRow { grade: number; classNum: number; number: number; name: string; fileRow: number; cells: unknown[] }
export interface RosterExcluded { fileRow: number; issues: RosterIssue[] }
export interface RosterDuplicate { key: string; label: string; fileRows: number[] }

detectRosterColumns(headers): RosterColumns                     // 학번 별칭 포함, 모든 화면 같은 표
rosterColumnProblems(cols): { missing: string[]; reused: string[] } // 규칙 6·7·8, 한국어 라벨. {학번, 이름}이면 완전한 것으로 본다
parseRoster(table: { rows: unknown[][]; rowNumbers: number[] }, cols): { rows: RosterRow[]; excluded: RosterExcluded[] }
resolveNames(rows: RosterRow[]): RosterRow[]                    // 판정 순서 ①. 같은 학생의 빈 이름 행에 이름을 채운다(서로 다른 이름은 그대로 둔다)
mergeRows<T extends { fileRow: number }>(rows: T[], target: (r: T) => string, written: (r: T) => string)
  : { rows: (T & { fileRows: number[] })[]; conflicts: RosterDuplicate[] } // 규칙 2. 합친 행의 번호를 모두 남긴다
requireNames(rows): { rows; excluded: RosterExcluded[] }        // 판정 순서 ③. 학생 단위. 제외에는 그 학생의 모든 행 번호
readRosterTable(fileRows, firstRow): { headers; rows; rowNumbers; neisForm|null }
formatExcluded(excluded): string                                 // 규칙 5 "N행 학년 오류 … 외 N행"
ROSTER_ISSUE_LABELS: Record<RosterIssue, string>
```

- 화면별 플래그(`requireName`, `dedupe`/`keepLast`, `nameConflicts`)는 두지 않는다. 이름이 빈 행은 `nameEmpty` 없이 `name: ''`로 돌려주고,
  등록 화면은 `resolveNames` → `mergeRows` → `requireNames` 순서로 부른다. `requireNames`는 **행이 아니라 학생 단위**다:
  어느 행에도 이름이 없는 학생만 오류다 — 규칙 1의 "새 학생" 판정이 등록 화면에선 항상 참이기 때문이다.
  기록 가져오기는 빈 이름을 그대로 넘기고 Rust가 같은 순서(이름 결정 → 중복 → 새 학생 이름 확인)로 판정한다.
- `parseStudentId`·`isValidIdentityPart`(`studentId.ts`), `detectColumns`·`isBlankRow`(`spreadsheet.ts`), `toRosterTable`·`detectNeisForm`(`neisImport.ts`)는 이동하지 않고 가져다 쓴다.
- 학번 별칭은 `RECORD_COL_ALIASES`에서 명단 쪽 별칭으로 옮긴다(**커밋 2**).

## 기록 가져오기: 중복 키와 행 번호

- **중복 키는 학생 + 해석된 활동**이다. 활동은 매칭을 끝낸 뒤의 값(기존 활동 id, 또는 새 활동 이름)이고, `SKIP_ACTIVITY` 열은 빼고 본다.
  파일의 두 열(또는 두 활동명)이 한 기존 활동에 연결된 경우와 B타입의 같은 머리글이 반복된 경우(IS ~155-160)도 여기서 걸린다.
- **프론트 사전 검사는 적용 전에** 끝낸다(Step 5 진입 시). 오류가 있으면 아무것도 만들지 않고 막는다. (2026-12-27부터 새 활동은 적용 명령이 같은 트랜잭션 안에서 만든다 — `import-new-activity-collision.md`.)
  새로 만들 활동 목록도 **제외 행을 뺀 뒤 남은 기록**에서 뽑는다.
- 행 번호를 잃지 않게 한다.
  - 일반 파일: `rawData`를 거를 때 파일 행 번호를 함께 보관한다.
  - 나이스: `toTypeB`의 결과 표는 학생당 한 줄이라 행 번호가 사라진다. 칸마다 원본 행 번호 목록(`cellRows`)을 함께 돌려주고,
    같은 학생·활동에서 내용이 다른 것은 `conflicts: RosterDuplicate[]`로 돌려준다(가져오기를 막는다). `duplicateStudentActivity` 제외 사유는 없앤다.
  - 나이스: `toTypeB`는 지금 학생의 첫 비지 않은 이름만 남긴다. 규칙 3을 위해 (학생, 이름, 행 번호)를 모두 돌려준다.
  - 나이스 명단(`toRosterTable`)의 네 값 동일 행 합치기는 **그대로 둔다**(규칙 B와 같은 동작). 합친 행의 번호는 첫 행만 남는
    현행을 유지하므로 `neisImport.test.ts`의 `rowNumbers` 단언도 바뀌지 않는다.
- **Rust 미리보기의 중복 키**: `activity_id > 0`이면 id, `activity_id = 0`이면 trim한 `activity_name`. 새 활동은 모두 id 0으로
  오므로 id만 보면 같은 학생의 서로 다른 새 활동이 거짓 충돌이 된다. Rust 테스트: 같은 학생 + 새 활동 이름 둘 → 충돌 아님.
- **미리보기 항목과 가져올 기록의 짝**: Rust 미리보기 결과 `items`는 **보낸 순서 그대로, 제외되지 않은 기록 하나당 한 항목**이다
  (프론트가 동일 행을 이미 합쳐 보내므로 Rust는 합치지 않는다; 제외는 `excluded`로만 돌려주고 `items`에서 빠진다).
  프론트는 보낸 기록의 `previewKey`를 Rust 항목에 붙여 v-for key·`checkedKeys`·`doImport`의 조회에 쓴다 —
  `${activity_id}-학년-반-번호`로 key를 다시 만들지 않는다(IS ~443-445, 512, 576; 새 활동끼리 `0-…`로 겹친다).
  순서를 맞추려고 Rust 항목에 보낸 기록의 index(`input_index: usize`)를 담고, 프론트는 index로 짝짓는다.

## Rust 변경

타입(`src-tauri/src/types.rs`):

```rust
ImportRecordInput  { ..., name: Option<String> /* 유지 */, rows: Vec<i64>, activity_name: Option<String> } // 새 활동은 activity_id = 0 + activity_name
ImportStudentName  { grade: i64, class_num: i64, number: i64, name: String, row: i64 }
ImportExcludedStudent { grade: i64, class_num: i64, number: i64, rows: Vec<i64>, reason: ImportExcludeReason }
#[serde(rename_all = "camelCase")]
enum ImportExcludeReason { NewStudentNameEmpty }                     // → "newStudentNameEmpty"
PreviewImportResult { items: Vec<PreviewImportItem>, excluded: Vec<ImportExcludedStudent> }
PreviewImportItem  { ..., input_index: usize }  // 보낸 기록의 위치. 프론트가 previewKey를 붙이는 데 쓴다
```

- 두 커맨드는 `records`와 함께 `names: Vec<ImportStudentName>`를 받는다. `names`는 **파일 전체의 읽을 수 있는 행**에서 모은 비지 않은 이름이다
  (내용이 비었거나 `SKIP_ACTIVITY`라 기록이 되지 않는 행 포함).
  **이름 판정(규칙 1·3)의 원천은 `records[].name` ∪ `names`다.** `ImportRecordInput.name`을 남기므로 `names` 없이 이름을 넘기는 기존 테스트
  (`test_bulk_import_creates_new_student`, `*_result_counts`, `test_preview_new_student_shows_empty_existing_content` 등)의 단언이 그대로 성립한다.
  학생을 만들거나 빈 이름을 채울 때는 첫 행의 `name`이 아니라 이 판정 결과를 쓴다.
- Rust는 `ImportStudentName.name`과 기록의 `name`을 trim하고, trim 뒤 빈 값은 이름 없음으로 본다.
- **제외는 행이 아니라 학생 단위다.** 나이스 B 표는 한 행이 기록 여러 건이 되고, 내용이 같아 합친 행들은 기록 한 건에 행 번호(`cellRows`)가 여러 개다.
  행 번호 하나로 제외를 돌려주면 일부 기록이 남거나 안내에서 행이 빠진다. 그래서 학번과 `rows`를 함께 돌려주고,
  **프론트는 학생 식별(학년·반·번호)로 기록을 뺀다.** `rows`는 안내용이며, 그 학생의 기록 `rows`를 모두 모은 것이다.
- 미리보기는 `activity_id`가 0인데 `activity_name`이 없거나 trim 뒤 빈 항목을 오류로 거부한다.
- `preview_import_records_impl`은 `PreviewImportResult`를 돌려준다. **새 활동 항목도 받는다**(`activity_id` 0, 이름은 `activity_name`,
  기존 내용은 빈 값). 지금은 새 활동으로 가는 기록이 미리보기를 건너뛰어(IS ~498-537) "새 학생 + 빈 이름"을 검사할 수 없다.
  기존 활동 id가 없으면 오류인 현행 동작은 유지한다.
- 프론트는 미리보기의 `excluded` 학생의 기록을 **적용 전에 모두 빼고**, 행 번호와 사유를 안내에 보인다. 제외 안내는 조용히 사라지지 않게 Step 5와 결과 화면에 남긴다.
- `bulk_import_records_impl`: 쓰기 전에 같은 판정 함수로 방어 검사를 하고, 걸리면 **거부한다**(아무것도 쓰지 않는다).
  "새 학생 + 이름 없음"이 적용까지 온 경우도 거부다. 적용은 제외를 하지 않으므로 `BulkImportResult`에는 제외 목록을 두지 않는다.
  같은 학생+활동의 같은 내용은 하나로 저장한다. `"이름 없음"` 제거.
- 거부 문구는 `student.rs` ~140-145의 형식을 따르되 활동 이름을 넣는다. 예:
  `파일 안에 같은 학생·같은 활동의 내용이 서로 다른 행이 있습니다: 1학년 1반 1번 · 활동명(3행, 7행). 한 줄만 남기고 다시 시도해주세요.`
  새 학생의 이름 충돌도 같은 형식(`… 이름이 서로 다른 행이 있습니다: 1학년 1반 1번(3행, 7행) …`).
- `bulk_upsert_students_impl`: 같은 학번·같은 이름은 하나로 치고, 이름이 다르면 현행 문구로 거부한다(규칙 2).
  "같은 이름"은 **암호화 전의 평문을 trim해** 비교한다. 입력끼리의 비교와 기존 행과의 비교(`maybe_decrypt`로 푼 값) 모두 같고,
  저장하는 이름도 trim한 값이다.
- **미리보기가 실패하면 가져오기를 막는다.** 지금은 그대로 넣는데(IS `doImport`), 그러면 제외 행이 빠지지 않아 적용이 거부되고
  그 전에 만든 빈 활동이 남는다. Step 5의 다음 조건(IS ~138, `!previewLoading.value`)에 `!previewError.value`를 더하고,
  `doImport`의 "미리보기가 실패해 항목이 없으면 그대로 넣는다" 주석(IS ~578)과 Step 5 오류 안내의
  "다음 단계로 진행하면 모든 항목이 가져와집니다" 문구(IS ~1068)를 "가져올 수 없다"는 새 동작에 맞게 고친다. CLAUDE.md의 낮음 등급 "나이스 양식에서 미리보기가 실패해도 진행" 항목이 함께 해소되므로 그 줄을 지운다(커밋 2).
- 프론트 Store(`record.js`)의 인자·결과 타입도 함께 고친다. 조용한 누락 금지.

## 구현 순서
1. **커밋 1 — 이동만**: 각 화면의 `.vue` 안 해석 로직을 **그대로** `roster.ts`의 **화면별 함수**로 옮기고(IS용·SB용·AS용),
   그 함수에 현행 동작을 고정하는 특성 테스트를 쓴다(위 표 그대로). 별칭표는 옮기지 않는다. 기존 테스트는 모두 수정 없이 통과한다
   (`test_bulk_import_uses_default_name_when_none`은 현행 동작 고정으로 남는다).
2. **커밋 2 — 화면별 함수를 공용 함수로 합치고 통일 규칙 1~6·8** 적용: 프론트 세 화면 + Rust 변경 + 학번 별칭 이동.
   바뀌는 기대값(변경 이유를 커밋 메시지에):
   - `record_tests.rs`의 `test_bulk_import_uses_default_name_when_none` → 학생을 만들지 않고 거부.
   - `neisImport.test.ts`의 동아리 중복 테스트(~93-103, "두 행 모두 뺀다") → 내용이 다르면 행 번호가 든 충돌, 같으면 하나.
   - 특성 테스트 중 결정으로 바뀌는 것.
   - 시그니처 변화에 따른 컴파일 수정: `ImportRecordInput`을 직접 만드는 Rust 테스트(`record_tests.rs`, `crypto_cmd_tests.rs`,
     `migration_v2_tests.rs`, `snapshot_tests.rs`)와 미리보기 결과를 읽는 테스트. 단언은 바꾸지 않는다.
   화면 순서는 IS → SB → **AS 마지막**(파일을 넣는 즉시 저장하므로).
3. ~~커밋 3 — AS 열 지정 UI~~: 하지 않는다(규칙 7의 AS 예외, 2026-12-26 소유자 결정).
빠른 시작은 처음부터 이 서비스만 쓴다.

## 테스트 계획
- 새 `src/services/roster.test.ts`: 열 인식(별칭·공백·대소문자·왼쪽 우선·학번 열·학번과 학년/반/번호 공존), 열 문제(누락·재사용·{학번, 이름}), 0·음수·소수·`"1반"`·`"3번"`·빈 칸,
  이름 trim·빈 이름, 빈 행(모든 칸)과 비고만 있는 행(제외), 파일 행 번호(일반·나이스), `mergeRows`(같으면 하나·다르면 충돌, 학생 키·학생+활동 키), 제외 안내 문구, `Number` 특이값 현행 고정.
  - 같은 학생의 빈 이름 행 + 이름 있는 행 → 이름 있는 학생 한 명(행 순서 무관, 제외·충돌 없음).
  - 같은 학생의 서로 다른 비지 않은 이름 두 개 → 행 번호가 든 오류.
- Rust(`record_tests.rs`):
  - 없는 학생 + 파일 어디에도 이름 없음 → 미리보기는 제외 보고, 적용은 거부(`"이름 없음"` 학생 없음).
  - 빈 이름 행이 먼저이고 뒤 행에 이름이 있는 새 학생 → 그 이름으로 생성. 이름이 `names`에만 있는 경우 포함.
  - 새 학생의 이름이 행마다 다름 → 행 번호가 든 오류. 있는 학생 + 빈 이름 → 기존 이름 유지.
  - 같은 학생+활동: 같은 내용은 하나, 다른 내용은 오류이고 아무것도 쓰지 않음. 미리보기도 같은 판정.
  - 새 활동 항목의 미리보기. `activity_id` 0 + 활동 이름 없음·공백 → 오류.
  - 공백만 있는 이름은 이름 없음. 제외는 학생 단위이고 그 학생의 행 번호를 모두 담는다.
- Rust(`student_tests.rs`): 같은 학번·같은 이름(앞뒤 공백만 다른 것 포함)은 하나, 다른 이름은 거부(기존 테스트 유지).
- 커밋 2에서 수정 없이 통과해야 하는 기존 테스트: `studentId.test.ts`, `spreadsheet.test.ts`, `neisExcelForms.test.ts`,
  `ruleExport.test.ts`, `importPreview.test.ts`, `student_tests.rs`의 기존 테스트 함수. 전체 `npm run ci`(검증은 push 후 GitHub CI).

## CDP 수동 점검 (스크린샷 대신 DOM 값으로)
**공용 시험 파일 한 벌**을 세 화면에 똑같이 넣는다: 일반 CSV(BOM), xlsx(빈 행·비고만 있는 행·같은 학생의 동일 행·값이 다른 행·`1반`·빈 이름·학번 한 열 시트),
나이스 명단 양식, 나이스 기록 양식.
- **SB**: 유효/제외 행 수, 제외 행의 파일 행 번호·사유, 중복 오류 문구, 가져온 뒤 학생 수.
- **AS**: 선택된 학생 수, 제외 안내·행 번호, 충돌 시 아무것도 저장되지 않았는지, 열을 못 찾을 때 빠진 열 이름이 담긴 오류.
- **IS**: 학번 미리보기, 제외 안내, 같은 학생+활동의 다른 내용이 막히고 활동이 생기지 않는지, 새 활동으로 가는 새 학생+빈 이름이 제외로 보이고 "이름 없음" 학생이 생기지 않는지.
결정으로 바뀐 항목 외에 수치가 전과 다르면 회귀다.

## 위험
- AS는 파일을 넣는 순간 저장한다 — 해석이 달라지면 바로 DB에 반영된다. AS 전환은 마지막에, 테스트·CDP 점검 뒤에.
- 빈 행 기준이 "모든 칸"으로 바뀌면 SB·AS에서 비고만 있는 행이 제외 안내에 새로 나타난다(의도된 변화). 문구가 과하지 않은지 CDP로 확인.
- 기록 가져오기의 다른 내용 중복을 오류로 바꾸면 전에는 들어가던 파일이 막힌다. 오류 문구에 행 번호를 꼭 보인다.
- 학번 별칭을 옮길 때 IS의 별칭 합치기 순서가 바뀌면 인식 결과가 달라질 수 있다 — `detectColumns` 테스트로 고정.
- `.vue`에서 `.ts`로 옮기면서 `Number`·`String` 변환이 달라지지 않게, 현행 동작을 먼저 테스트로 고정한 뒤 옮긴다.

## 다음 단계
개정 5 Opus 재감사(승인) → 커밋 1 → 커밋 2 → CDP 적대적 실측 → PR·머지.
