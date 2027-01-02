<script setup>
import {computed, ref} from 'vue'
import {save} from '@tauri-apps/plugin-dialog'
import {useActivityStore} from '../stores/activity.js'
import {useRecordStore} from '../stores/record.js'
import {useFileStore} from '../stores/file.js'
import {AlertTriangle, Download, FileSpreadsheet, Loader2} from '@lucide/vue'
import {
  activeNeisConflicts,
  collectImportRecords,
  formatDuplicates,
  formatExcluded,
  importActivityColumns,
  importColumnProblems,
  readImportTable,
  studentExclusionsToRows,
  studentIdPreview,
} from '../services/roster'
import {useSheetFile} from '../composables/useSheetFile'
import {activityNameKey, matchActivity, sameNameActivityId} from '../services/notation'
import {bufferToBase64} from '../services/spreadsheet'
import WizardLayout from '../components/WizardLayout.vue'
import NeisFileCard from '../components/NeisFileCard.vue'
import DiffView from '../components/DiffView.vue'
import UiCheck from '../components/ui/UiCheck.vue'
import UiChoiceCard from '../components/ui/UiChoiceCard.vue'
import UiSegmented from '../components/ui/UiSegmented.vue'
import {Workbook} from 'exceljs'
import {SAMPLE_A_ROWS, SAMPLE_B_COLS, SAMPLE_B_ROWS} from '../data/sampleImportData'
import {classifyPreviewItem, describePreviewError, isAlwaysIncluded, rejectedMessage} from '../services/importPreview'

// ── 스토어 ────────────────────────────────────────────────────

const activityStore = useActivityStore()
const recordStore = useRecordStore()
const fileStore = useFileStore()

const FIELD_LABELS_A = {
  grade: '학년', classNum: '반', number: '번호',
  name: '이름 (선택)', activityName: '활동명', activityContent: '활동내용',
}

// ── 상태 ──────────────────────────────────────────────────────

// 0 = 안내, 1 = 파일, 2 = 양식, 3 = 열 매핑, 4 = 활동 연결, 5 = 변경 확인, 6 = 실행, 7 = 완료
const step = ref(0)
const previewCollapsed = ref(false)
const idMode = ref('fields') // 'fields' | 'studentId'
const fileName = ref('')
const parseError = ref('')
const fileInputRef = ref(null)

const rawHeaders = ref([])
const rawData = ref([])
// rawData[i]의 파일 행 번호. 나이스 양식이면 칸마다 원본 행 번호 목록도 둔다.
const rawRowNumbers = ref([])
const neisCellRows = ref(null)

const fileType = ref(null)

const colMap = ref({
  grade: null, classNum: null, number: null, name: null,
  activityName: null, activityContent: null, studentId: null,
})

// activityMatchMap 값: 양수 = 기존 활동 id, 0 = 새로 만들기, SKIP_ACTIVITY = 가져오지 않음.
const SKIP_ACTIVITY = -1
const activityMatchMap = ref({})
const dbActivities = ref([])

// 머리글이 빈 열은 이름 없는 활동을 만들 수 없으므로 화면에서 따로 부른다.
function activityLabel(name) {
  return name === '' ? '(이름 없는 열)' : name
}

const importing = ref(false)
const importResult = ref(null)
// 가져오기 뒤 활동 목록 다시 읽기 실패(가져오기 자체는 성공). 결과 화면에 띄운다.
const refreshWarning = ref('')
const importError = ref('')
const isNavigating = ref(false)

// ── Diff 미리보기 상태 ────────────────────────────────────────
const previewLoading = ref(false)
const previewError = ref('')
const previewItems = ref([])
const checkedKeys = ref(new Set())
const diffViewMode = ref('raw')
const pendingRecords = ref([])
// 이름 판정에 쓰는 파일의 이름 있는 행. 미리보기와 적용에 같은 값을 보낸다.
const pendingNames = ref([])
// 가져오지 않는 행 {fileRow, issues}: 학생을 읽을 수 없는 행, 활동 이름이 빈 행, 새 학생인데 이름이 없는 학생의 행.
// 조용히 사라지면 안 되므로 Step 5와 완료 화면에 남긴다.
const excludedRows = ref([])

// ── 나이스 엑셀 (#111) ───────────────────────────────────────
// 인식한 양식. 있으면 Step 2·3을 채워 두고 건너뛴다(이전으로 오면 잠겨 있다).
const detectedNeisForm = ref(null)
// 변환에서 뺀 행 {fileRow, issues}. 행 내용은 담지 않는다.
const neisExcluded = ref([])
// 같은 학생·같은 활동의 내용이 다른 행, 이름 있는 행(변환 결과)
const neisConflicts = ref([])
const neisNames = ref([])
// 통일 표기 활동 이름 → 파일의 원문 표기들. 기존 활동 매칭에서 '글자까지 같음'을 원문으로 본다.
const neisSpellings = ref({})

// ── Computed ──────────────────────────────────────────────────

const previewRows = computed(() => rawData.value.slice(0, 5))

// 열 지정의 문제(빠진 필수 열, 같은 열을 두 필드에 지정). 규칙은 roster.ts 하나가 정한다.
const columnProblems = computed(() => importColumnProblems(colMap.value, idMode.value, fileType.value))
const hasDuplicateCols = computed(() => columnProblems.value.reused.length > 0)

const canGoNext = computed(() => {
  if (step.value === 0) return true
  if (step.value === 1) return rawHeaders.value.length > 0
  if (step.value === 2) return fileType.value !== null
  if (step.value === 3) return columnProblems.value.missing.length === 0 && !hasDuplicateCols.value
  if (step.value === 4) {
    // 이름 없는 열에 '새로 만들기'(0)가 남아 있으면 넘어가지 않는다(옵션은 막혀 있지만 방어).
    if (activityMatchMap.value[''] === 0) return false
    // 기존 활동과 같은 이름을 '새로 만들기'로 두면 넘어가지 않는다(옵션은 막혀 있지만 방어). Rust도 거부한다.
    if (extractedActivities.value.some(n => activityMatchMap.value[n] === 0 && sameNameIdOf(n) !== null)) return false
    return importedActivityNames.value.length > 0
  }
  // 미리보기가 실패하면 가져올 수 없다. 그대로 넣으면 제외할 행이 빠지지 않아 적용이 거부되고,
  // 그 전에 만든 새 활동이 빈 채로 남는다.
  if (step.value === 5) return !previewLoading.value && !previewError.value
  return false
})

const extractedActivities = computed(() => {
  if (fileType.value === 'A') {
    const col = colMap.value.activityName
    if (col === null) return []
    const set = new Set()
    rawData.value.forEach(row => {
      const v = String(row[col] ?? '').trim()
      if (v) set.add(v)
    })
    return [...set]
  } else {
    // 매칭은 이름 단위다. 같은 이름의 머리글은 한 줄에서 함께 정한다(열 인덱스는
    // activityColIndices가 모두 가진다). 내용이 다른 중복은 loadPreview가 막는다.
    return [...new Set(bTypeActivityCols.value.map(c => c.name))]
  }
})

// B타입의 활동 열. 두 식별 방식의 식별 열을 모두 뺀다(roster.ts가 정한다).
const bTypeActivityCols = computed(() => importActivityColumns(rawHeaders.value, colMap.value, idMode.value))

// 가져올(제외하지 않은) 활동. Step 4 진행 판정·안내와 Step 6 요약이 함께 쓴다.
const importedActivityNames = computed(() =>
    extractedActivities.value.filter(n => activityMatchMap.value[n] !== SKIP_ACTIVITY))
const skippedActivityCount = computed(() =>
    extractedActivities.value.length - importedActivityNames.value.length)
// 표기만 다른 새 활동('자율·자치'·'자율ㆍ자치')은 하나로 만들어지므로 정규화한 이름으로 센다.
const newActivityCount = computed(() => new Set(
    importedActivityNames.value.filter(n => activityMatchMap.value[n] === 0).map(activityNameKey)).size)

const activityColIndices = computed(() => {
  if (fileType.value !== 'B') return []
  return bTypeActivityCols.value
})

const kindOf = item => classifyPreviewItem(item.existing_content, item.new_content)
const changedPreviewItems = computed(() => previewItems.value.filter(item => kindOf(item) === 'changed'))
const newPreviewItemsCount = computed(() => previewItems.value.filter(item => isAlwaysIncluded(kindOf(item))).length)
const unchangedCount = computed(() => previewItems.value.filter(item => kindOf(item) === 'same').length)

/** 제외 안내: '3행(학년 오류), 7행(이름 없음) 외 N행' */
const neisExcludedText = computed(() => formatExcluded(neisExcluded.value))
const excludedText = computed(() => formatExcluded(excludedRows.value))
const checkedChangedCount = computed(() =>
    changedPreviewItems.value.filter(item => checkedKeys.value.has(item.key)).length
)
const allChangedChecked = computed(() =>
    changedPreviewItems.value.length > 0 &&
    changedPreviewItems.value.every(item => checkedKeys.value.has(item.key))
)


const studentIdPreviewRows = computed(() =>
    studentIdPreview(rawData.value.slice(0, 5), colMap.value.studentId))

// ── 파일 처리 ─────────────────────────────────────────────────

// 파일 읽기·읽는 중 막기·오류 문구는 공용 경로가 맡는다(#113). 다음 단계로 가는 중이나
// 가져오는 중에 파일이 바뀌면 진행 중인 단계가 엉뚱한 표를 읽으므로 그때도 받지 않는다.
const {reading, dragging, onDragOver, onDragLeave, onDrop, onFileChange} = useSheetFile({
  isBusy: () => isNavigating.value || importing.value,
  onStart: (file) => {
    fileName.value = file.name
    parseError.value = ''
    rawHeaders.value = []
    rawData.value = []
    rawRowNumbers.value = []
    neisCellRows.value = null
    // 새 파일이면 Step 2 이후에 고른 것은 모두 앞 파일 기준이라 버린다.
    resetAfterFileStep()
  },
  onError: (message) => { parseError.value = message },
  onTable: ({rows, firstRow}) => {
      // 나이스 양식이면 B타입으로 바꾼 표, 아니면 빈 행을 뺀 표와 자동 인식한 열.
      const r = readImportTable(rows, firstRow)
      detectedNeisForm.value = r.neisForm
      neisExcluded.value = r.neisExcluded
      neisConflicts.value = r.neisConflicts
      neisNames.value = r.neisNames
      neisSpellings.value = r.neisSpellings
      if (!r.table) return // 가져올 행 없음 배너만 보인다('다음' 꺼짐)
      rawHeaders.value = r.table.headers
      rawData.value = r.table.rows
      rawRowNumbers.value = r.table.rowNumbers
      neisCellRows.value = r.table.cellRows
      if (r.neisForm) fileType.value = 'B'
      idMode.value = r.table.idMode
      colMap.value = r.table.cols
  },
})

// ── 네비게이션 ────────────────────────────────────────────────

async function goNext() {
  if (!canGoNext.value) return
  if (isNavigating.value) return
  isNavigating.value = true

  parseError.value = ''
  previewError.value = ''
  importError.value = ''

  try {
    // 나이스 엑셀: Step 2·3은 이미 채웠으니 활동 연결로 바로 간다.
    if (step.value === 1 && detectedNeisForm.value) {
      await loadDbActivities()
      if (importError.value) {
        parseError.value = importError.value
        return
      }
      initActivityMatchMap()
      step.value = 4
      return
    }
    if (step.value === 3) {
      await loadDbActivities()
      if (importError.value) return
      initActivityMatchMap()
    }
    if (step.value === 4) {
      await loadPreview()
    }
    step.value++
  } finally {
    isNavigating.value = false
  }
}

function goPrev() {
  if (step.value > 0) step.value--
}

async function loadDbActivities() {
  try {
    await activityStore.fetchActivities()
    dbActivities.value = activityStore.activities.map(a => ({id: a.id, name: a.name}))
  } catch (e) {
    importError.value = '활동 목록 로드 실패: ' + String(e)
  }
}

// 이 열의 이름(나이스 양식이면 원문 표기까지)과 글자까지 같은 기존 활동. 있으면 '새로 만들기'를 막는다 —
// 같은 이름으로 새로 만들면 기존 활동의 기록을 비교 없이 덮어썼다(2026-12-27 재감사).
function sameNameIdOf(actName) {
  if (actName === '') return null
  const spellings = detectedNeisForm.value ? (neisSpellings.value[actName] ?? []) : []
  return sameNameActivityId([actName, ...spellings], dbActivities.value)
}

function initActivityMatchMap() {
  // 이전 단계로 갔다 돌아와도 Step 4에서 고른 값은 유지한다. 새 파일을 넣으면
  // resetAfterFileStep이 비우므로 여기 남는 것은 같은 파일에서 고른 값뿐이다.
  // 활동 목록을 다시 읽었으니 고른 활동이 아직 있을 때만 쓴다.
  const prevMap = activityMatchMap.value
  const map = {}
  for (const actName of extractedActivities.value) {
    const chosen = prevMap[actName]
    // 이름 없는 열은 새로 만들 수 없다 — 이전 값 0은 버리고 '가져오지 않음'으로 둔다.
    if (actName === '' && (chosen === undefined || chosen === 0)) {
      map[actName] = SKIP_ACTIVITY
      continue
    }
    // 이전 선택이 '새로 만들기'여도 그사이 같은 이름의 활동이 생겼으면 버리고 아래에서 다시 정한다.
    if ((chosen === 0 && sameNameIdOf(actName) === null) || chosen === SKIP_ACTIVITY
        || (chosen !== undefined && chosen !== 0 && dbActivities.value.some(a => a.id === chosen))) {
      map[actName] = chosen
      continue
    }
    // 글자까지 같은 활동 → 없으면 표기만 다른 활동이 하나일 때 → 아니면 '새로 만들기'(notation.ts).
    const spellings = detectedNeisForm.value ? (neisSpellings.value[actName] ?? [actName]) : [actName]
    // 자동 연결이 없을 때 같은 이름의 활동이 있으면 그 활동으로 둔다(기록이 실제로 가던 곳). Step 5에서
    // '변경' 비교로 보인다. 그것도 없으면 '새로 만들기'.
    map[actName] = matchActivity(spellings, dbActivities.value) ?? sameNameIdOf(actName) ?? 0
  }
  activityMatchMap.value = map
}

// ── Diff 미리보기 로드 ────────────────────────────────────────

function toggleAllChanged() {
  const s = new Set(checkedKeys.value)
  if (allChangedChecked.value) {
    changedPreviewItems.value.forEach(item => s.delete(item.key))
  } else {
    changedPreviewItems.value.forEach(item => s.add(item.key))
  }
  checkedKeys.value = s
}

function toggleItem(key) {
  const s = new Set(checkedKeys.value)
  if (s.has(key)) s.delete(key)
  else s.add(key)
  checkedKeys.value = s
}

async function loadPreview() {
  previewLoading.value = true
  previewError.value = ''
  previewItems.value = []
  checkedKeys.value = new Set()
  pendingRecords.value = []
  pendingNames.value = []
  excludedRows.value = []

  try {
    const collected = collectImportRecords({
      fileType: fileType.value,
      table: {rows: rawData.value, rowNumbers: rawRowNumbers.value, cellRows: neisCellRows.value},
      cols: colMap.value,
      idMode: idMode.value,
      activityCols: activityColIndices.value,
      matchMap: activityMatchMap.value,
      skipActivity: SKIP_ACTIVITY,
      keepEmptyContent: !!detectedNeisForm.value,
      neisNames: detectedNeisForm.value ? neisNames.value : null,
      activityNames: Object.fromEntries(dbActivities.value.map(a => [a.id, a.name])),
    })

    // 같은 학생·같은 활동의 내용이 다르면 어느 쪽이 정본인지 알 수 없다. 활동을 만들기 전에 막는다.
    const conflicts = [
      ...activeNeisConflicts(neisConflicts.value, activityMatchMap.value, SKIP_ACTIVITY),
      ...collected.conflicts,
    ]
    if (conflicts.length > 0) {
      previewError.value = rejectedMessage(formatDuplicates(conflicts, 'record'))
      return
    }

    const toInput = r => ({
      grade: r.grade, class_num: r.class_num, number: r.number, name: r.name,
      activity_id: r.activity_id, activity_name: r.activity_name, content: r.content, rows: r.rows,
    })
    const result = await recordStore.previewImportRecords(collected.records.map(toInput), collected.names)

    // 새 학생인데 파일 어디에도 이름이 없는 학생은 그 학생의 기록을 모두 뺀다(학생 단위).
    const excludedStudents = new Set(result.excluded.map(e => `${e.grade}-${e.class_num}-${e.number}`))
    pendingRecords.value = collected.records
        .filter(r => !excludedStudents.has(`${r.grade}-${r.class_num}-${r.number}`))
    pendingNames.value = collected.names
    excludedRows.value = [
      ...neisExcluded.value,
      ...collected.excluded,
      ...studentExclusionsToRows(result.excluded),
    ]

    // Rust 항목은 보낸 순서 그대로, 제외되지 않은 기록 하나당 하나다. 보낸 기록의 key를 붙인다.
    const allItems = result.items.map(item => ({
      ...item,
      key: collected.records[item.input_index].previewKey,
    }))

    previewItems.value = allItems

    const initChecked = new Set()
    for (const item of allItems) {
      if (kindOf(item) === 'changed') initChecked.add(item.key)
    }
    checkedKeys.value = initChecked

  } catch (e) {
    previewError.value = describePreviewError(e)
  } finally {
    previewLoading.value = false
  }
}

// ── 가져오기 실행 ─────────────────────────────────────────────

async function doImport() {
  importing.value = true
  importError.value = ''
  importResult.value = null
  refreshWarning.value = ''

  try {
    // 미리보기를 마친 기록만 가져온다. 실패한 상태로는 Step 5에서 넘어오지 못하지만 방어한다.
    if (previewError.value) {
      importError.value = '변경사항 확인이 끝나지 않아 가져올 수 없습니다. 이전 단계에서 오류를 확인해주세요.'
      return
    }

    // 넣을 기록을 먼저 고른다. Rust는 보낸 기록의 새 활동만 만들므로, 제외된 행이나 동일 항목만 있는
    // 활동은 만들어지지 않는다.
    const included = []
    for (const pending of pendingRecords.value) {
      const previewItem = previewItems.value.find(p => p.key === pending.previewKey)
      if (!previewItem) {
        importError.value = `미리보기에 없는 기록이 있어 가져올 수 없습니다: ${pending.grade}학년 ${pending.class_num}반 ${pending.number}번 · ${pending.activity_name}`
        return
      }
      const kind = kindOf(previewItem)
      if (isAlwaysIncluded(kind) || (kind === 'changed' && checkedKeys.value.has(pending.previewKey))) {
        included.push(pending)
      }
    }

    if (included.length === 0) {
      importError.value = '가져올 데이터가 없습니다.'
      return
    }

    const records = included.map(pending => ({
      grade: pending.grade,
      class_num: pending.class_num,
      number: pending.number,
      name: pending.name,
      // 새 활동은 id 0 + 이름 그대로 보낸다. Rust가 같은 트랜잭션 안에서 만들어, 저장이 실패하면 함께 되돌린다.
      activity_id: pending.activity_id,
      activity_name: pending.activity_name,
      content: pending.content,
      rows: pending.rows,
    }))
    importResult.value = await recordStore.bulkImportRecords(records, pendingNames.value)
    // 새 활동이 생겼을 수 있으니 활동 목록을 다시 읽는다. 실패해도 가져오기는 끝났다 — 결과 화면에 경고로 알린다.
    try {
      await activityStore.fetchActivities()
    } catch (e) {
      refreshWarning.value = `가져오기는 끝났지만 활동 목록을 다시 읽지 못했습니다. 화면을 다시 열어 주세요. ${String(e)}`
    }
    step.value = 7
  } catch (e) {
    importError.value = '가져오기 실패: ' + String(e)
  } finally {
    importing.value = false
  }
}

// ── 예시 파일 다운로드 ─────────────────────────────────────────

async function downloadSampleA() {
  try {
    const filePath = await save({
      title: 'A타입 예시 파일 저장',
      defaultPath: '예시_A타입.xlsx',
      filters: [{name: 'Excel 파일', extensions: ['xlsx']}],
    })
    if (!filePath) return
    const headers = ['학년', '반', '번호', '이름', '활동명', '활동내용']
    const workbook = new Workbook()
    const worksheet = workbook.addWorksheet('예시')
    worksheet.addRow(headers)
    for (const row of SAMPLE_A_ROWS) {
      worksheet.addRow(headers.map(h => row[h]))
    }
    const buffer = await workbook.xlsx.writeBuffer()
    const data = bufferToBase64(buffer)
    await fileStore.writeBytesFile(filePath, data)
  } catch (e) {
    parseError.value = `파일 저장 실패: ${e}`
  }
}

async function downloadSampleB() {
  try {
    const filePath = await save({
      title: 'B타입 예시 파일 저장',
      defaultPath: '예시_B타입.xlsx',
      filters: [{name: 'Excel 파일', extensions: ['xlsx']}],
    })
    if (!filePath) return
    const workbook = new Workbook()
    const worksheet = workbook.addWorksheet('예시')
    worksheet.addRow(SAMPLE_B_COLS)
    for (const row of SAMPLE_B_ROWS) {
      worksheet.addRow(SAMPLE_B_COLS.map(c => row[c]))
    }
    const buffer = await workbook.xlsx.writeBuffer()
    const data = bufferToBase64(buffer)
    await fileStore.writeBytesFile(filePath, data)
  } catch (e) {
    parseError.value = `파일 저장 실패: ${e}`
  }
}

function resetWizard() {
  step.value = 1
  fileName.value = ''
  parseError.value = ''
  rawHeaders.value = []
  rawData.value = []
  rawRowNumbers.value = []
  neisCellRows.value = null
  importing.value = false
  isNavigating.value = false
  resetAfterFileStep()
}

/** Step 2 이후에 고르거나 계산한 것을 모두 버린다. 새 파일을 넣을 때와 처음부터 다시 할 때 쓴다. */
function resetAfterFileStep() {
  fileType.value = null
  idMode.value = 'fields'
  colMap.value = {
    grade: null,
    classNum: null,
    number: null,
    name: null,
    activityName: null,
    activityContent: null,
    studentId: null
  }
  activityMatchMap.value = {}
  dbActivities.value = []
  importResult.value = null
  refreshWarning.value = ''
  importError.value = ''
  previewLoading.value = false
  previewError.value = ''
  previewItems.value = []
  checkedKeys.value = new Set()
  diffViewMode.value = 'raw'
  pendingRecords.value = []
  pendingNames.value = []
  excludedRows.value = []
  detectedNeisForm.value = null
  neisExcluded.value = []
  neisConflicts.value = []
  neisNames.value = []
}
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">

    <!-- 툴바 -->
    <div class="page-hdr">
      <div class="flex flex-col min-w-0">
        <h2 class="page-title">데이터 가져오기(Import)</h2>
        <p class="page-desc">다양한 형식의 학교생활기록부 기재 문장을 본 프로그램으로 가져옵니다.</p>
      </div>
    </div>

    <WizardLayout
        :stepCount="7"
        :firstStep="0"
        :currentStep="step"
        :canGoNext="canGoNext"
        :isNavigating="isNavigating"
        :busy="isNavigating || importing || reading"
        :showFooter="!importResult"
        @prev="goPrev"
        @next="goNext"
    >

      <!-- Step 0: 가져올 수 있는 파일 안내 -->
      <div v-if="step === 0">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 0. 가져올 수 있는 파일 안내</h3>
          <p class="text-base text-ink-4 m-0 mb-6">가져올 수 있는 파일은 나이스에서 다운로드 받은 엑셀, 그리고 A타입·B타입 엑셀 파일입니다.</p>

          <!-- 나이스 엑셀: 양식 목록은 data/neisExcelForms.ts가 정본이다 -->
          <NeisFileCard :screens="['recordImport']" class="mb-4">
            나이스에서 다운로드 받은 엑셀 파일을 선택하면 양식을 인식하고 열 단위(B타입)로 바꿔 가져옵니다.
          </NeisFileCard>

          <div class="grid gap-4 grid-duo-card break-keep">
            <!-- A 타입 (예시용, 클릭 불가) -->
            <div class="border border-line rounded-card p-5 cursor-default">
              <div class="flex items-center gap-3 mb-3">
                <!-- badge: 파일 형식 타입 뱃지 --><span class="badge">A 타입</span>
                <span class="text-base font-semibold text-ink">행 단위 활동 형식</span>
              </div>
              <p class="text-base text-ink-5 m-0 mb-3 leading-relaxed">한 행에 학생 1명의 활동 1개를 기재합니다.<br>학생 1명의 활동은 여러 행에 걸쳐 기록됩니다(학생 1명 = 여러 행).</p>
              <div class="overflow-x-auto border border-line rounded-chip [&_tr:last-child_td]:border-b-0">
                <!-- table cell preview: 형식 미리보기 --><table class="border-collapse w-full text-base">
                  <thead><tr>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학년</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">반</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">번호</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">이름</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">활동명</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">활동내용</th>
                  </tr></thead>
                  <tbody>
                  <tr><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">현장체험학습</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">지역 기관을 탐방...</td></tr>
                  <tr><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학급자치회</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">회의에 적극 참여...</td></tr>
                  <tr><td class="py-1 px-2 text-ink-3 whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">2</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">학생B</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">체육대회</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">다양한 종목에 참여...</td></tr>
                  </tbody>
                </table>
              </div>
              <button type="button" class="btn-secondary mt-4" @click.stop="downloadSampleA">
                <Download :size="13"/>
                A타입 예시 다운로드
              </button>
            </div>

            <!-- B 타입 (예시용, 클릭 불가) -->
            <div class="border border-line rounded-card p-5 cursor-default">
              <div class="flex items-center gap-3 mb-3">
                <!-- badge: 파일 형식 타입 뱃지 --><span class="badge">B 타입</span>
                <span class="text-base font-semibold text-ink">열 단위 활동 형식</span>
              </div>
              <p class="text-base text-ink-5 m-0 mb-3 leading-relaxed">활동이 열(헤더)로 구분된 형식입니다.<br>학생 1명의 모든 활동이 한 행에 기록됩니다(학생 1명 = 1행).</p>
              <div class="overflow-x-auto border border-line rounded-chip [&_tr:last-child_td]:border-b-0">
                <!-- table cell preview: 형식 미리보기 --><table class="border-collapse w-full text-base">
                  <thead><tr>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학년</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">반</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">번호</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">이름</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">현장체험학습</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학급자치회</th>
                  </tr></thead>
                  <tbody>
                  <tr><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">지역 기관을...</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">회의에 적극...</td></tr>
                  <tr><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">2</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생B</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap"></td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap"></td></tr>
                  <tr><td class="py-1 px-2 text-ink-3 whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">5</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">학생E</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap"></td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">학급 행사 준비...</td></tr>
                  </tbody>
                </table>
              </div>
              <button type="button" class="btn-secondary mt-4" @click.stop="downloadSampleB">
                <Download :size="13"/>
                B타입 예시 다운로드
              </button>
            </div>
          </div>
      </div>

      <!-- Step 1: 파일 업로드 -->
      <div v-else-if="step === 1">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 1. 가져올 파일 선택</h3>
        <p class="text-base text-ink-4 m-0 mb-6">CSV 또는 XLSX 파일을 선택하거나 드래그하세요.</p>

        <input ref="fileInputRef" type="file" accept=".csv,.xlsx,.xls" class="hidden" tabindex="-1" aria-hidden="true" @change="onFileChange"/>

        <button
            type="button"
            class="w-full bg-transparent border rounded-card py-12 px-6 text-center cursor-pointer transition-[border-color,background-color] duration-200 flex flex-col items-center gap-2 disabled:cursor-not-allowed disabled:opacity-60"
            :disabled="isNavigating || importing || reading"
            :class="rawHeaders.length > 0 ? ['border-green-edge', 'border-solid'] : dragging ? ['border-dashed','border-blue'] : ['border-dashed','border-line-2','hover:border-blue']"
            @dragover="onDragOver"
            @dragleave="onDragLeave"
            @drop="onDrop"
            @click="fileInputRef.click()"
        >
          <FileSpreadsheet :size="40" class="text-ink-5"/>
          <span v-if="!fileName" class="text-base text-ink-5">파일을 여기에 드래그하거나 클릭하여 선택</span>
          <span v-else class="text-base font-semibold text-ink-2">{{ fileName }}</span>
          <span class="text-base text-ink-4">CSV, XLSX 지원</span>
        </button>

        <p v-if="parseError" role="alert" class="msg-error mt-3 mb-6">{{ parseError }}</p>

        <!-- 나이스 엑셀 인식 결과 -->
        <template v-if="detectedNeisForm">
          <template v-if="rawHeaders.length > 0">
            <div role="status" class="msg-success mt-3">
              나이스 '{{ detectedNeisForm.displayName }}' 양식이 자동 인식되었습니다.<template v-if="!parseError"> '다음'을 누르면 활동 매칭 단계로 넘어갑니다.</template>
            </div>
            <div v-if="neisExcludedText"
                 class="flex items-start gap-3 px-3 py-3 rounded-btn bg-amber/[8%] border border-amber-edge text-base text-amber leading-[1.5] mt-3">
              <AlertTriangle :size="16" class="shrink-0 mt-1"/>
              <div class="flex flex-col gap-1">
                <span>제외한 행: {{ neisExcludedText }}</span>
                <span>이 행들은 가져오지 않습니다.</span>
              </div>
            </div>
          </template>
          <div v-else role="alert"
               class="flex items-start gap-3 px-3 py-3 rounded-btn bg-amber/[8%] border border-amber-edge text-base text-amber leading-[1.5] mt-3">
            <AlertTriangle :size="16" class="shrink-0 mt-1"/>
            <div class="flex flex-col gap-1">
              <span class="font-semibold">나이스 '{{ detectedNeisForm.displayName }}' 양식으로 인식했지만 가져올 수 있는 행이 없습니다.</span>
              <span v-if="neisExcludedText">제외한 행: {{ neisExcludedText }}</span>
            </div>
          </div>
        </template>

        <div v-if="rawHeaders.length > 0">
          <div class="mb-3 pb-3 border-b border-line"></div>
          <p class="text-base text-ink-5 m-0 mb-3">미리보기 (첫 {{ Math.min(rawData.length, 5) }}행)</p>
          <div class="overflow-x-auto border border-line rounded-btn">
            <!-- table cell preview: 원본 파일 미리보기 --><table class="border-collapse min-w-full text-base">
              <thead><tr>
                <th v-for="(h, i) in rawHeaders" :key="i" class="py-2 px-3 bg-surface text-ink-5 font-semibold text-left whitespace-nowrap border-b border-line">{{ h }}</th>
              </tr></thead>
              <tbody>
              <!-- 파일에서 읽은 줄을 훑는 표다. 행 단위 hover를 준다. -->
              <tr v-for="(row, i) in previewRows" :key="i" class="row-hover">
                <td v-for="(cell, j) in row" :key="j" class="py-1.5 px-3 text-ink-2 border-b border-line-soft whitespace-nowrap max-w-[200px] overflow-hidden text-ellipsis">{{ cell }}</td>
              </tr>
              </tbody>
            </table>
          </div>
        </div>
      </div>

      <!-- Step 2: 양식 선택 -->
      <div v-else-if="step === 2">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 2. 엑셀 파일 양식 선택</h3>
        <p class="text-base text-ink-4 m-0 mb-6">가져올 엑셀 파일 양식에 맞는 타입을 선택하세요. 잘못된 타입을 선택하면 데이터 오류 또는 항목 누락이 발생할 수 있습니다.</p>

        <div role="radiogroup" aria-label="가져올 파일 형식" class="grid gap-4 grid-duo-card break-keep">
          <!-- A 타입 -->
          <UiChoiceCard v-model="fileType" value="A" name="import-type" :disabled="!!detectedNeisForm">
            <span class="flex items-center gap-3 mb-3">
              <!-- badge: 파일 형식 타입 뱃지 --><span class="badge">A 타입</span>
              <span class="text-base font-semibold text-ink">행 단위 활동 형식</span>
            </span>
            <span class="block text-base text-ink-5 mb-3 leading-relaxed">한 행에 학생 1명의 활동 1개를 기재합니다.<br>학생 1명의 활동은 여러 행에 걸쳐 기록됩니다(학생 1명 = 여러 행).</span>
            <template #extra>
              <div class="overflow-x-auto border border-line rounded-chip [&_tr:last-child_td]:border-b-0">
                <!-- table cell preview: 형식 미리보기 --><table class="border-collapse w-full text-base">
                  <thead><tr>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학년</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">반</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">번호</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">이름</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">활동명</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">활동내용</th>
                  </tr></thead>
                  <tbody>
                  <tr><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">현장체험학습</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">지역 기관을 탐방...</td></tr>
                  <tr><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학급자치회</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">회의에 적극 참여...</td></tr>
                  <tr><td class="py-1 px-2 text-ink-3 whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">2</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">학생B</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">체육대회</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">다양한 종목에 참여...</td></tr>
                  </tbody>
                </table>
              </div>
            </template>
          </UiChoiceCard>

          <!-- B 타입 -->
          <UiChoiceCard v-model="fileType" value="B" name="import-type">
            <span class="flex items-center gap-3 mb-3">
              <!-- badge: 파일 형식 타입 뱃지 --><span class="badge">B 타입</span>
              <span class="text-base font-semibold text-ink">열 단위 활동 형식</span>
            </span>
            <span class="block text-base text-ink-5 mb-3 leading-relaxed">활동이 열(헤더)로 구분된 형식입니다.<br>학생 1명의 모든 활동이 한 행에 기록됩니다(학생 1명 = 1행).</span>
            <template #extra>
              <div class="overflow-x-auto border border-line rounded-chip [&_tr:last-child_td]:border-b-0">
                <!-- table cell preview: 형식 미리보기 --><table class="border-collapse w-full text-base">
                  <thead><tr>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학년</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">반</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">번호</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">이름</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">현장체험학습</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학급자치회</th>
                  </tr></thead>
                  <tbody>
                  <tr><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">지역 기관을...</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">회의에 적극...</td></tr>
                  <tr><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">2</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생B</td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap"></td><td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap"></td></tr>
                  <tr><td class="py-1 px-2 text-ink-3 whitespace-nowrap">3</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">1</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">5</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">학생E</td><td class="py-1 px-2 text-ink-3 whitespace-nowrap"></td><td class="py-1 px-2 text-ink-3 whitespace-nowrap">학급 행사 준비...</td></tr>
                  </tbody>
                </table>
              </div>
            </template>
          </UiChoiceCard>
        </div>
      </div>

      <!-- Step 3: 열 매핑 -->
      <div v-else-if="step === 3">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 3. 열 매핑</h3>
        <p class="text-base text-ink-4 m-0 mb-6">엑셀 파일의 각 열을 올바르게 연결하세요. <span class="text-red ml-0.5">*</span> 는 필수입니다.</p>

        <!-- 학생 식별 방식 토글 -->
        <div class="flex items-center gap-4 mb-6">
          <span class="text-base text-ink-2 whitespace-nowrap">학생 식별 방식</span>
          <UiSegmented
              v-model="idMode"
              :disabled="!!detectedNeisForm"
              name="import-id-mode"
              label="학생 식별 방식"
              :options="[{ value: 'fields', label: '학년 · 반 · 번호' }, { value: 'studentId', label: '학번' }]"
          />
        </div>

        <div class="flex flex-col gap-3">
          <!-- 학번 모드: 단일 열 선택 + 파싱 미리보기 -->
          <template v-if="idMode === 'studentId'">
            <div class="grid grid-cols-[160px_1fr] items-center gap-4">
              <label for="import-col-studentId" class="text-base text-ink-2">학번 <span class="text-red ml-0.5">*</span></label>
              <select id="import-col-studentId" class="ui-input cursor-pointer" v-model="colMap['studentId']">
                <option :value="null">— 선택 안 함 —</option>
                <option v-for="(h, i) in rawHeaders" :key="i" :value="i">{{ h }}</option>
              </select>
            </div>
            <div v-if="colMap['studentId'] !== null" class="mt-1 py-3 px-4 bg-surface border border-line rounded-btn">
              <p class="text-base text-ink-5 m-0 mb-3">파싱 미리보기 (ABCC·4자리, ABBCC·5자리, ABBCCC·6자리 / A=학년, B=반, C=번호)</p>
              <!-- table cell preview: 학번 파싱 미리보기 --><table class="border-collapse w-auto text-base sid-preview-table">
                <thead><tr>
                  <th class="py-2 px-3 bg-base text-ink-3 font-medium text-left whitespace-nowrap border-b border-line">학번 원본</th>
                  <th class="py-2 px-3 bg-base text-ink-3 font-medium text-left whitespace-nowrap border-b border-line">학년</th>
                  <th class="py-2 px-3 bg-base text-ink-3 font-medium text-left whitespace-nowrap border-b border-line">반</th>
                  <th class="py-2 px-3 bg-base text-ink-3 font-medium text-left whitespace-nowrap border-b border-line">번호</th>
                </tr></thead>
                <tbody>
                <tr v-for="(r, i) in studentIdPreviewRows" :key="i" :class="{ 'sid-row-error': r.error }">
                  <td class="py-1.5 px-3 text-ink-2 border-b border-line-soft whitespace-nowrap">{{ r.raw }}</td>
                  <td class="py-1.5 px-3 text-ink-2 border-b border-line-soft whitespace-nowrap">{{ r.grade }}</td>
                  <td class="py-1.5 px-3 text-ink-2 border-b border-line-soft whitespace-nowrap">{{ r.classNum }}</td>
                  <td class="py-1.5 px-3 text-ink-2 border-b border-line-soft whitespace-nowrap">{{ r.number }}</td>
                </tr>
                </tbody>
              </table>
            </div>
          </template>
          <!-- 필드 직접 지정 모드 -->
          <template v-else>
            <div v-for="field in ['grade','classNum','number']" :key="field" class="grid grid-cols-[160px_1fr] items-center gap-4">
              <label :for="`import-col-${field}`" class="text-base text-ink-2">{{ FIELD_LABELS_A[field] }} <span class="text-red ml-0.5">*</span></label>
              <select :id="`import-col-${field}`" class="ui-input cursor-pointer" v-model="colMap[field]" :disabled="!!detectedNeisForm">
                <option :value="null">— 선택 안 함 —</option>
                <option v-for="(h, i) in rawHeaders" :key="i" :value="i">{{ h }}</option>
              </select>
            </div>
          </template>

          <!-- 이름 (공통, 선택) -->
          <div class="grid grid-cols-[160px_1fr] items-center gap-4">
            <label for="import-col-name" class="text-base text-ink-2">이름 (선택)</label>
            <select id="import-col-name" class="ui-input cursor-pointer" v-model="colMap['name']" :disabled="!!detectedNeisForm">
              <option :value="null">— 선택 안 함 —</option>
              <option v-for="(h, i) in rawHeaders" :key="i" :value="i">{{ h }}</option>
            </select>
          </div>

          <!-- A타입 활동 필드 -->
          <template v-if="fileType === 'A'">
            <div v-for="field in ['activityName','activityContent']" :key="field" class="grid grid-cols-[160px_1fr] items-center gap-4">
              <label :for="`import-col-${field}`" class="text-base text-ink-2">{{ FIELD_LABELS_A[field] }} <span class="text-red ml-0.5">*</span></label>
              <select :id="`import-col-${field}`" class="ui-input cursor-pointer" v-model="colMap[field]">
                <option :value="null">— 선택 안 함 —</option>
                <option v-for="(h, i) in rawHeaders" :key="i" :value="i">{{ h }}</option>
              </select>
            </div>
          </template>
          <!-- B타입 활동 열 자동 표시 -->
          <template v-else>
            <div class="grid grid-cols-[160px_1fr] items-center gap-4">
              <span class="text-base text-ink-2">활동 열 (자동)</span>
              <div class="flex flex-wrap gap-1.5 items-center min-h-9">
                <span v-if="extractedActivities.length === 0" class="text-base text-ink-5">학생 정보 열을 선택하면 나머지가 활동 열로 지정됩니다.</span>
                <span v-for="n in extractedActivities" :key="n"
                      class="badge">{{ activityLabel(n) }}</span><!-- badge: 활동 열 칩 -->
              </div>
            </div>
          </template>

          <p v-if="hasDuplicateCols" role="alert" class="text-base text-red m-0 mt-2">동일한 열을 여러 필드에 지정할 수 없습니다. 각 필드에 서로 다른 열을 선택해 주세요.</p>
          <p v-if="importError" role="alert" class="text-base text-red m-0 mt-2">{{ importError }}</p>
        </div>
      </div>

      <!-- Step 4: 활동 매칭 -->
      <div v-else-if="step === 4">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 4. 활동 매칭</h3>
        <p class="text-base text-ink-4 m-0 mb-6">파일의 활동명을 기존 활동에 연결하거나 새로 만드세요. 이름이 일치하면 자동 매칭됩니다. 가져오지 않을 열은 '가져오지 않음'을 선택하세요.</p>

        <p v-if="extractedActivities.length === 0" class="text-base text-ink-5 m-0">파일에서 활동을 찾을 수 없습니다. 이전 단계로 돌아가 열 매핑을 확인하세요.</p>

        <div v-else class="flex flex-col border border-line rounded-btn overflow-hidden">
          <div class="grid items-center gap-3 py-3 px-4 bg-surface text-base font-medium text-ink-3 bg-base border-b border-line grid-mapper">
            <span>파일의 활동명</span>
            <span></span>
            <span>연결할 활동</span>
          </div>
          <!-- 줄마다 연결할 활동을 고르는 목록이라, 어느 줄을 건드리는 중인지 짚여야 한다. -->
          <div v-for="actName in extractedActivities" :key="actName"
               class="grid items-center gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-mapper transition-colors hover:bg-glass-hover">
            <span class="text-base"
                  :class="activityMatchMap[actName] === SKIP_ACTIVITY ? 'text-ink-5 line-through' : 'text-ink-2'">{{ activityLabel(actName) }}</span>
            <span class="text-base text-ink-5 text-center">→</span>
            <select class="ui-input w-full cursor-pointer"
                    v-model="activityMatchMap[actName]"
                    :aria-label="`${activityLabel(actName)} — 연결할 활동`">
              <option :value="0" :disabled="actName === '' || sameNameIdOf(actName) !== null">
                ＋ 새로 만들기{{ actName !== '' && sameNameIdOf(actName) !== null ? ' (같은 이름의 활동이 있음)' : '' }}
              </option>
              <option v-for="a in dbActivities" :key="a.id" :value="a.id">{{ a.name }}</option>
              <option disabled>──────────</option>
              <option :value="SKIP_ACTIVITY">가져오지 않음</option>
            </select>
          </div>
        </div>

        <p v-if="extractedActivities.length > 0 && importedActivityNames.length === 0"
           class="text-base text-ink-5 m-0 mt-3">가져올 활동이 없습니다. 하나 이상 연결하거나 새로 만드세요.</p>
      </div>

      <!-- Step 5: 변경사항 확인 -->
      <div v-else-if="step === 5">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 5. 변경사항 확인</h3>
        <p class="text-base text-ink-4 m-0 mb-6">기존 데이터와 비교하여 변경될 항목을 확인하고 업데이트할 항목을 선택하세요.</p>

        <div v-if="previewLoading" class="py-12 text-center text-ink-5 text-base">기존 데이터와 비교 중...</div>
        <p v-if="previewError" role="alert" class="msg-error mt-3 mb-6">
          {{ previewError }}<br>
          <span class="text-base text-ink-5">이전 단계로 돌아가 확인하거나, 파일을 고친 뒤 다시 시도해주세요.</span><!-- caption: 오류 안내 서브노트 -->
        </p>

        <template v-if="!previewLoading && !previewError">
          <!-- 통계 바 -->
          <div class="flex gap-3 mb-5 flex-wrap">
            <!-- badge: 변경 통계 뱃지 --><span class="badge badge--amber tabular-nums">변경 {{ changedPreviewItems.length }}건</span>
            <!-- badge: 신규 통계 뱃지 --><span class="badge badge--green tabular-nums">신규 {{ newPreviewItemsCount }}건</span>
            <!-- badge: 동일 통계 뱃지 --><span class="badge tabular-nums">동일 {{ unchangedCount }}건</span>
          </div>

          <!-- 가져오지 않는 행 안내 (조용히 사라지면 안 된다): 파일 행 번호 + 사유 -->
          <div v-if="excludedText"
               class="flex items-start gap-3 px-3 py-3 rounded-btn bg-amber/[8%] border border-amber-edge text-base text-amber leading-[1.5] mb-3">
            <AlertTriangle :size="16" class="shrink-0 mt-1"/>
            <span>제외한 행: {{ excludedText }}. 이 행들은 가져오지 않습니다.</span>
          </div>

          <!-- 변경 항목 없음 -->
          <div v-if="changedPreviewItems.length === 0" class="py-10 text-center">
            <p class="text-base text-ink m-0 mb-2">변경되는 항목이 없습니다.</p>
            <p v-if="newPreviewItemsCount > 0" class="text-base text-ink-5 m-0 mt-1">신규 기록 {{ newPreviewItemsCount }}건이 자동으로 추가됩니다.</p>
            <p v-if="unchangedCount > 0" class="text-base text-ink-5 m-0 mt-1">{{ unchangedCount }}건은 기존과 동일하여 건너뜁니다.</p>
          </div>

          <!-- 변경 항목 목록 -->
          <template v-else>
            <div class="flex items-center justify-between mb-3 flex-wrap gap-3">
              <UiCheck
                  :model-value="allChangedChecked"
                  @update:model-value="toggleAllChanged"
              >
                전체 선택/해제
                <span class="text-ink-5 text-base tabular-nums">({{ checkedChangedCount }}/{{ changedPreviewItems.length }})</span>
              </UiCheck>
              <UiSegmented
                  v-model="diffViewMode"
                  name="import-diff-view"
                  label="보기 방식"
                  :options="[{ value: 'raw', label: '원문 보기' }, { value: 'diff', label: '변경사항 보기' }]"
              />
            </div>

            <div class="flex flex-col gap-3">
              <div
                  v-for="item in changedPreviewItems"
                  :key="item.key"
                  class="rounded-btn overflow-hidden transition-[opacity,border-color] duration-200 border"
                  :class="checkedKeys.has(item.key) ? 'border-amber-edge' : 'border-line'"
              >
                <div
                    class="flex items-center gap-3 py-3 px-3 border-b"
                    :class="checkedKeys.has(item.key) ? 'bg-amber/[0.05] border-amber-edge' : 'bg-surface border-line'"
                >
                  <UiCheck
                      class="shrink-0"
                      :model-value="checkedKeys.has(item.key)"
                      label="이 항목 업데이트"
                      @update:model-value="toggleItem(item.key)"
                  />
                  <span class="text-base text-ink-2 font-semibold">
                    {{ item.grade }}학년 {{ item.class_num }}반 {{ item.number }}번
                    <template v-if="item.student_name"> · {{ item.student_name }}</template>
                  </span>
                  <span class="text-ink-5 text-base">|</span>
                  <span class="text-base text-amber">{{ item.activity_name }}</span>
                </div>
                <div class="grid grid-cols-2">
                  <div class="py-3 px-3">
                    <div class="text-base font-semibold text-ink-5 mb-1.5">기존</div>
                    <div class="text-base text-ink-2 leading-relaxed whitespace-pre-wrap break-all">
                      <DiffView v-if="diffViewMode === 'diff'" :before="item.new_content" :after="item.existing_content"/>
                      <template v-else>{{ item.existing_content }}</template>
                    </div>
                  </div>
                  <div class="py-3 px-3 border-l border-line">
                    <div class="text-base font-semibold text-ink-5 mb-1.5">변경 후</div>
                    <div class="text-base text-ink-2 leading-relaxed whitespace-pre-wrap break-all">
                      <span v-if="item.new_content === ''" class="text-amber">(삭제됨 — 기존 내용이 지워집니다)</span>
                      <DiffView v-else-if="diffViewMode === 'diff'" :before="item.existing_content" :after="item.new_content"/>
                      <template v-else>{{ item.new_content }}</template>
                    </div>
                  </div>
                </div>
              </div>
            </div>

            <p v-if="newPreviewItemsCount > 0" class="text-base text-green mt-3">
              + 신규 기록 {{ newPreviewItemsCount }}건은 자동으로 추가됩니다.
            </p>
            <p v-if="unchangedCount > 0" class="text-base text-ink-5 mt-3">
              {{ unchangedCount }}건은 기존과 동일하여 건너뜁니다.
            </p>
          </template>
        </template>
      </div>

      <!-- Step 6: 실행 -->
      <div v-else-if="step === 6">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 6. 가져오기 실행</h3>

        <div v-if="!importResult">
          <div class="border border-line rounded-btn overflow-hidden mb-6">
            <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
              <span class="text-base text-ink-5">파일</span>
              <span class="text-base text-ink-2">{{ fileName }}</span>
            </div>
            <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
              <span class="text-base text-ink-5">양식</span>
              <span class="text-base text-ink-2">{{ fileType === 'A' ? 'A타입 — 행 단위 활동 형식' : 'B타입 — 열 단위 활동 형식' }}</span>
            </div>
            <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
              <span class="text-base text-ink-5">데이터 행</span>
              <span class="text-base text-ink-2">{{ rawData.length }}행</span>
            </div>
            <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
              <span class="text-base text-ink-5">가져올 활동</span>
              <span class="text-base text-ink-2">{{ importedActivityNames.length }}개</span>
            </div>
            <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
              <span class="text-base text-ink-5">생성할 활동</span>
              <span class="text-base text-ink-2">{{ newActivityCount }}개</span>
            </div>
            <div v-if="skippedActivityCount > 0" class="grid gap-3 py-3 px-4 grid-detail-140">
              <span class="text-base text-ink-5">가져오지 않음</span>
              <span class="text-base text-ink-2">{{ skippedActivityCount }}개</span>
            </div>
          </div>

          <p v-if="importError" role="alert" class="msg-error mt-3 mb-6">{{ importError }}</p>
        </div>
      </div>

      <!-- 완료 -->
      <div v-else-if="step === 7" class="flex flex-col items-center gap-4 py-12">
        <div class="text-[40px] text-green">✓</div>
        <p class="text-xl font-semibold text-ink m-0">가져오기 완료</p>
        <div class="flex gap-8">
          <div class="flex flex-col items-center gap-1">
            <span class="text-[28px] font-semibold text-ink">{{ importResult.students_created }}</span>
            <span class="text-base text-ink-5">학생 신규 생성</span>
          </div>
          <div class="flex flex-col items-center gap-1">
            <span class="text-[28px] font-semibold text-ink">{{ importResult.students_updated }}</span>
            <span class="text-base text-ink-5">학생 업데이트</span>
          </div>
          <div class="flex flex-col items-center gap-1">
            <span class="text-[28px] font-semibold text-ink">{{ importResult.records_saved }}</span>
            <span class="text-base text-ink-5">기록 저장</span>
          </div>
        </div>
        <div v-if="excludedText"
             class="flex items-start gap-3 px-3 py-3 rounded-btn bg-amber/[8%] border border-amber-edge text-base text-amber leading-[1.5]">
          <AlertTriangle :size="16" class="shrink-0 mt-1"/>
          <span>가져오지 않은 행: {{ excludedText }}</span>
        </div>
        <div v-if="refreshWarning" role="alert"
             class="flex items-start gap-3 px-3 py-3 rounded-btn bg-amber/[8%] border border-amber-edge text-base text-amber leading-[1.5]">
          <AlertTriangle :size="16" class="shrink-0 mt-1"/>
          <span>{{ refreshWarning }}</span>
        </div>
        <button type="button"
            class="btn-secondary mt-2"
            @click="resetWizard"
        >새로 가져오기</button>
      </div>

      <!-- Step 3 하단 파일 미리보기 -->
      <div v-if="step === 3 && rawHeaders.length > 0">
        <div class="mb-3 pb-3 border-b border-line"></div>
        <div class="border border-line rounded-btn overflow-hidden mt-8 mb-2">
          <button type="button"
                  class="w-full flex items-center justify-between h-control px-3 bg-surface border-none text-left cursor-pointer select-none hover:bg-glass-hover"
                  :aria-expanded="!previewCollapsed"
                  @click="previewCollapsed = !previewCollapsed">
            <span class="text-base text-ink-5">{{ fileName }} · {{ rawData.length }}행</span>
            <span class="text-base text-ink-5">{{ previewCollapsed ? '펼치기 ▾' : '접기 ▴' }}</span>
          </button>
          <div v-if="!previewCollapsed" class="overflow-x-auto border-t border-line">
            <table class="border-collapse min-w-full text-base">
              <thead><tr>
                <th v-for="h in rawHeaders" :key="h" class="py-2 px-3 bg-surface text-ink-5 font-semibold text-left whitespace-nowrap border-b border-line">{{ h }}</th>
              </tr></thead>
              <tbody>
              <tr v-for="(row, i) in previewRows" :key="i">
                <td v-for="(cell, j) in row" :key="j" class="py-1.5 px-3 text-ink-2 border-b border-line-soft whitespace-nowrap max-w-[200px] overflow-hidden text-ellipsis">{{ cell }}</td>
              </tr>
              </tbody>
            </table>
          </div>
        </div>
      </div>

      <!-- 마지막 단계: 하단 오른쪽 자리에 실행 단추 -->
      <template v-if="step === 6" #action>
        <button type="button" class="btn-primary" :disabled="importing" @click="doImport">
          <Loader2 v-if="importing" :size="16" class="animate-spin"/>
          <Download v-else :size="16"/>
          {{ importing ? '가져오는 중...' : '가져오기 실행' }}
        </button>
      </template>
    </WizardLayout>

  </div>
</template>

<style scoped>
/* 학번 오류 행 — 자식 td에 색 적용 */
.sid-row-error td {
  color: var(--c-red);
}
</style>
