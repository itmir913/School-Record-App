# KeepAlive·캐시 무효화와 2차 감사 수정 계획 (#133)

승인된 계획이다. 뒤의 것이 앞의 것을 덮는다: 1차 계획 → 2차 계획 → 2차 개정(적대적 검토 승인, 2026-12-28).

---

# 수정 계획서: KeepAlive·캐시 무효화

> 검토: opus 적대적 검토자 **APPROVE** (1차 REQUEST CHANGES의 필수 항목 반영 뒤). 검토는 코드 정독이며, 동작은 5절 시나리오로 확인해야 한다.
> **소유자 결정 필요:** A5에서 결과가 낡았을 때 내보내기를 끌지(권장: 끈다).

## 원인
KeepAlive 화면은 DB에서 나온 상태(선택 id, 결과)를 지역에 들고 있고, 무효화는 화면마다 손으로 쓴 `onActivated`에 맡긴다.
"무엇이 바뀌었다"는 신호가 한 곳에 없어서, 화면이나 명령을 더할 때마다 빠뜨릴 수 있다.

## 1. 단일 관문과 개정 번호 (구조)
- `src/stores/ipc.js`를 새로 둔다. 스토어는 `@tauri-apps/api/core` 대신 여기의 `invoke`를 쓴다(프론트의 모든 호출이 지난다).
- 같은 파일의 `COMMANDS` 표에 모든 Rust 명령을 적는다: `'read'` 또는 바꾸는 영역 배열
  (`students` `areas` `activities` `records` `synonyms` `replaceRules` `config` `snapshots` `history`).
  - `restore_snapshot`·`quick_start`·`bulk_import_records`·`apply_replace`처럼 여러 영역을 바꾸는 명령은 모두 적는다.
  - `delete_student`·`delete_activity`·`delete_area`는 CASCADE로 지워지는 영역(records 등)까지 적는다.
  - `open_project`·`new_project`·`close_project`는 전 영역이다.
- 쓰기 명령은 **성공·실패와 무관하게** 끝난 뒤(finally) 해당 영역의 번호를 올린다(커밋 뒤 마무리 단계에서 실패할 수 있다).
  표에 없는 명령은 전 영역을 올린다(안전한 쪽).
- 번호는 `ipc.js`의 reactive 객체 하나다. 래퍼는 `invoke(...args)`로 **인자를 그대로** 넘기고(인자 없는 호출에 `undefined`를 붙이지 않는다) 반환값·예외도 그대로 통과시켜 기존 `vi.mock('@tauri-apps/api/core')` 테스트가 유지되게 한다. `updateStore.js`가 쓰는 `Channel`은 `ipc.js`에서 재수출한다.
- 분류: `set_column_width`는 `config`, `save_history_snapshot`·`update_history_note`는 `history`(결과 낡음 판정에 쓰지 않는다).

## 2. 화면 쪽 공용 도구 (`src/composables/freshness.js`)
- `useLiveSelection(idsRef, () => 살아 있는 id 목록 | null)`: 목록이 바뀔 때마다 없는 id를 뺀다. `null`이면 건드리지 않는다. 공급자는 **`store.loading || store.error ? null : ids`** 다(실패 뒤 재조회는 `error=''`, 목록 `[]` 상태를 거친다). 실제로 뺄 id가 있을 때만 새 배열을 대입한다(치환 미리보기 watch가 헛돌지 않게). 유사도 활동 공급자는 지금처럼 `hasRecords` 조건을 유지한다.
- 단위 테스트: "실패 → 재시도 중 → 성공" 순서에서 선택이 유지됨을 고정한다.
- `useResultStamp('이름', domains)`: `stamp()`는 **요청을 보내기 직전의** 번호를 잡아 두고 결과를 받은 뒤 확정한다. `isStale`은 그 뒤 번호가 올랐는지다.

## 3. 결함별 수정
| # | 수정 |
|---|---|
| A1 유사도 결과 삭제 | 복원 때 캐시를 즉시 버린다(아래 "복원 순서"). 옛 인스턴스의 `sim.reset()`이 복원 시점에 끝난다. |
| A4 복원 중 이탈 | `@restored` 이벤트 대신 `WorkspaceView`가 `ipc.js`의 복원 번호(`restore_snapshot` **성공** 시 증가)를 watch해 위 처리를 한다. 복원 실패 문구는 스냅샷 화면이 이미 사라졌으면 `project.openWarnings`에 담는다. 스냅샷 화면의 완료 안내는 그 화면 지역 상태라 그대로다(키 고정). |
| A2·A3 지운 id 잔류 | 점검·치환·체크리스트·유사도의 `selectedAreaIds`/`selectedActivityIds`에 `useLiveSelection`. 치환 미리보기는 기존 watch가 버린다. 체크리스트는 1단계에서도 정리된다. **치환**: 범위가 특정 영역인데 선택이 비면 Step 3에서 Step 2로 되돌리고(적용 중 제외), `runPreview`·`runApply`도 같은 조건이면 보내지 않는다. 점검 Step 3·4도 같은 방어(`startSearch`는 이미 빈 영역을 막는다). |
| A5 낡은 결과 | 점검 Step 4·유사도 Step 3에 "검증한 뒤 내용이 바뀌었습니다. 다시 검증하세요." 띠. 결과는 남긴다(화면 주석의 "그 시점의 사진" 설계 유지). 내보내기·"기록에서 열기"는 **소유자 결정 필요**(권장: 낡으면 내보내기를 끈다. 승인 전 기본 구현은 띠만). |
| A6 치환 `loadError` | `onActivated`·`resetWizard`에서 비운다. 점검의 `searchError`·`exportError`는 **`onDeactivated`에서** 비운다(본 오류만 사라지고, 떠난 뒤 난 오류는 남는다). |
| A7 유의어 읽기 실패 | 위 공급자(기존 그룹 watch의 정리 부분을 대체). 선택을 살리면 빈 `store.groups`로 0건 성공이 되므로 **`store.loading || store.error || selectedWordCount === 0`이면 Step 2 다음·Step 3 검색 단추와 `startSearch`를 막고**, Step 2·3에 `store.error`를 보인다. 단어 없는 그룹만 골라 막힐 때는 이유를 한 줄 보여 준다. |
| A8 숨은 빠른 시작 | `onActivated`/`onDeactivated`로 활성 여부를 두고, `recordsSig` watch는 활성일 때만 `refresh()`한다(돌아올 때는 이미 `onActivated`가 다시 읽는다). |

### 복원 순서 (A1·A4)
`include`는 ref다. 순서는 하나뿐이다: ① `include = []` ② `await nextTick()` ③ **같은 틱에서** `include = KEEP_ALIVE; sectionKey++`.
`sectionKey++`를 ①과 함께 하면, 복원 중 KeepAlive 화면으로 옮겨 간 경우(A4) 새 인스턴스가 캐시 대상 표시 없이 마운트돼 `onActivated`가 불리지 않는다(Vue 3.5).
처리를 `src/composables/keepAliveReset.js`로 빼고 `vue`의 `createRenderer`의 최소 렌더러로 검사한다: 숨은 인스턴스가 즉시 언마운트되고, 보이는 KeepAlive 화면이 새로 만들어지며 `onActivated`가 불린다.

알려진 결과(의도): 복원 중 다른 화면으로 옮기면 그 화면도 새로 만들어져 지역 초안이 사라진다. 기록 화면이면 복원 중 친 글이 언마운트 때 저장돼 그 칸은 복원값을 덮는다(사용자가 방금 친 글이 남는 쪽). 재현 시나리오에 "복원 중 기록 화면에서 입력"을 넣는다.

A9(가져오기·암호화 중 화면 이탈 시 결과·오류 소실)와 A10(설정 연속 변경 순서, 미재현)은 KeepAlive 밖의 별개 문제라 이번 범위에서 뺀다(이슈에 기록).

## 4. CI 강제 (`src/freshness-rules.test.js`, 기존 `test:ts`에 포함되어 진입점·워크플로 변경 없음)
1. `src/stores/ipc.js` 밖의 `src/**/*.{js,ts,vue}`(테스트 제외)에 **`@tauri-apps/api/core` 모듈 경로가 나타나면** 실패(named·`import *`·동적 `import()`·재수출 모두). 음성 대조에 세 형태를 넣는다.
2. `src-tauri/src/main.rs`의 `generate_handler!` 명령 목록과 `COMMANDS` 키가 **정확히 일치**해야 한다(새 명령은 분류하기 전까지 빨강, 없어진 명령도 빨강).
3. `KEEP_ALIVE` 목록을 `src/views/keepAlive.js`로 옮기고 화면마다 상태 선언표를 둔다.
   - 검사는 KeepAlive 화면 `<script setup>`의 **모든 최상위 `ref(`·`shallowRef(`**(`[]`·`null`·`{}`·`new …`·문자열 초기값 포함)를 이름과 무관하게 추출한다. 각 ref는 선언표에서 `selection` / `result` / `ui` 중 하나여야 하고, 미분류나 선언만 있고 없는 이름은 실패다.
   - `selection`은 소스에 `useLiveSelection(이름`이 있어야 통과한다.
   - `result`는 `useResultStamp('이름', domains)`가 있거나, 재조회·폐기 방식을 사유 문자열로 적어야 한다(치환: 활성화 때 폐기, 체크리스트: 재조회). 스토어의 결과(`sim.report`)도 같은 표에 적는다.
   - KeepAlive 화면은 `onActivated`를 가져야 한다. `onBeforeUnmount`의 공용 스토어 `reset` 호출은 선언된 것만 허용한다.
4. 각 검사는 위반 예시 문자열에 대해 실제로 실패하는지 음성 대조 테스트를 둔다.
5. `CLAUDE.md`에 규칙 한 단락을 더한다(새 명령은 `COMMANDS`, 새 KeepAlive 상태는 선언).

한계: 3은 `ref` 밖의 상태(`reactive`, 컴포저블이 돌려주는 값)를 못 본다. 분류가 **틀린** 것(영역 누락)도 못 잡는다 — CASCADE 명령의 분류는 `ipc.test.js`로 고정한다. 개정 번호는 낡음 띠와 복원 처리에만 쓰며, 목록 재조회는 여전히 화면의 `onActivated`다.

## 5. 검증
- `npm run ci`.
- 단위: `ipc.js`(성공·실패·미분류·인자 전달), composable 셋.
- 브라우저 재현 시나리오(이슈의 재현 절차)를 수정 뒤 다시 돌려 모두 사라지는지, 대조(유의어 수정 → 기록 화면 반영)가 유지되는지 확인.
- 스키마 변경 없음(`SCHEMA_VERSION` 그대로).

## 순서
1) ipc.js + 테스트 → 2) A1·A4 → 3) A2·A3·A6·A7·A8 → 4) A5 → 5) CI 규칙·CLAUDE.md.


---

## 2차 수정 계획서 (**미승인** — 반영본 재검토 중에 중단)

1차 검토에서 "수정 요청"을 받고 필수 지적을 반영한 판이다. **반영본은 승인받지 못했다.** 구현 전에 다시 검토할 것.


**소유자 결정 필요(구현하지 않음):** ① 일괄 추가·영역 배정의 저장 전 확인(F6) ② 기본 규칙·유의어 "갱신"이 지운 항목을 되살리는 동작 ③ 낡은 결과의 내보내기 차단.

## 1. 진행 중 작업의 수명 (E3·G1·G2·F4·F5)
- `WizardLayout`에 `busy`: 참이면 '이전'·'다음'을 끄고 본문을 `<fieldset :disabled="busy" class="contents">`로 감싼다. 완료 단계는 `step++`가 아니라 번호를 직접 넣는다.
  - 넘기는 상태를 못 박는다: 가져오기(`isNavigating`·`importing`·읽는 중), 내보내기·체크리스트(`isNavigating`·`exporting`), 치환(`isPreviewing`·`isApplying`), 점검(`searching`·`exporting`), 유사도(`sim.loading`·`exporting`), 빠른 시작(**`running`만**. `refreshing`은 넘기지 않는다). 치환 1단계의 짧은 편집(`isAdjusting` 등)은 넘기지 않는다.
  - fieldset은 drop·`div` 클릭·Teleport를 못 막는다. `useSheetFile`의 `isBusy`는 유지하고, F4·F5는 **읽은 시점의 값**(`{area, grid}`, 대응표 사본)을 함께 저장해 머리글·파일명·요약·저장이 그것만 쓴다.
- `BaseModal`의 `escapeDisabled`를 `busy`로 대체(Esc·X 차단). 저장/적용 중 모달은 모두 넘기고 취소 단추도 끈다.
- CI: `WizardLayout`·`BaseModal`의 **모든 사용처**가 `:busy`를 넘기거나 사유 있는 예외 목록에 있어야 한다.

## 2. 저장 유실 (E1·E2·E4)
- E4 `flushPendingDebounces`(`allSettled`):
  - 실패 칸은 `cellContent.get(key) === 그때 저장하려던 내용`일 때만 `failedSaves`와 `savingState='error'`에 넣는다(그 사이 새 글이 저장됐으면 옛 글을 넣지 않는다). 그리드에 없는 기존 실패분은 그대로 둔다.
  - `handledTimers` 키는 결과가 모두 나온 **뒤에** 뺀다(창 닫기 가드가 진행 중 칸을 보게).
  - 성공한 칸의 `'error'` 표시를 지운다. 첫 오류를 던지는 계약은 유지. 배너 조건은 지금(`failedSaves.size === 0`) 그대로.
  - 테스트: flush 중 새 글 저장 성공 후 옛 저장 실패, 부분 실패, 실패 후 재시도.
- E1: 업데이트 store에 `installing`(내려받기 또는 설치) 하나.
  - 설치는 시작 화면의 `UpdateModal`에서도 시작된다. `UpdateModal`은 `:busy="installing"`, 작업 화면 섹션 이동은 `WorkspaceView` 한 곳에서 막고, `installGuards`에 `beforeEach`로 경로 이동(뒤로 가기 포함)을 취소한다. 창 닫기(X)는 막지 않는다.
  - 확인 대화상자에 "받는 동안 다른 작업을 할 수 없습니다"를 적는다(다운로드에 시간 제한이 없다).
  - 시작 전 `waitLeavingSave()`, `pendingSaveError`가 있으면 시작하지 않고 `installError`에 이유. `install_app_update`의 "잃는 것이 없다" 주석을 고친다.
- E2: `window` 캡처 `keydown`에서 `e.code==='F5'`(보조키 무관), `(ctrl|meta)+e.code==='KeyR'`, `BrowserRefresh`를 막는다. 배포 빌드에서 input·textarea·선택한 글이 아닌 곳의 `contextmenu`도 막는다. `beforeunload`는 쓰지 않는다. Windows 실기 확인.

## 3. 거짓 결과 (F1·F2·F3·F7)
- F1 (`similarity.rs`):
  - 범위 전체에서 기록마다 `best_pct{상대,점수}`·`best_run{상대,점수}`를 구해 대표·그룹원 모두에 붙인다.
  - 이웃이 있는데 남은 기록은 가장 비슷한 상대의 그룹에 붙인다(점수 칸은 대표와의 실제 점수 — 기존 `test_group_member_scores_are_against_rep`·`test_no_doc_in_two_groups` 유지).
  - 화면의 통과 조건은 `best_pct ≥ T 또는 best_run ≥ R`, 그룹 유지 조건은 "통과한 그룹원 또는 대표의 best가 통과". 그룹 정렬(`top`)도 best.
  - 대표와 기준 미달인 그룹원에는 "가장 비슷한 상대: 이름·점수(다른 그룹이면 번호)". `similarityExport.ts`와 머리 주석도 맞춘다.
  - 테스트: 반례 셋(대표에게 상대를 빼앗긴 고아 / 그룹 경계 / 대표의 상대가 다른 그룹) + 무작위 입력의 모든 (T,R) 칸을 전수 쌍 계산과 대조.
- F2: 길이 L=4..=12마다 `L어절 해시 → 서로 다른 기록 앞 둘`을 만들어 `best_run`과 상대를 정확히 얻는다(어절 수에 비례). L=12면 그 상대와 DP로 실제 길이를 잰다. `(d,상대)`를 연속 일치 후보에 넣는다. DP는 이 후보와 화면에 나오는 대표–그룹원 쌍에만. `MAX_SHINGLE_POSTINGS` 주석의 틀린 근거를 고친다. 테스트: 201명 이상 같은 문장, 조각이 상한을 넘는 8어절 반례, 모아 비교 1,500건 성능.
- F3: `replaceAll(q, () => replaceWith.value)` + 테스트.
- F7: 점검 결과 강조를 `matchRanges`로. matcher는 **검색 시점의 것**을 결과와 함께 둔다.

## 4. 낮음
`refreshAfterWrite`를 area·activity 스토어에(`fetchAreas`·`fetchActivities`는 계속 던진다), `spreadsheet.ts` 빈 머리글 `Array.from`, `loadPreferences` 시작에서 툴바 기본값 복원, 일괄 모달 `parseError` 초기화, 체크리스트 이전→다음에서 고친 주제 유지(`autoTopic` 비교 재사용).
- `quickStart`의 `resetGrid`는 **유지한다**(없애면 커밋 전 그리드가 편집 가능하게 남는다). B7·B8은 이번 범위에서 뺀다.

## 5. F6 (알리기만)
가져오기 `preview_import_records` 결과의 `name_mismatches`를 5단계에 띄운다(빠른 시작에는 표시하지 않는다 — 덮어쓰기가 의도). 일괄 추가·영역 배정은 저장 **뒤** 결과에 "이름이 바뀐 학생" 목록(`bulk_upsert_students`가 반환). 저장 규칙과 흐름은 그대로.

## 검증
`npm run ci`, 이슈의 재현 시나리오 전후 비교. Windows 실기(E1·E2)는 따로 표시. 스키마 변경 없음.

---


# #133 2차 수정 계획 — 개정판 (이슈의 2차 계획에 대한 변경분)

아래에 적지 않은 항목은 이슈 댓글의 2차 계획 그대로다.

## 소유자 결정
- F6: 현재 동작 유지. 2차 계획 5절 삭제. CLAUDE.md DESIGN DECISIONS에 적는다.
- 기본 규칙·유의어 "갱신"의 되살림: 의도된 동작. DESIGN DECISIONS에 적는다.
- KeepAlive 유지.
- 낡은 결과: 띠·내보내기 차단 대신 **초기화**(범위·기준 선택은 남기고 실행 직전 단계). 유사도 → 기록에서 열기 → 수정 → 복귀 때 결과가 사라지는 비용을 알렸고 승인받았다. 1차 계획 A5를 대체한다.

## 낡은 결과 초기화 (A5 대체)
- 대상 영역: 점검 = records·students·areas·activities·synonyms, 유사도 = records·students·areas·activities. config·snapshots·history는 보지 않는다.
- 검증 요청 전에 `recordStore.waitLeavingSave()`를 기다린 뒤 번호를 잡는다.
- `onActivated`에서 낡았으면 초기화(유사도 2단계, 점검 3단계). 응답을 받았을 때 이미 낡았으면 응답을 버리고 그 단계에 머문다(이유 한 줄 표시).
- 내보내는 중에는 초기화하지 않고 끝난 뒤 다음 활성화에서 한다. 점검의 내보내기 완료 화면은 초기화하지 않는다.
- 유사도 결과는 공용 스토어에 있으므로 `sim.reset()`, 비교 선택·선택 그룹도 지운다.

## E1 (설계 변경)
- Rust: `install_app_update`를 `download_app_update`(받은 바이트를 PendingUpdate에 함께 보관)와 `install_app_update`(설치·재시작)로 나눈다. 서명 검증은 플러그인의 download가 지금처럼 한다. 설치 실패 시의 PendingUpdate 처리는 지금과 같다(다시 확인).
- 내려받는 동안은 아무것도 막지 않는다. 끝나면 상태 `downloaded`, 단추 "설치하고 다시 시작". 설치 단추는 업데이트 화면/시작 화면 모달에만 있으므로 그 순간 기록 화면은 언마운트돼 있다. `checkUpdate`·`installUpdate` 중복 방지는 새 상태를 포함한다. `downloaded`에서 다시 확인하면 받은 바이트를 버린다.
- 설치 클릭: **동기로** `installing=true`(전역 덮개로 입력·이동 차단) → `waitLeavingSave()` → `pendingSaveError`가 있으면 설치하지 않고 덮개를 내리고 별도 안내(자동 설치 실패 문구가 아님) → `install_app_update`. 설치는 네트워크가 없어 덮개가 오래 남지 않는다. 덮개는 제목 표시줄의 창 단추를 가리지 않는다.
- 설치 중 진행 중이던 다른 화면의 쓰기는 트랜잭션이라 반쯤 쓰이지 않는다.
- UI가 바뀌므로 소유자 목업 승인 후 연결한다.

## E4 (추가)
- 왼쪽 메뉴로 기록 화면을 떠날 때: 먼저 flush, 실패하면 옮기지 않고 오류를 보인다(`leaveGuard`와 같은 한 번 막기 규칙). 영역 전환·시작 화면 나가기와 같아진다. 닫는 길(✕, 뒤로 가기)과 중복 flush하지 않는지 테스트.
- 저장 성공 500ms 타이머는 상태가 `'saved'`일 때만 지운다.

## F1
- "상대"는 **바닥 기준을 넘는 이웃 중에서만** 고른다. `best_pct`, `best_run` 상대를 따로 구한다. 고아는 그 이웃 중 점수가 가장 높은 상대의 그룹에 붙인다(이웃은 모두 배정돼 있다).
- 화면은 지금 (T,R)에서 통과시킨 쪽의 상대를 보인다(둘 다면 pct). Rust는 상대를 기록 식별자(학생 id, 활동 id)와 이름으로 주고, 그룹 번호는 거른 뒤 프론트가 붙인다. 상대의 그룹이 잘렸거나 없으면 이름만. 모아 비교는 활동 이름도.
- 그룹원 없이 대표만 남는 그룹은 대표의 best가 통과하면 보인다. 기준 미달 대표가 통과한 그룹원과 함께 보이면 화면·엑셀에 "기준 미달(대표)" 표시.
- 그룹원 정렬은 지금처럼 대표와의 점수순. 500개 상한 앞의 그룹 정렬은 (best pct, best run) 둘 다 보아 연속 일치로만 묶인 그룹이 먼저 잘리지 않게 한다.
- 통과·그룹 유지·번호 매기기는 `services/`의 순수 함수로 빼 Vitest로 고정한다. `similarityExport.test.ts` 기대값 변경은 설계 변경이다.

## F2 (방식 교체)
- L=4..=12 해시 대신 범위 전체 어절 id의 **일반화 접미사 배열**(prefix doubling, 외부 의존 없음) + LCP. 각 접미사에서 앞·뒤로 가장 가까운 "다른 기록"의 접미사까지 LCP 최소값을 보면 기록마다 상한 없는 정확한 최장 연속 일치와 상대를 얻는다. LCP는 기록 경계를 넘지 않는다. 4 미만은 버린다.
- 테스트: 201명 이상 같은 문장, d0=W 앞 12어절+다른 글 / d1=d2=W(30어절) 반례, 상한을 넘는 8어절 반례, 무작위 입력을 전수 DP와 대조, 전부 같은 글 1,500건 최악 성능.

## 선택 지적 반영
- E3: 교체 시작 시 검색어·바꿀 글을 잡고, 미리보기와 다르면 적용하지 않는다. 검색 중도 busy.
- E2: contextmenu 허용은 input·textarea, 또는 누른 위치가 선택 영역 위일 때만.

## 낮음 항목 처분
- 수정: 영역·활동 refreshAfterWrite, 빈 머리글, 툴바 기본값, 일괄 모달 parseError, 체크리스트 주제 유지, `manual/chapters/similarity.html`의 "반복 표현도 저장" 문구를 실제에 맞춤.
- 보류(소유자 확인 뒤 deferred.md): 반복 표현 50개 상한 안내 없음, 그리드 읽기 실패 뒤 같은 영역 재시도 불가, 빠른 시작 resetGrid의 드문 읽기 버림.
- "B7·B8" 문구는 삭제.

## 2차 판정 반영

### F2 그룹 쪼개짐
- 상한(200)을 넘은 4어절 조각마다 '그 조각을 쓴 첫 기록 - 나머지 기록'을 후보 쌍에 더한다(조각당 기록 수에 비례). 접미사 배열은 best_run 값과 상대에 쓴다. 기록마다 다른 끝 표식을 넣는다.
- 테스트: 201명·250명의 같은 8어절 문장이 1그룹인지까지 고정한다.

### E4 메뉴 이동 관문 (leaveGuard를 그대로 쓰지 않는다)
- flush를 기다리는 동안만 잠그고, 이동·취소 모두에서 관문이 project.leaving을 푼다(성공·실패 모두).
- 실패 문구는 작업 화면의 pendingSaveError에 담고, 메뉴 이동에 맞는 문구(다시 누르면 저장하지 않고 화면을 옮깁니다)를 쓴다.
- '한 번 막았음' 표시는 leaveGuard·종료 경고와 따로 둔다.
- 테스트: 나갔다 돌아와 입력 가능, 대기 중 메뉴 두 번 눌러도 한 번만 이동, 메뉴에서 막힌 뒤 ✕는 다시 한 번 막힌다.

### 선택 지적
- E1: 설치 덮개가 있는 동안 WorkspaceView 이동 관문과 beforeEach 취소를 함께 둔다(키보드·뒤로 가기). 덮개가 내려가는 두 경로(저장 실패, 설치 실패)를 테스트. 확인 대화상자 문구, 개발용 stub, update.rs 머리 주석, COMMANDS 표에 새 명령 반영.
- 낡은 결과: 화면이 활성인 동안에도 낡음을 watch하고, 내보내기가 끝났을 때 한 번 더 본다.

### 구현할 때 지킬 것 (승인 때의 선택 지적)
- E4 첫 번째 막힘 문구는 기록 화면의 saveError 배너에 띄운다(pendingSaveError에 담으면 저장에 성공해도 남는다).
- E4 메뉴 이동과 닫기(✕)가 겹치면 한쪽이 진행 중일 때 다른 쪽을 무시한다. 사이드바와 화면의 navigate 모두 같은 관문을 지난다. 잠금 해제와 화면 교체는 같은 틱.
- 점검의 내보내기 완료 화면은 낡음 watch에서도 초기화하지 않는다.

---

## 구현 중 소유자 결정(위 계획보다 앞선다)
- F1: 표시 문구·가장 비슷한 상대·엑셀 열 추가를 하지 않는다. 거르기 값(`best_pct`·`best_run`)만 쓴다.
- E1: 내려받기와 설치를 나누지 않는다. 한 번 누르면 끝날 때까지 작업 화면 전체를 막는다(창 단추는 남는다).
  시작 화면의 업데이트 모달은 막지 않는다(잃을 입력이 없고, 모달이 창 단추를 덮는다).
