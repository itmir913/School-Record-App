<script setup>
import UiLoading from '../components/ui/UiLoading.vue'
import {computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch} from 'vue'
import {getCurrentWindow} from '@tauri-apps/api/window'
import {onBeforeRouteLeave} from 'vue-router'
import {useProjectStore} from '../stores/project'
import {createLeaveGuard} from '../composables/leaveGuard'
import {createMenuLeaveGuard} from '../composables/menuLeaveGuard'
import {flushCells} from '../composables/cellFlush'
import {ALargeSmall, ArrowLeftRight, ArrowUpDown, Check, Circle, CircleAlert, Camera, ChevronsRight, Copy, History, SpellCheck, Eye, EyeOff, Maximize2, Minimize2, Minus, Plus, Pin, PinOff, Search} from '@lucide/vue'
import {useAreaStore} from '../stores/area'
import {useRecordStore} from '../stores/record'
import {useConfigStore} from '../stores/configStore'
import {byteLength, cellByteLength, isBlankText, joinActivityTexts, normalizeForJoin} from '../services/recordText'
import CellHistoryModal from '../components/CellHistoryModal.vue'
import SpellCheckPopover from '../components/SpellCheckPopover.vue'
import {useSpellcheckStore} from '../stores/spellcheck'
import QuickReplaceModal from '../components/QuickReplaceModal.vue'
import UiStepper from '../components/ui/UiStepper.vue'
import UiToggleButton from '../components/ui/UiToggleButton.vue'
import UiBytePie from '../components/ui/UiBytePie.vue'
import SynonymLiveToggle from '../components/SynonymLiveToggle.vue'
import SynonymCellBadges from '../components/SynonymCellBadges.vue'
import {buildSynonymMatcher, detectInText} from '../services/synonymService'
import {useSynonymStore} from '../stores/synonymStore'
import {useGridReflow} from '../composables/useGridReflow'

const areaStore = useAreaStore()
const recordStore = useRecordStore()
const configStore = useConfigStore()

// 선택값·전환 상태·되돌리기는 areaStore가 맡는다. 이 화면은 전환 처리기만 등록한다.
const selectedAreaId = computed(() => areaStore.selectedAreaId)
const loadError = ref('')
const rootEl = ref(null)

// 툴바 토글은 configStore(APP_CONFIGS)에 저장되어 재진입/재시작 후에도 유지된다.
const freezeColumns = computed(() => configStore.recordToolbar.freezeColumns)
const smartScroll = computed(() => configStore.recordToolbar.smartScroll)
const compactCell = computed(() => configStore.recordToolbar.compactCell)
const highlightEmpty = computed(() => configStore.recordToolbar.highlightEmpty)
const showPreview = computed(() => configStore.recordToolbar.showPreview)
const collapsePersonalInfo = computed(() => configStore.recordToolbar.collapsePersonalInfo)
const collapsedActivities = ref(new Set())

const settingError = ref('')
const copyError = ref('')
const saveError = ref('')

// reloadGrid가 셀 내용을 다 채운 뒤 올린다 — 재계산 계기. (gridGen은 응답 순서 판별용으로 별개)
const gridFilledTick = ref(0)

// 셀 높이 재계산의 유일한 입구. 새 계기는 sources에 한 줄 더한다(계기 목록은 useGridReflow 머리 주석).
const reflow = useGridReflow({
  compact: () => compactCell.value,
  sources: () => [
    configStore.recordToolbar.freezeColumns,
    configStore.recordToolbar.collapsePersonalInfo,
    configStore.recordToolbar.showPreview,
    configStore.recordToolbar.compactCell,
    configStore.recordCellFontSize,
    collapsedActivities.value, // Set은 교체로만 바꾼다(제자리 변경은 발화하지 않는다)
    gridFilledTick.value,
    recordStore.gridData?.column_widths, // 객체 교체로만 바뀐다
  ],
  observe: rootEl,
})

// 토글 저장 실패를 사용자에게 알린다. 저장에 성공했을 때만 true.
async function setToolbarOption(name, value) {
  settingError.value = ''
  try {
    await configStore.setRecordToolbarOption(name, value)
    return true
  } catch (e) {
    settingError.value = `설정을 저장하지 못했습니다: ${e}`
    return false
  }
}

// 표시값이 곧 실제 셀 글자 크기(px)다.
// 저장값은 예전 형식(표시 크기 - 2)을 그대로 둔다. 이미 저장한 사용자의 화면 크기가
// 바뀌지 않게 하고, 스테퍼에는 실제로 그려지는 크기를 보여 준다.
const FONT_SIZE_MIN = 10
const FONT_SIZE_MAX = 28
const CELL_FS_OFFSET = 2

async function changeFontSize(delta) {
  const next = Math.min(FONT_SIZE_MAX, Math.max(FONT_SIZE_MIN, configStore.recordCellFontSize + delta))
  if (next === configStore.recordCellFontSize) return
  settingError.value = ''
  try {
    await configStore.setRecordCellFontSize(next)
  } catch (e) {
    settingError.value = `설정을 저장하지 못했습니다: ${e}`
  }
}

function toggleActivity(actId) {
  const next = new Set(collapsedActivities.value)
  if (next.has(actId)) next.delete(actId)
  else next.add(actId)
  collapsedActivities.value = next
}

const spellcheck = useSpellcheckStore()
const savingState = ref(new Map())
const cellContent = reactive(new Map())
const debounceTimers = new Map()
// 저장에 실패한 셀과 **그때 저장하려던 내용**.
// 키만 담아두면 재시도할 때 cellContent에서 내용을 찾아야 하는데, 그 사이 그리드가
// 다시 실리면 값이 없어 빈 문자열을 쓰거나(저장된 내용이 지워진다), 같은 활동이 다른
// 영역에도 속해 있으면 엉뚱한 값을 쓴다. 내용을 함께 담아 그 부류를 없앤다.
const failedSaves = new Map()
// 진행 중인 저장. 타이머가 발동한 뒤 결과가 나오기 전까지 그 셀은 debounceTimers에도
// failedSaves에도 없다. 이 공백을 가드와 flush 양쪽에서 함께 봐야 한다 — 한쪽만
// 보면 저장 중인 셀을 두고 창이 닫히거나 전환이 진행된다.
const inFlightSaves = new Map()

// ── 실시간 유의어 검사 ──
// 배지는 셀의 "지금 글"이 아니라 마지막으로 검사한 글에서 나온다. 검사 시점은 자동 저장과 같다:
// 그리드를 채울 때(reloadGrid), 저장할 때(saveCell·flushPendingDebounces).
const synonymStore = useSynonymStore()
const checkedText = reactive(new Map())

// 그룹·꺼진 그룹·토글이 바뀔 때만 다시 만든다. 만들기가 던지면 원인을 matcherError에 든다.
const matcherState = computed(() => {
  if (!configStore.recordToolbar.synonymLive) return {matcher: null, error: ''}
  try {
    return {
      matcher: buildSynonymMatcher(
          synonymStore.groups ?? [],
          (synonymStore.groups ?? []).map(g => g.id).filter(id => !configStore.synonymLiveDisabledGroups.has(id)),
      ),
      error: '',
    }
  } catch (e) {
    return {matcher: null, error: `유의어 정규식을 만들지 못했습니다: ${e}`}
  }
})
const synonymMatcher = computed(() => matcherState.value.matcher)
// 실패는 그룹 불러오기 실패와 정규식 생성 실패 둘뿐이다. 단어가 없는 것은 실패가 아니다.
const synonymFailure = computed(() => {
  if (!configStore.recordToolbar.synonymLive) return ''
  return synonymStore.error || matcherState.value.error
})

// 템플릿에서 셀마다 정규식을 돌리지 않는다(입력할 때마다 다시 그려진다).
// 셀별로 (matcher, 검사한 글)이 같으면 이전 hits 배열을 그대로 돌려줘, 다른 셀의 배지가 다시 그려지지 않게 한다.
// matcher는 그룹·꺼진 그룹·토글이 바뀔 때만 새 객체가 되므로 객체 동일성으로 같은 기준인지 알 수 있다.
const hitsCache = new Map()
const hitsByCell = computed(() => {
  const map = new Map()
  const matcher = synonymMatcher.value
  if (!matcher) { hitsCache.clear(); return map }
  for (const key of hitsCache.keys()) if (!checkedText.has(key)) hitsCache.delete(key)
  for (const [key, text] of checkedText) {
    let entry = hitsCache.get(key)
    if (!entry || entry.matcher !== matcher || entry.text !== text) {
      entry = {matcher, text, hits: detectInText(text, matcher)}
      hitsCache.set(key, entry)
    }
    if (entry.hits.length) map.set(key, entry.hits)
  }
  return map
})
const NO_HITS = []
function getCellHits(activityId, studentId) {
  return hitsByCell.value.get(cellKey(activityId, studentId)) ?? NO_HITS
}
function getCheckedText(activityId, studentId) {
  return checkedText.get(cellKey(activityId, studentId)) ?? ''
}
const showQuickReplace = ref(false)

// **창을 닫는 경로**에는 onBeforeUnmount가 걸리지 않는다. 섹션 전환은
// <component :is>가 언마운트를 일으키지만, 앱을 닫으면 Vue는 언마운트되지 않고
// 프로세스가 내려간다. 디바운스는 키 입력마다 리셋되므로 한 문장을 쉬지 않고 쓴 뒤
// X를 누르면 그 문장이 통째로 사라졌다. 닫기를 가로채 먼저 저장한다.
let unlistenClose = null
let unmounted = false
// 종료를 막고 경고한 적이 있는가. 두 번째 시도는 통과시켜 갇히지 않게 한다.
let closeWarned = false
const project = useProjectStore()
// 시작 화면으로 떠날 때 남은 저장을 파일을 닫기 전에 끝낸다. 동작과 이유는 composables/leaveGuard.js.
// 훅은 아래 onBeforeRouteLeave로 건다. 시작 화면의 닫기 가드보다 먼저 돌고, 오류를 던지지 않는다.
const leaveGuard = createLeaveGuard({
  flush: flushPendingDebounces,
  project,
  showError: (message) => { saveError.value = message },
})
// 메뉴로 다른 화면에 갈 때의 저장. WorkspaceView가 부른다(composables/menuLeaveGuard.js).
const menuGuard = createMenuLeaveGuard({
  flush: flushPendingDebounces,
  project,
  showError: (message) => { saveError.value = message },
})
recordStore.setMenuLeaveHandler(menuGuard.leave)
recordStore.setFlushHandler(flushPendingDebounces)
// 열기 흐름이 끝나지 않았거나(닫는 중 포함) 떠나는 중이면 셀 입력을 받지 않는다. 그 사이 친 글은
// 파일을 닫은 뒤에 저장이 나가 "DB not open"으로 실패해 잃는다.
// 영역을 바꾸는 동안(areaStore.switching)도 막는다. 앞선 저장을 기다리는 사이 친 글은 새 영역의 그리드를 읽을 때
// 저장 전 값으로 덮여 보이고, 거기서 다시 고치면 덮어쓴다(2026-12-27 감사). 전환 상태는 스토어가 맡는다.
const cellsLocked = computed(() => !project.ready || project.leaving || areaStore.switching)

// 종료 경고를 푼다. 예전에는 saveCell 성공에서만 풀려서, 한 번 실패한 뒤 영역 전환
// flush로 전부 저장돼 정상으로 돌아와도 경고가 남았다. 그 상태의 다음 X 클릭은
// 저장 시도조차 없이 그대로 종료돼 원래 유실 버그가 되살아났다.
function clearCloseWarning() {
  closeWarned = false
  leaveGuard.resetWarning()
  menuGuard.resetWarning()
  // 다른 셀이 아직 실패 상태면 그 진단 메시지를 지우면 안 된다.
  // "디스크 가득참"과 "DB 잠김"을 구분할 유일한 단서다.
  if (failedSaves.size === 0) saveError.value = ''
}

onMounted(async () => {
  // 다른 화면(유사도 검증의 '기록에서 열기')가 맡긴 셀은 무슨 일이 생기든 이 마운트에서 비운다 — 실패해도 다음 진입에 남아 엉뚱하게 열리지 않게.
  const cell = areaStore.takePendingCell()
  // 폭 관찰은 useGridReflow가 이 훅보다 먼저 등록한 onMounted에서 붙인다(첫 렌더 이후의 폭 변화를 놓치지 않게).

  // 유의어 그룹은 파일마다 다르고 스토어는 파일을 바꿔도 비워지지 않는다. 마운트마다 비어 있든 말든 다시 읽는다.
  // fetchGroups는 던지지 않고 synonymStore.error에 남긴다 — 셀 도구줄에 "유의어 검사 실패"로 보인다.
  synonymStore.fetchGroups()

  const unlisten = await getCurrentWindow().onCloseRequested(async (event) => {
    // 진행 중인 저장을 빼먹으면, 그 셀은 어느 집합에도 없어 가드가 그냥 통과하고
    // Tauri 래퍼가 곧바로 destroy를 불러 진행 중인 쓰기를 끊는다.
    if (debounceTimers.size === 0 && failedSaves.size === 0 && inFlightSaves.size === 0) return

    // 한 번 막고 알린 뒤에도 다시 닫으려 하면 그대로 닫는다.
    // 계속 막으면 디스크가 가득 찬 상황에서 앱을 아예 끌 수 없게 된다
    // (작업 관리자로 강제 종료하면 어차피 내용도 잃는다).
    if (closeWarned) return

    event.preventDefault()
    try {
      await flushPendingDebounces()
    } catch (e) {
      // 저장에 실패했는데 닫아버리면 내용이 사라진다. 한 번은 멈추고 알린다.
      closeWarned = true
      saveError.value =
          `미저장 내용을 저장하지 못했습니다: ${String(e)}
` +
          '내용을 다른 곳에 복사해 두세요. 다시 닫기를 누르면 저장하지 않고 종료합니다.'
      return
    }
    // 저장은 끝났다. 여기서 실패하면 저장 문제가 아니라 창을 닫지 못하는 문제이므로
    // 메시지를 구분한다(예전에는 저장 실패로 잘못 안내했다).
    //
    // destroy에는 core:window:allow-destroy 권한이 필요하다. Tauri의
    // onCloseRequested 래퍼는 preventDefault를 부르지 않은 경우에도 자기가 destroy를
    // 호출하므로, 권한이 없으면 **리스너를 등록했다는 사실만으로 앱이 안 닫힌다.**
    try {
      await getCurrentWindow().destroy()
    } catch (e) {
      // 여기 도달하면 저장은 끝난 뒤다(위 catch에서 이미 return). 경고 래치를
      // 세워도 다음 시도는 가드에서 먼저 빠져나가므로 의미가 없다. 메시지만 남긴다.
      saveError.value = `작업은 저장했지만 창을 닫지 못했습니다: ${String(e)}`
    }
  })

  // 등록은 IPC 왕복이라 await 중에 언마운트될 수 있다. 그러면 onBeforeUnmount는
  // unlistenClose가 아직 null인 것을 보고 지나가고, 리스너만 영영 남는다.
  // 죽은 인스턴스의 핸들러가 쌓이면 각자 preventDefault를 불러 앱이 안 닫힌다.
  if (unmounted) {
    unlisten()
    return
  }
  unlistenClose = unlisten

  try {
    await areaStore.fetchAreas()
  } catch (e) {
    // 영역을 못 불러오면 드롭다운이 비어 "영역이 없음"과 구분되지 않는다.
    loadError.value = `영역 목록을 불러오지 못했습니다: ${String(e)}`
    return
  }

  if (unmounted) return
  // 맡긴 셀이 없으면 지난번에 보던 영역을 다시 고른다.
  if (!cell) {
    try {
      await areaStore.selectLastArea()
    } catch (e) {
      loadError.value = `지난번에 보던 영역을 열지 못했습니다: ${String(e)}`
    }
    return
  }

  // (맡긴 셀은 마운트 맨 처음에 꺼내 두었다.) 영역을 고르고 셀로 이동한다.
  try {
    await areaStore.selectArea(cell.areaId)
    await nextTick()
    if (unmounted) return
    // 전환이 거절되면(미저장 내용을 저장하지 못한 경우 등) 선택이 되돌려진다. 그 이유는 위 배너(saveError)가 이미 알린다.
    if (areaStore.selectedAreaId !== cell.areaId) {
      saveError.value = (saveError.value ? saveError.value + '\n' : '') +
          '영역을 전환하지 못해 요청한 셀을 열지 못했습니다.'
      return
    }
    if (!document.querySelector(`[data-cell-key="${cellKey(cell.activityId, cell.studentId)}"]`)) {
      saveError.value = '기록 셀을 찾지 못했습니다. 영역의 활동·학생 배정이 변경되었는지 확인해 주세요.'
      return
    }
    await focusActivityCell(cell.activityId, cell.studentId)
  } catch (e) {
    saveError.value = `기록 셀을 열지 못했습니다: ${String(e)}`
  }
})

// 기록 화면을 떠날 때의 저장(leaveGuard 참고).
// 메뉴 이동이 저장을 기다리는 중이면 닫기(✕)는 무시한다(한 번에 한 길만).
onBeforeRouteLeave(() => menuGuard.running ? false : leaveGuard.leave())

onBeforeUnmount(() => {
  unmounted = true
  recordStore.setMenuLeaveHandler(null)
  recordStore.setFlushHandler(null)
  if (unlistenClose) unlistenClose()
  // 언마운트는 동기라 await할 수 없다. flush를 걸어두면 invoke는 이미 발행되므로
  // 컴포넌트가 사라져도 저장은 끝까지 진행된다(섹션 전환에서 확인된 동작).
  // 이 경로의 실패는 배너를 띄울 컴포넌트가 이미 사라진다. console.error만 남기면
  // 작성한 내용이 아무 표시 없이 사라지므로(CLAUDE.md가 금지하는 silent failure),
  // 컴포넌트보다 오래 사는 store에 담아 워크스페이스가 보여주게 한다.
  // 다시 들어온 화면이 저장보다 먼저 읽지 않도록 이 저장을 store에 맡긴다.
  recordStore.trackLeavingSave(flushPendingDebounces().catch(e => {
    recordStore.pendingSaveError =
        `화면을 옮기기 전 저장하지 못한 내용이 있습니다: ${String(e)}`
  }))
  areaStore.resetSelection()
  recordStore.resetGrid()
})

// 영역 id로 최신 여부를 판별하면 A→B→A 전환에서 구멍이 난다. id가 같아 통과해버려,
// 아주 늦게 도착한 옛 A 응답이 그 사이 입력한 키를 덮어쓴다. 세대 번호로 판별한다.
let gridGen = 0

async function reloadGrid(id) {
  // 전환 중 저장을 기다리는 사이 화면을 떠났으면 읽지 않는다. 사라진 화면의 늦은 요청이
  // 다시 들어온 화면의 요청을 옛 요청으로 밀어내면, 셀 내용이 빈 채로 그리드가 보인다.
  if (unmounted) return
  const myGen = ++gridGen
  await recordStore.fetchAreaGrid(id)
  if (myGen !== gridGen) return
  // 늦게 도착한 응답은 store에 반영되지 않는다. 아직 아무것도 실린 적이 없으면
  // gridData가 null이므로, 최신 응답이 도착할 때까지 재구성을 미룬다.
  if (!recordStore.gridData) return
  cellContent.clear()
  checkedText.clear()
  // failedSaves는 비우지 않는다. 저장하려던 내용을 자체적으로 들고 있고,
  // 기록은 (활동, 학생)으로 식별되어 어느 영역을 보고 있든 같은 행이므로
  // 그리드가 바뀌어도 그대로 재시도하는 것이 맞다.
  for (const r of recordStore.gridData.records) {
    cellContent.set(cellKey(r.activity_id, r.student_id), r.content)
    checkedText.set(cellKey(r.activity_id, r.student_id), r.content)
  }
  savingState.value = new Map()
  gridFilledTick.value++
  await reflow.settled()
}

areaStore.setSwitchHandler(switchArea)

async function switchArea(id, prevId) {
  // 영역을 바꾸기 전에 미저장 셀을 먼저 저장한다. 실패하면 전환을 되돌린다 —
  // 선택만 바뀌고 그리드는 이전 영역인 상태로 두면, 화면의 영역명과 내용이
  // 어긋나고 QuickReplace가 미리보기와 다른 영역에 적용될 수 있다.
  try {
    await flushPendingDebounces()
  } catch (e) {
    // 그리드를 지우는 loadError가 아니라 배너(saveError)로 알린다.
    // loadError는 그리드를 통째로 대체해, 저장 못 한 내용을 복사할 수도 없게 만든다.
    saveError.value = `이전 영역의 미저장 내용을 저장하지 못했습니다: ${String(e)}`
    // 선택 되돌리기는 store가 한다(false = 되돌림).
    return false
  }
  loadError.value = ''
  if (!id) {
    recordStore.gridData = null
    checkedText.clear()
    return true
  }
  try {
    await reloadGrid(id)
    if (selectedAreaId.value !== id) return true
    collapsedActivities.value = new Set()
  } catch (e) {
    if (selectedAreaId.value !== id) return true
    loadError.value = String(e)
  }
  return true
}

// 디바운스 대기 중인 셀을 즉시 DB에 저장한다.
// QuickReplace는 DB를 직접 읽어 교체하므로, 실행 전에 미저장 내용을 먼저 반영해야 한다.
async function flushPendingDebounces() {
  await flushCells({
    debounceTimers, failedSaves, inFlightSaves, cellContent,
    save: (key, content) => {
      const [actId, stuId] = key.split('-').map(Number)
      checkedText.set(key, content)
      return recordStore.upsertRecord(actId, stuId, content)
    },
    onSettled: (saved, failed) => {
      const next = new Map(savingState.value)
      for (const key of saved) if (next.get(key) === 'error') next.delete(key)
      for (const key of failed) next.set(key, 'error')
      savingState.value = next
    },
  })
  clearCloseWarning()
}

async function handleQuickReplaceDone() {
  showQuickReplace.value = false
  const id = selectedAreaId.value
  if (!id) return
  try {
    await reloadGrid(id)
  } catch (e) {
    if (selectedAreaId.value !== id) return
    loadError.value = String(e)
  }
}

function truncateName(name, max = 10) {
  return name.length > max ? name.slice(0, max) + '…' : name
}

function cellKey(activityId, studentId) {
  return `${activityId}-${studentId}`
}

function getCellContent(activityId, studentId) {
  return cellContent.get(cellKey(activityId, studentId)) ?? ''
}

function getCellSavingState(activityId, studentId) {
  return savingState.value.get(cellKey(activityId, studentId))
}

async function toggleCompactCell() {
  await setToolbarOption('compactCell', !compactCell.value)
}

function onCellInput(activityId, studentId, event) {
  const key = cellKey(activityId, studentId)
  const content = event.target.value
  cellContent.set(key, content)
  // 새로 친 내용은 아직 한 번도 저장을 시도하지 않았다. 예전 실패 때문에 내려둔
  // 경고를 그대로 두면, 다음 X 클릭이 저장 시도 없이 이 내용을 버리고 종료한다.
  closeWarned = false
  leaveGuard.resetWarning()
  menuGuard.resetWarning()
  const tr = event.target.closest('tr')
  if (tr) reflow.syncRow(tr)

  if (savingState.value.get(key) === 'error') {
    const cleared = new Map(savingState.value)
    cleared.delete(key)
    savingState.value = cleared
  }

  if (debounceTimers.has(key)) {
    clearTimeout(debounceTimers.get(key))
  }
  const timer = setTimeout(() => saveCell(activityId, studentId, content), 1000)
  debounceTimers.set(key, timer)
}

function onGridWheel(event) {
  const el = event.currentTarget
  if (Math.abs(event.deltaX) > 0) {
    event.preventDefault()
    el.scrollLeft += event.deltaX
    return
  }
  if (!smartScroll.value) {
    if (event.shiftKey) {
      event.preventDefault()
      el.scrollLeft += event.deltaY
    }
    return
  }
  const inFixedArea = event.target.closest('.td-fixed, .th-fixed') !== null
  if (inFixedArea) return
  event.preventDefault()
  el.scrollLeft += event.deltaY
}

async function saveCell(activityId, studentId, content) {
  const key = cellKey(activityId, studentId)
  // 타이머가 발동했으므로 대기 목록에서 뺀다. 남겨두면 이후 flush마다
  // 마운트 이후 편집한 모든 셀을 다시 저장하게 된다.
  debounceTimers.delete(key)
  const stateMap = new Map(savingState.value)
  stateMap.set(key, 'saving')
  savingState.value = stateMap
  // 저장 성공 여부와 무관하게, 저장하려는 글로 유의어를 다시 검사한다.
  checkedText.set(key, content)
  const pending = recordStore.upsertRecord(activityId, studentId, content)
  inFlightSaves.set(key, pending)
  try {
    await pending
    const next = new Map(savingState.value)
    next.set(key, 'saved')
    savingState.value = next
    failedSaves.delete(key)
    clearCloseWarning()
    setTimeout(() => {
      // 그 사이 같은 셀에 켜진 'error'·'saving' 표시는 지우지 않는다.
      if (savingState.value.get(key) !== 'saved') return
      const clear = new Map(savingState.value)
      clear.delete(key)
      savingState.value = clear
    }, 500)
  } catch (e) {
    const next = new Map(savingState.value)
    next.set(key, 'error')
    savingState.value = next
    // 타이머는 이미 발동해 사라졌으므로 여기 담아두지 않으면 재시도할 길이 없다.
    // 키만이 아니라 **저장하려던 내용**을 함께 담는다.
    failedSaves.set(key, content)
    // 빨간 셀만으로는 "디스크 가득참"과 "DB 잠김"을 구분할 수 없다.
    // 메시지를 버리지 않고 사용자에게 보여준다.
    saveError.value = `저장하지 못했습니다: ${String(e)}`
  } finally {
    // 그 사이 같은 셀에 새 저장이 시작됐다면 그쪽 것을 지우지 않는다.
    if (inFlightSaves.get(key) === pending) inFlightSaves.delete(key)
  }
}


const byteLimit = computed(() => {
  if (!selectedAreaId.value || !areaStore.areas.length) return null
  const area = areaStore.areas.find(a => a.id === selectedAreaId.value)
  return area ? area.byte_limit : null
})

function isOverLimit(activityId, studentId) {
  if (!byteLimit.value) return false
  const content = getCellContent(activityId, studentId)
  return cellByteLength(content) > byteLimit.value
}

// [복사]와 합계 바이트가 같은 글을 쓴다(joinActivityTexts 참고).
function joinedStudentRecord(studentId) {
  return joinActivityTexts(
    recordStore.gridData.activities.map(act => getCellContent(act.id, studentId)),
    configStore.exportCSeparator ?? ' ',
  )
}

const totalBytesCache = computed(() => {
  if (!recordStore.gridData) return new Map()
  const map = new Map()
  for (const student of recordStore.gridData.students) {
    map.set(student.id, byteLength(joinedStudentRecord(student.id)))
  }
  return map
})

function studentTotalBytes(studentId) {
  return totalBytesCache.value.get(studentId) ?? 0
}

function isStudentOverLimit(studentId) {
  if (!byteLimit.value) return false
  return studentTotalBytes(studentId) > byteLimit.value
}

function isStudentEmpty(studentId) {
  return studentTotalBytes(studentId) === 0
}

function getCellBgClass(actId, studentId) {
  const state = getCellSavingState(actId, studentId)
  if (state === 'saving') return '!bg-blue/30'
  if (state === 'saved') return '!bg-green/30'
  if (state === 'error') return '!bg-red/40 outline outline-2 outline-red'
  if (isOverLimit(actId, studentId)) return 'cell-overlimit-bg'
  return ''
}

const copiedCells = ref(new Set())
const copiedStudents = ref(new Set())

function markCopied(setRef, key) {
  setRef.value.add(key)
  setRef.value = new Set(setRef.value)
  setTimeout(() => {
    setRef.value.delete(key)
    setRef.value = new Set(setRef.value)
  }, 1000)
}

async function copyCell(activityId, studentId) {
  try {
    copyError.value = ''
    await navigator.clipboard.writeText(normalizeForJoin(getCellContent(activityId, studentId)))
    markCopied(copiedCells, cellKey(activityId, studentId))
  } catch (e) {
    // 조용히 넘기면 복사된 줄 알고 붙여넣기 때 빈 내용이 들어간다.
    copyError.value = `클립보드 복사에 실패했습니다: ${e}`
  }
}

async function copyStudentRecord(studentId) {
  const joined = joinedStudentRecord(studentId)
  try {
    copyError.value = ''
    await navigator.clipboard.writeText(joined)
    markCopied(copiedStudents, studentId)
  } catch (e) {
    copyError.value = `클립보드 복사에 실패했습니다: ${e}`
  }
}

// 셀의 카메라 단추: 그 셀의 현재 버전을 변경 기록(ActivityRecordHistory)에 메모 없이
// 남긴다. 히스토리 모달의 '현재 버전 저장'과 같은 동작이고, 전체 스냅샷과는 다르다.
// 이 화면에는 아직 저장되지 않은 입력(디바운스 대기)이 있을 수 있어 먼저 그것을 저장한다.
// 그러지 않으면 방금 친 내용이 빠진 판이 기록된다.
const historySaveStates = ref(new Map()) // cellKey → 'saving' | 'done' | 'error'
// 배너는 하나라 마지막으로 실패한 셀의 오류만 담는다. 주인(셀 키)을 함께 두어, 다른 셀의
// 시작·되돌림이 남의 오류를 지우지 않게 한다.
const historySaveError = ref('')
let historySaveErrorKey = null
let historySaveUnmounted = false

function clearHistorySaveError(key) {
  if (historySaveErrorKey !== key) return
  historySaveError.value = ''
  historySaveErrorKey = null
}
const historySaveAnnounce = ref('')
// 셀마다 되돌림 타이머 하나. 새 상태로 바뀌면 이전 타이머를 지운다 — 남겨 두면
// 앞 클릭의 타이머가 뒤 클릭의 'saving'을 지워 요청 중에 단추가 다시 눌린다.
const historySaveTimers = new Map()

function setHistorySaveState(key, state, revertMs = 0) {
  // 저장 중에 화면을 떠나면 끝난 뒤 새 타이머를 만들지 않는다.
  if (historySaveUnmounted) return
  clearTimeout(historySaveTimers.get(key))
  historySaveTimers.delete(key)
  const m = new Map(historySaveStates.value)
  if (state) m.set(key, state)
  else m.delete(key)
  historySaveStates.value = m
  if (state && revertMs) {
    historySaveTimers.set(key, setTimeout(() => {
      historySaveTimers.delete(key)
      setHistorySaveState(key, null)
      if (state === 'error') clearHistorySaveError(key)
    }, revertMs))
  }
}

async function saveCellHistory(activityId, studentId) {
  const key = cellKey(activityId, studentId)
  if (historySaveStates.value.get(key) === 'saving') return
  setHistorySaveState(key, 'saving')
  clearHistorySaveError(key)
  historySaveAnnounce.value = ''
  try {
    // 실패 원인이 다르면 문구도 다르게 — 입력 저장 실패를 기록 실패로 오해하지 않게.
    try {
      await flushPendingDebounces()
    } catch (e) {
      throw new Error(`입력한 내용을 먼저 저장하지 못해 현재 버전을 기록하지 않았습니다: ${e?.message ?? e}`)
    }
    try {
      await recordStore.saveHistorySnapshot({activityId, studentId, note: null})
    } catch (e) {
      throw new Error(`현재 버전을 기록하지 못했습니다: ${e?.message ?? e}`)
    }
    // 직전 기록과 내용이 같으면 Rust가 새 행을 만들지 않지만, 그 판은 이미 기록돼 있으므로 성공이다.
    setHistorySaveState(key, 'done', 1500)
    historySaveAnnounce.value = '현재 버전을 기록했습니다'
  } catch (e) {
    setHistorySaveState(key, 'error', 4000)
    historySaveError.value = e.message
    historySaveErrorKey = key
    historySaveAnnounce.value = e.message
  }
}

onBeforeUnmount(() => {
  historySaveUnmounted = true
  for (const t of historySaveTimers.values()) clearTimeout(t)
})

// 학년·반·번호 열 폭은 머리글("번호" 두 글자)이 셀 글씨 크기를 따라 커져도 들어가게 넓힌다.
const PI_COL_MIN_PX = 48
const NAME_COL_MIN_PX = 100
const piColPx = computed(() =>
    Math.max(PI_COL_MIN_PX, Math.ceil(2 * (configStore.recordCellFontSize + CELL_FS_OFFSET) + 12)))
// 이름 열도 네 글자 이름이 한 줄에 들어가게 넓힌다.
const nameColPx = computed(() =>
    Math.max(NAME_COL_MIN_PX, Math.ceil(4 * (configStore.recordCellFontSize + CELL_FS_OFFSET) + 22)))
const nameLeftPx = computed(() => collapsePersonalInfo.value ? 0 : 3 * piColPx.value)
const fixedBasePx = computed(() => nameLeftPx.value + nameColPx.value)
const nameColLeft = 'left-name'
const previewColLeft = 'left-pv'
// ── 열 너비 단계(#83) ───────────────────────────────
// 단계 값·기본값·범위 검사는 Rust가 정한다. 여기서는 단계 번호를 클래스로 옮기기만 한다.
const WIDTH_STEP_MAX = 4
const PREVIEW_PX = [280, 320, 360, 400, 440]
const widths = computed(() => recordStore.gridData?.column_widths)
const storedPreviewStep = computed(() => widths.value?.preview ?? 2)
// 화면에 그리는 미리보기 단계. 틀고정에서 창이 좁아져 저장된 단계로는 고정 열이 화면을 덮으면,
// 들어가는 가장 넓은 단계로 낮춰 그린다(저장값은 그대로 — 창을 넓히면 돌아온다). 0단계도 안 들어가면 0단계.
// 이 값이 바뀌는 계기(창 폭·틀고정·개인정보 접기·저장값)는 모두 이미 재계산 계기라 sources에 따로 넣지 않는다.
const previewStep = computed(() => {
  let s = storedPreviewStep.value
  while (s > 0 && !previewStepFits(s)) s--
  return s
})
function actStep(actId) {
  return widths.value?.activities?.[actId] ?? 2
}

// 틀고정이면 학년~바이트 열이 왼쪽에 붙어 있다. 미리보기를 넓혀 그 폭이 화면을 다 덮으면 활동 열에
// 닿을 수 없으므로, 활동 열이 최소 이만큼은 보이게 남겨 두는 단계까지만 넓힌다.
const ACT_VISIBLE_RESERVE = 240
const BYTE_COL_PX = 90
function previewStepFits(step) {
  if (!freezeColumns.value) return true
  const fixed = fixedBasePx.value + PREVIEW_PX[step] + BYTE_COL_PX
  return fixed + ACT_VISIBLE_RESERVE <= reflow.width.value
}
const previewCanGrow = computed(() =>
    previewStep.value < WIDTH_STEP_MAX && previewStepFits(previewStep.value + 1))

const byteColLeft = 'left-byte'
const stickyVars = computed(() => ({
  '--pi-w': piColPx.value + 'px',
  '--name-w': nameColPx.value + 'px',
  '--name-left': nameLeftPx.value + 'px',
  '--pv-left': fixedBasePx.value + 'px',
  '--byte-left': (fixedBasePx.value + (showPreview.value ? PREVIEW_PX[previewStep.value] : 0)) + 'px',
}))

// 너비를 바꾼 직후 잠깐 표 머리의 다른 클릭(열 접기·다른 열 −/+)을 무시한다.
// 열 폭이 바뀌면 단추가 밀려, 같은 자리를 연달아 누른 두 번째 클릭이 엉뚱한 단추에 떨어지기 때문이다.
const MISCLICK_GUARD_MS = 500
let lastWidthChange = {at: 0, col: null}
function inMisclickGuard(col) {
  return Date.now() - lastWidthChange.at < MISCLICK_GUARD_MS && lastWidthChange.col !== col
}

function onToggleActivity(actId) {
  if (inMisclickGuard(null)) return
  toggleActivity(actId)
}

function gridScroller() {
  return document.querySelector('.record-table')?.closest('.overflow-auto, .overflow-x-auto') ?? null
}

// 머리 줄 바로 아래에서 처음 보이는 행 — 세로 보정의 기준.
function firstVisibleRow(scroller) {
  const top = scroller.getBoundingClientRect().top
      + (document.querySelector('.record-table thead')?.offsetHeight ?? 0)
  for (const tr of scroller.querySelectorAll('.record-table tbody tr')) {
    if (tr.getBoundingClientRect().bottom > top) return tr
  }
  return null
}

async function onColumnWidthStep(col, delta) {
  // col: 'preview' | 활동 id
  const current = col === 'preview' ? previewStep.value : actStep(col)
  const next = current + delta
  if (recordStore.widthBusy || next < 0 || next > WIDTH_STEP_MAX) return
  if (col === 'preview' && delta > 0 && !previewCanGrow.value) return
  if (inMisclickGuard(col)) return
  const areaId = selectedAreaId.value
  if (!areaId) return

  const key = col === 'preview' ? 'preview' : `act-${col}`
  const findTh = () => document.querySelector(`.record-table th[data-col="${key}"]`)
  const scroller = gridScroller()
  const freeze = freezeColumns.value
  // 기준점: 누른 열 머리의 x(가로 보정), 틀고정이면 보이는 첫 행의 위치와 scrollTop(세로 보정).
  // − 단추는 이름 왼쪽, + 단추는 오른쪽에 있으므로 그쪽 가장자리를 기준으로 삼는다.
  const edge = delta > 0 ? 'right' : 'left'
  const thBefore = findTh()?.getBoundingClientRect()[edge]
  const anchorRow = freeze && scroller ? firstVisibleRow(scroller) : null
  const anchorTop = anchorRow?.getBoundingClientRect().top
  const scrollTopBefore = scroller?.scrollTop ?? 0
  const widthBefore = scroller?.clientWidth
  // 높이를 다시 재는 동안 Chromium의 스크롤 앵커링이 수동 보정과 겹치지 않게 잠시 끈다.
  if (freeze && scroller) scroller.classList.add('[overflow-anchor:none]')

  settingError.value = ''
  try {
    const target = col === 'preview' ? {kind: 'preview'} : {kind: 'activity', id: col}
    const {applied} = await recordStore.setColumnWidth(areaId, target, next)
    if (!applied) return
    lastWidthChange = {at: Date.now(), col}
    await reflow.settled()
    // 틀고정 그리드의 세로 스크롤바가 생기거나 사라지면 채움 상태의 열 폭이 또 바뀐다.
    if (scroller?.isConnected && scroller.clientWidth !== widthBefore) await reflow.request()
    if (!scroller?.isConnected) return

    // 가로: 활동 열만. 미리보기는 틀고정이면 sticky라 scrollLeft와 무관하다.
    const th = findTh()
    if (col !== 'preview' && th?.isConnected && thBefore != null) {
      scroller.scrollLeft += th.getBoundingClientRect()[edge] - thBefore
    }
    // 세로: 틀고정일 때만. 높이를 다시 재는 순간 스크롤 범위가 줄어 scrollTop이 깎이므로 반드시 복원한다.
    if (freeze) {
      scroller.scrollTop = scrollTopBefore
      if (anchorRow?.isConnected && anchorTop != null) {
        scroller.scrollTop += anchorRow.getBoundingClientRect().top - anchorTop
      }
    }
  } catch (e) {
    settingError.value = `열 너비를 저장하지 못했습니다: ${e}`
  } finally {
    scroller?.classList.remove('[overflow-anchor:none]')
  }
}

function studentRowBgClass(studentId) {
  if (isStudentOverLimit(studentId)) return 'cell-overlimit'
  if (highlightEmpty.value && isStudentEmpty(studentId)) return 'cell-empty-row'
  return ''
}

const activityColorMap = computed(() => {
  if (!recordStore.gridData) return new Map()
  return new Map(
    recordStore.gridData.activities.map((act, i) => [act.id, i % 12])
  )
})

function getActivityColorClass(actId) {
  const idx = activityColorMap.value.get(actId)
  return idx !== undefined ? `act-hl-${idx}` : ''
}

function studentPreviewSpans(studentId) {
  if (!recordStore.gridData) return []
  return recordStore.gridData.activities
    .map(act => ({ act, content: getCellContent(act.id, studentId) }))
    .filter(s => !isBlankText(s.content))
}

async function togglePreview() {
  if (!await setToolbarOption('showPreview', !showPreview.value)) return
  // 미리보기 열은 셀 높이가 자동일 때만 행 높이가 맞으므로 함께 해제한다.
  if (showPreview.value && compactCell.value) {
    await setToolbarOption('compactCell', false)
  }
}

async function focusActivityCell(actId, studentId) {
  if (collapsedActivities.value.has(actId)) {
    const next = new Set(collapsedActivities.value)
    next.delete(actId)
    collapsedActivities.value = next
    await nextTick()
  }
  const el = document.querySelector(`[data-cell-key="${cellKey(actId, studentId)}"]`)
  if (!el) return
  // scrollIntoView는 틀고정(sticky) 열·머리 행을 모른다. 'nearest'로는 셀이 고정 열 밑에
  // 가려진 채 멈추므로, 고정 영역 바로 오른쪽(아래)에 셀이 붙도록 직접 스크롤한다.
  const td = el.closest('td')
  // 틀고정이 꺼져 있으면 가리는 것이 없으니 기본 동작으로 충분하다.
  const scroller = freezeColumns.value ? td?.closest('.overflow-auto') : null
  if (td && scroller) {
    const box = scroller.getBoundingClientRect()
    const cell = td.getBoundingClientRect()
    const frozen = td.parentElement.querySelector('.freeze-border-right')
    const left = frozen ? frozen.getBoundingClientRect().right : box.left
    // thead 상자는 sticky가 아니라 스크롤과 함께 위로 사라진다. 화면에 붙어 있는 것은 th이므로
    // 머리 행의 아래 끝은 th에서 읽는다(thead로 읽으면 내려 둔 상태에서 그만큼 어긋난다).
    const headCell = scroller.querySelector('thead th')
    const top = headCell ? headCell.getBoundingClientRect().bottom : box.top
    const dx = cell.left - left
    // 세로도 셀 머리를 머리 행 바로 아래에 맞춘다 — 가로처럼 셀의 시작점에서 읽기 시작하게.
    const dy = cell.top - top
    scroller.scrollTo({ left: scroller.scrollLeft + dx, top: scroller.scrollTop + dy, behavior: 'smooth' })
  } else {
    el.scrollIntoView({ behavior: 'smooth', block: 'start', inline: 'nearest' })
  }
  el.focus({ preventScroll: true })
}

const historyModal = ref(null)

// 모달의 "현재 버전 저장"은 화면이 아니라 DB의 값을 기록한다. 먼저 저장해 둘을
// 맞추고, 저장에 실패하면 열지 않는다 — 열어 두면 화면 값을 보존했다고 믿지만
// 실제로는 이전 값이 기록된다. 쓰기가 실패하는 상태라 스냅샷도 어차피 실패한다.
async function openHistory(act, student) {
  try {
    await flushPendingDebounces()
  } catch (e) {
    saveError.value =
        `저장하지 못한 내용이 있어 히스토리를 열 수 없습니다: ${String(e)}`
    return
  }
  historyModal.value = {
    activityId: act.id,
    studentId: student.id,
    activityName: act.name,
    studentName: student.name,
    currentContent: getCellContent(act.id, student.id),
  }
}

// 검사하는 글과 저장된 글이 같아야 적용할 수 있다. 먼저 저장하고, 실패하면 열지 않는다.
const spellTarget = ref(null)
async function openSpellcheck(act, student, event) {
  const anchor = event.currentTarget
  const key = cellKey(act.id, student.id)
  // 같은 단추를 다시 누르면 닫는다.
  if (spellTarget.value?.key === key) return closeSpellcheck()
  closeSpellcheck()
  try {
    await flushPendingDebounces()
  } catch (e) {
    saveError.value = `저장하지 못한 내용이 있어 맞춤법을 검사할 수 없습니다: ${String(e)}`
    return
  }
  const area = areaStore.areas.find(a => a.id === selectedAreaId.value)
  spellTarget.value = {studentName: student.name, areaName: area?.name ?? act.name, key, anchor}
  spellcheck.openSingle({activity_id: act.id, student_id: student.id, content: getCellContent(act.id, student.id)})
}

// 적용은 이미 저장까지 했다. 셀에 보이는 글만 맞춘다.
function onSpellApplied(content) {
  const {key} = spellTarget.value
  cellContent.set(key, content)
  checkedText.set(key, content)
  nextTick(() => {
    const tr = document.querySelector(`[data-cell-key="${key}"]`)?.closest('tr')
    if (tr) reflow.syncRow(tr)
  })
}

onBeforeUnmount(() => {
  closeSpellcheck()
  spellcheck.releaseEngine()
})
watch(selectedAreaId, () => closeSpellcheck())
// 검사한 뒤 셀의 글이 바뀌면 옛 글의 결과를 닫는다. 적용으로 바뀐 것은 스토어의 글과 같다.
watch(() => spellTarget.value && cellContent.get(spellTarget.value.key), (content) => {
  if (spellTarget.value && content !== spellcheck.single?.content) closeSpellcheck()
})

function closeSpellcheck() {
  if (!spellTarget.value) return
  spellTarget.value = null
  spellcheck.closeSingle().catch((e) => { saveError.value = String(e) })
}

function isNewGroup(students, index) {
  if (index === 0) return false
  const prev = students[index - 1]
  const curr = students[index]
  return prev.grade !== curr.grade || prev.class_num !== curr.class_num
}
</script>

<template>
  <div ref="rootEl" class="h-full" :style="[{ '--cell-fs': (configStore.recordCellFontSize + CELL_FS_OFFSET) + 'px' }, stickyVars]">
    <div
        class="flex flex-col box-border"
        :class="freezeColumns ? 'h-full overflow-hidden' : ''"
    >

      <!-- 툴바 -->
      <div class="flex flex-wrap items-center px-6 py-2 border-b border-glass-edge shrink-0 gap-2 glass-soft relative z-10 min-h-13">
        <div class="flex items-center flex-wrap justify-end gap-2 ml-auto">
          <!-- 글자 크기. Aa 표식은 스테퍼 테두리 안에 둔다(밖에 두면 묶음에서 떨어져 보인다). -->
          <UiStepper
              :model-value="configStore.recordCellFontSize + CELL_FS_OFFSET"
              :min="FONT_SIZE_MIN + CELL_FS_OFFSET"
              :max="FONT_SIZE_MAX + CELL_FS_OFFSET"
              suffix="px"
              label="셀 글자 크기"
              @update:model-value="(v) => changeFontSize(v - CELL_FS_OFFSET - configStore.recordCellFontSize)"
          >
            <template #lead>
              <ALargeSmall :size="16" class="shrink-0" aria-hidden="true"/>
            </template>
          </UiStepper>

          <UiToggleButton
              :model-value="freezeColumns"
              label="틀 고정"
              :icon="PinOff"
              :icon-on="Pin"
              title="틀 고정 켜기/끄기"
              @update:model-value="(v) => setToolbarOption('freezeColumns', v)"
          />

          <UiToggleButton
              :model-value="smartScroll"
              label="스마트 스크롤"
              :icon="ArrowUpDown"
              :icon-on="ArrowLeftRight"
              title="스마트 스크롤: 활동 영역에서 휠 → 좌우 스크롤"
              @update:model-value="(v) => setToolbarOption('smartScroll', v)"
          />

          <!-- 라벨은 고정(상태에 따라 글자가 바뀌면 도구줄이 흔들린다). 켜짐 = 고정, 꺼짐 = 자동 -->
          <UiToggleButton
              :model-value="compactCell"
              label="셀 높이 고정"
              :icon="Maximize2"
              :icon-on="Minimize2"
              title="셀 높이: 고정(ON) / 자동(OFF)"
              @update:model-value="() => toggleCompactCell()"
          />

          <UiToggleButton
              :model-value="highlightEmpty"
              label="빈 학생"
              :icon="Circle"
              :icon-on="CircleAlert"
              title="기록이 없는 학생 행 강조 켜기/끄기"
              @update:model-value="(v) => setToolbarOption('highlightEmpty', v)"
          />

          <!-- 실시간 유의어 검사 토글 + 그룹 선택. 저장 실패는 아래 설정 오류 줄에 띄운다. -->
          <SynonymLiveToggle @error="settingError = $event"/>

          <UiToggleButton
              :model-value="showPreview"
              label="미리보기"
              :icon="EyeOff"
              :icon-on="Eye"
              title="미리보기 열 켜기/끄기"
              @update:model-value="() => togglePreview()"
          />

          <button
              type="button"
              class="btn-icon"
              aria-label="빠른 텍스트 교체"
              :disabled="!selectedAreaId || !recordStore.gridData"
              title="빠른 텍스트 교체"
              @click="showQuickReplace = true"
          >
            <Search :size="16"/>
          </button>
        </div>
      </div>

      <!-- 셀 저장 실패 알림. 설정 저장 실패와 달리 작성 내용이 걸린 문제이므로
           경고(amber)가 아니라 오류(red)로, 별도 줄에 띄운다. -->
      <div
          v-if="saveError"
          class="px-6 py-2 border-b border-line-2 shrink-0 bg-red/[0.08]"
      >
        <p class="text-base text-red m-0">{{ saveError }}</p>
      </div>

      <span class="sr-only" aria-live="polite">{{ historySaveAnnounce }}</span>

      <!-- 설정 저장/로드·클립보드 복사 실패 알림 -->
      <div
          v-if="settingError || configStore.preferencesError || copyError || historySaveError"
          class="px-6 py-2 border-b border-line-2 shrink-0 bg-amber/[0.08]"
      >
        <p class="text-base text-amber m-0">{{ settingError || configStore.preferencesError || copyError || historySaveError }}</p>
      </div>

      <!-- 빈 상태: 영역 미선택. 영역 목록을 못 읽었을 때도 미선택이므로, 그때는 아래 에러에 자리를 내준다. -->
      <div v-if="!selectedAreaId && !loadError" class="ui-fade-in flex items-center justify-center flex-1 min-h-75 p-12">
        <p class="text-base text-ink-3 m-0 text-center leading-relaxed">제목 표시줄의 영역(Area) 목록에서 영역을 선택하세요.</p>
      </div>

      <!-- 로딩 -->
      <UiLoading v-else-if="recordStore.loading" class="flex-1 min-h-75"/>

      <!-- 에러 -->
      <div v-else-if="loadError" class="ui-fade-in flex items-center justify-center flex-1 min-h-75 p-12">
        <p class="text-base text-red m-0 text-center leading-relaxed">{{ loadError }}</p>
      </div>

      <!-- 그리드 없음 -->
      <div
          v-else-if="!recordStore.gridData || recordStore.gridData.students.length === 0 || recordStore.gridData.activities.length === 0"
          class="ui-fade-in flex items-center justify-center flex-1 min-h-75 p-12"
      >
        <p class="text-base text-ink-3 m-0 text-center leading-relaxed">
          <template v-if="recordStore.gridData && recordStore.gridData.students.length === 0">이 영역에 배정된 학생이 없습니다. 영역 관리에서 <strong><u>학생 배정</u></strong> 버튼을 눌러 학생을 배정하세요.</template>
          <template v-else-if="recordStore.gridData && recordStore.gridData.activities.length === 0">이 영역에 등록된 활동이 없습니다. 영역 관리에서 <strong><u>포함할 활동</u></strong>을 추가하세요.</template>
          <template v-else>데이터를 불러올 수 없습니다.</template>
        </p>
      </div>

      <!-- 그리드 -->
      <div class="ui-fade-in"
          v-else
          :class="freezeColumns ? 'flex-1 overflow-auto bg-surface' : 'overflow-x-auto bg-surface'"
          @wheel="onGridWheel"
      >
        <table class="record-table border-separate border-spacing-0 min-w-full">
          <thead>
          <tr>
            <th
                v-if="!collapsePersonalInfo"
                class="th-fixed font-semibold text-ink-2 bg-base p-0 h-px border-b border-line-soft border-r border-line-soft whitespace-nowrap text-center pi-col left-0"
                :class="freezeColumns ? 'sticky top-0 z-[5]' : ''"
            ><button type="button" class="w-full h-full py-2.5 px-1 cursor-pointer select-none hover:bg-surface" title="클릭하여 학년·반·번호 숨기기" aria-expanded="true" aria-label="학년 — 학년·반·번호 숨기기" @click="setToolbarOption('collapsePersonalInfo', true)">학년</button></th>
            <th
                v-if="!collapsePersonalInfo"
                class="th-fixed font-semibold text-ink-2 bg-base p-0 h-px border-b border-line-soft border-r border-line-soft whitespace-nowrap text-center pi-col left-pi-1"
                :class="freezeColumns ? 'sticky top-0 z-[5]' : ''"
            ><button type="button" class="w-full h-full py-2.5 px-1 cursor-pointer select-none hover:bg-surface" title="클릭하여 학년·반·번호 숨기기" aria-expanded="true" aria-label="반 — 학년·반·번호 숨기기" @click="setToolbarOption('collapsePersonalInfo', true)">반</button></th>
            <th
                v-if="!collapsePersonalInfo"
                class="th-fixed font-semibold text-ink-2 bg-base p-0 h-px border-b border-line-soft border-r border-line-soft whitespace-nowrap text-center pi-col left-pi-2"
                :class="freezeColumns ? 'sticky top-0 z-[5]' : ''"
            ><button type="button" class="w-full h-full py-2.5 px-1 cursor-pointer select-none hover:bg-surface" title="클릭하여 학년·반·번호 숨기기" aria-expanded="true" aria-label="번호 — 학년·반·번호 숨기기" @click="setToolbarOption('collapsePersonalInfo', true)">번호</button></th>
            <th
                class="th-fixed font-semibold bg-base py-2.5 px-2.5 border-b border-line-soft border-r border-line-soft whitespace-nowrap text-center name-col"
                :class="[
                  freezeColumns ? 'sticky top-0 z-[5]' : '',
                  nameColLeft,
                  collapsePersonalInfo
                    ? 'text-amber border-l-2 border-l-amber-edge'
                    : 'text-ink-2'
                ]"
            >
              <button
                  v-if="collapsePersonalInfo"
                  type="button"
                  class="flex w-full items-center justify-center gap-1 cursor-pointer select-none"
                  title="학년·반·번호 숨김 — 클릭하여 복원"
                  aria-expanded="false"
                  aria-label="이름 — 학년·반·번호 다시 보이기"
                  @click="setToolbarOption('collapsePersonalInfo', false)"
              >
                <ChevronsRight :size="13" class="shrink-0" aria-hidden="true"/>
                이름
              </button>
              <span v-else>이름</span>
            </th>
            <th
                v-if="showPreview"
                data-col="preview"
                class="th-fixed font-semibold text-ink-2 bg-base py-1 px-2 border-b border-line-soft border-r border-line-soft whitespace-nowrap text-center"
                :class="[freezeColumns ? 'sticky top-0 z-[5]' : '', previewColLeft, `pv-w-${previewStep}`]"
            ><div class="flex items-center gap-1">
              <button type="button" class="btn-ghost-sm col-w-btn" title="열 좁게" aria-label="미리보기 열 좁게"
                      :aria-disabled="previewStep <= 0 || recordStore.widthBusy"
                      @click.stop="onColumnWidthStep('preview', -1)"><Minus :size="16"/></button>
              <span class="flex-1 min-w-0">미리보기</span>
              <button type="button" class="btn-ghost-sm col-w-btn" title="열 넓게" aria-label="미리보기 열 넓게"
                      :aria-disabled="!previewCanGrow || recordStore.widthBusy"
                      @click.stop="onColumnWidthStep('preview', 1)"><Plus :size="16"/></button>
            </div></th>
            <th
                class="th-fixed font-semibold text-ink-2 bg-base py-2.5 px-2.5 border-b border-line-soft border-r border-line-soft whitespace-nowrap text-center w-[90px] min-w-[90px] max-w-[90px]"
                :class="[freezeColumns ? 'sticky top-0 z-[5] freeze-border-right' : '', byteColLeft]"
            >바이트</th>
            <th
                v-for="act in recordStore.gridData.activities"
                :key="act.id"
                :data-col="`act-${act.id}`"
                class="font-semibold text-ink-2 bg-base p-0 border-b border-line-soft border-r border-line-soft text-center hover:bg-surface"
                :class="[
                  freezeColumns ? 'sticky top-0 z-[3]' : '',
                  showPreview ? getActivityColorClass(act.id) : '',
                  collapsedActivities.has(act.id)
                    ? 'act-col-collapsed whitespace-nowrap overflow-hidden text-ellipsis text-ink-3'
                    : `whitespace-normal break-keep act-w-${actStep(act.id)}`
                ]"
            ><div class="flex items-center h-full" :class="collapsedActivities.has(act.id) ? '' : 'px-2 gap-1'">
              <button v-if="!collapsedActivities.has(act.id)" type="button" class="btn-ghost-sm col-w-btn"
                      title="열 좁게" :aria-label="`${act.name} 열 좁게`"
                      :aria-disabled="actStep(act.id) <= 0 || recordStore.widthBusy"
                      @click.stop="onColumnWidthStep(act.id, -1)"><Minus :size="16"/></button>
              <button
                  type="button"
                  class="flex-1 min-w-0 h-full py-2.5 cursor-pointer select-none [overflow-wrap:anywhere]"
                  :class="collapsedActivities.has(act.id) ? 'w-full px-2 overflow-hidden text-ellipsis' : 'px-1'"
                  :aria-expanded="!collapsedActivities.has(act.id)"
                  :aria-label="`${act.name} — ${collapsedActivities.has(act.id) ? '펼치기' : '접기'}`"
                  @click="onToggleActivity(act.id)"
              >{{ collapsedActivities.has(act.id) ? truncateName(act.name) : act.name }}</button>
              <button v-if="!collapsedActivities.has(act.id)" type="button" class="btn-ghost-sm col-w-btn"
                      title="열 넓게" :aria-label="`${act.name} 열 넓게`"
                      :aria-disabled="actStep(act.id) >= WIDTH_STEP_MAX || recordStore.widthBusy"
                      @click.stop="onColumnWidthStep(act.id, 1)"><Plus :size="16"/></button>
            </div></th>
          </tr>
          </thead>
          <tbody>
          <tr
              v-for="(student, idx) in recordStore.gridData.students"
              :key="student.id"
              :class="isNewGroup(recordStore.gridData.students, idx) ? 'row-group-start' : ''"
          >
            <!-- 학년 -->
            <td
                v-if="!collapsePersonalInfo"
                class="td-fixed text-ink-3 bg-base py-1.5 px-1 border-b border-line-soft border-r border-line-soft align-top text-center pi-col left-0"
                :class="[freezeColumns ? 'sticky z-[2]' : '', studentRowBgClass(student.id)]"
            >{{ student.grade }}</td>
            <!-- 반 -->
            <td
                v-if="!collapsePersonalInfo"
                class="td-fixed text-ink-3 bg-base py-1.5 px-1 border-b border-line-soft border-r border-line-soft align-top text-center pi-col left-pi-1"
                :class="[freezeColumns ? 'sticky z-[2]' : '', studentRowBgClass(student.id)]"
            >{{ student.class_num }}</td>
            <!-- 번호 -->
            <td
                v-if="!collapsePersonalInfo"
                class="td-fixed text-ink-3 bg-base py-1.5 px-1 border-b border-line-soft border-r border-line-soft align-top text-center pi-col left-pi-2"
                :class="[freezeColumns ? 'sticky z-[2]' : '', studentRowBgClass(student.id)]"
            >{{ student.number }}</td>
            <!-- 이름 -->
            <td
                class="td-fixed text-ink-2 bg-base py-1.5 px-2.5 border-b border-line-soft border-r border-line-soft align-top text-center name-col break-all"
                :class="[
                  freezeColumns ? 'sticky z-[2]' : '',
                  nameColLeft,
                  collapsePersonalInfo ? 'border-l-2 border-l-amber-edge' : '',
                  studentRowBgClass(student.id)
                ]"
            >{{ student.name }}</td>
            <!-- 미리보기 -->
            <td
                v-if="showPreview"
                class="td-fixed bg-base text-ink py-2 px-3 border-b border-line-soft border-r border-line-soft align-top leading-relaxed overflow-hidden break-all"
                :class="[freezeColumns ? 'sticky z-[2]' : '', previewColLeft, studentRowBgClass(student.id), `pv-w-${previewStep}`]"
            >
              <!-- td는 행 높이만큼 늘어나므로, 실제 내용 높이는 이 래퍼로 측정한다 -->
              <div class="preview-inner">
                <template v-for="(seg, i) in studentPreviewSpans(student.id)" :key="seg.act.id">
                  <span v-if="i > 0" class="whitespace-pre-wrap">{{ configStore.exportCSeparator ?? ' ' }}</span>
                  <!-- button이 아니라 span이다: button은 display:inline을 줘도 통째로 한 덩어리(inline-block)로
                       놓여, 활동마다 상자가 되고 문장이 이어 흐르지 않는다. 키보드 조작은 role·tabindex로 준다. -->
                  <span
                      role="button"
                      tabindex="0"
                      class="act-hl-base whitespace-pre-wrap cursor-pointer hover:underline focus-visible:outline-2 focus-visible:outline-blue-2"
                      :class="getActivityColorClass(seg.act.id)"
                      :title="seg.act.name"
                      :aria-label="`${seg.act.name} 셀로 이동`"
                      @click="focusActivityCell(seg.act.id, student.id)"
                      @keydown.enter.prevent="focusActivityCell(seg.act.id, student.id)"
                      @keydown.space.prevent="focusActivityCell(seg.act.id, student.id)"
                  >{{ seg.content }}</span>
                </template>
              </div>
            </td>
            <!-- 바이트 -->
            <td
                class="td-fixed bg-base py-1.5 px-2.5 border-b border-line-soft border-r border-line-soft align-top text-center w-[90px] min-w-[90px] max-w-[90px]"
                :class="[freezeColumns ? 'sticky z-[2] freeze-border-right' : '', byteColLeft, studentRowBgClass(student.id)]"
            >
              <UiBytePie
                  v-if="byteLimit"
                  class="mx-auto mb-1"
                  :value="studentTotalBytes(student.id)"
                  :limit="byteLimit"
              />
              <span
                  v-if="byteLimit"
                  class="text-meta tabular-nums block leading-4"
                  :class="isStudentOverLimit(student.id) ? 'text-red' : (highlightEmpty && isStudentEmpty(student.id) ? 'text-amber' : 'text-ink-3')"
              >{{ studentTotalBytes(student.id) }} / {{ byteLimit }} Bytes</span>
              <button type="button"
                  class="btn-ghost-sm mx-auto mt-1 flex"
                  :title="copiedStudents.has(student.id) ? '복사됨' : '복사'"
                  :aria-label="copiedStudents.has(student.id) ? '복사됨' : '복사'"
                  @click.stop="copyStudentRecord(student.id)"
              >
                <Check v-if="copiedStudents.has(student.id)" :size="16" class="text-green"/>
                <Copy v-else :size="16"/>
              </button>
            </td>
            <!-- 활동 셀 -->
            <td
                v-for="act in recordStore.gridData.activities"
                :key="act.id"
                class="text-ink-2 py-1.5 px-2 border-b border-line-soft border-r border-line-soft align-top relative transition-[background-color] duration-500"
                :class="[
                  collapsedActivities.has(act.id) ? 'act-col-collapsed !p-0 !bg-line-2' : [getCellBgClass(act.id, student.id), `act-w-${actStep(act.id)}`]
                ]"
            >
              <template v-if="!collapsedActivities.has(act.id)">
                <textarea spellcheck="false"
                    class="cell-input block mb-1.5 w-full box-border py-1.5 px-2 leading-normal bg-transparent border rounded-btn text-ink resize-none outline-none transition-[background-color,box-shadow] duration-150 min-h-[60px] overflow-y-auto placeholder:text-ink-5"
                    :class="compactCell ? 'max-h-[60px] overflow-y-auto' : ''"
                    :data-cell-key="cellKey(act.id, student.id)"
                    :aria-label="`${student.name} · ${act.name}`"
                    :value="getCellContent(act.id, student.id)"
                    :readonly="cellsLocked"
                    @input="onCellInput(act.id, student.id, $event)"
                    rows="1"
                />
                <div
                    class="text-caption tabular-nums text-right pt-1 flex items-center justify-end gap-1"
                    :class="isOverLimit(act.id, student.id) ? 'text-red' : 'text-ink-5'"
                >
                  <!-- 탐지된 유의어 배지(마지막으로 검사한 글 기준) -->
                  <SynonymCellBadges
                      :hits="getCellHits(act.id, student.id)"
                      :matcher="synonymMatcher"
                      :failure="synonymFailure"
                      :text="getCheckedText(act.id, student.id)"
                      :student-name="student.name"
                      :font-size="(configStore.recordCellFontSize + CELL_FS_OFFSET) + 'px'"
                      :activity-name="act.name"
                  />
                  <span class="mr-1">{{ cellByteLength(getCellContent(act.id, student.id)) }} Bytes</span>
                  <button type="button"
                      class="btn-ghost-sm"
                      title="맞춤법 검사"
                      aria-label="맞춤법 검사"
                      :disabled="cellsLocked || isBlankText(getCellContent(act.id, student.id))"
                      @click.stop="openSpellcheck(act, student, $event)"
                  >
                    <SpellCheck :size="16"/>
                  </button>
                  <button type="button"
                      class="btn-ghost-sm"
                      :title="copiedCells.has(cellKey(act.id, student.id)) ? '복사됨' : '복사'"
                      :aria-label="copiedCells.has(cellKey(act.id, student.id)) ? '복사됨' : '복사'"
                      @click.stop="copyCell(act.id, student.id)"
                  >
                    <Check v-if="copiedCells.has(cellKey(act.id, student.id))" :size="16" class="text-green"/>
                    <Copy v-else :size="16"/>
                  </button>
                  <button type="button"
                      class="btn-ghost-sm"
                      title="변경 기록"
                      aria-label="변경 기록"
                      @click.stop="openHistory(act, student)"
                  >
                    <History :size="16"/>
                  </button>
                  <button type="button"
                      class="btn-ghost-sm"
                      :disabled="historySaveStates.get(cellKey(act.id, student.id)) === 'saving'"
                      :aria-busy="historySaveStates.get(cellKey(act.id, student.id)) === 'saving'"
                      :title="historySaveStates.get(cellKey(act.id, student.id)) === 'done' ? '현재 버전을 기록했습니다' : '현재 버전 저장'"
                      aria-label="현재 버전 저장"
                      @click.stop="saveCellHistory(act.id, student.id)"
                  >
                    <Check v-if="historySaveStates.get(cellKey(act.id, student.id)) === 'done'" :size="16" class="text-green"/>
                    <CircleAlert v-else-if="historySaveStates.get(cellKey(act.id, student.id)) === 'error'" :size="16" class="text-red"/>
                    <Camera v-else :size="16"/>
                  </button>
                </div>
              </template>
            </td>
          </tr>
          </tbody>
        </table>
      </div>
    </div>

    <!-- 히스토리 모달 -->
    <CellHistoryModal
        v-if="historyModal"
        :activity-id="historyModal.activityId"
        :student-id="historyModal.studentId"
        :activity-name="historyModal.activityName"
        :student-name="historyModal.studentName"
        :current-content="historyModal.currentContent"
        @close="historyModal = null"
    />

    <SpellCheckPopover
        v-if="spellTarget && spellcheck.single"
        :key="spellTarget.key"
        :anchor="spellTarget.anchor"
        :student-name="spellTarget.studentName"
        :area-name="spellTarget.areaName"
        :font-size="configStore.recordCellFontSize + CELL_FS_OFFSET"
        @applied="onSpellApplied"
        @close="closeSpellcheck"
    />

    <!-- 빠른 텍스트 교체 모달 -->
    <QuickReplaceModal
        v-if="showQuickReplace && selectedAreaId && recordStore.gridData"
        :area-id="selectedAreaId"
        :grid-data="recordStore.gridData"
        :cell-content="cellContent"
        :flush-pending="flushPendingDebounces"
        :font-size="(configStore.recordCellFontSize + CELL_FS_OFFSET) + 'px'"
        @close="showQuickReplace = false"
        @done="handleQuickReplaceDone"
    />
  </div>
</template>

<style scoped>
.record-table { font-size: var(--cell-fs, 16px); }
/* 글씨 크기가 홀수 px이면 1.5배 줄 높이가 소수(15px → 22.5px)가 되어 머리 행 아래로 모든 행 경계가
   반 픽셀에 걸리고, 틀고정 열의 1px 구분선이 스크롤 위치에 따라 사라진다. 정수 px로 올림한다. */
.record-table thead th { line-height: round(up, 1.5em, 1px); }
/* 틀고정 머리 칸 위의 틈 가리기. 머리 줄 높이가 기기 픽셀에 딱 맞지 않으면(두 줄 머리 등)
   sticky 칸 위에 1px 미만의 틈이 생겨 밑으로 지나가는 행이 비친다. 칸 자신의 배경으로 1px 덮는다. */
.record-table thead th.sticky::before {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  top: -1px;
  height: 1px;
  background: inherit;
}

/* 반 구분선 — 자식 td 선택자 */
.row-group-start td {
  border-top: 1px solid var(--c-line);
}

/* 입력란은 테두리를 그리지 않는다 — 표의 격자가 이미 칸을 나누므로, 칸 안에 또 테두리를
 * 두면 선이 이중으로 겹친다. 테두리 자리(1px)는 투명하게 남겨 상태가 바뀌어도 글자가
 * 움직이지 않는다. 입력 가능함은 hover의 옅은 잉크로, 편집 중은 면색과 안쪽 링으로 알린다
 * (box-shadow라 레이아웃을 건드리지 않는다). */
.cell-input {
  font-size: var(--cell-fs, 16px);
  border-color: transparent;
}
.cell-input:hover {
  background-color: var(--c-glass-hover);
}
/* 편집 중에 면색을 깔지 않는다. 불투명한 면은 셀(td)에 칠한 저장 상태색을 덮어,
 * 입력하는 동안 저장 중(파랑)·완료(녹색)·실패(빨강)가 테두리 자리에만 비쳤다.
 * 편집 중임은 안쪽 링 하나로 충분하고, 링은 레이아웃을 건드리지 않는다. */
.cell-input:focus {
  box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--c-blue) 55%, transparent);
}

/* sticky 셀 행 강조 — 불투명 (반투명 bg는 스크롤 시 뒤 내용이 비침) */
.td-fixed.cell-overlimit,
.cell-overlimit-bg {
  background-color: var(--c-overlimit-bg) !important;
}

.td-fixed.cell-empty-row {
  background-color: color-mix(in srgb, var(--c-amber) 18%, var(--c-base)) !important;
}
</style>
