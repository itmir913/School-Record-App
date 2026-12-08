# 기록 화면 셀 높이 재계산 계기 통합 — 리팩터 계획

#83(열 너비 조절)의 선행 작업. 소유자 결정(2026-12-08): 계기를 한 곳으로 모으는 리팩터를 **먼저** 하고, 회귀 없음을 판정받은 뒤 #83을 구현한다.

## 목표
- 셀 높이를 다시 맞춰야 하는 계기를 **한 목록**에 모은다. 새 계기는 그 목록에 **한 줄** 더하면 끝난다(#83의 열 너비가 첫 사례).
- 재계산이 끝날 때까지 기다릴 수 있게 한다(`await settled()`).
- **동작은 바꾸지 않는다.** 예외는 "소유자 승인 항목" 하나뿐이다.

## 현재 구조 (RecordSection.vue) — 계기 전수(감사로 완전성 확인됨)
높이 함수: `naturalHeight`, `cellOverhead`, `syncRowHeights(tr)`, `syncAllRows()`, `clearAllRowHeights()`, 입구 `resyncHeights()`(nextTick → compact면 clear, 아니면 syncAll). 질의는 `document` 전역(`.record-table tr`, `.cell-input`).
1. 단일 getter가 배열을 돌려주는 watch(기본 flush `pre`): 툴바 4종(틀고정·개인정보 접기·미리보기·compact), 셀 글자 크기, `collapsedActivities`(늘 Set **교체**로 바뀜 — 제자리 변경은 지금도 발화 안 함)
2. 루트(`rootEl`) ResizeObserver → 폭 변화만, 첫 콜백 건너뜀, 150ms 안정 후 `resyncHeights`
3. `reloadGrid` 끝(조기 반환 두 개 뒤, `cellContent` 채운 뒤) `await resyncHeights()` — 영역 전환·빠른 교체 완료
4. `onCellInput` → `cellContent.set` 직후 **동기로** 그 행 `syncRowHeights(tr)` (compact면 생략)
5. `focusActivityCell` → 접힌 열을 펴고 `await nextTick()` 뒤 스크롤
6. 언마운트 → `stopObservingResize`
다른 파일에는 높이 경로가 없다(CellHistoryModal은 close만, QuickReplace는 done → reloadGrid, Export·Checklist는 자체 ref).

## 새 구조
두 층으로 나눈다 — 테스트 환경이 `node`이고 jsdom·test-utils가 없으므로(vite.config.js, package.json), 새 의존성 없이 시험할 수 있게 한다.

### 1) `src/composables/reflowScheduler.js` — 순수 로직(DOM·Vue 없음)
```js
createReflowScheduler({ run, nextTick })   // run: () => void (동기 측정 함수), nextTick 주입
  .mark()         // 계기가 바뀌었다: 다음 틱에 1회 실행 예약(같은 틱 여러 번 → 1회)
  .request()      // 계기 값 변화 없이 명시 재실행(예: #83의 그리드 clientWidth 변화). Promise 반환 = 그 실행 완료
  .settled()      // await nextTick()으로 pre watcher를 먼저 돌린 뒤, 진행 중·예약(dirty)이 없을 때까지 반복 대기
  .dispose()      // 이후 mark/request 무시, 대기 중인 settled는 즉시 resolve
```
- `settled()`는 **폭 관찰의 150ms 대기 타이머를 기다리지 않는다**(영역 전환이 창 크기 조절 동안 묶이는 새 지연을 만들지 않기 위해 — 감사 확정). 타이머가 끝나 `mark()`된 뒤에야 그 실행이 대상이 된다.
- 실행 중에 `mark()`가 오면 끝난 뒤 한 번 더 돈다. `settled()`는 그것까지 기다린다.
- dispose 뒤(언마운트 뒤) `settled()`는 즉시 resolve — 감시가 멈춘 뒤 늦게 끝난 `reloadGrid`가 매달리지 않게. **`request()`도 dispose 뒤에는 이미 resolve된 promise를 돌려준다**(영영 풀리지 않는 promise 금지).
- **실행 순서는 "dirty 해제 → `await nextTick()` → `run()`"**. `mark()`는 pre watcher 안(flush 도중)에서 불리므로 이 순서여야 렌더 뒤 DOM을 잰다.

### 2) `src/composables/useGridReflow.js` — Vue 결합부
```js
const reflow = useGridReflow({
  compact: () => compactCell.value,
  sources: () => [                       // ← 계기 목록. 새 계기는 여기 한 줄.
    configStore.recordToolbar.freezeColumns,
    configStore.recordToolbar.collapsePersonalInfo,
    configStore.recordToolbar.showPreview,
    configStore.recordToolbar.compactCell,
    configStore.recordCellFontSize,
    collapsedActivities.value,           // Set은 교체로만 바꾼다
    gridFilledTick.value,                // reloadGrid가 cellContent를 다 채운 뒤 올린다
    // #83: recordStore.gridData?.column_widths  (객체 교체로만 바뀐다 — 제자리 변경 금지)
  ],
  observe: rootEl,                       // 단일 대상
})
reflow.syncRow(tr)       // 셀 입력 전용
await reflow.settled()
await reflow.request()
```
규약(구현자가 바꾸지 말 것):
- **감시 형태**: `watch(sources, () => scheduler.mark())` — 단일 getter가 배열을 돌려주는 형태, 기본 flush. `watch([getter들])`·`deep`·`flush:'sync'`로 바꾸지 않는다(지금과 동일한 발화 조건 유지).
- **실행 본문**: 지금 `resyncHeights`의 본문(compact면 `clearAllRowHeights`, 아니면 `syncAllRows`)과 측정 함수들을 **글자 그대로** 옮긴다. 질의는 지금처럼 `document` 전역 선택자. 표는 `v-else` 사슬 안이라 로딩마다 사라지므로 ref로 바꾸지 않는다.
- **`syncRow(tr)`**: **동기 실행, nextTick 없음, 스케줄러·`settled()` 상태와 무관.** compact면 아무것도 안 한다. 지금 `onCellInput`과 같은 시점에 잰다(미리보기가 한 타 늦는 기존 결함도 그대로 유지 — 바꾸지 않는다).
- **폭 관찰**: 단일 대상, 지금 로직 그대로(`entries[0]`, `lastObservedWidth`, 첫 콜백 건너뜀, 폭 불변 무시, 150ms 안정 후 `mark()`). 그리드 div 관찰 추가는 **이번에 안 한다**(로딩마다 재생성 → 재설계 필요, 무회귀 판정을 흐림).
- **수명**: `onMounted`에서 관찰 시작(컴포넌트 `onMounted`의 첫 await 전과 같은 틱 — 동치), `onBeforeUnmount`에서 관찰 해제·타이머 취소·`scheduler.dispose()`.
- `resyncHeights`라는 이름은 없앤다.

## 호출부 변경
| 지금 | 바뀐 뒤 |
|---|---|
| watch 6항목 → `resyncHeights` | `sources`에 같은 6항목 |
| `reloadGrid` 끝 `await resyncHeights()` | 같은 자리(조기 반환 뒤, 채움 뒤)에서 `gridFilledTick.value++` 후 `await reflow.settled()` |
| 루트 ResizeObserver·`onRootResize`·`stopObservingResize`·`RESIZE_SETTLE_MS` | composable |
| `onCellInput`의 `if (!compactCell) syncRowHeights(tr)` | `reflow.syncRow(tr)` |
| `focusActivityCell`의 `await nextTick()` | `await reflow.settled()` — **소유자 승인 항목** |

## 소유자 승인 항목 (회귀 0 요구의 유일한 예외)
- **`focusActivityCell`이 재계산 완료를 기다린 뒤 스크롤한다.** 지금은 접힌 열을 펴면 항상 스크롤이 재계산보다 **먼저** 실행된다(감사 실측: watch → 스크롤 → 측정). 그래서 높이가 바뀌기 전 배치로 스크롤 양을 계산한다. 바꾸면 최종 배치 기준으로 스크롤한다. 높이 결과는 같고 `scrollLeft/scrollTop`만 달라진다. 접힌 열이 아닐 때는 await가 없어 경로가 그대로다.
- 승인되지 않으면 `await nextTick()`을 그대로 둔다.

- **현재 상태(2026-12-08): 승인 대기, `await nextTick()` 유지.** 시제품 실측에서 지금 방식으로도 미리보기에서 접힌 열로 이동할 때 높이 위반 0이었다.

## #83 계획과의 관계
issue-83-column-width.md에 반영 완료: 너비는 `sources`에 한 줄, 처리 핸들러는 `await reflow.settled()` 뒤 스크롤 보정, 그리드 `clientWidth` 변화 시 `reflow.request()`.

## 구현과 달라진 점 (2026-12-08)
- `syncRow(tr)`는 동기로 한 번 재고, `.preview-inner`가 있으면 `nextTick` 뒤 한 번 더 잰다. 입력 직후 미리보기가 한 타 늦던 기존 결함을 소유자 결정으로 함께 고쳤다(시제품 실측: 입력 직후 불일치 0).
- composable이 루트 폭을 `width` ref로 내준다. #83의 미리보기 화면 단계 낮춤이 이 값을 쓴다.

## 실측 결과 (2026-12-08)
리팩터 전후로 같은 시나리오를 시제품(실제 프론트엔드 + 가짜 백엔드)에서 비교해 높이·스크롤 값이 같았다. #83까지 얹은 뒤에도 위 시나리오 전부에서 높이 불변식 위반 0(빠른 교체 완료는 시제품에 기능이 없어 미측정). 실제 앱(WebView2)에서는 너비·글씨 크기 변경 경로를 쟀고 위반 0.

## 테스트 (node 환경, 새 의존성 없음 — `ci` 스크립트 변경 없음)
`src/composables/reflowScheduler.test.js` — nextTick은 주입한 가짜(마이크로태스크)로:
- 같은 동기 구간 다중 `mark()` → `run` 1회
- **계기를 바꾼(`mark`) 같은 동기 구간에서 부른 `settled()`는 `run` 뒤에 resolve**
- 아무 계기 없이 `settled()` → `run` 0회로 resolve
- 실행 중 `mark()` → 1회 더, `settled()`는 두 번째 뒤 resolve
- `request()` → 계기 없이도 1회 실행, 그 완료에 resolve
- `dispose()` 뒤 `mark/request` 무시, 대기 중 `settled()` 즉시 resolve, **dispose 뒤 `request()`가 resolve**
- 실제 Vue(`ref`/`watch`/`nextTick`, node 환경, 새 의존성 없음)로 한 건: 계기 ref 변경 직후 `settled()`가 watch 콜백·`run` 뒤에 resolve
Vue 결합부(watch·관찰·수명)는 CDP 실측으로 판정한다.

## 회귀 판정 (구현 후, 실제 앱 CDP — 수치만, 스크린샷 금지)
리팩터 전 커밋과 후 커밋에서 같은 시나리오를 돌려 비교.
- **채취 값**: 모든 `.cell-input`의 `style.height`(인라인)와 `offsetHeight` **둘 다**(compact는 인라인이 비어 계산 높이만으로는 회귀를 못 잡는다). 그리드 컨테이너 `scrollLeft/scrollTop`.
- **채취 시점**: `await document.fonts.ready` + rAF 2회 + 300ms(150ms 폭 타이머·smooth 스크롤 종료 뒤).
- **동일 조건**: 같은 DB 파일 사본, `innerWidth/innerHeight`·`devicePixelRatio`를 수치로 기록해 두 커밋이 같은지 확인.
- **셀 입력**: 같은 키 순서의 `input` 이벤트로 재현(미리보기 한 타 지연 때문에 순서가 값에 영향).
- 시나리오:
  - 영역 열기 / 영역 전환 / 접힌 열이 있는 채 영역 전환 / A→B→A 빠른 연속 전환
  - 빠른 교체 완료(미리보기 켬)
  - 툴바 4종 각각 켬·끔, compact 켠 상태에서 미리보기 켜기, 글자 크기 ±
  - 활동 열 접기·펴기
  - 미리보기 문장 클릭으로 접힌 열 이동 — **높이는 같아야 하고, 스크롤 값은 승인 항목대로 달라지는 것이 정상**(승인 안 되면 같아야 함)
  - 셀 입력(줄 늘리기·줄이기), compact 켬 상태 입력, 입력 1초 뒤 저장됨
  - 창 폭 변경(사이드바 접기·펴기, 창 크기)
  - 틀고정 켬 상태에서 툴바·접기·창 폭
  - 섹션을 나갔다 다시 들어오기, 학생·활동이 없는 영역(표 없음)
