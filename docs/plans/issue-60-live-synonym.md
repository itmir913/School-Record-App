# #60 실시간 유의어 탐지 — 구현 계획

상태: 승인(2차 감사 APPROVE, 판정 위치 결정 FRONTEND — CLAUDE.md DESIGN DECISIONS에 기록)
UI·결정의 출처: 이슈 #60의 2026-12-08 댓글(목업 확정본). 목업 파일은 이 계획대로 실제 컴포넌트로 옮긴 뒤 지운다.

## 0. 범위와 제약
- **스키마 변경 없음.** 저장은 기존 `APP_CONFIGS` 키-값만 쓴다. `schema.sql`·`SCHEMA_VERSION`·`MIGRATIONS`·`ENCRYPTED_COLUMNS` 무변경.
- Rust 변경 없음(새 커맨드 없음). 아래 1절 참고.
- 컴포넌트는 `invoke()`를 부르지 않는다. 저장은 `configStore`, 그룹은 `synonymStore`를 거친다.
- 조용한 실패 금지: 설정 저장 실패·그룹 불러오기 실패·탐지 실패는 화면에 알린다.

## 1. 탐지 로직 — 유의어 점검과 같은 함수
소유자 결정은 "유의어 점검과 같은 일치 기준"이다. 유의어 점검의 판정은 지금 **프론트엔드** `src/services/synonymService.ts`의 `performInspection`이 한다(정규식 교대 `w1|w2|…`, 그룹·단어 삽입 순서, 겹치지 않는 왼쪽부터 일치). 기준을 같게 하는 가장 확실한 방법은 **같은 코드를 쓰는 것**이므로:

- `synonymService.ts`에서 정규식 만들기를 함수로 꺼낸다.
  - `buildSynonymMatcher(groups, enabledGroupIds): {source, groupOf: Map<word, groupName>} | null`
    - 단어 집합(trim, 빈 단어 제외)과 교대 정규식의 **원문**을 돌려준다.
    - 단어가 하나도 없으면 `null` — "검사할 것 없음"이며 실패가 아니다.
    - 정규식 생성이 실패하면 **던진다** — 이것만 실패다(1차 감사 6).
    - 정규식 객체는 쓰는 쪽에서 호출마다 새로 만든다. `g` 정규식의 `lastIndex` 공유 문제를 원천 차단한다(1차 감사 8).
  - `performInspection`은 이 함수를 써서 동작을 바꾸지 않는다(기존 테스트가 그대로 통과해야 한다).
  - `detectInText(text, matcher): {word, group, at}[]` — `matchAll`로 위치까지. 같은 단어는 처음 나온 것 하나만, 처음 나온 순서. matcher가 null이면 빈 배열.
  - `matchRanges(text, matcher): {start, end, word}[]` — 모달 강조용. 같은 정규식이라 배지와 강조가 어긋나지 않는다.
- **정정:** 이슈 댓글 결정표의 "같은 Rust 함수"는 사실과 다르다 — 점검의 판정은 Rust에 없다. PR과 이슈에 정정을 적는다(1차 감사 7).
- CLAUDE.md는 "핵심 로직은 Rust"라고 하지만, 유의어 점검이 이미 프론트엔드에 있고 소유자 결정이 "그것과 같게"다. Rust로 새로 만들면 두 구현이 갈라질 위험이 있어 **이번엔 기존 서비스를 공유**한다. Rust 이관은 두 기능을 함께 옮기는 별도 작업으로 남긴다.
- 알려진 성질(점검과 동일): `구글|구글문서` 순서면 `구글문서` 안에서 `구글`이 먼저 잡힌다. 목업의 "포함이면 모두"와 다르다 — 결정대로 점검과 맞춘다.

## 2. 저장 (파일별, APP_CONFIGS)
`configStore.js`
- `RECORD_TOOLBAR_CONFIG_KEYS`에 `synonymLive: 'record_synonym_live'`, 기본값 **true**(소유자 결정: 켜짐). 기존 토글과 같은 `setRecordToolbarOption`·롤백·오류 경로를 그대로 탄다.
- 꺼진 그룹: 새 키 `record_synonym_live_disabled_groups`, 값은 정수 id의 JSON 배열.
  - `synonymLiveDisabledGroups: ref(Set)` + `setSynonymLiveDisabledGroups(ids)` — 낙관적 반영, 실패하면 이전 값으로 되돌리고 throw(기존 토글과 같은 규칙).
  - 읽기: 파싱 실패·배열 아님·정수 아닌 항목은 무시하고 빈 집합으로. 이유는 `preferencesError`에 남긴다.
  - `PREFERENCE_KEYS`에 넣어 파일을 열 때 함께 읽는다(파일별).
- 지운 그룹의 id가 목록에 남아도 해가 없다(없는 그룹은 어차피 대상이 아님). 그룹 삭제 시 정리하지 않는다 — 정리 실패를 또 하나의 오류 경로로 만들지 않기 위해. 화면의 개수 표시(`켜진 수/전체`)는 **존재하는 그룹 기준**으로 센다.

## 2-1. 파일을 바꿔 열 때 (1차 감사 1·2)
- 그룹: `synonymStore`는 파일을 바꿔도 초기화되지 않는다. RecordSection이 마운트될 때마다 **비어 있든 말든** `fetchGroups()`를 부른다. 작업 화면에 들어오면 기록 화면이 새로 마운트되므로 다른 파일의 그룹이 남지 않는다.
- 꺼진 그룹·토글: `loadPreferences` 맨 앞(`preferencesError = ''` 직후, invoke 전)에서 `synonymLiveDisabledGroups`를 빈 집합으로, `recordToolbar.synonymLive`를 기본값으로 되돌린다. 읽기에 실패해도 이전 파일 값이 남지 않는다. 파싱 실패 안내는 그 초기화 뒤에 `preferencesError`에 적는다.

## 3. 재검사 시점 — 자동 저장과 같은 시점
- 배지는 셀의 "지금 글"이 아니라 **마지막으로 검사한 글**에서 나온다: `RecordSection`에 `checkedText: Map<cellKey, string>`(반응형).
- 갱신 위치(1차 감사 3·4):
  - **`reloadGrid` 안**: gen 검사를 통과해 `cellContent`를 다시 채우는 같은 루프에서 `checkedText`도 비우고 다시 채운다. 영역 전환·빠른 교체 완료·마운트가 모두 여기를 지나므로 호출부를 따로 챙기지 않는다. 버려진(늦게 온) 응답으로는 채우지 않는다.
  - `gridData = null`로 비우는 곳에서 `checkedText`도 비운다.
  - **`saveCell`**: upsert를 `await`하기 전에 그 셀을 갱신한다(저장 실패와 무관).
  - **`flushPendingDebounces`**: 실제로 저장할 `targets`(실패분 포함)로 upsert 직전에 갱신한다. 저장할 것이 없어 일찍 돌아가는 경로는 건드리지 않는다.
- 배지 계산(1차 감사 5): 템플릿에서 셀마다 정규식을 돌리지 않는다(입력할 때마다 다시 그려진다). `hitsByCell = computed(Map<key, hits>)`를 `checkedText`·`matcher`에서 만들고 템플릿은 Map에서 읽기만 한다. 토글이 꺼지면 matcher를 만들지 않고 빈 Map.
- `matcher`는 그룹·꺼진 그룹·토글이 바뀔 때만 다시 만든다(computed). 생성이 던지면 그 오류를 `matcherError`로 들고 있는다.

## 4. 화면 (목업 그대로)
새 컴포넌트(목업에서 이름만 바꿔 옮김):
- `SynonymLiveToggle.vue` — 도구줄 토글 + ▾ 팝오버. 상태는 `configStore`, 그룹은 `synonymStore`. 저장 실패는 RecordSection의 기존 `settingError` 줄에 띄운다(emit).
- `SynonymCellBadges.vue` — 셀 도구줄 배지 줄 + `+N` + 구분선. 배지 줄 전체가 단추. 탐지 없으면 아무것도 렌더하지 않는다.
- `SynonymLocationModal.vue` — 읽기 전용 위치 모달. 강조는 `matchRanges`를 쓴다(목업의 자체 분할 로직 삭제).
- `RecordSection.vue`: 목업 import·`[목업 #60]` 표식 제거, 위 컴포넌트로 교체.
- 실패 표시(1차 감사 6):
  - 실패는 그룹 불러오기 실패와 정규식 생성 실패(`matcherError`) 둘뿐이다. `synonymStore.error`는 점검 화면의 추가·삭제 실패에도 쓰이므로 그대로 쓰지 않는다 — `synonymStore`에 불러오기 전용 `fetchError`를 따로 둔다(2차 감사 1).
  - 그때 **모든 셀**의 도구줄 배지 자리(구분선 왼쪽)에 빨간 글자 "유의어 검사 실패"(배지 아님)를 두고, 툴팁에 원인을 보인다. 한 줄 글자라 도구줄 높이(32px)는 그대로다.
  - 단어가 없는 것(그룹 0개·전부 끔)은 실패가 아니며 아무것도 그리지 않는다.
  - 설정 저장 실패 → 기존 `settingError`.
- CSS: `--c-syn`·`--c-syn-ink`·`.badge--syn`은 목업 그대로 `style.css`에 둔다(목업 주석 정리). 컴포넌트 전용 배치 규칙은 scoped.
- 접힌 활동 열(`collapsedActivities`)에서는 셀 도구줄이 없으므로 그리지 않는다(기존과 동일).

## 5. 함께 하는 일
- 빠른 텍스트 교체 모달의 미리보기 문장도 셀 글자 크기를 따른다(이미 반영, 같은 작업에 포함).
- 목업 파일 삭제: `SynonymLiveToggleMock.vue`, `SynonymCellStripMock.vue`, `SynonymCellModalMock.vue`, `synonymLiveMock.js`. (`src/proto/`는 추적하지 않는 실험 폴더라 손대지 않는다.)

## 6. 테스트
vitest(`src/services/synonymService.test.ts`):
- `performInspection` 기존 테스트 전부 그대로 통과. 겹치는 단어가 든 고정 입력에서 리팩터링 전후 `detectedWords`가 같은지 고정값으로 단정.
- `buildSynonymMatcher`: 빈 그룹·공백 단어 → null, 꺼진 그룹 제외, 정규식 특수문자 이스케이프.
- `detectInText`: matcher가 null이면 빈 배열, 처음 나온 순서, 같은 단어 한 번, 그룹 이름, 점검과 같은 겹침 처리(`구글|구글문서`), 빈 글.
- `matchRanges`: 위치가 `detectInText`와 일치, 여러 번 나온 단어 모두.

configStore(vitest, `invoke` 모킹):
- 꺼진 그룹 읽기: 정상 배열 / 깨진 JSON / 정수 아닌 항목.
- 저장 실패 시 롤백.
- 읽기 실패(get_configs 거부) 시 꺼진 그룹·토글이 기본값으로 돌아감.
- 꺼진 그룹 JSON이 깨졌을 때: 안내가 `preferencesError`에 남고(초기화 뒤에 적힘), 다른 설정은 정상으로 읽힘(2차 감사 2).

## 7. 검증
- 감사자 CLEAN 판정(diff 대상).
- `npm run ci` 통과.
- CDP 실측(두 너비 900·1600, 두 테마):
  - 토글·팝오버·배지·`+N`·모달 배치/비율/여백·대비.
  - 파일을 다시 열었을 때 설정 유지, 기본값 켜짐.
  - 저장 시점에만 배지가 바뀌는지.
  - 그룹 불러오기 실패 표시.
  - 파일 A를 연 뒤 그룹이 다른 파일 B를 열어 B의 그룹만 보이는지.
