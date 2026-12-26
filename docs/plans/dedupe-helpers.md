# 계획: 갈라진 구현 통합 (복사 코드 정리 → 규칙 통일)

상태: **2단계 구현됨 (2026-12-27)**. 1단계는 94f6bf5.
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

**2단계 구현됨 (2026-12-27)** (Opus 승인 후). 줄 번호는 1단계를 커밋한 94f6bf5 기준.
`schema.sql`·`SCHEMA_VERSION`·`ENCRYPTED_COLUMNS`는 바꾸지 않는다(저장 표현과 컬럼이 그대로다).

구현 순서(위험이 낮은 것부터, 항목마다 커밋): 1 바이트 → 2 내보내기 → 3 정렬 → 4 활동 매칭 → 5 빈 기록.
1·2는 화면과 내보낸 파일만, 3은 읽기 순서만, 4는 새 활동이 만들어지는 조건, 5는 저장되는 값까지 바꾼다.

## 1. 칸 바이트 배지·초과 표시는 정리한 글로 센다
- `src/services/recordText.ts`에 하나를 둔다. `cellByteLength(x) = byteLength(normalizeForJoin(x))`
- 같은 파일에 `isBlankText(x)`(모든 글자가 `\s` 또는 U+0085)를 두고, `normalizeForJoin`은 `isBlankText(x)`이면 `''`를
  돌려준다. JS의 `trim()`·`\s`는 U+0085를 공백으로 보지 않기 때문이다. 이것으로 배지·내보내기·합계가 일치한다.
- 바꿀 곳(`sections/RecordSection.vue`): `isOverLimit` 518–522, 칸 배지 1244. 둘 다 `cellByteLength`.
- 그대로: [복사] 578(`normalizeForJoin`), 학생 합계 525–537과 `StudentOverviewModal.vue` 63
  (`joinActivityTexts`)은 이미 같은 규칙이다. 저장 값은 바뀌지 않는다.
- 테스트(TS, `recordText.test.ts`): `\n`·`\r\n`·단독 `\r`·연속 공백·앞뒤 공백·공백뿐(0)·
  U+0085뿐(`'\u0085'`, `' \u0085\n'` → 0).
  칸이 하나일 때 `cellByteLength(x) === byteLength(joinActivityTexts([x], sep))`. Rust 변경·테스트 없음.
- CDP: 줄바꿈이 든 한도 경계 칸에서 배지 = [복사]한 글의 바이트, 칸 배경·배지 색이 같은 기준.

## 2. 내보내기는 `normalizeForJoin`/`joinActivityTexts`를 쓴다
- `sections/ExportSection.vue`: `normalizeContent`를 지운다. A·B타입은 `normalizeForJoin`,
  C타입은 `joinActivityTexts(활동별 원문, configStore.exportCSeparator)`.
- 치환 엔진과 묶지 않는다(설계 유지).
- **CLAUDE.md 문구 수정(구현 커밋에서. 2026-12-27 소유자 승인)**: 뜻(치환 규칙과 독립)은 그대로 두고 함수 이름만
  바꾼다. `ExportSection`의 `normalizeContent` 항목의 최종 문구:
  > - `ExportSection`의 `normalizeForJoin`(`services/recordText.ts`, 줄바꿈·이중 공백 정리)은 치환 규칙과 무관하게 항상 적용된다. 기본 치환 규칙에 같은 정규식이 있지만, 사용자가 그 규칙을 꺼도 내보내기는 정리해야 하므로 의도적으로 독립된 로직이다. 치환 엔진과 묶지 말 것.
- 테스트(TS): `\r\n`·단독 `\r`, U+0085뿐인 칸(빈 칸으로 내보냄), C타입 이어 붙이기의 빈 칸(U+0085뿐 포함) 제외와
  구분자. Rust 없음.
- CDP: CRLF가 든 기록을 A·B·C로 내보낸 셀에 `\r`이 없고, C타입 셀이 [복사] 결과와 같다(구분자가 같을 때).

## 3. 영역·활동 순서는 Rust의 비교 함수 하나

### 비교 함수
새 모듈 `src-tauri/src/text.rs`의 `compare_names(a: (&str, i64), b: (&str, i64)) -> Ordering`(이름, id).

1. 비교 키를 만든다: 분해형(NFD) 한글 자모를 완성형으로 합치고(유니코드 조합 산식), 가운뎃점 변형
   (U+2219·U+318D·U+30FB)을 U+00B7로 바꾼다. U+318D는 한글 자모 블록에 있어 바꾸지 않으면 한글로 분류된다.
2. 앞에서부터 토큰 단위로 비교한다. ASCII 숫자가 이어진 구간은 한 토큰이다.
3. 토큰의 종류(순서대로): **공백·기호**(`!is_alphanumeric()`) < **숫자**(ASCII 숫자) < **한글**(완성형·자모)
   < **로마자**(ASCII 영문자만) < **그 밖**(한자, `é`, 전각 숫자 등). ASCII 숫자만 숫자로 보는 것과 맞춘다.
4. 전순서가 보장되도록 **(종류/값 키 목록, 대소문자, 원문 문자열, id)의 사전식 비교**로 구현한다.
   - 종류/값 키: 토큰마다 (종류, 값). 숫자의 값은 (앞의 0을 뗀 길이, 그 숫자열)이며 정수 변환을 하지 않는다
     (`2반` < `10반`). 로마자는 소문자, 나머지는 코드 순서. 목록이 먼저 끝나는 이름이 앞.
   - 대소문자: 소문자 먼저(지금 화면의 `localeCompare`와 같은 방향).
   - 원문 문자열: 코드 순서. 마지막으로 id.

- 확인한 사실: 완성형 한글(U+AC00–U+D7A3)은 코드 순서가 곧 가나다순이다. 조합용 자모(U+1100–)와 호환 자모
  (`ㄱ`, U+3130–)는 코드가 앞이라 모든 완성형보다 앞에 온다(낱자모는 허용).
- **새 의존성 없음.** `Cargo.lock`에 `unicode-normalization`·ICU 정렬 크레이트가 없고, 필요한 것은 한글 조합뿐이다.

### Rust 적용 지점 (SQL의 이름 `ORDER BY`는 지우고 가져온 뒤 `sort_by`)
| 위치 (`commands/`) | 대상 | 처리 |
|---|---|---|
| `area.rs` 9–58 `get_areas_impl` (ORDER BY 19) | 영역, 영역의 활동 | 묶은 뒤 둘 다 정렬 |
| `activity.rs` 9–63 `get_activities_impl` (17, 지금 id순) | 활동, 활동의 영역 | 묶은 뒤 둘 다 정렬 |
| `record.rs` 23–43 `get_area_grid_impl` (29) | 기록 열 | 정렬 |
| `record.rs` `get_student_overview_impl` (1013) | 영역, 영역의 활동 | SQL은 영역 id순으로 묶기만 하고, 묶은 뒤 둘 다 정렬 |
| 같은 함수의 미배정 조회 (1056) | 미배정 활동 | 정렬 |
| `similarity.rs` 153 | 활동 범위(pooled 합치는 순서도 따라온다) | 정렬 |
| `similarity.rs` 162 | 활동 설명의 영역 이름 | id를 함께 읽어 정렬 |
| `similarity.rs` 179 | "기록에서 열기"의 첫 영역 | 이름을 함께 읽어 정렬한 뒤 `or_insert` |
| `similarity.rs` 227, 236 | 영역 범위, 범위 안 활동 | 정렬 |
| `synonym.rs` 175–186 (`all`, `GROUP_CONCAT` 177) | 점검 행 순서, `area_name` | 영역 이름은 Rust에서 활동별로 모아 정렬해 지금과 같은 `,`로 잇는다. SQL `ORDER BY`(186)는 `MIN(a.id), act.id` 키만 빼고 `s.grade, s.class_num, s.number`(학생 순서)는 남긴다. 행은 (첫 영역, 활동)으로 안정 정렬. 영역 없는 행은 지금처럼 맨 앞 |
| `synonym.rs` 201–212 (`areas`) | 점검 행 순서 | `ORDER BY`(212)는 `a.id, act.id` 키만 빼고 학생 순서는 남긴다. (영역, 활동) 안정 정렬. `GROUP BY ar.id` 대신 정렬 뒤 기록 id로 중복 제거(이름순 첫 영역) |
| `replace.rs` `preview_replace_impl` (지금 순서 지정 없음) | 치환 미리보기 목록 | (활동, 학년, 반, 번호)로 정렬 |

안정 정렬로 학생 순서를 보존한다. 유의어 그룹·치환 규칙·스냅샷·학생 정렬은 대상이 아니다.

### 프론트 재정렬 제거
`ActivityModal.vue` 34, `AreaModal.vue` 22–23, `ActivitySection.vue` 14, `AreaSection.vue` 17,
`SimilaritySection.vue` 63. `activity.js`·`area.js`의 저장·삭제·일괄 생성은 모두 다시 조회하고
목록에 직접 덧붙이는 곳이 없다. `ChecklistSection.vue` 77·`AreaPicker.vue`·내보내기·치환·점검의 영역 선택은
Store 순서를 그대로 쓰므로 고칠 것이 없다.

### 테스트·CDP
- Rust: 비교 함수 — `2학년 자율`·`인공지능 기초`·`AI 수학`, `2반`·`10반`, `02`·`2`, 대소문자만 다른 이름,
  NFD 한글, `ㆍ`와 `·`, 괄호·공백, 긴 숫자, 같은 이름의 id 순. 위 표의 각 조회 순서 테스트
  (id순·이진 순서와 결과가 다른 이름을 쓴다). 유사도 "기록에서 열기"의 영역.
- TS: 새 테스트 없음(전체 실행).
- CDP: 영역·활동 화면, 두 모달, 제목 표시줄 선택, 기록 열, 내보내기, 학생 개요, 유사도, 점검, 치환 미리보기의
  순서가 같다. 활동 색(`act-hl-*`)은 순서를 따라 다시 배정된다.

## 4. 활동 이름 매칭 (A·B·나이스)
- 규칙: ① 글자까지 같은 DB 활동 → ② 없으면 `unifyNotation`(NFC + 가운뎃점) 뒤 같은 활동이 **정확히 하나**면 연결
  → ③ 0개나 여러 개면 자동 연결하지 않는다. 기본값은 지금 `initActivityMatchMap`의 미일치와 같이
  **'새로 만들기'**(이름 없는 열만 '가져오지 않음'). Step 4에서 사용자가 바꾼다.
- 위치: 새 `src/services/notation.ts`로 `unifyNotation`을 옮기고(`neisImport.ts`가 가져다 쓴다),
  `activityNameKey(s) = unifyNotation(s.trim())`, `matchActivity(spellings, dbActivities)`를 같이 둔다.
- **Rust에는 두지 않는다.** Rust에는 표기를 맞춰 보는 중복 검사가 없다(`record.rs` `activity_key`는
  받은 이름 그대로). 아래처럼 프론트가 대표 이름 하나로 보내면 양쪽이 어긋나지 않는다.
- 바꿀 곳:
  - `sections/ImportSection.vue` `initActivityMatchMap`(DB 비교 `a.name === actName`) → `matchActivity`.
  - `services/roster.ts` `collectImportRecords`(`recordKey` 615–616): 새 활동의 중복 키를
    `new:${activityNameKey(actName)}`로, `activity_name`은 그 키에서 처음 나온 이름으로. 한 파일의 표기만 다른
    두 이름이 활동 둘을 만들지 않고, 내용이 다르면 기존 충돌 처리에 걸린다.
  - `services/neisImport.ts` 203: 파일 쪽을 먼저 정규화해 원문이 사라지면 ①을 판정할 수 없다. 열 이름과
    저장할 새 이름은 지금처럼 통일 표기를 쓰되, 활동별 원문 표기 목록을 결과에 더해(`readImportTable` →
    `ImportSection`) `matchActivity`에 넘긴다. 원문 표기들이 서로 다른 DB 활동에 글자까지 일치하면 '여러 개'다.
- 새 A·B 활동의 저장 표기는 지금처럼 파일 원문. 직접 추가·기본 영역 추가에는 적용하지 않는다.
- 테스트(TS): `matchActivity`의 원문 우선·정규화 하나·0개·여러 개, NFD·가운뎃점(A·B·나이스), 같은 파일의
  두 표기가 새 활동 하나가 되는지와 충돌. Rust: 변경 없음.
- CDP: 세 형식에서 표기만 다른 이름이 기존 활동에 연결되고, DB에 표기만 다른 둘이 있으면 글자까지 같은 쪽에 연결된다.

## 5. 공백만 있는 기록은 빈 기록

### 방식: 쓸 때 `''`로 + 읽을 때 판정 (권장)
- `ActivityRecord.content`는 암호화 대상이고 `maybe_encrypt`는 `''`만 건너뛴다. 암호화 파일에서 공백뿐인 기록은
  암호문이라 SQL의 `content != ''`·`TRIM`으로 볼 수 없다.
- `text.rs`에 `is_blank(&str)`(모든 글자가 `is_whitespace()` 또는 U+FEFF)와 `blank_to_empty(&str) -> &str`.
  TS `recordText.ts`의 `isBlankText`(1번 항목에서 추가, `\s` + U+0085)도 같은 집합이다.
- **쓰기**(2026-12-27 소유자 확인): 공백뿐인 내용은 셀 저장·가져오기·치환 결과·빠른 교체에서 `''`로 저장한다.
  읽기만 고치면 저장 값이 계속 갈려 택하지 않는다.
- **기존 데이터**(2026-12-27 소유자 결정): **이미 저장된 공백뿐인 기록은 마이그레이션·일괄 보정을 하지 않고, 앱 버전
  확인도 하지 않는다.** 그대로 두고 읽을 때 Rust의 `is_blank`(복호화 뒤)가 빈 기록으로 판정한다. 복원한 값도 같다.
- 쓸 때 바꿔도 **히스토리 행은 생기지 않는다**: 셀 저장은 `ActivityRecord`만 고친다. 치환·교체·가져오기의
  "적용 전" 스냅샷은 지금과 같은 조건에서만 생기고, 과거 히스토리는 고치지 않는다. 복원(`snapshot.rs` 193)은
  값을 그대로 복사한다.

### 쓰기 지점 (`commands/`)
| 위치 | 처리 |
|---|---|
| `record.rs` 154–171 `upsert_record_impl` (셀 저장·빠른 교체) | `blank_to_empty` 뒤 암호화 |
| `record.rs` `bulk_import_records_impl` (저장 735–761) | 저장 값과 "import" 히스토리 조건에 같은 값 |
| `replace.rs` `preview_replace_impl`·`apply_replace_impl` | 치환 결과를 `blank_to_empty`. 미리보기와 적용이 같아야 한다 |

### 읽기 지점
| 위치 | 처리 |
|---|---|
| `commands/activity.rs` 13 (`record_count`) | 하위 질의를 빼고 `SELECT activity_id, content … WHERE content != ''`를 한 번 읽어 복호화·`is_blank` 뒤 센다. `get_activities` 커맨드가 `resolve_data_key`로 키를 받는다 |
| `commands/record.rs` 936 `get_activity_records_impl` | 복호화 뒤 거른다 |
| `commands/record.rs` 가져오기 미리보기의 `existing_content`(878–886)·`new_content` | `blank_to_empty`(공백 → 빈 칸이 '변경'으로 뜨지 않게) |
| `commands/record.rs` 1069 미배정 활동 | `is_blank` |
| `commands/synonym.rs` 184·210 → 235 | 복호화 뒤 거른다 |
| `engine.rs` 518·551 `get_records_for_scope` | 복호화 뒤 거른다(치환 대상·전체 건수에서 빠진다) |
| `commands/similarity.rs` 206·280 | `is_blank` |
| `components/StudentOverviewModal.vue` 61·160 | `isBlankText` |
| `sections/RecordSection.vue` 821 (미리보기 열) | `isBlankText` |
| `sections/ChecklistSection.vue` 126 | `isBlankText` |
| `services/recordText.ts` `extractTopic` | `isBlankText` |
| `services/roster.ts` `collectImportRecords`의 빈 내용 판정(590–592 A타입, 600–603 B·나이스) | `.trim()` 결과의 참·거짓 대신 `isBlankText` |

- `get_activities`가 데이터 키를 받으면 `resolve_data_key`의 조건(`ensure_migrated` 통과 + 잠금 해제)이 걸린다.
  호출은 모두 작업 화면(`ActivitySection`·`AreaSection`·`ImportSection`·`SimilaritySection`)과 그 안의 저장
  동작에서 나오므로 이 조건을 만족한다.

- 그대로: `SimilaritySection.vue` 54·`ActivityCard.vue`는 `record_count`를 따라온다. 합계·[복사]·내보내기는
  `normalizeForJoin`이 이미 빈 글로 만든다. `record.rs`의 `trim()` 595·698·888은 **학생 이름** 판정이라 대상이
  아니다. 기록 그리드 조회는 저장 값을 그대로 보인다. 화면에 친 공백은 다시 읽기 전까지 남는다.
- 성능: 평문 파일도 건수를 세려고 내용을 읽고, 암호화 파일은 기록마다 AES-GCM 복호화가 더해진다(키는 잠금 해제
  때 만든 것을 쓰므로 PBKDF2는 다시 돌지 않는다). 활동 목록은 저장·삭제마다 다시 읽으므로 큰 파일에서 잰다.
  풀리지 않는 암호문은 건수에서 '작성'으로 세고 목록을 실패시키지 않는다.

### 테스트·CDP
- Rust: `is_blank`(빈 글, 공백, 줄바꿈, 탭, 전각·비분리 공백, U+FEFF, U+0085, 글 있음). 평문·암호화 각각
  쓰기 세 경로가 `''`를 저장하는지, 공백뿐인 **기존** 값이 건수·활동 기록·점검·치환·유사도·개요에서 빠지는지,
  미리보기와 적용의 일치, 셀 저장이 히스토리를 만들지 않는지, 손상 암호문이 있어도 활동 목록이 열리는지.
  `get_activities_impl` 서명 변경에 따른 기존 테스트 수정.
- TS: `isBlankText`를 Rust와 같은 입력(U+0085 포함)으로. `collectImportRecords`에서 U+0085뿐인 칸이 A·B타입은
  건너뛰어지는지.
- CDP: 공백·줄바꿈만 친 칸이 다시 읽으면 비고, 건수·작성 현황·체크리스트·미리보기 열에서 빠진다.
  암호화 파일에서도 같다. 큰 파일에서 활동 화면 진입 시간을 전후로 잰다.
