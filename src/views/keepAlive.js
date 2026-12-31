/**
 * KeepAlive로 상태를 남기는 화면과, 그 화면이 들고 있는 상태의 선언표(#133).
 * **새 화면은 넣지 않는 것이 기본이다.** 넣지 않은 화면은 들어올 때마다 새로 만들어진다.
 *
 * freshness-rules.test.js가 화면의 모든 최상위 ref/shallowRef를 이 표와 대조한다.
 * - 'selection': DB의 id를 든 선택. 소스에 `useLiveSelection(이름`이 있어야 한다.
 * - ['result', 사유]: DB에서 온 결과. 낡았을 때 어떻게 새로 고치는지 적는다.
 * - 'ui': 화면 조작 상태. `ref(null)`·`ref([])`이면 ['ui', 사유]로 적는다.
 */
export const KEEP_ALIVE = ['StudentSection', 'SimilaritySection', 'InspectSection', 'ReplaceSection', 'ChecklistSection', 'QuickStartSection']

const ui = (...names) => Object.fromEntries(names.map(n => [n, 'ui']))
const sel = (...names) => Object.fromEntries(names.map(n => [n, 'selection']))
const uiWhy = (why, ...names) => Object.fromEntries(names.map(n => [n, ['ui', why]]))
const result = (why, ...names) => Object.fromEntries(names.map(n => [n, ['result', why]]))

const TEMPLATE_REF = '템플릿 ref'

export const SCREEN_STATE = {
  StudentSection: {
    ...ui('modalVisible', 'modalMode', 'bulkModalVisible', 'saving', 'activeIndex', 'narrow'),
    ...uiWhy(TEMPLATE_REF, 'studentModalRef', 'tocRef', 'listRef', 'bodyRef'),
    ...result('활성화 때 학생 목록을 다시 읽고, 미리보기 모달은 열 때마다 이 id로 새로 읽는다', 'overviewId'),
    ...result('학생 수정 모달이 열려 있는 동안만 쓰고, 모달이 화면을 덮어 그동안 다른 화면에 갈 수 없다', 'selectedStudent'),
  },
  SimilaritySection: {
    ...ui('loadError', 'step', 'unit', 'scopeMode', 'pool', 'query', 'staleNotice', 'threshold', 'runMin', 'sliderPos', 'runPos',
        'tab', 'listCollapsed', 'selectedGroup', 'pickedGroup', 'selectedPhrase', 'diffLoading', 'diffError', 'exporting', 'exportError', 'exportNotice'),
    ...uiWhy('펼친 도움말', 'openHelp'),
    ...uiWhy(TEMPLATE_REF, 'groupPanel', 'phrasePanel'),
    ...uiWhy('결과 안에서 체크한 두 기록. 결과를 비울 때 함께 비운다', 'compare'),
    ...uiWhy('체크한 두 기록의 대조. 선택이 바뀌면 다시 계산한다', 'diffOps'),
    ...sel('selectedAreaIds', 'selectedActivityIds'),
    // 결과(sim.report)는 스토어에 있다: useResultStamp('report')
  },
  InspectSection: {
    ...ui('step', 'bulkVisible', 'newGroupName', 'addGroupError', 'editError', 'showAddGroup', 'isUpdatingSynonyms',
        'newWordInputs', 'csvInputs', 'csvUploading', 'searching', 'searchError', 'loadError', 'groupSelectionTouched',
        'scopeMode', 'staleNotice', 'exporting', 'exportError'),
    ...uiWhy('내보내기 알림', 'groupExportMsg'),
    ...uiWhy('삭제 확인 중인 그룹. 확인 단추를 눌러야만 쓰이고, 없는 id의 삭제는 무해하다', 'confirmingGroupId'),
    ...sel('selectedGroupIds', 'selectedAreaIds'),
    ...result("useResultStamp('inspectResults')로 낡으면 비운다", 'inspectResults', 'resultMatcher'),
    ...result('내보낸 파일 안내(파일은 그 시점의 것)', 'exportResult'),
  },
  ReplaceSection: {
    ...ui('step', 'bulkVisible', 'editForm', 'editError', 'loadError', 'operationError', 'isAdjusting', 'isUpdatingRules',
        'showAddForm', 'newRule', 'addError', 'scopeMode', 'previewError', 'isPreviewing', 'hasRanPreview', 'showAllPreview',
        'applyError', 'isApplying'),
    ...uiWhy('내보내기 알림', 'exportMsg'),
    ...uiWhy('편집·삭제 확인 중인 규칙. 저장을 눌러야만 쓰이고 없는 id면 오류가 뜬다', 'editingId', 'confirmingDeleteId'),
    ...sel('selectedAreaIds'),
    ...result('활성화 때와 규칙·범위가 바뀔 때 버린다(invalidatePreview)', 'previewItems'),
    ...result('적용이 끝났다는 안내(적용은 이미 일어났다)', 'applyResult'),
  },
  ChecklistSection: {
    ...ui('step', 'previewEnabled', 'exporting', 'exportError', 'isNavigating'),
    ...sel('selectedAreaIds'),
    ...result('2·3단계에서 활성화 때 다시 읽고, 실패하면 1단계로 돌아간다', 'students', 'activityCount', 'loadedAreas', 'previewRows'),
    ...result('내보낸 파일 안내(파일은 그 시점의 것)', 'exportResult'),
  },
  QuickStartSection: {
    ...ui('step', 'previewError', 'loadError', 'refreshing', 'openKey', 'running', 'runError', 'refreshWarning'),
    ...uiWhy('읽은 파일(DB가 아니다)', 'files', 'badFiles', 'duplicateNames'),
    ...uiWhy(TEMPLATE_REF, 'fileInputRef'),
    ...result('활성화 때와 실행 직전에 다시 읽는다(refresh)', 'preview'),
    ...result('가져오기가 끝났다는 안내', 'result'),
  },
}

/** 화면이 사라질 때 비워도 되는 공용 스토어(그 화면만 쓰는 결과). */
export const STORE_RESET_ON_UNMOUNT = {SimilaritySection: 'sim.reset()'}
