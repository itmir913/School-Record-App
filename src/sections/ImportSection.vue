<script setup>
import {computed, ref} from 'vue'
import {save} from '@tauri-apps/plugin-dialog'
import {useActivityStore} from '../stores/activity.js'
import {useRecordStore} from '../stores/record.js'
import {useFileStore} from '../stores/file.js'
import {AlertTriangle, Download, FileSpreadsheet, Loader2} from '@lucide/vue'
import {RECORD_COL_ALIASES, STUDENT_COL_ALIASES} from '../data/columnAliases'
import {isValidIdentityPart, parseStudentId} from '../services/studentId'
import {detectColumns, isBlankRow, readSheet} from '../services/spreadsheet'
import WizardLayout from '../components/WizardLayout.vue'
import DiffView from '../components/DiffView.vue'
import UiCheck from '../components/ui/UiCheck.vue'
import UiChoiceCard from '../components/ui/UiChoiceCard.vue'
import UiSegmented from '../components/ui/UiSegmented.vue'
import {Workbook} from 'exceljs'
import {SAMPLE_A_ROWS, SAMPLE_B_COLS, SAMPLE_B_ROWS} from '../data/sampleImportData'
import {NEIS_EXCEL_FORMS} from '../data/neisExcelForms'
import {detectNeisForm, toTypeB} from '../services/neisImport'
import {classifyPreviewItem, isAlwaysIncluded} from '../services/importPreview'

// Step 0 안내에 그리는 나이스 양식(가져오기에서 인식하는 것만)
const NEIS_RECORD_FORMS = NEIS_EXCEL_FORMS.filter(f => f.detectableIn.includes('recordImport'))
const NEIS_SKIP_LABELS = {
  identityUnreadable: '학년·반·번호를 읽을 수 없는 행',
  activityNameEmpty: '활동 이름 칸이 빈 행',
  duplicateStudentActivity: '같은 학생·같은 활동이 두 번 이상 나온 행',
}
const SKIP_ROWS_SHOWN = 5

// ── 스토어 ────────────────────────────────────────────────────

const activityStore = useActivityStore()
const recordStore = useRecordStore()
const fileStore = useFileStore()

const COL_ALIASES = {...STUDENT_COL_ALIASES, ...RECORD_COL_ALIASES}

const FIELD_LABELS_A = {
  grade: '학년', classNum: '반', number: '번호',
  name: '이름 (선택)', activityName: '활동명', activityContent: '활동내용',
}
const FIELD_LABELS_B = {
  grade: '학년', classNum: '반', number: '번호', name: '이름 (선택)',
}
const REQUIRED_A = ['grade', 'classNum', 'number', 'activityName', 'activityContent']
const REQUIRED_B = ['grade', 'classNum', 'number']

// ── 상태 ──────────────────────────────────────────────────────

// 0 = 안내, 1 = 파일, 2 = 양식, 3 = 열 매핑, 4 = 활동 연결, 5 = 변경 확인, 6 = 실행, 7 = 완료
const step = ref(0)
const previewCollapsed = ref(false)
const idMode = ref('fields') // 'fields' | 'studentId'
const dragging = ref(false)
const fileName = ref('')
const parseError = ref('')
const fileInputRef = ref(null)

const rawHeaders = ref([])
const rawData = ref([])

const fileType = ref(null)

const colMap = ref({
  grade: null, classNum: null, number: null, name: null,
  activityName: null, activityContent: null, studentId: null,
})

const activityMatchMap = ref({})
const dbActivities = ref([])

const importing = ref(false)
const importResult = ref(null)
const importError = ref('')
const isNavigating = ref(false)
// 파일을 읽는 중. 이 동안 다른 파일은 받지 않는다(processFile).
const reading = ref(false)

// ── Diff 미리보기 상태 ────────────────────────────────────────
const previewLoading = ref(false)
const previewError = ref('')
const previewItems = ref([])
const checkedKeys = ref(new Set())
const diffViewMode = ref('raw')
const pendingRecords = ref([])
// 학번을 해석하지 못해 임포트에서 빠진 행 수. 0이 아니면 사용자에게 알린다.
const skippedRowCount = ref(0)

// ── 나이스 엑셀 (#111) ───────────────────────────────────────
// 인식한 양식. 있으면 Step 2·3을 채워 두고 건너뛴다(이전으로 오면 잠겨 있다).
const detectedNeisForm = ref(null)
// 변환에서 뺀 행 {row, reason}. 행 내용은 담지 않는다.
const neisSkipped = ref([])

// ── Computed ──────────────────────────────────────────────────

const previewRows = computed(() => rawData.value.slice(0, 5))

const hasDuplicateCols = computed(() => {
  const targetKeys = {
    fields: ['grade', 'classNum', 'number', 'name', 'activityName', 'activityContent'],
    studentId: ['studentId', 'name', 'activityName', 'activityContent']
  }
  const currentKeys = targetKeys[idMode.value] || []
  const vals = currentKeys
      .map(key => colMap.value[key])
      .filter(v => v !== null && v !== undefined && v !== '')
  return vals.length !== new Set(vals).size
})

const canGoNext = computed(() => {
  if (step.value === 0) return true
  if (step.value === 1) return rawHeaders.value.length > 0
  if (step.value === 2) return fileType.value !== null
  if (step.value === 3) {
    if (hasDuplicateCols.value) return false
    const m = colMap.value
    if (idMode.value === 'studentId') {
      if (m.studentId === null) return false
      if (fileType.value === 'A') return m.activityName !== null && m.activityContent !== null
      return true
    }
    const required = fileType.value === 'A' ? REQUIRED_A : REQUIRED_B
    return required.every(f => m[f] !== null)
  }
  if (step.value === 4) return extractedActivities.value.length > 0
  if (step.value === 5) return !previewLoading.value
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
    const m = colMap.value
    const identityCols = idMode.value === 'studentId'
        ? [m.studentId, m.name]
        : [m.grade, m.classNum, m.number, m.name]
    const mapped = new Set(identityCols.filter(v => v !== null))
    return rawHeaders.value.filter((_, i) => !mapped.has(i))
  }
})

const activityColIndices = computed(() => {
  if (fileType.value !== 'B') return []
  const m = colMap.value
  const identityCols = idMode.value === 'studentId'
      ? [m.studentId, m.name]
      : [m.grade, m.classNum, m.number, m.name]
  const mapped = new Set(identityCols.filter(v => v !== null))
  return rawHeaders.value
      .map((name, index) => ({name, index}))
      .filter(({index}) => !mapped.has(index))
})

const kindOf = item => classifyPreviewItem(item.existing_content, item.new_content)
const changedPreviewItems = computed(() => previewItems.value.filter(item => kindOf(item) === 'changed'))
const newPreviewItemsCount = computed(() => previewItems.value.filter(item => isAlwaysIncluded(kindOf(item))).length)
const unchangedCount = computed(() => previewItems.value.filter(item => kindOf(item) === 'same').length)

/** 뺀 행을 이유별 한 줄로: '라벨: 4행, 9행 … 외 N행' */
const neisSkipLines = computed(() => {
  const byReason = new Map()
  for (const s of neisSkipped.value) {
    if (!byReason.has(s.reason)) byReason.set(s.reason, [])
    byReason.get(s.reason).push(s.row)
  }
  return [...byReason].map(([reason, rows]) => {
    const shown = rows.slice(0, SKIP_ROWS_SHOWN).map(r => `${r}행`).join(', ')
    const more = rows.length > SKIP_ROWS_SHOWN ? ` 외 ${rows.length - SKIP_ROWS_SHOWN}행` : ''
    return `${NEIS_SKIP_LABELS[reason] ?? reason}: ${shown}${more}`
  })
})
const checkedChangedCount = computed(() =>
    changedPreviewItems.value.filter(item => checkedKeys.value.has(item.key)).length
)
const allChangedChecked = computed(() =>
    changedPreviewItems.value.length > 0 &&
    changedPreviewItems.value.every(item => checkedKeys.value.has(item.key))
)


const studentIdPreviewRows = computed(() => {
  const col = colMap.value.studentId
  if (col === null) return []
  return rawData.value.slice(0, 5).map(row => {
    const raw = row[col]
    const p = parseStudentId(raw)
    if (!p) return {raw, grade: '?', classNum: '?', number: '?', error: true}
    // 파싱은 됐지만 0이 섞인 경우('0101' → 학년 0)도 임포트에서 빠지므로 오류로 표시한다.
    const ok = [p.grade, p.classNum, p.number].every(isValidIdentityPart)
    return {raw, ...p, error: !ok}
  })
})

// ── 공통 헬퍼 ────────────────────────────────────────────────

function resolveIdentity(row) {
  const m = colMap.value
  let identity
  if (idMode.value === 'studentId') {
    const p = parseStudentId(row[m.studentId])
    if (!p) return null
    identity = {grade: p.grade, class_num: p.classNum, number: p.number}
  } else {
    identity = {
      grade: Number(row[m.grade]),
      class_num: Number(row[m.classNum]),
      number: Number(row[m.number]),
    }
  }
  // 두 경로 모두 1 이상의 정수만 허용한다. 학번 '0101'처럼 0이 나오는 경우,
  // 음수(백엔드 CHECK 제약), 소수(i64 역직렬화 실패)가 모두 여기서 걸린다.
  if (!Object.values(identity).every(isValidIdentityPart)) return null
  return identity
}

// ── 파일 처리 ─────────────────────────────────────────────────

function onDragOver(e) {
  e.preventDefault()
  dragging.value = true
}

function onDragLeave() {
  dragging.value = false
}

function onDrop(e) {
  e.preventDefault()
  dragging.value = false
  const file = e.dataTransfer.files[0]
  if (file) processFile(file)
}

function onFileChange(e) {
  const file = e.target.files[0]
  if (file) processFile(file)
  e.target.value = ''
}

function bufferToBase64(buffer) {
  const bytes = new Uint8Array(buffer)
  let binary = ''
  const chunk = 8192
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(binary)
}

function processFile(file) {
  // 다음 단계로 가는 중·가져오는 중·앞 파일을 읽는 중에는 새 파일을 받지 않는다.
  // 읽기는 비동기라, 받으면 앞 파일의 읽기가 뒤 파일보다 늦게 끝날 때(큰 파일 → 작은 파일)
  // 이름은 뒤 파일인데 나이스 인식·잠금은 앞 파일 것이 남는다(CDP 실측으로 재현).
  // 드롭은 단추의 disabled로 막히지 않으므로 여기서 막는다.
  if (isNavigating.value || importing.value || reading.value) return
  fileName.value = file.name
  parseError.value = ''
  rawHeaders.value = []
  rawData.value = []
  // 새 파일이면 Step 2 이후에 고른 것은 모두 앞 파일 기준이라 버린다.
  resetAfterFileStep()

  const ext = file.name.split('.').pop().toLowerCase()
  if (!['csv', 'xlsx', 'xls'].includes(ext)) {
    parseError.value = 'CSV(.csv) 또는 엑셀(.xlsx, .xls) 파일만 지원합니다.'
    return
  }
  if (ext === 'xls') {
    parseError.value = 'XLS 형식은 지원되지 않습니다. XLSX 형식으로 변환 후 다시 시도해주세요.'
    return
  }

  const reader = new FileReader()
  reading.value = true
  reader.onerror = () => {
    reading.value = false
    parseError.value = '파일을 읽을 수 없습니다. 파일 권한을 확인해주세요.'
  }
  reader.onload = async (ev) => {
    try {
      const {rows, firstRow} = await readSheet(ev.target.result, ext)
      if (rows.length < 2) {
        parseError.value = '데이터가 없습니다. 헤더 포함 최소 2행이 필요합니다.'
        return
      }
      // 1행을 한 번 들여다본다. 나이스 양식이면 B타입으로 바꿔 넣고, 아니면 기존 길.
      const form = detectNeisForm(rows[0], 'recordImport')
      if (form) {
        const t = toTypeB(form, rows[0], rows.slice(1), firstRow)
        detectedNeisForm.value = form
        neisSkipped.value = t.skipped
        if (t.rows.length === 0) return // 가져올 행 없음 배너만 보인다('다음' 꺼짐)
        rawHeaders.value = t.headers
        rawData.value = t.rows
        fileType.value = 'B'
        idMode.value = 'fields'
        colMap.value = {
          grade: 0, classNum: 1, number: 2, name: 3,
          activityName: null, activityContent: null, studentId: null,
        }
        return
      }
      rawHeaders.value = rows[0].map(h => String(h ?? '').trim())
      // 빈 행은 건너뛴다. 남기면 "학년·반·번호를 읽을 수 없는 행"으로 세어진다.
      rawData.value = rows.slice(1).filter(r => !isBlankRow(r))
      autoDetectColumns()
    } catch (err) {
      parseError.value = '파싱 오류: ' + err.message
    } finally {
      reading.value = false
    }
  }
  reader.readAsArrayBuffer(file)
}


function autoDetectColumns() {
  const map = detectColumns(rawHeaders.value, COL_ALIASES)
  colMap.value = map
  if (map.studentId !== null && map.grade === null && map.classNum === null && map.number === null) {
    idMode.value = 'studentId'
  } else {
    idMode.value = 'fields'
  }
}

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

function initActivityMatchMap() {
  // 이전 단계로 갔다 돌아와도 Step 4에서 고른 값은 유지한다. 새 파일을 넣으면
  // resetAfterFileStep이 비우므로 여기 남는 것은 같은 파일에서 고른 값뿐이다.
  // 활동 목록을 다시 읽었으니 고른 활동이 아직 있을 때만 쓴다.
  const prevMap = activityMatchMap.value
  const map = {}
  for (const actName of extractedActivities.value) {
    const chosen = prevMap[actName]
    if (chosen === 0 || (chosen !== undefined && dbActivities.value.some(a => a.id === chosen))) {
      map[actName] = chosen
      continue
    }
    const match = dbActivities.value.find(a => a.name === actName)
    map[actName] = match ? match.id : 0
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
  skippedRowCount.value = 0

  try {
    const m = colMap.value
    const existingActRecords = []
    const newActRawItems = []

    function buildPending(row, identity, actName, activity_id, content) {
      const name = m.name !== null ? (String(row[m.name] ?? '').trim() || null) : null
      const previewKey = activity_id > 0
          ? `${activity_id}-${identity.grade}-${identity.class_num}-${identity.number}`
          : `new-${actName}-${identity.grade}-${identity.class_num}-${identity.number}`
      return {
        grade: identity.grade,
        class_num: identity.class_num,
        number: identity.number,
        name,
        activity_id,
        activity_name: actName,
        content,
        previewKey
      }
    }

    if (fileType.value === 'A') {
      for (const row of rawData.value) {
        const identity = resolveIdentity(row)
        if (!identity) {
          skippedRowCount.value++
          continue
        }
        const actName = String(row[m.activityName] ?? '').trim()
        const content = String(row[m.activityContent] ?? '').trim()
        if (!actName || !content) continue
        const activity_id = activityMatchMap.value[actName]
        if (activity_id === undefined) continue
        const rec = buildPending(row, identity, actName, activity_id, content)
        if (activity_id > 0) existingActRecords.push(rec)
        else newActRawItems.push(rec)
      }
    } else {
      for (const row of rawData.value) {
        const identity = resolveIdentity(row)
        if (!identity) {
          skippedRowCount.value++
          continue
        }
        for (const {name: actName, index} of activityColIndices.value) {
          const content = String(row[index] ?? '').trim()
          // A·B타입 파일의 빈 칸은 "적지 않음"이라 건너뛴다. 나이스 엑셀의 빈 칸은 나이스의
          // 현재 상태라 그대로 넣는다(기존 내용이 지워진다 — Step 5에서 '삭제됨'으로 보인다).
          if (!content && !detectedNeisForm.value) continue
          const activity_id = activityMatchMap.value[actName]
          if (activity_id === undefined) continue
          const rec = buildPending(row, identity, actName, activity_id, content)
          if (activity_id > 0) existingActRecords.push(rec)
          else newActRawItems.push(rec)
        }
      }
    }

    pendingRecords.value = [...existingActRecords, ...newActRawItems]

    let backendItems = []
    if (existingActRecords.length > 0) {
      backendItems = await recordStore.previewImportRecords(
          existingActRecords.map(r => ({
            grade: r.grade, class_num: r.class_num, number: r.number,
            name: r.name, activity_id: r.activity_id, content: r.content,
          }))
      )
    }

    const allItems = [
      ...backendItems.map(item => ({
        key: `${item.activity_id}-${item.grade}-${item.class_num}-${item.number}`,
        grade: item.grade,
        class_num: item.class_num,
        number: item.number,
        student_name: item.student_name,
        activity_id: item.activity_id,
        activity_name: item.activity_name,
        new_content: item.new_content,
        existing_content: item.existing_content,
      })),
      ...newActRawItems.map(r => ({
        key: r.previewKey,
        grade: r.grade,
        class_num: r.class_num,
        number: r.number,
        student_name: r.name || `${r.grade}학년 ${r.class_num}반 ${r.number}번`,
        activity_id: r.activity_id,
        activity_name: r.activity_name,
        new_content: r.content,
        existing_content: '',
      })),
    ]

    previewItems.value = allItems

    const initChecked = new Set()
    for (const item of allItems) {
      if (kindOf(item) === 'changed') initChecked.add(item.key)
    }
    checkedKeys.value = initChecked

  } catch (e) {
    previewError.value = '미리보기 로드 실패: ' + String(e)
  } finally {
    previewLoading.value = false
  }
}

// ── 가져오기 실행 ─────────────────────────────────────────────

async function doImport() {
  importing.value = true
  importError.value = ''
  importResult.value = null

  try {
    const finalMap = {...activityMatchMap.value}
    const newNames = Object.entries(finalMap).filter(([, id]) => id === 0).map(([name]) => name)
    if (newNames.length > 0) {
      const nameToId = await activityStore.createActivitiesBatch(newNames)
      for (const [name, id] of Object.entries(nameToId)) {
        finalMap[name] = id
      }
    }

    const records = []
    for (const pending of pendingRecords.value) {
      const activity_id = pending.activity_id > 0
          ? pending.activity_id
          : finalMap[pending.activity_name]
      if (!activity_id) continue

      const previewItem = previewItems.value.find(p => p.key === pending.previewKey)

      // 미리보기가 실패해 항목이 없으면 그대로 넣는다(Step 5 오류 안내 문구와 같은 약속).
      let include = true
      if (previewItem) {
        const kind = kindOf(previewItem)
        include = isAlwaysIncluded(kind) || (kind === 'changed' && checkedKeys.value.has(pending.previewKey))
      }

      if (include) {
        records.push({
          grade: pending.grade,
          class_num: pending.class_num,
          number: pending.number,
          name: pending.name,
          activity_id,
          content: pending.content,
        })
      }
    }

    if (records.length === 0) {
      importError.value = '가져올 데이터가 없습니다.'
      return
    }

    importResult.value = await recordStore.bulkImportRecords(records)
    step.value++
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
  importError.value = ''
  previewLoading.value = false
  previewError.value = ''
  previewItems.value = []
  checkedKeys.value = new Set()
  diffViewMode.value = 'raw'
  pendingRecords.value = []
  skippedRowCount.value = 0
  detectedNeisForm.value = null
  neisSkipped.value = []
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
        :showFooter="!importResult"
        @prev="goPrev"
        @next="goNext"
    >

      <!-- Step 0: 가져올 수 있는 파일 안내 -->
      <div v-if="step === 0">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 0. 가져오기(Import) 가능한 파일 안내</h3>
          <p class="text-base text-ink-4 m-0 mb-6">가져올 수 있는 파일은 나이스에서 다운로드 받은 엑셀, 그리고 A타입·B타입 엑셀 파일입니다.</p>

          <!-- 나이스 엑셀: 양식 목록은 data/neisExcelForms.ts가 정본이다 -->
          <div class="border border-line rounded-card p-5 cursor-default mb-4">
            <div class="flex items-center gap-3 mb-3">
              <!-- badge: 파일 형식 뱃지 --><span class="badge">나이스</span>
              <span class="text-base font-semibold text-ink">나이스에서 다운로드 받은 엑셀</span>
            </div>
            <p class="text-base text-ink-5 m-0 mb-4 leading-relaxed">나이스에서 다운로드 받은 파일을 고치지 않고 그대로 넣으면 양식을 인식하고 열 단위(B타입)로 바꿔 가져옵니다.</p>
            <!-- grid-duo-card는 간격 16px(gap-4)을 전제로 2열 폭을 잡는다. 더 넓히면 1열로 내려간다. -->
            <ul class="list-disc list-outside p-0 m-0 grid gap-x-4 gap-y-3 grid-duo-card break-keep">
              <li v-for="f in NEIS_RECORD_FORMS" :key="f.id" class="ml-5 text-base text-ink-2">
                <span class="font-medium">{{ f.displayName }}</span>
                <span class="block text-ink-4">{{ f.neisMenuPath.join(' → ') }}</span>
              </li>
            </ul>
          </div>

          <div class="grid gap-4 grid-duo-card">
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
            <div v-if="neisSkipLines.length > 0"
                 class="flex items-start gap-3 px-3 py-3 rounded-btn bg-amber/[8%] border border-amber-edge text-base text-amber leading-[1.5] mt-3">
              <AlertTriangle :size="16" class="shrink-0 mt-1"/>
              <div class="flex flex-col gap-1">
                <span v-for="line in neisSkipLines" :key="line">{{ line }}</span>
                <span>이 행들은 가져오지 않습니다.</span>
              </div>
            </div>
          </template>
          <div v-else role="alert"
               class="flex items-start gap-3 px-3 py-3 rounded-btn bg-amber/[8%] border border-amber-edge text-base text-amber leading-[1.5] mt-3">
            <AlertTriangle :size="16" class="shrink-0 mt-1"/>
            <div class="flex flex-col gap-1">
              <span class="font-semibold">나이스 '{{ detectedNeisForm.displayName }}' 양식으로 인식했지만 가져올 수 있는 행이 없습니다.</span>
              <span v-for="line in neisSkipLines" :key="line">{{ line }}</span>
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

        <div role="radiogroup" aria-label="가져올 파일 형식" class="grid gap-4 grid-duo-card">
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
                      class="badge">{{ n }}</span><!-- badge: 활동 열 칩 -->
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
        <p class="text-base text-ink-4 m-0 mb-6">파일의 활동명을 기존 활동에 연결하거나 새로 만드세요. 이름이 일치하면 자동 매칭됩니다.</p>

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
            <span class="text-base text-ink-2">{{ actName }}</span>
            <span class="text-base text-ink-5 text-center">→</span>
            <select class="ui-input w-full cursor-pointer"
                    v-model="activityMatchMap[actName]"
                    :aria-label="`${actName} — 연결할 활동`">
              <option :value="0">＋ 새로 만들기</option>
              <option v-for="a in dbActivities" :key="a.id" :value="a.id">{{ a.name }}</option>
            </select>
          </div>
        </div>
      </div>

      <!-- Step 5: 변경사항 확인 -->
      <div v-else-if="step === 5">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 5. 변경사항 확인</h3>
        <p class="text-base text-ink-4 m-0 mb-6">기존 데이터와 비교하여 변경될 항목을 확인하고 업데이트할 항목을 선택하세요.</p>

        <div v-if="previewLoading" class="py-12 text-center text-ink-5 text-base">기존 데이터와 비교 중...</div>
        <p v-if="previewError" role="alert" class="msg-error mt-3 mb-6">
          {{ previewError }}<br>
          <span class="text-base text-ink-5">미리보기 오류가 있어도 다음 단계로 진행하면 모든 항목이 가져와집니다.</span><!-- caption: 오류 안내 서브노트 -->
        </p>

        <template v-if="!previewLoading">
          <!-- 통계 바 -->
          <div class="flex gap-3 mb-5 flex-wrap">
            <!-- badge: 변경 통계 뱃지 --><span class="badge badge--amber tabular-nums">변경 {{ changedPreviewItems.length }}건</span>
            <!-- badge: 신규 통계 뱃지 --><span class="badge badge--green tabular-nums">신규 {{ newPreviewItemsCount }}건</span>
            <!-- badge: 동일 통계 뱃지 --><span class="badge tabular-nums">동일 {{ unchangedCount }}건</span>
          </div>

          <!-- 학번을 해석하지 못해 빠진 행 안내 (조용히 사라지면 안 된다) -->
          <div v-if="skippedRowCount > 0"
               class="flex items-center gap-3 px-3 py-3 rounded-btn bg-amber/[8%] border border-amber-edge text-base text-amber leading-[1.5] mb-3">
            <AlertTriangle :size="16" class="shrink-0"/>
            <span>학년·반·번호를 읽을 수 없어 <strong>{{ skippedRowCount }}행</strong>이 제외되었습니다. 학번 형식과 열 지정을 확인해주세요.</span>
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
              <span class="text-base text-ink-5">활동 수</span>
              <span class="text-base text-ink-2">{{ extractedActivities.length }}개</span>
            </div>
            <div class="grid gap-3 py-3 px-4 grid-detail-140">
              <span class="text-base text-ink-5">새로 만들 활동</span>
              <span class="text-base text-ink-2">{{ Object.values(activityMatchMap).filter(v => v === 0).length }}개</span>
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
