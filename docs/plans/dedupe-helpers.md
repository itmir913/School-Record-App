# 계획: 갈라진 구현 통합 (복사 코드 정리 → 규칙 통일)

상태: **1단계 구현됨 (2026-12-27), 2단계 계획 (구현 전)**.
브랜치 `refactor/dedupe-helpers`. 줄 번호는 2026-12-27 master(4ce0807) 기준.

## 목적
같은 로직이 여러 곳에 따로 있다. 두 단계로 나눠 처리한다.

- **1단계**: 동작은 같고 코드만 복사된 곳을 한 곳으로 모은다. **동작 변화 없음.** 이 브랜치에서 먼저 한다.
- **2단계**: 곳마다 동작이 다른 곳을 하나의 규칙으로 통일한다. 동작이 바뀐다(2026-12-27 소유자 결정).
  1단계가 끝난 뒤에 구현하며, **구현 전에 2단계만의 Opus 승인을 따로 받는다.**

공통: `schema.sql`·`SCHEMA_VERSION` 변경 없음. 컴포넌트는 `invoke()`를 부르지 않는다(파일 쓰기는 `fileStore.writeBytesFile`).
import는 상대 경로만. 검증은 `ci`.

---

# 1단계: 동작이 같은 복사 코드

대조 결과 아래 항목은 **모두 같은 입력에 같은 결과**를 낸다. 2단계로 미룰 항목은 없다.
코드 모양이 다른 곳(a의 체크리스트, e의 사이드바)은 항목에 같은 이유를 적었다.

## a. `bufferToBase64`
- **소유자**: `src/services/spreadsheet.ts` 243–251 (`ruleExport.ts`·`similarityExport.ts`가 이미 사용).
- **사본**:
  - `components/AreaStudentModal.vue` 138–146
  - `components/StudentBulkImportModal.vue` 82–90
  - `sections/ExportSection.vue` 113–121
  - `sections/ImportSection.vue` 203–211
  - `sections/InspectSection.vue` 311–319
  - `sections/ChecklistSection.vue` 298–304 (함수가 아니라 인라인, 바이트 하나씩 붙임)
- **동일성**: 앞의 함수 사본은 본문(청크 8192, `btoa`)이 공용 함수와 같다. 체크리스트는 반복 방식만 다르고
  `btoa`에 넘기는 문자열이 같다. 차이는 속도뿐이다.
- **바꾸기**: 사본을 지우고 `'../services/spreadsheet'`에서 가져온다. b를 먼저 하면 두 모달의 사본은 함께 사라진다.
- **테스트**: `spreadsheet.test.ts`에 빈 버퍼, 청크 경계(8191·8192·8193바이트), 0x00·0xFF가 섞인 큰 버퍼를
  `Buffer.from(...).toString('base64')`와 비교.

## b. 학생 명렬표 샘플 저장
- **사본**: `StudentBulkImportModal.vue` 92–112, `AreaStudentModal.vue` 148–164.
- **현재 동작(같음)**: `save()`(제목 `샘플 파일 저장`, 기본 이름 `예시_학생_명렬표.xlsx`, 필터 `Excel 파일`/`xlsx`)
  → 고르지 않으면 종료 → `parseCsv(SAMPLE_CSV)` → 시트 `예시`에 행 추가 → `writeBytesFile`.
  실패 문구는 `'샘플 파일 저장 실패: ' + String(e)`이고, 시작할 때 이전 오류를 지우지 않는다.
  다른 것은 오류를 담는 ref 이름(`parseError` / `excelError`)뿐이다.
- **결정: 서비스** `src/services/sampleRoster.ts`. 반응형 상태가 없으므로 composable이 아니다.
  `ruleExport.ts`의 `saveWorkbook`과 같은 꼴로 쓰기 함수를 주입받는다.
  ```ts
  /** 저장 위치를 묻고 샘플 명렬표를 쓴다. 고르지 않으면 null. 실패는 던진다. */
  export async function saveSampleRoster(write: (path: string, data: string) => Promise<void>): Promise<string | null>
  ```
  서비스는 Store도 `invoke`도 모른다.
- **바꾸기**: 두 모달의 `downloadSample`은 `try { await saveSampleRoster(fileStore.writeBytesFile) } catch …`만 남긴다.
  `Workbook`·`save`·`SAMPLE_CSV`·`parseCsv` import는 다른 사용이 없으면 지운다.
- **테스트**: `sampleRoster.test.ts` — `plugin-dialog`의 `save`를 모의. 취소 시 `write` 미호출,
  저장 시 base64를 다시 읽어 시트 이름과 행이 `parseCsv(SAMPLE_CSV)`와 같은지, `write` 실패가 그대로 던져지는지.

## c. 끌어다 놓기·파일 선택 처리기
- **소유자**: `src/composables/useSheetFile.js`. 지금은 `{reading, readFile}`만 돌려주며 드래그 처리는 없다.
- **사본** (`dragging` ref, `onDragOver`, `onDragLeave`, `onDrop`, `onFileChange`):
  - `sections/ImportSection.vue` 47, 181–201
  - `components/RuleBulkImportModal.vue` 34, 128–148
  - `components/StudentBulkImportModal.vue` 30, 114–134
  - `components/AreaStudentModal.vue` 109, 124–136
- **현재 동작(같음)**: dragover는 `preventDefault` 후 `dragging = true`, dragleave는 `false`,
  drop은 `preventDefault`·`false`·`files[0]`가 있으면 읽기, change는 `files[0]`가 있으면 읽고 `value = ''`.
  읽는 중 거부는 모두 `readFile` 안에서 한다.
- **바꾸기**: composable이 `dragging, onDragOver, onDragLeave, onDrop, onFileChange`를 함께 돌려준다.
  화면은 그대로 구조 분해해 템플릿 바인딩 이름을 유지한다. 드롭존 마크업과 `:class`는 화면마다 다르므로 손대지 않는다.
- **테스트**: `useSheetFile.test.js`에 가짜 이벤트로 상태 전이, `preventDefault` 호출, 파일 없는 drop/change,
  change 뒤 `value` 초기화, `isBusy`일 때 drop 무시.

## d. 날짜 표시(UTC → ko-KR)
- **사본**: `components/CellHistoryModal.vue` 143–149, `sections/SnapshotSection.vue` 113–119. 글자까지 같다.
- **소유자**: `src/utils/formatDate.js`의 `formatDate(str)`. 본문을 그대로 옮긴다
  (`new Date(str.replace(' ', 'T') + 'Z')`, 연·월·일·시·분 2자리). 빈 값 방어 등을 새로 넣지 않는다.
- **테스트**: `formatDate.test.js` — 기대값을 `Date.UTC(...)`로 만든 `Date`의 같은 옵션 `toLocaleString`으로 비교해
  실행 환경의 시간대에 기대지 않는다.

## e. 경로에서 파일 이름
- **소유자**: `src/utils/pathLabel.js`의 `splitPath(path).name` (13–18). 새 함수를 만들지 않는다.
- **사본**:
  - `split(/[\\/]/).pop()`: `ChecklistSection.vue` 321, `ExportSection.vue` 203, `InspectSection.vue` 46·385,
    `ReplaceSection.vue` 47, `SimilaritySection.vue` 315
  - `replace(/\\/g, '/').split('/').pop()`: `components/WorkspaceSidebar.vue` 78–81
- **동일성**: 문자열 입력에서는 셋 다 "마지막 `\` 또는 `/` 뒤"다. 구분자가 없으면 전체, 구분자로 끝나면 `''`,
  빈 문자열이면 `''`, 확장자는 건드리지 않는다. `splitPath`만 `null`·`undefined`를 `''`로 받는데,
  호출부는 그 전에 취소를 거르므로(사이드바도 `!props.filePath` 검사) 닿지 않는다.
- **바꾸기**: 각 줄을 `splitPath(x).name`으로. 사이드바의 빈 값 검사는 남겨도 된다.
- **테스트**: `pathLabel.test.js`에 윈도·POSIX·혼합·구분자 없음·끝 구분자·빈 문자열.

## f. 기본 바이트 한도 1500
- **사본**: `components/AreaModal.vue` 17(초기값)·34(새 영역 초기화)·124(placeholder),
  `data/defaultAreas.ts` 11–15.
- **소유자**: `src/data/defaultAreas.ts`에 `export const DEFAULT_BYTE_LIMIT = 1500`.
- **바꾸기**: `AreaModal`의 두 값과 placeholder(`:placeholder="String(DEFAULT_BYTE_LIMIT)"`)가 이 상수를 쓴다.
  `DEFAULT_AREAS`의 값은 리터럴로 둔다.
- **참고**: 새 영역 입력 기본값과 `DEFAULT_AREAS`의 영역별 NEIS 한도는 다른 개념이고 서로 따로 바뀔 수 있으므로
  합치지 않는다.
- **테스트**: 값 옮기기라 새 테스트 없음. CDP로 확인.

## 커밋 순서
1. a + b (샘플 서비스와 base64 통합, 테스트 포함)
2. c
3. d + e
4. f

## 1단계 CDP 확인 (실제 WebView2)
- 학생 일괄 추가·영역 일괄배정의 샘플 저장, 기록 가져오기의 A/B 샘플 저장, 내보내기, 체크리스트,
  유의어 점검 결과 저장 → 파일이 열리고 완료 화면의 파일 이름이 맞다.
- 네 화면의 드롭존: 드래그 중 강조, 벗어나면 해제, 놓으면 읽힘, 같은 파일을 다시 골라도 읽힘.
- 변경 기록 창과 스냅샷 화면의 날짜 표기가 전과 같다.
- 사이드바·유사도·치환·유의어 내보내기 안내의 파일 이름.
- 새 영역 창의 한도 기본값과 placeholder.

---

# 2단계: 규칙 통일 (결정됨 — 2026-12-27 소유자)

계획 수준으로 적는다. 구현 전에 세부를 확정하고 **Opus 승인을 따로 받는다.**

## 1. 칸의 바이트 배지·초과 표시는 정리한 글로 센다 — 결정됨
- 현재: [복사](`RecordSection.vue` 578)와 학생 합계(525–537)는 정리한 글인데, 칸 배지(1244)와
  `isOverLimit`(518–522)는 원문을 센다.
- 결정: 둘 다 `byteLength(normalizeForJoin(x))`. 규칙의 소유자는 `services/recordText.ts`
  (예: `cellByteLength`를 두어 배지와 초과 판정이 같은 함수를 부른다).
- 영향: 칸 배경(`cell-overlimit-bg`)과 배지 색이 같은 기준을 따른다. 저장 값은 그대로다.
- 테스트: 줄바꿈·`\r\n`·연속 공백·앞뒤 공백이 든 글. CDP: 한도 경계 칸에서 배지 = 복사한 글의 바이트.

## 2. 내보내기는 `normalizeForJoin`/`joinActivityTexts`를 쓴다 — 결정됨
- 현재: `ExportSection.vue` 125–130의 `normalizeContent`는 `/\n+/`만 공백으로 바꿔 `\r`이 남고,
  C타입 이어 붙이기(157)를 따로 한다.
- 결정: A·B타입은 `normalizeForJoin`, C타입은 `joinActivityTexts(…, configStore.exportCSeparator)`.
- **CLAUDE.md 설계 유지**: 내보내기 정리는 치환 규칙과 독립이다. 치환 엔진과 묶지 않는다.
  CLAUDE.md의 `normalizeContent` 이름 언급은 함께 고친다(문서 수정은 소유자 확인).
- 테스트: `recordText.test.ts`에 `\r\n`·단독 `\r`. CDP: CRLF가 든 기록을 내보낸 셀에 `\r`이 없다.

## 3. 영역·활동 순서는 Rust가 만드는 한국어 이름순 하나 — 결정됨
- 프론트의 재정렬 제거: `ActivityModal.vue` 34, `AreaModal.vue` 22, `ActivitySection.vue` 14,
  `AreaSection.vue` 17, `SimilaritySection.vue` 62. 저장·삭제 뒤 Store가 다시 조회하는지(목록 끝에
  덧붙이는 곳이 없는지) 확인하고 지운다.
- Rust 대상: `area.rs` 19, `record.rs` 29·1013·1056, `similarity.rs` 153·162·179·227·236,
  `activity.rs` 17(지금은 id순, 활동 안의 영역 목록도 `a.id`순), `synonym.rs` 186·212(지금은 영역 id·활동 id순).
  유의어 그룹(`synonym.rs` 16)과 학생 정렬은 대상이 아니다.
- **방법**: SQLite에는 한국어 정렬이 없다. 비교 함수를 **Rust 한 곳**(`compare_names(a, b) -> Ordering`)에 두고
  조회 결과를 가져온 뒤 `sort_by`한다. SQL의 이름 `ORDER BY`를 믿지 않는다. 동률은 id순.
  영역×활동×학생으로 펼친 결과는 (영역 이름, 영역 id, 활동 이름, 활동 id)로 안정 정렬해 학생 순서를 보존하고,
  행을 순서대로 묶는 코드는 정렬 뒤에도 같은 대상이 이어지는지 확인한다. 이름은 암호화 대상이 아니다.
- **비교 규칙(구현 전 확정)**: 화면의 `localeCompare('ko')`와 달라지지 않게 숫자·기호 → 한글 → 로마자,
  로마자는 대소문자 무시를 기본안으로 한다. 완성형 한글은 코드 순서가 가나다순이다.
  자릿수 비교(`2반` < `10반`)는 넣지 않는다(지금 화면도 하지 않는다). 새 의존성(`icu_collator`)은
  기본안이 실제 이름에서 부족할 때만 검토한다.
- 테스트: 비교 함수 단위 테스트(한글·영문 대소문자·숫자·NFD), 각 조회의 순서 테스트.
  CDP: 영역·활동 화면, 기록 열, 내보내기, 유사도, 유의어 점검의 순서가 같다.

## 4. 공백만 있는 기록은 빈 기록 — 결정됨
- 규칙: **Rust 함수 하나**(`is_blank_record(&str)` = 앞뒤 공백을 지우면 빔).
- `ActivityRecord.content`는 암호화 대상이고 `skip_empty`는 `''`만 건너뛴다. 암호화 파일에서는 공백만 있는
  기록도 암호문이므로 SQL의 `content != ''`(또는 `TRIM`)로 판정할 수 없다. **복호화한 뒤** 위 함수로 거른다.
- Rust 대상:
  - SQL `content != ''`: `activity.rs` 13(건수 — 키를 받아 복호화해 세도록 바뀐다), `record.rs` 936,
    `synonym.rs` 184·210, `engine.rs` 518·551, `similarity.rs` 169·251
  - Rust 판정: `record.rs` 1069, `similarity.rs` 206·280
  - 함께 검토: `record.rs` 698(저장된 내용), 761(가져오기 이력 생성), `engine.rs` 432(치환 입력)
- 프론트 대상: `StudentOverviewModal.vue` 61·160, `ChecklistSection.vue` 124, `RecordSection.vue` 821,
  1·2의 정리 함수. 프론트는 받은 글의 표시용 판정만 남기고 `recordText.ts` 한 함수를 쓴다.
  `SimilaritySection.vue` 53과 `ActivityCard.vue`는 Rust의 `record_count`를 쓰므로 activity.rs가 바뀌면 따라온다.
- 주의: JS `trim()`과 Rust `trim()`은 일부 문자(U+FEFF, U+0085)를 다르게 본다. 한쪽에 맞춰 명시한다.
- 저장된 값은 바꾸지 않는다(마이그레이션 없음). 복원·히스토리의 "같은 내용" 비교는 대상이 아니다.
- 테스트: 평문·암호화 두 파일에서 공백·줄바꿈·전각 공백만 있는 기록의 건수·유사도·점검·치환·개요.
  CDP: 공백만 입력한 칸이 건수와 작성 현황에서 빠진다. 건수 조회의 복호화 비용을 큰 파일에서 잰다.

## 5. 활동 이름 매칭은 양쪽에 `unifyNotation` — 결정됨
- 현재: 나이스 경로의 파일 쪽만 정규화한다(`neisImport.ts` 203). DB 이름과의 비교(`ImportSection.vue` 314)는 원문 일치다.
- 결정: 모든 가져오기 형식에서 **양쪽**에 `unifyNotation`(NFC + 가운뎃점 통일)을 적용한다.
- 대상: `ImportSection.vue` 126–141(파일 이름 추출)·314(DB 비교), `roster.ts` 589 부근(A타입 이름, B타입 열 이름과
  `matchMap` 키가 같은 값이어야 한다). Rust의 새 활동 판정(`record.rs` `activity_key`와 생성 경로)이 표기만 다른
  이름을 따로 만들지 않는지 확인한다.
- 구현 전 확정: 정규화하면 같아지는 DB 활동이 둘일 때의 선택(기본안: 원문 일치 우선, 그다음 id가 작은 것),
  새 활동을 만들 때 저장할 표기(기본안: 파일 원문).
- 테스트: `roster.test.ts`·`neisImport.test.ts`에 NFD 이름과 가운뎃점 변형(A·B·나이스).
  CDP: 표기만 다른 활동 이름이 기존 활동에 자동으로 연결된다.
