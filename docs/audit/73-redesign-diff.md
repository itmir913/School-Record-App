# #73 리디자인 diff 적대적 감사 (0.3.1 → f96d917)

- 감사일: 2026-12-08
- 범위: 태그 `0.3.1`과 `f96d917`(감사 시점 HEAD) 사이의 `src/`·`src-tauri/src/` 변경 중 **로직**(Store, 섹션·컴포넌트의 `<script>`, 템플릿의 이벤트·v-model 연결).
- 제외: 순수 스타일(`style.css`, 클래스 교체), CLAUDE.md 「DESIGN DECISIONS」, 0.2.11 이전 스키마 호환.
- Rust 변경(`engine.rs`의 비덮어쓰기 쓰기, 메모 편집 커맨드 등)은 리디자인이 아니라 #55·#62·#65 기능 추가다. 동작 판정은 각 이슈의 테스트(`no_overwrite_tests.rs`, `snapshot_tests.rs`, `record_tests.rs`)에 맡기고, 여기서는 프론트엔드 호출부의 invoke 이름·인자만 대조했다.

## 결론

**확정된 회귀 없음.** 로직이 바뀐 지점마다 이전·이후 동작을 대조했고, 아래 「동작 변경」은 모두 의도된 변경(리디자인 또는 별도 이슈)으로 판단했다. 확정하지 못한 것은 「의심」에 따로 둔다.

## 대조 결과

### 1. 기록 화면 영역 선택 — 컴포넌트 지역 상태 → `areaStore` (동등)
- 이전: `RecordSection.vue`(0.3.1)의 지역 `selectedAreaId` + `watch` + `revertTarget` 가드 + `switchingArea`로 `<select :disabled>`.
- 이후: `stores/area.js`의 `selectArea`/`setSwitchHandler`/`resetSelection`, `components/AreaPicker.vue`(제목 표시줄), `RecordSection.vue`의 `switchArea`가 `false`를 돌려주면 store가 되돌린다.
- 대조:
  - 전환 중 재선택 차단: 이전 `:disabled="switchingArea"` ↔ 이후 `:disabled="areaStore.switching"` + `selectArea` 첫 줄의 `switching` 검사. 동등.
  - 미저장 저장 실패 시 되돌리기: 이전 `revertTarget`으로 watch 재실행 방지 ↔ 이후 처리기 반환값으로 store가 직접 되돌림(감시자 없음 → 재실행 문제 자체가 없음). 동등 이상.
  - 처리기 예외: `switchArea`는 내부에서 모두 잡으므로 던지지 않는다. 던지더라도 `AreaPicker`가 `openWarnings`로 알린다(조용한 실패 아님).
  - 화면을 떠났다 돌아오면 선택이 비는 동작: 이전엔 지역 ref라 자연히 초기화 ↔ 이후 `onBeforeUnmount`의 `resetSelection()`. 동등. 세대 번호로 떠난 뒤 도착한 전환 결과가 선택을 되살리지 않는다(`area.test.js`).
  - 떠난 뒤 도착한 그리드 응답: `recordStore.resetGrid()`가 요청 차례를 올려 무시한다. `flushPendingDebounces`는 `gridData`가 아니라 지역 `cellContent`를 읽으므로 `resetGrid`가 미저장 내용 저장을 방해하지 않는다(`RecordSection.vue` 168–183, 240–).
  - `recordStore.gridData`를 읽는 다른 화면 없음(`QuickReplaceModal`은 기록 화면이 props로 넘김).

### 2. 스냅샷: 모달 → 섹션 (동등)
- 이전 `components/SnapshotModal.vue` → 이후 `sections/SnapshotSection.vue`.
- `restored` emit 유지, `WorkspaceView.vue`가 `@restored="sectionKey++"`로 받는다(이전엔 모달에서 받음). 스냅샷 화면 자신은 키를 고정해 완료 안내가 남는다.
- 생성 후 `unshift` → 목록 재조회로 변경. 결과 동등(서버 정렬을 따름).
- 메모 공백 정리: 이전 컴포넌트의 `trim()` → 이후 `snapshot.js`의 `memo?.trim() || null`. 동등(정규화가 store 한 곳으로 이동).
- 사이드바의 스냅샷 단추: 모달 열기 → 메모 없는 즉시 저장. 실패는 아이콘·aria-live·`snapshot-error` → 작업 화면 배너. 메모를 붙인 생성은 스냅샷 화면에서 가능.

### 3. 테마 토글: 기록 화면 도구줄 → 제목 표시줄 (동등 + 확장)
- 이전 `RecordSection.toggleTheme`이 `settingError`로 실패 표시 ↔ 이후 `TitleBar.toggleTheme`이 `error` emit → 작업 화면은 `openWarnings`, 홈은 `error` 상자. 실패 시 `configStore.setTheme`이 ref·DOM·localStorage를 모두 되돌린다.
- 홈(파일 없음)에서는 DB 쓰기를 건너뛰고 localStorage에만 남긴다. 파일을 열면 DB 값이 덮는다.

### 4. 셀 히스토리 모달 (동등 + 확장)
- `useEscapeKey` → `BaseModal`. 닫기 이벤트 유지.
- 메모 `trim() || null`이 `record.js`의 `saveHistorySnapshot`으로 이동. 동등.

### 5. 홈 화면 열기 흐름 (동등)
- `openPath`로 묶였지만 순서는 그대로: `openProject` → `refreshEncryptionStatus` → (암호화면 비밀번호 모달) → `migrateSchema` → 정리 상태 → 백업 → 버전 기록. 마이그레이션 뒤 단계는 모두 try/catch(DESIGN DECISIONS 준수). 실패 시 `closeProject()` 유지.
- 새로 추가된 `recordRecent`도 마이그레이션 뒤에 있고 예외를 배너로 넘긴다(열기를 막지 않음).
- 창 크기 재설정(`setSize` 등) 제거: `tauri.conf.json`·`tauri.macos.conf.json`이 1360×720, 최소 900×600으로 띄우므로 동일한 시작 크기.

### 6. 위저드 섹션의 선택 연결 (동등)
템플릿에서 사라진 `@click="x = …"` 대입이 전부 `v-model`로 옮겨졌는지 대조했다.

| 파일 | 사라진 대입 | 이후 |
|---|---|---|
| ExportSection | `exportType`, `selectedAreaId` | `UiChoiceCard v-model` |
| ImportSection | `diffViewMode`, `fileType`, `idMode` | `v-model` |
| ChecklistSection | `previewEnabled`, `selectedAreaId` | `v-model` |
| Inspect/ReplaceSection | `toggleArea`(범위가 `specific`일 때만) | `UiChoiceCard multiple v-model` + `:disabled="scopeMode !== 'specific'"` |

그 밖의 섹션(Student·Area·Activity·Settings, 학생 일괄 등록·비밀번호·빠른 치환 모달)은 템플릿 핸들러 이름이 이전과 같고 모두 스크립트에 정의돼 있다.

### 7. 브라우저 `confirm()`/`alert()` 제거
- Inspect 그룹 삭제·Replace 규칙 삭제: `confirm()` → 같은 자리 2단계 확인 단추. 확인 없이 지워지는 경로 없음.
- Inspect 내보내기의 "결과 없음" `alert`: 결과가 없으면 단추가 비활성·숨김이라 도달 불가. 방어 `return`만 남음.

### 8. `stores/file.js`
읽는 곳이 없던 `loading`·`error` 제거. 예외는 그대로 던져 호출부 배너로 간다. 동작 동등.

## 동작 변경 (의도로 판단, 회귀 아님)
- **Inspect 유의어 그룹 기본값이 '전체 선택'**으로 바뀜(이전: 아무것도 선택 안 됨). 사용자가 한 번 고르면 유지, 처음부터 하기에서 전체 선택으로 복원.
- **파일에 테마 값이 없으면** 이전엔 다크, 이후엔 마지막으로 쓰던 테마(localStorage).
- 사이드바 스냅샷 단추가 모달 대신 즉시 저장.

## 의심 — 해소됨
- **기록 표의 글자 크기가 같은 저장값에서 2px 커졌다.** → 2026-12-08 소유자가 의도된 변경으로 확인. 그대로 둔다. 따라서 최종 판정은 **회귀 없음**. 이전 `.record-table { font-size: var(--cell-fs) }`·편집칸 `calc(var(--cell-fs) + 2px)`, `--cell-fs` = 저장값. 이후 `--cell-fs` = 저장값 + 2(`CELL_FS_OFFSET`), 표·편집칸 모두 `var(--cell-fs)`. 즉 **편집칸 크기는 그대로**이고 표의 나머지 글자(미리보기·이름 등)만 2px 커진다. 주석의 "이미 저장한 사용자의 화면 크기가 바뀌지 않게"는 편집칸에 한해 맞다. 리디자인(#52, `15c8e97`)의 의도(기본 14→16px)다.
