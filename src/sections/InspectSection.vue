<script setup>
import UiLoading from '../components/ui/UiLoading.vue'
import {computed, nextTick, onActivated, onDeactivated, ref, watch} from 'vue'
import {useRecordStore} from '../stores/record'
import {useLiveSelection, useResultStamp} from '../composables/freshness'
import {save} from '@tauri-apps/plugin-dialog'
import {revealItemInDir} from '@tauri-apps/plugin-opener'
import {Workbook} from 'exceljs'
import {
  Check,
  ChevronRight,
  ExternalLink,
  FileDown,
  Loader2,
  Plus,
  RefreshCw,
  ScanSearch,
  TableProperties,
  Trash2,
  X,
} from '@lucide/vue'
import {useSynonymStore} from '../stores/synonymStore'
import {useAreaStore} from '../stores/area'
import {useFileStore} from '../stores/file'
import {buildSynonymMatcher, highlightParts, performInspection} from '../services/synonymService'
import {bufferToBase64} from '../services/spreadsheet'
import {splitPath} from '../utils/pathLabel'
import {openCellTitle, openInRecord} from '../services/openInRecord'
import WizardLayout from '../components/WizardLayout.vue'
import UiCheck from '../components/ui/UiCheck.vue'
import UiChoiceCard from '../components/ui/UiChoiceCard.vue'
import RuleBulkImportModal from '../components/RuleBulkImportModal.vue'
import {SYNONYM_IMPORT_SPEC} from '../data/ruleImport'
import {exportSynonyms, saveSynonymSample} from '../services/ruleExport'

const store = useSynonymStore()
const areaStore = useAreaStore()
const fileStore = useFileStore()
const recordStore = useRecordStore()

// ── 기록에서 열기 ───────────────────────────────────────────
// 고치고 돌아오면 결과는 비워진다(dropIfStale).
const emit = defineEmits(['navigate'])
function openCell(record) {
  openInRecord({areaId: record.open_area_id, activityId: record.activity_id, studentId: record.student_id},
      areaStore.requestOpenCell, screen => emit('navigate', screen))
}

// ── 단계 ─────────────────────────────────────────────────────

const step = ref(1)

// ── 일괄 추가·내보내기(#76) ─────────────────────────────
// Step 1에서만 쓴다. 뒤 단계는 이미 고른 그룹으로 점검을 진행 중이다.
const bulkVisible = ref(false)
const groupExportMsg = ref(null) // {ok, text}
async function exportGroups() {
  groupExportMsg.value = null
  try {
    const path = await exportSynonyms(store.groups, fileStore.writeBytesFile)
    if (path) groupExportMsg.value = {ok: true, text: `유의어 그룹 ${store.groups.length}개를 내보냈습니다 — ${splitPath(path).name}`}
  } catch (e) {
    groupExportMsg.value = {ok: false, text: `내보내지 못했습니다: ${String(e)}`}
  }
}

// ── Step 1: 그룹 관리 ─────────────────────────────────────────

const newGroupName = ref('')
const addGroupError = ref('')
// 목록을 고치다 난 오류(삭제·단어 추가·기본 유의어 갱신). 목록 위에 띄운다.
// store.error는 목록을 못 읽었을 때의 자리라, 거기 담으면 목록 자체를 가린다.
const editError = ref('')
const showAddGroup = ref(false)

async function submitNewGroup() {
  const name = newGroupName.value.trim()
  if (!name) return
  addGroupError.value = ''
  editError.value = ''
  try {
    await store.createGroup(name)
    newGroupName.value = ''
    showAddGroup.value = false
  } catch (e) {
    addGroupError.value = String(e)
  }
}

// 그룹 삭제는 2단계 확인: 삭제 버튼 → 같은 자리에 취소/확인
const confirmingGroupId = ref(null)

async function askDeleteGroup(id) {
  confirmingGroupId.value = id
  await nextTick()
  document.querySelector('[data-confirm-delete]')?.focus()
}

async function removeGroup(id) {
  confirmingGroupId.value = null
  editError.value = ''
  try {
    await store.deleteGroup(id)
  } catch (e) {
    editError.value = String(e)
  }
}

async function removeWord(id) {
  editError.value = ''
  try {
    await store.deleteWord(id)
  } catch (e) {
    editError.value = String(e)
  }
}

// ── 기본 유의어 갱신 ───────────────────────────────────────────
const isUpdatingSynonyms = ref(false)

async function onApplySynonymUpdate() {
  if (isUpdatingSynonyms.value) return
  editError.value = ''
  isUpdatingSynonyms.value = true
  try {
    await store.applySynonymUpdate()
  } catch (e) {
    editError.value = e?.toString() ?? '기본 유의어 갱신 실패'
  } finally {
    isUpdatingSynonyms.value = false
  }
}

// 단어 추가 (그룹별 입력)
const newWordInputs = ref({})

function getWordInput(groupId) {
  if (!newWordInputs.value[groupId]) newWordInputs.value[groupId] = ''
  return newWordInputs.value[groupId]
}

function setWordInput(groupId, val) {
  newWordInputs.value[groupId] = val
}

async function submitWord(groupId) {
  const word = (newWordInputs.value[groupId] ?? '').trim()
  if (!word) return
  editError.value = ''
  try {
    await store.addWord(groupId, word)
    newWordInputs.value[groupId] = ''
  } catch (e) {
    editError.value = String(e)
  }
}

// CSV 일괄 업로드 (그룹별)
const csvInputs = ref({})
const csvUploading = ref({})

function getCsvInput(groupId) {
  if (!csvInputs.value[groupId]) csvInputs.value[groupId] = ''
  return csvInputs.value[groupId]
}

function setCsvInput(groupId, val) {
  csvInputs.value[groupId] = val
}

async function submitCsv(groupId) {
  const raw = csvInputs.value[groupId] ?? ''
  const words = raw
      .split(/[\n,]+/)
      .map((w) => w.trim())
      .filter(Boolean)
  if (words.length === 0) return
  editError.value = ''
  csvUploading.value[groupId] = true
  try {
    await store.addWordsBatch(groupId, words)
    csvInputs.value[groupId] = ''
  } catch (e) {
    editError.value = String(e)
  } finally {
    csvUploading.value[groupId] = false
  }
}

// ── Step 2: 그룹 선택 ─────────────────────────────────────────

const selectedGroupIds = ref([])
const searching = ref(false)
const searchError = ref('')
const loadError = ref('')
const inspectResults = ref([])
// 결과를 낸 검색 시점의 matcher. 강조 위치는 이것으로 정해 배지와 어긋나지 않게 한다.
const resultMatcher = ref(null)

/* 기본값은 전체 선택이다 — 점검은 보통 가진 그룹을 다 걸고 돌린다. 다만 사용자가 한 번이라도
   직접 고른 뒤에는 건드리지 않는다. 그러지 않으면 일부러 다 끈 상태가 그룹 목록이 바뀔 때마다
   전체 선택으로 되돌아간다. */
const groupSelectionTouched = ref(false)

watch(
    () => store.groups.map((g) => g.id).join(','),
    (ids) => {
      // 직접 고른 선택은 둔다(지워진 그룹은 아래 useLiveSelection이 뺀다). 읽기 실패·재조회의 빈 목록은 보지 않는다.
      if (groupSelectionTouched.value || store.loading || store.error) return
      selectedGroupIds.value = ids ? ids.split(',').map(Number) : []
    },
    {immediate: true},
)
// 지워진 그룹이 남으면 "선택된 그룹 1개 · 단어 0개"로 점검이 돌아 "발견되지 않았습니다"가 뜬다.
useLiveSelection(selectedGroupIds, () => store.loading || store.error ? null : store.groups.map((g) => g.id))

function toggleGroup(id) {
  groupSelectionTouched.value = true
  const idx = selectedGroupIds.value.indexOf(id)
  if (idx === -1) selectedGroupIds.value.push(id)
  else selectedGroupIds.value.splice(idx, 1)
}

function isSelected(id) {
  return selectedGroupIds.value.includes(id)
}

const isAllSelected = computed(() =>
    store.groups.length > 0 && selectedGroupIds.value.length === store.groups.length,
)

function toggleAllGroups() {
  groupSelectionTouched.value = true
  selectedGroupIds.value = isAllSelected.value ? [] : store.groups.map((g) => g.id)
}

const selectedWordCount = computed(() => {
  const wordSet = new Set()
  for (const g of store.groups) {
    if (selectedGroupIds.value.includes(g.id)) {
      g.items.forEach((item) => {
        const w = item.word.trim()
        if (w) wordSet.add(w)
      })
    }
  }
  return wordSet.size
})

// 유의어를 읽지 못했거나 고른 단어가 없으면 0건이 "문제없음"으로 보이므로 검색을 막는다.
const searchBlocked = computed(() => store.loading || !!store.error || selectedWordCount.value === 0)
const blockedReason = computed(() => {
  if (store.error) return `유의어 그룹을 불러오지 못했습니다: ${store.error}`
  if (!store.loading && selectedGroupIds.value.length > 0 && selectedWordCount.value === 0) return '선택한 그룹에 단어가 없습니다.'
  return ''
})

// ── Step 3: 범위 선택 ─────────────────────────────────────────

const scopeMode = ref('all')        // 'all' | 'specific'
const selectedAreaIds = ref([])

watch(scopeMode, () => {
  selectedAreaIds.value = []
})
useLiveSelection(selectedAreaIds, () => areaStore.loading || areaStore.error ? null : areaStore.areas.map((a) => a.id))

// ── 위저드 네비게이션 ─────────────────────────────────────────

const canGoNext = computed(() => {
  if (step.value === 2) return !searchBlocked.value
  return true
})

function goPrev() {
  if (step.value === 4) backToScope()
  else if (step.value === 3) backToGroups()
  else step.value--
}

function goNext() {
  step.value++
}

// ── 검색 실행 ──────────────────────────────────────────────────

const results = useResultStamp('inspectResults', ['records', 'students', 'areas', 'activities', 'synonyms'])
const staleNotice = ref('')
let active = true

// 검증한 뒤 바탕 데이터가 바뀌었으면 결과를 비우고 실행 직전 단계로 돌린다(고른 범위는 남긴다).
// 내보내는 중과 내보내기 완료 화면은 그대로 둔다.
function dropIfStale() {
  if (step.value !== 4 || !results.isStale.value || exporting.value || exportResult.value) return
  inspectResults.value = []
  results.clear()
  staleNotice.value = '검증한 뒤 내용이 바뀌어 결과를 비웠습니다. 다시 검증하세요.'
  step.value = 3
}
watch(results.isStale, () => { if (active) dropIfStale() })

async function startSearch() {
  if (searching.value || searchBlocked.value) return
  if (scopeMode.value === 'specific' && selectedAreaIds.value.length === 0) return
  searching.value = true
  searchError.value = ''
  staleNotice.value = ''
  exportError.value = ''
  try {
    // 기록 화면에서 맡긴 저장이 끝난 뒤에 번호를 잡는다.
    await recordStore.waitLeavingSave()
    const at = results.stamp()
    await store.fetchRecords(
        scopeMode.value === 'all' ? 'all' : 'areas',
        scopeMode.value === 'specific' ? selectedAreaIds.value : [],
    )
    if (results.changedSince(at)) {
      staleNotice.value = '검색하는 사이 내용이 바뀌었습니다. 다시 검색하세요.'
      return
    }
    inspectResults.value = performInspection(
        selectedGroupIds.value,
        store.groups,
        store.records,
    )
    resultMatcher.value = buildSynonymMatcher(store.groups, selectedGroupIds.value)
    results.commit(at)
    step.value = 4
  } catch (e) {
    searchError.value = String(e)
  } finally {
    searching.value = false
  }
}

function backToScope() {
  if (exportResult.value) {
    exportResult.value = null
    return
  }
  inspectResults.value = []
  results.clear()
  exportError.value = ''
  step.value = 3
}

function backToGroups() {
  step.value = 2
}

// ── Excel 내보내기 ─────────────────────────────────────────────

const exporting = ref(false)
// Step 4 전용. store.error는 Step 1에서만 렌더되므로 거기 담으면 실패가 보이지 않는다.
const exportError = ref('')
const exportResult = ref(null)

async function exportToExcel() {
  // 결과가 없으면 내보내기 단추가 감춰지고 비활성화된다. 여기 닿지 않지만 방어로 둔다.
  if (inspectResults.value.length === 0) return

  const now = new Date()
  const pad = (n) => String(n).padStart(2, '0')
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}_${pad(now.getHours())}${pad(now.getMinutes())}`
  const defaultPath = `유의어점검결과_${stamp}.xlsx`

  exportError.value = ''
  // 저장 위치를 고르는 동안에도 결과를 비우지 않는다. 내보낼 목록도 누른 시점의 것이다.
  const rows = inspectResults.value
  exporting.value = true
  try {
    let filePath
    try {
      filePath = await save({
        defaultPath,
        filters: [{name: 'Excel 파일', extensions: ['xlsx']}],
      })
    } catch (e) {
      exportError.value = `저장 위치를 고르는 창을 열지 못했습니다: ${String(e)}`
      return
    }
    if (!filePath) return

    const wb = new Workbook()
    const ws = wb.addWorksheet('유의어점검')

    ws.columns = [
      {header: '학년', key: 'grade', width: 8},
      {header: '반', key: 'class_num', width: 8},
      {header: '번호', key: 'number', width: 8},
      {header: '이름', key: 'name', width: 10},
      {header: '영역', key: 'area', width: 16},
      {header: '활동', key: 'activity', width: 22},
      {header: '원본 내용', key: 'content', width: 60},
      {header: '탐지된 유의어', key: 'words', width: 32},
    ]

    ws.getRow(1).font = {bold: true}
    ws.getRow(1).alignment = {horizontal: 'center', vertical: 'middle'}

    for (const {record, detectedWords} of rows) {
      const row = ws.addRow({
        grade: record.grade,
        class_num: record.class_num,
        number: record.number,
        name: record.student_name,
        area: record.area_name,
        activity: record.activity_name,
        content: record.content,
        words: detectedWords.join(', '),
      })
      row.getCell('content').alignment = {wrapText: true, vertical: 'top'}
    }

    const buffer = await wb.xlsx.writeBuffer()
    const data = bufferToBase64(buffer)
    await fileStore.writeBytesFile(filePath, data)
    exportResult.value = {
      fileName: splitPath(filePath).name,
      filePath,
      rowCount: rows.length,
    }
    step.value = 5
  } catch (e) {
    exportError.value = `Excel 파일을 저장하지 못했습니다: ${String(e)}`
  } finally {
    exporting.value = false
    // 저장하는 사이 낡았으면 여기서 비운다(완료 화면은 둔다).
    dropIfStale()
  }
}

function resetWizard() {
  step.value = 1
  // 처음 상태로 돌아가므로 기본값(전체 선택)도 되살린다.
  groupSelectionTouched.value = false
  selectedGroupIds.value = store.groups.map((g) => g.id)
  inspectResults.value = []
  scopeMode.value = 'all'
  selectedAreaIds.value = []
  results.clear()
  staleNotice.value = ''
  searching.value = false
  searchError.value = ''
  exporting.value = false
  exportError.value = ''
  exportResult.value = null
}

// ── 초기화 ────────────────────────────────────────────────────

// 본 오류만 지운다. 떠난 뒤 난 오류는 남아 돌아왔을 때 보인다.
onDeactivated(() => {
  active = false
  searchError.value = ''
  exportError.value = ''
})

onActivated(() => {
  active = true
  dropIfStale()
  editError.value = ''
  // 지난번 실패 문구가 다시 읽기에 성공한 뒤에도 남지 않게 먼저 비운다.
  loadError.value = ''
  store.fetchGroups()
  // 영역을 못 불러오면 범위 선택이 비어 "영역이 없음"과 구분되지 않는다.
  areaStore.fetchAreas().catch(e => {
    loadError.value = `영역 목록을 불러오지 못했습니다: ${String(e)}`
  })
})
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">

    <!-- 헤더 -->
    <div class="page-hdr">
      <div class="flex flex-col min-w-0">
        <h2 class="page-title">기재 유의어 점검(Wording Check)</h2>
        <p class="page-desc">중·고등학교 학교생활기록부 기재요령에 근거하여 유의어 및 금지어를 점검합니다.</p>
      </div>
      <div class="flex items-center gap-2 flex-shrink-0">
        <button type="button" class="btn-secondary" :disabled="step !== 1"
            :title="step !== 1 ? '유의어는 Step 1에서 관리합니다' : undefined"
            @click="bulkVisible = true">
          <TableProperties :size="16"/>
          일괄 추가
        </button>
        <button type="button" class="btn-secondary" :disabled="step !== 1 || !store.groups.length"
            :title="step !== 1 ? '유의어는 Step 1에서 관리합니다' : undefined"
            @click="exportGroups">
          <FileDown :size="16"/>
          내보내기
        </button>
      </div>
    </div>

    <RuleBulkImportModal
        v-if="bulkVisible"
        kind="synonym"
        :spec="SYNONYM_IMPORT_SPEC"
        :preview="store.previewImport"
        :commit="store.importSynonyms"
        :save-sample="saveSynonymSample"
        @close="bulkVisible = false"
    />

    <WizardLayout
        :stepCount="3"
        :currentStep="step"
        :canGoNext="canGoNext"
        :isNavigating="false"
        :busy="searching || exporting"
        :showFooter="!exportResult"
        @prev="goPrev"
        @next="goNext"
    >

      <!-- ─── Step 1: 유의어 그룹 관리 ─────────────────────── -->
      <div v-if="step === 1">
        <!-- 좁은 화면에서는 제목 아래로 단추가 쌓인다 -->
        <div class="flex flex-col gap-3 mb-6 md:flex-row md:items-start md:justify-between md:gap-4">
          <div>
            <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 1. 유의어 관리</h3>
            <p class="text-base text-ink-4 m-0">학교생활기록부 점검에 사용할 유의어 그룹과 검색 대상 단어를 관리합니다.</p>
          </div>
          <div class="flex flex-wrap items-center gap-2 shrink-0">
            <button type="button"
                class="btn-secondary"
                :disabled="store.loading || !!store.error"
                @click="showAddGroup = true"
            >
              <Plus :size="15"/>
              그룹 추가
            </button>
            <button type="button"
                class="btn-secondary relative"
                :disabled="isUpdatingSynonyms || store.loading"
                title="새로 추가된 기본 유의어 그룹을 반영합니다"
                @click="onApplySynonymUpdate"
            >
              <span v-if="store.needsSynonymUpdate"
                    class="absolute -top-0.5 -right-0.5 w-2 h-2 rounded-full bg-blue ring-2 ring-surface"/>
              <RefreshCw :size="14" :class="{ 'animate-spin': isUpdatingSynonyms }"/>
              기본 유의어 갱신
            </button>
          </div>
        </div>
        <!-- 새 그룹 입력(단추는 제목 오른쪽). 목록이 길어도 눈에 띄게 목록 위에 연다 -->
        <div v-if="showAddGroup" class="mb-4">
          <div class="flex gap-2 items-center">
            <input
                v-model="newGroupName"
                class="ui-input flex-1 w-auto"
                aria-label="새 그룹 이름"
                placeholder="새 그룹 이름"
                @keydown.enter="submitNewGroup"
                @keydown.esc.prevent="showAddGroup = false; addGroupError = ''"
                autofocus
            />
            <button type="button" class="btn-primary" @click="submitNewGroup">
              <Plus :size="13"/>
              생성
            </button>
            <button type="button" class="btn-secondary" @click="showAddGroup = false; addGroupError = ''">취소</button>
          </div>
          <p v-if="addGroupError" role="alert" class="text-base text-red m-0 mt-1.5">{{ addGroupError }}</p>
        </div>
        <div v-if="groupExportMsg" :role="groupExportMsg.ok ? 'status' : 'alert'" class="mb-4" :class="groupExportMsg.ok ? 'msg-success' : 'msg-error'">{{ groupExportMsg.text }}</div>

        <!-- 목록을 고치다 난 에러. 목록을 못 읽은 상태에서도 보이도록 아래 분기 밖에 둔다. -->
        <div v-if="editError" role="alert" class="msg-error mb-3">{{ editError }}</div>

        <!-- 로딩 -->
        <UiLoading v-if="store.loading"/>

        <!-- 에러 -->
        <div v-else-if="store.error" role="alert" class="ui-fade-in msg-error">{{ store.error }}</div>

        <template v-else>

          <div v-if="store.groups.length === 0" class="ui-fade-in empty-state">
            <p class="text-lg font-semibold text-ink-3 m-0">아직 유의어 그룹이 없습니다</p>
            <p class="text-base text-ink-5 m-0">[그룹 추가]로 직접 만들거나 [기본 유의어 갱신]으로 기본 목록을 불러오세요.</p>
          </div>
          <!-- 그룹 카드 목록 -->
          <div class="ui-fade-in flex flex-col gap-4">
            <div v-for="group in store.groups" :key="group.id"
                 class="card flex flex-col gap-3">

              <!-- 그룹 헤더. 행간만큼 글자가 내려앉는다 — 치환 규칙 목록 제목과 같이 당겨
                   글자 위 여백을 왼쪽 여백(p-6)과 맞춘다(실측). -->
              <div class="flex items-center gap-3 -mt-[5px]">
                <!-- 개수는 제목에 붙인다 — 단추 옆에 두면 높이가 달라 어긋나 보인다. -->
                <span class="flex flex-1 min-w-0 items-center gap-2">
                  <span class="text-lg font-semibold text-ink-4 truncate" :title="group.name">{{ group.name }}</span>
                  <!-- badge: 유의어 수 뱃지 --><span class="badge shrink-0 tabular-nums">{{ group.items.length }}개</span>
                </span>
                <template v-if="confirmingGroupId === group.id">
                  <span class="text-base text-ink-3">포함된 단어도 모두 삭제됩니다.</span>
                  <button type="button" class="btn-secondary" @click="confirmingGroupId = null">취소</button>
                  <button type="button" class="btn-danger-fill" data-confirm-delete @click="removeGroup(group.id)">삭제</button>
                </template>
                <button
                    v-else
                    type="button"
                    class="btn-ghost-sm text-red"
                    :aria-expanded="confirmingGroupId === group.id"
                    @click="askDeleteGroup(group.id)"
                    title="그룹 삭제"
                    :aria-label="`그룹 삭제: ${group.name}`"
                >
                  <Trash2 :size="15" aria-hidden="true"/>
                </button>
              </div>

              <!-- 단어 chips -->
              <div class="flex flex-wrap gap-1.5 min-h-7">
                <span v-for="item in group.items" :key="item.id"
                      class="badge rounded-full gap-1"> <!-- badge: 유의어 단어 칩 -->
                  {{ item.word }}
                  <button type="button"
                      class="btn-ghost-sm"
                      :aria-label="`단어 삭제: ${item.word}`"
                      :title="`단어 삭제: ${item.word}`"
                      @click="removeWord(item.id)"
                  >
                    <X :size="11"/>
                  </button>
                </span>
                <!-- caption: 빈 그룹 안내 --><span v-if="group.items.length === 0" class="text-base text-ink-4 italic">단어 없음</span>
              </div>

              <!-- 단어 추가 입력 -->
              <div class="flex gap-2 items-center">
                <input
                    class="ui-input flex-1 w-auto"
                    :aria-label="`단어 추가: ${group.name}`"
                    placeholder="단어 추가..."
                    :value="getWordInput(group.id)"
                    @input="setWordInput(group.id, $event.target.value)"
                    @keydown.enter="submitWord(group.id)"
                />
                <button type="button"
                    class="btn-primary"
                    @click="submitWord(group.id)"
                >
                  <Plus :size="13"/>
                  추가
                </button>
              </div>

              <!-- 유의어 일괄 추가 -->
              <details class="group border-t border-line pt-2.5">
                <!-- 화살표는 가져오기 Step 0 접기·펼치기와 같은 모양(열리면 90° 돈다).
                     닫혀 있으면 이 줄이 카드 끝이다 — 행간만큼 남는 아래 여백을 당겨 카드 여백(p-6)과 맞춘다(실측). -->
                <summary class="-mb-1 group-open:mb-0 flex items-center text-base text-ink-5 cursor-pointer select-none list-none [&::-webkit-details-marker]:hidden">
                  유의어 일괄 추가
                  <ChevronRight :size="14" aria-hidden="true" class="shrink-0 ml-1.5 transition-transform duration-200 group-open:rotate-90"/>
                </summary>
                <div class="flex flex-col gap-2 mt-3">
                  <textarea
                      class="ui-input h-auto py-2 min-h-[80px] resize-y"
                      :aria-label="`유의어 일괄 추가: ${group.name}`"
                      placeholder="줄바꿈 또는 쉼표로 구분하여 여러 단어를 입력하세요"
                      :value="getCsvInput(group.id)"
                      @input="setCsvInput(group.id, $event.target.value)"
                  />
                  <button type="button"
                      class="btn-primary"
                      :disabled="csvUploading[group.id]"
                      @click="submitCsv(group.id)"
                  >
                    <Loader2 v-if="csvUploading[group.id]" :size="13" class="animate-spin"/>
                    <span v-else>업로드</span>
                  </button>
                </div>
              </details>

            </div>
          </div>

        </template>
      </div>

      <!-- ─── Step 2: 그룹 선택 ─────────────────────────────── -->
      <div v-if="step === 2">
        <div class="flex items-start justify-between gap-4 mb-6">
          <div>
            <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 2. 점검할 그룹 선택</h3>
            <p class="text-base text-ink-4 m-0">검색에 사용할 유의어 그룹을 하나 이상 선택하세요.</p>
          </div>
          <button type="button"
              class="btn-secondary shrink-0"
              :disabled="store.groups.length === 0"
              @click="toggleAllGroups"
          >
            <Check :size="14"/>
            {{ isAllSelected ? '전체 해제' : '전체 선택' }}
          </button>
        </div>

        <div class="flex flex-col gap-2 mb-5">
          <div
              v-for="group in store.groups"
              :key="group.id"
              class="py-3 px-4 bg-surface border border-line rounded-btn transition-colors hover:bg-glass-hover"
          >
            <UiCheck
                class="w-full"
                :model-value="isSelected(group.id)"
                @update:model-value="toggleGroup(group.id)"
            >
              <span class="flex flex-col gap-0.5">
                <span class="text-base font-medium text-ink">{{ group.name }}</span>
                <span class="text-base text-ink-5 tabular-nums">{{ group.items.length }}개 단어</span>
              </span>
            </UiCheck>
          </div>
        </div>

        <div v-if="blockedReason" role="alert" class="msg-error mb-3">{{ blockedReason }}</div>

        <div class="text-base text-ink-5 mb-5">
          선택된 그룹: <strong class="font-semibold text-ink-2 tabular-nums">{{ selectedGroupIds.length }}개</strong> &nbsp;|&nbsp;
          중복 제거 단어: <strong class="font-semibold text-ink-2 tabular-nums">{{ selectedWordCount }}개</strong>
        </div>
      </div>

      <!-- ─── Step 3: 점검 범위 선택 ──────────────────────────── -->
      <div v-if="step === 3" class="flex flex-col gap-8">
        <!-- 단계 소개 → 첫 묶음은 24px(다른 단계와 같다). 바깥 gap-8에서 8px를 뺀다 -->
        <div class="-mb-2">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 3. 점검 범위 선택</h3>
          <p class="text-base text-ink-4 m-0">유의어를 점검할 생기부 범위를 선택하세요.</p>
        </div>

        <!-- 범위: 전체 영역 / 특정 영역 -->
        <section class="flex flex-col gap-3">
          <h4 class="text-base font-semibold text-ink-2 m-0">범위</h4>
          <div class="grid grid-cols-2 gap-3">
            <UiChoiceCard v-model="scopeMode" value="all" name="inspect-scope"
                          title="전체 영역" desc="모든 생기부 기록을 점검합니다"/>
            <UiChoiceCard v-model="scopeMode" value="specific" name="inspect-scope"
                          title="특정 영역" desc="점검할 영역을 직접 선택합니다"/>
          </div>
        </section>

        <!-- 개별 영역 (특정 영역일 때만 선택 가능) -->
        <section class="flex flex-col gap-3">
          <h4 class="text-base font-semibold text-ink-2 m-0">점검할 영역 선택</h4>
          <p v-if="areaStore.areas.length === 0" class="text-base text-ink-5 m-0">등록된 영역이 없습니다.</p>
          <div v-else class="grid grid-cards-220 gap-3">
            <UiChoiceCard
                v-for="area in areaStore.areas"
                :key="area.id"
                v-model="selectedAreaIds"
                multiple
                :value="area.id"
                :disabled="scopeMode !== 'specific'"
                :title="area.name"
                :desc="`활동 ${area.activities.length}개`"
            />
          </div>
          <p v-if="scopeMode === 'specific' && selectedAreaIds.length > 0" class="text-base text-ink-5 m-0">
            {{ selectedAreaIds.length }}개 영역 선택됨
          </p>
        </section>

        <div class="flex flex-col gap-3">
        <!-- 검색 에러 -->
        <div v-if="staleNotice" role="status" class="msg-error">{{ staleNotice }}</div>
        <div v-if="exportError" role="alert" class="msg-error">{{ exportError }}</div>
        <div v-if="blockedReason" role="alert" class="msg-error">{{ blockedReason }}</div>
        <div v-if="loadError" role="alert" class="msg-error">{{ loadError }}</div>
        <div v-if="searchError" role="alert" class="msg-error">{{ searchError }}</div>
        </div>
      </div>

      <!-- ─── Step 4: 결과 보고 ──────────────────────────────── -->
      <div v-if="step === 4">

        <!-- 점검 결과 헤더 -->
        <div class="flex items-start justify-between gap-5 mb-6">
          <div>
            <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 4. 점검 결과</h3>
            <p v-if="inspectResults.length > 0" class="text-base text-ink-5 m-0">
              총 <strong>{{ inspectResults.length }}건</strong>의 기록에서 유의어가 탐지되었습니다.
            </p>
            <p v-else class="text-base text-ink-5 m-0">
              선택한 유의어 그룹에 해당하는 기록이 없습니다.
            </p>
          </div>
        </div>

        <div v-if="exportError" role="alert" class="msg-error mb-3">{{ exportError }}</div>

        <div v-if="inspectResults.length === 0" class="empty-state">
          <ScanSearch :size="40" class="text-green/40"/>
          <p class="text-lg font-semibold text-green m-0">탐지된 유의어가 없습니다</p>
          <p class="text-base text-ink-4 m-0">유의어가 발견되지 않았습니다.</p>
        </div>

        <!-- table cell preview: 점검 결과 테이블 -->
        <div v-else class="overflow-x-auto border border-line rounded-btn">
          <!-- 한 기록이 두 줄이다. 윗줄은 누구의 어느 활동인지(좁은 칸들), 아랫줄은 내용이다.
               원본 내용을 윗줄에 같이 두면 어떤 열 너비를 줘도 글이 세로로 찌그러진다.
               두 줄을 한 덩어리로 묶으려고 기록마다 tbody를 따로 두었다 — hover도 그 단위로
               걸린다. 아랫줄의 7:3은 표의 열 너비와 무관한 안쪽 격자라, 윗줄 칸 너비를
               바꿔도 흔들리지 않는다. -->
          <table class="min-w-full table-fixed border-collapse text-base [&_tbody:hover_td]:bg-glass-hover [&_tbody:last-child_td]:border-b-0">
            <!-- 앞 넷은 들어갈 글자가 정해져 있어 고정 폭이다(학년·반·번호는 세 자리까지,
                 이름은 외국인 학생 이름까지). 남는 폭은 영역과 활동이 4:6으로 나눈다 —
                 활동 이름이 조금 더 길다. 영역에 퍼센트를 주고 활동을 비워 두면 나머지를
                 활동이 받으므로, 표가 넓어져도 비율이 유지된다. -->
            <colgroup>
              <col class="w-14">
              <col class="w-14">
              <col class="w-16">
              <col class="w-28">
              <col class="w-[28%]">
              <col>
            </colgroup>
            <thead class="bg-surface">
            <tr>
              <th class="py-3 px-3 text-left font-medium text-ink-3 bg-base border-b border-line whitespace-nowrap">학년</th>
              <th class="py-3 px-3 text-left font-medium text-ink-3 bg-base border-b border-line whitespace-nowrap">반</th>
              <th class="py-3 px-3 text-left font-medium text-ink-3 bg-base border-b border-line whitespace-nowrap">번호</th>
              <th class="py-3 px-3 text-left font-medium text-ink-3 bg-base border-b border-line whitespace-nowrap">이름</th>
              <th class="py-3 px-3 text-left font-medium text-ink-3 bg-base border-b border-line whitespace-nowrap">영역</th>
              <th class="py-3 px-3 text-left font-medium text-ink-3 bg-base border-b border-line whitespace-nowrap">활동</th>
            </tr>
            </thead>
            <tbody v-for="{ record, detectedWords } in inspectResults" :key="record.id">
            <tr>
              <td class="pt-3 px-3 align-top text-ink-2 whitespace-nowrap text-base text-ink-4">{{ record.grade || '' }}</td><!-- table cell preview -->
              <td class="pt-3 px-3 align-top text-ink-2 whitespace-nowrap text-base text-ink-4">{{ record.class_num || '' }}</td><!-- table cell preview -->
              <td class="pt-3 px-3 align-top text-ink-2 whitespace-nowrap text-base text-ink-4">{{ record.number || '—' }}</td><!-- table cell preview -->
              <td class="pt-3 px-3 align-top text-ink-2 whitespace-nowrap text-base text-ink-4">{{ record.student_name || '—' }}</td><!-- table cell preview -->
              <td class="pt-3 px-3 align-top text-ink-5 text-base wrap-name">{{ record.area_name || '—' }}</td><!-- table cell preview -->
              <td class="pt-3 px-3 align-top">
                <button type="button" class="act-jump act-jump--wrap"
                        :disabled="record.open_area_id == null"
                        :title="openCellTitle(record.open_area_id, record.activity_name)"
                        @click="openCell(record)"><span class="act-jump-name">{{ record.activity_name }}</span><ExternalLink :size="14" class="shrink-0" aria-hidden="true"/></button>
              </td>
            </tr>
            <tr>
              <!-- relative가 필요하다. 안에 둔 sr-only가 position:absolute라, 담는 블록이
                   될 조상이 없으면 html을 기준으로 떠서 page-body의 overflow 클립을 벗어난다.
                   그러면 표 아래쪽 라벨들이 문서를 늘려 창 전체에 세로 스크롤이 생긴다. -->
              <td colspan="6" class="relative pb-3 pt-1.5 px-3 align-top border-b border-line">
                <!-- 내용이 먼저, 유의어 배지는 그 아래 줄이다. 좌우로 나누면 긴 문장이 폭을
                     빼앗겨 줄 수가 늘고, 배지가 한두 개뿐인 행에서는 오른쪽이 빈 여백이 된다.
                     눈에 보이는 라벨은 두지 않는다 — 왼쪽은 문장, 아래는 배지라 형태로 구별되고
                     행마다 라벨을 반복하면 정작 읽을 것과 경쟁한다. 낭독에는 구분이 필요하므로
                     sr-only 텍스트만 앞머리에 둔다(colspan 셀 안은 표 모델에 열이 없어 머리글로
                     연결할 방법이 없다). -->
                <div class="flex flex-col gap-2">
                  <div class="cell-content text-ink-2 leading-relaxed break-all">
                    <span class="sr-only">원본 내용: </span>
                    <span class="whitespace-pre-wrap break-all"><template
                        v-for="(part, i) in highlightParts(record.content, resultMatcher)" :key="i"
                    ><mark v-if="part.hit" class="inspect-mark">{{ part.text }}</mark><template v-else>{{ part.text }}</template></template></span>
                  </div>
                  <div v-if="detectedWords.length" class="flex flex-wrap items-center gap-1">
                    <span class="sr-only">발견된 유의어: </span>
                    <!-- badge: 감지된 유의어 뱃지 -->
                    <span
                        v-for="word in detectedWords"
                        :key="word"
                        class="badge badge--amber"
                    >{{ word }}</span>
                  </div>
                </div>
              </td>
            </tr>
            </tbody>
          </table>
        </div>

      </div>

      <!-- 내보내기 완료 화면 -->
      <div v-if="step === 5 && exportResult" class="flex flex-col items-center gap-4 py-12">
        <div class="text-[40px] text-green">✓</div>
        <p class="text-xl font-semibold text-ink m-0">내보내기 완료</p>
        <div class="flex gap-8">
          <div class="flex flex-col items-center gap-1">
            <span class="text-[28px] font-semibold text-ink">{{ exportResult.rowCount }}</span>
            <span class="text-base text-ink-5">행 저장됨</span>
          </div>
        </div>
        <p class="text-base text-ink-4 m-0">{{ exportResult.fileName }}</p>
        <div class="flex gap-3 mt-2">
          <button type="button"
              class="btn-secondary"
              @click="revealItemInDir(exportResult.filePath)"
          >파일 확인</button>
          <button type="button"
              class="btn-secondary"
              @click="resetWizard"
          >처음으로 돌아가기</button>
        </div>
      </div>

      <!-- 범위 단계: 하단 오른쪽 자리에 검색 시작 -->
      <template v-if="step === 3" #action>
        <button
            type="button"
            class="btn-primary"
            :disabled="searching || searchBlocked || (scopeMode === 'specific' && selectedAreaIds.length === 0)"
            @click="startSearch"
        >
          <Loader2 v-if="searching" :size="16" class="animate-spin"/>
          <ScanSearch v-else :size="16"/>
          {{ searching ? '검색 중...' : '검색 시작' }}
        </button>
      </template>
      <!-- 결과 단계: 같은 자리에 내보내기(체크리스트 내보내기와 같은 자리) -->
      <template v-else-if="step === 4 && inspectResults.length > 0 && !exportResult" #action>
        <button type="button" class="btn-primary" :disabled="exporting" @click="exportToExcel">
          <Loader2 v-if="exporting" :size="16" class="animate-spin"/>
          <FileDown v-else :size="16"/>
          {{ exporting ? '저장 중...' : 'Excel 내보내기' }}
        </button>
      </template>
    </WizardLayout>

  </div>
</template>

<style scoped>
.inspect-mark {
  background-color: color-mix(in srgb, var(--c-amber) 30%, transparent);
  color: var(--c-amber);
}
</style>
