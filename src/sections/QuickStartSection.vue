<script setup>
// 빠른 시작: 나이스 엑셀 파일 하나 = 영역 하나 + 활동 하나(docs/plans/quick-start.md).
// 파일의 학생을 등록·배정하고, 내용이 있는 기록만 가져온다(빈 칸은 건너뛴다).
// 판정과 집계는 services/quickStart.ts, invoke는 stores/quickStart.js. 여기는 표시와 상태만 둔다.
// 초안은 이 화면의 지역 상태에만 둔다 — 다른 파일을 열면 WorkspaceView가 언마운트되어 사라진다.
import {computed, onActivated, ref, watch} from 'vue'
import {AlertTriangle, ArrowRight, ChevronDown, ChevronUp, Download, FileSpreadsheet, Landmark, PenLine, X, Zap} from '@lucide/vue'
import WizardLayout from '../components/WizardLayout.vue'
import NeisFormList from '../components/NeisFormList.vue'
import {useSheetFile} from '../composables/useSheetFile'
import {useQuickStartStore} from '../stores/quickStart'
import {useStudentStore} from '../stores/student'
import {useAreaStore} from '../stores/area'
import {useActivityStore} from '../stores/activity'
import {describePreviewError} from '../services/importPreview'
import {
  buildPlan, buildQuickStartInput, defaultAreaName, defaultByteLimit, parseNeisFile, QUICK_START_FORM_SCREENS, sameFile,
} from '../services/quickStart'

const quickStartStore = useQuickStartStore()
const studentStore = useStudentStore()
const areaStore = useAreaStore()
const activityStore = useActivityStore()

const step = ref(0)

// ── Step 1: 파일 ──────────────────────────────────────────────
const files = ref([])      // 해석된 파일 + 영역 이름·바이트 초안
const badFiles = ref([])   // 읽지 못했거나 나이스 양식이 아닌 파일
const duplicateNames = ref([])
const fileInputRef = ref(null)
let nextKey = 1

const {reading, dragging, onDragOver, onDragLeave, onDrop, onFileChange} = useSheetFile({
  multiple: true,
  isBusy: () => running.value || refreshing.value,
  onTable: (table, file) => {
    if (files.value.some(f => sameFile(f.meta, file))) {
      duplicateNames.value.push(file.name)
      return
    }
    const r = parseNeisFile(table.rows, table.firstRow)
    if (r.error !== null) {
      badFiles.value.push({key: `b${nextKey++}`, fileName: file.name, error: r.error})
      return
    }
    // 원본 행과 File 객체는 보관하지 않는다(KeepAlive 메모리). 같은 파일 판정에 필요한 값만 남긴다.
    files.value.push({
      key: `f${nextKey++}`,
      fileName: file.name,
      meta: {name: file.name, size: file.size, lastModified: file.lastModified},
      parsed: r.file,
      areaName: defaultAreaName(r.file),
      byteLimit: defaultByteLimit(r.file.form),
    })
  },
  onError: (message, file) => {
    badFiles.value.push({key: `b${nextKey++}`, fileName: file?.name ?? '', error: message})
  },
})

function onPick(e) {
  duplicateNames.value = []
  onFileChange(e)
}

function onDropFiles(e) {
  duplicateNames.value = []
  onDrop(e)
}

function removeFile(key) {
  files.value = files.value.filter(f => f.key !== key)
  if (openKey.value === key) openKey.value = ''
}

function removeBad(key) {
  badFiles.value = badFiles.value.filter(f => f.key !== key)
}

const fileSummary = f => {
  const p = f.parsed
  const records = !p.form.recordFields ? '기록 칸 없음'
      : p.records.length > 0 ? `기록 ${p.records.length}건` : '기록 내용 없음'
  return `${p.form.displayName} · 학생 ${p.students.length}명 · ${records}`
}

// ── Step 2: 판정과 미리보기 ─────────────────────────────────────
const preview = ref(null)          // {sig, items}
const previewError = ref('')
const loadError = ref('')
const refreshing = ref(false)
let refreshSeq = 0

const db = computed(() => ({
  students: studentStore.students,
  areas: areaStore.areas,
  activities: activityStore.activities,
}))

// 미리보기는 보낸 목록에 대한 결과다. 목록이 바뀌면(파일 제거, 활동 목록 변경) 그 결과는 쓰지 않는다.
const basePlan = computed(() => buildPlan(files.value, db.value, null))
const recordsSig = computed(() => JSON.stringify(basePlan.value.previewRecords))
const plan = computed(() => {
  const items = preview.value && preview.value.sig === recordsSig.value ? preview.value.items : null
  return buildPlan(files.value, db.value, items)
})
const previewReady = computed(() => !!preview.value && preview.value.sig === recordsSig.value)

/** 목록을 다시 읽고 미리보기를 다시 부른다(Step 2 진입, 화면 복귀, 실행 직전). 성공하면 true. */
async function refresh() {
  const seq = ++refreshSeq
  refreshing.value = true
  loadError.value = ''
  previewError.value = ''
  try {
    try {
      await quickStartStore.loadLists()
    } catch (e) {
      if (seq === refreshSeq) loadError.value = `목록을 읽지 못했습니다: ${String(e)}`
      return false
    }
    try {
      // 목록을 새로 읽으면 활동 연결이 바뀌어 보낼 기록도 바뀔 수 있다. 그 변화는 watch가 아니라
      // 여기서 이어 받는다(watch가 새 refresh를 띄우면 이 호출이 밀려 실행 단추가 아무 일 없이 끝난다).
      // 미리보기를 기다리는 사이 파일을 빼도 마찬가지로 다시 부른다.
      for (;;) {
        const sig = recordsSig.value
        const r = await quickStartStore.previewQuickStart(basePlan.value.previewRecords)
        if (seq !== refreshSeq) return false
        if (sig !== recordsSig.value) continue
        preview.value = {sig, items: r.items}
        return true
      }
    } catch (e) {
      if (seq === refreshSeq) {
        preview.value = null
        previewError.value = describePreviewError(e)
      }
      return false
    }
  } finally {
    if (seq === refreshSeq) refreshing.value = false
  }
}

// Step 2에서 파일을 빼면 보낼 기록이 바뀐다. 영역 이름·바이트는 미리보기와 무관하다(다시 부르지 않는다).
watch(recordsSig, () => {
  // 도는 중인 refresh는 끝에서 바뀐 목록을 스스로 다시 보낸다.
  if (step.value === 2 && !refreshing.value) refresh()
})

onActivated(() => {
  if (step.value === 2) refresh()
})

const openKey = ref('')
function toggle(key) { openKey.value = openKey.value === key ? '' : key }

const KIND = {
  new: {label: '신규', cls: 'badge--green'},
  changed: {label: '변경', cls: 'badge--amber'},
  same: {label: '동일', cls: ''},
}
const recordTotal = c => c.counts.new + c.counts.changed + c.counts.same
const cardOf = key => plan.value.cards.find(c => c.key === key)

// ── Step 3: 실행 ──────────────────────────────────────────────
const running = ref(false)
const runError = ref('')
const result = ref(null)
const refreshWarning = ref('')

async function runImport() {
  runError.value = ''
  running.value = true
  try {
    // 실행 직전에 목록과 미리보기를 다시 본다(다른 화면에서 영역·활동이 바뀌었을 수 있다).
    if (!(await refresh())) {
      // 실패 사유(loadError·previewError)가 이미 보이지 않으면 여기서 알린다. 조용히 끝내지 않는다.
      if (!loadError.value && !previewError.value) {
        runError.value = '미리보기를 다시 확인하는 중에 내용이 바뀌었습니다. 확인한 뒤 다시 눌러 주세요.'
      }
      return
    }
    if (plan.value.blockers > 0) {
      runError.value = '그사이 바뀐 내용이 있어 고쳐야 하는 파일이 생겼습니다. 빨간 표시를 확인하세요.'
      return
    }
    const input = buildQuickStartInput(plan.value, files.value, preview.value.items)
    const r = await quickStartStore.runQuickStart(input)
    result.value = r.result
    refreshWarning.value = r.refreshError ? `가져오기는 끝났지만 목록을 새로 읽지 못했습니다: ${r.refreshError}` : ''
    // 성공하면 초안을 비운다.
    files.value = []
    badFiles.value = []
    preview.value = null
    step.value = 3
  } catch (e) {
    runError.value = '가져오기 실패: ' + String(e?.message ?? e)
  } finally {
    running.value = false
  }
}

const doneItems = computed(() => {
  const r = result.value
  if (!r) return []
  return [
    {label: '영역 생성', n: r.area_ids.length},
    {label: '활동 생성', n: r.activities_created},
    {label: '학생 신규 생성', n: r.students_created},
    {label: '학생 업데이트', n: r.students_updated},
    {label: '배정한 학생', n: r.students_assigned},
    {label: '기록 저장', n: r.records_saved},
  ].filter(x => x.n > 0)
})

function startOver() {
  files.value = []
  badFiles.value = []
  duplicateNames.value = []
  preview.value = null
  result.value = null
  runError.value = ''
  refreshWarning.value = ''
  openKey.value = ''
  step.value = 1
}

// ── 마법사 ────────────────────────────────────────────────────
const canGoNext = computed(() => {
  if (step.value === 0) return true
  if (step.value === 1) return files.value.length > 0 && badFiles.value.length === 0 && !reading.value
  if (step.value === 2) return previewReady.value && plan.value.blockers === 0 && !refreshing.value && !running.value
  return false
})

function goPrev() {
  if (step.value === 1) step.value = 0
  else if (step.value === 2 && !running.value) step.value = 1
}

async function goNext() {
  if (!canGoNext.value) return
  if (step.value === 0) {
    step.value = 1
  } else if (step.value === 1) {
    step.value = 2
    openKey.value = ''
    await refresh()
  } else if (step.value === 2) {
    await runImport()
  }
}
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">
    <div class="page-hdr">
      <div class="flex flex-col min-w-0">
        <h2 class="page-title">빠른 시작(Quick Start)</h2>
        <p class="page-desc">나이스에서 다운로드 받은 엑셀 파일로 영역을 만들고, 학생 배정과 기록 가져오기까지 한 번에 수행합니다.</p>
      </div>
    </div>

    <WizardLayout
        :stepCount="4"
        :firstStep="0"
        :currentStep="step"
        :canGoNext="canGoNext"
        :isNavigating="running || refreshing"
        :showFooter="step < 3"
        @prev="goPrev"
        @next="goNext"
    >
      <!-- ── Step 0. 빠른 시작 안내(가져오기 Step 0과 같은 자리) ── -->
      <div v-if="step === 0">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 0. 빠른 시작 안내</h3>
        <p class="text-base text-ink-4 m-0 mb-6">나이스에서 다운로드 받은 엑셀 파일을 그대로 가져오면, 생기부 작성 직전까지 준비가 끝납니다.</p>

        <!-- 흐름: 넓은 창에서는 가로로 잇고(화살표), 좁으면 세로로 쌓는다(화살표 숨김) -->
        <div class="grid grid-cols-1 lg:grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)_auto_minmax(0,1.15fr)_auto_minmax(0,1fr)] gap-3 items-stretch mb-8">
          <div class="card flex flex-col gap-2">
            <span class="hue-tile hue-blue size-9"><Landmark :size="20"/></span>
            <span class="text-base font-semibold text-ink">나이스에서 내려받기</span>
            <span class="text-base text-ink-4 leading-relaxed">아래 양식의 화면에서 [엑셀 내려받기]</span>
          </div>
          <div class="hidden lg:flex items-center text-ink-5" aria-hidden="true"><ArrowRight :size="18"/></div>
          <div class="card flex flex-col gap-2">
            <span class="hue-tile hue-blue size-9"><FileSpreadsheet :size="20"/></span>
            <span class="text-base font-semibold text-ink">파일 그대로 넣기</span>
            <span class="text-base text-ink-4 leading-relaxed">열거나 고치지 않아도 됩니다. 여러 개 한꺼번에.</span>
          </div>
          <div class="hidden lg:flex items-center text-ink-5" aria-hidden="true"><ArrowRight :size="18"/></div>
          <div class="card flex flex-col gap-2">
            <span class="hue-tile hue-blue size-9"><Zap :size="20"/></span>
            <span class="text-base font-semibold text-ink">파일마다 자동으로</span>
            <div class="flex flex-wrap gap-1.5">
              <!-- badge: 만들어지는 대상 --><span class="badge hue-area hue-chip">영역 하나</span>
              <!-- badge: 만들어지는 대상 --><span class="badge hue-activity hue-chip">활동 하나</span>
              <!-- badge: 만들어지는 대상 --><span class="badge hue-student hue-chip">학생 등록·배정</span>
              <!-- badge: 만들어지는 대상 --><span class="badge hue-record hue-chip">적힌 기록 채우기</span>
            </div>
          </div>
          <div class="hidden lg:flex items-center text-ink-5" aria-hidden="true"><ArrowRight :size="18"/></div>
          <div class="card flex flex-col gap-2">
            <span class="hue-tile hue-record size-9"><PenLine :size="20"/></span>
            <span class="text-base font-semibold text-ink">바로 생기부 작성</span>
            <span class="text-base text-ink-4 leading-relaxed">'생기부 작성'에서 영역을 고르면 학생과 활동 칸이 준비되어 있습니다. 빈 칸은 이어서 쓰면 됩니다.</span>
          </div>
        </div>

        <h4 class="text-base font-semibold text-ink m-0 mb-3">이렇게 진행됩니다</h4>
        <ol class="list-none m-0 p-0 flex flex-col gap-4 mb-8">
          <li class="flex items-start gap-3">
            <span class="hue-num hue-neutral text-base">1</span>
            <div class="flex flex-col gap-0.5">
              <span class="flex items-center gap-2 text-base font-semibold text-ink">나이스 엑셀 파일 넣기<!-- badge: 하는 사람 --><span class="badge">선생님</span></span>
              <span class="text-base text-ink-4">아래 양식의 파일을 여러 개 한꺼번에 넣어도 됩니다.</span>
            </div>
          </li>
          <li class="flex items-start gap-3">
            <span class="hue-num hue-neutral text-base">2</span>
            <div class="flex flex-col gap-0.5">
              <span class="flex items-center gap-2 text-base font-semibold text-ink">만들어질 내용 확인<!-- badge: 하는 사람 --><span class="badge">선생님</span></span>
              <span class="text-base text-ink-4">파일마다 영역 이름과 바이트 수 제한을 확인하고, 바뀌는 기록이 있으면 미리 봅니다.</span>
            </div>
          </li>
          <li class="flex items-start gap-3">
            <span class="hue-num hue-blue text-base">3</span>
            <div class="flex flex-col gap-0.5">
              <span class="flex items-center gap-2 text-base font-semibold text-ink">한 번에 만들기<!-- badge: 하는 사람 --><span class="badge hue-blue hue-chip">앱</span></span>
              <span class="text-base text-ink-4">영역·활동 생성, 학생 등록·배정, 기록 채우기를 한 번에 수행합니다. 하나라도 실패하면 아무것도 바뀌지 않습니다.</span>
            </div>
          </li>
        </ol>

        <!-- 위 두 묶음과 같은 짜임(굵은 제목 + 나열). 가져오기 Step 0은 다른 파일 형식 카드와 나란해서 카드(NeisFileCard)로 둔다. -->
        <h4 class="text-base font-semibold text-ink m-0 mb-1.5">가져올 수 있는 나이스 엑셀</h4>
        <p class="text-base text-ink-4 m-0 mb-4">나이스의 아래 화면에서 내려받은 파일입니다.</p>
        <NeisFormList :screens="QUICK_START_FORM_SCREENS"/>
      </div>

      <!-- ── Step 1. 파일 선택 ───────────────────────────── -->
      <div v-else-if="step === 1">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 1. 가져올 파일 선택</h3>
        <p class="text-base text-ink-4 m-0 mb-6">나이스에서 다운로드 받은 엑셀 파일을 선택하거나 드래그하세요. 여러 파일을 한 번에 선택할 수 있으며, 파일 하나마다 영역과 활동이 하나씩 만들어집니다. 기록 내용이 없는 파일도 가져올 수 있습니다.</p>

        <input ref="fileInputRef" type="file" accept=".xlsx,.xls" multiple class="hidden" tabindex="-1" aria-hidden="true" @change="onPick"/>

        <!-- 가져오기 Step 1과 같은 놓는 칸 -->
        <button
            type="button"
            class="w-full bg-transparent border rounded-card py-12 px-6 text-center cursor-pointer transition-[border-color,background-color] duration-200 flex flex-col items-center gap-2 disabled:cursor-not-allowed disabled:opacity-60"
            :disabled="reading || running"
            :class="dragging ? ['border-dashed','border-blue'] : ['border-dashed','border-line-2','hover:border-blue']"
            @dragover="onDragOver"
            @dragleave="onDragLeave"
            @drop="onDropFiles"
            @click="fileInputRef.click()"
        >
          <FileSpreadsheet :size="40" class="text-ink-5"/>
          <span class="text-base text-ink-5">{{ reading ? '파일을 읽는 중...' : '파일을 여기에 드래그하거나 클릭하여 선택' }}</span>
          <span class="text-base text-ink-4">나이스 엑셀(XLSX) 지원</span>
        </button>

        <p v-if="duplicateNames.length" class="flex items-center gap-2 text-base text-amber m-0 mt-3">
          <AlertTriangle :size="16" class="shrink-0"/>이미 선택한 파일입니다: {{ duplicateNames.join(', ') }}
        </p>

        <template v-if="files.length + badFiles.length > 0">
          <p class="text-base text-ink-5 m-0 mt-6 mb-3">선택한 파일 {{ files.length + badFiles.length }}개</p>
          <ul class="list-none m-0 p-0 border border-line rounded-btn overflow-hidden">
            <li v-for="f in badFiles" :key="f.key" data-bad class="flex items-center gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 bg-red/[7%]">
              <AlertTriangle :size="16" class="text-red shrink-0"/>
              <div class="flex flex-col min-w-0 flex-1">
                <span class="text-base text-ink-2 truncate">{{ f.fileName }}</span>
                <span class="text-base text-red">{{ f.error }} 목록에서 제거해 주세요.</span>
              </div>
              <button type="button" class="btn-icon" :aria-label="`${f.fileName} 목록에서 제거`" @click="removeBad(f.key)"><X :size="16"/></button>
            </li>
            <li v-for="f in files" :key="f.key" class="flex items-center gap-3 py-3 px-4 border-b border-line-soft last:border-b-0">
              <FileSpreadsheet :size="16" class="text-ink-5 shrink-0"/>
              <div class="flex flex-col min-w-0 flex-1">
                <span class="text-base text-ink-2 truncate">{{ f.fileName }}</span>
                <span class="text-base text-ink-5 truncate">{{ fileSummary(f) }}</span>
              </div>
              <button type="button" class="btn-icon" :aria-label="`${f.fileName} 목록에서 제거`" @click="removeFile(f.key)"><X :size="16"/></button>
            </li>
          </ul>
        </template>
      </div>

      <!-- ── Step 2. 변경사항 확인 ───────────────────────── -->
      <div v-else-if="step === 2">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 2. 변경사항 확인</h3>
        <p class="text-base text-ink-4 m-0 mb-6">기존 데이터와 비교하여 만들어질 영역과 변경될 기록을 확인하세요. 영역 이름과 바이트 수 제한은 여기서 바꿀 수 있습니다.</p>

        <p v-if="loadError" role="alert" class="msg-error m-0 mb-6">{{ loadError }}</p>
        <p v-if="previewError" role="alert" class="msg-error m-0 mb-6">{{ previewError }}</p>
        <p v-if="runError" role="alert" class="msg-error m-0 mb-6">{{ runError }}</p>

        <!-- 요약: 가져오기 Step 6·내보내기 Step 3과 같은 상세 표 -->
        <div class="border border-line rounded-btn overflow-hidden mb-6">
          <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
            <span class="text-base text-ink-5">새로 만들 영역</span>
            <span class="text-base text-ink-2">{{ plan.totals.areas }}개</span>
          </div>
          <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
            <span class="text-base text-ink-5">새로 만들 활동</span>
            <span class="text-base text-ink-2">{{ plan.totals.newActivities }}개</span>
          </div>
          <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
            <span class="text-base text-ink-5">배정할 학생</span>
            <span class="text-base text-ink-2">{{ plan.totals.students }}명(신규 {{ plan.totals.newStudents }}명)</span>
          </div>
          <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
            <span class="text-base text-ink-5">가져올 기록</span>
            <span class="text-base text-ink-2">{{ previewReady ? `${plan.totals.records}건` : refreshing ? '확인하는 중...' : '-' }}</span>
          </div>
        </div>

        <p v-if="plan.blockers" role="alert" class="msg-error m-0 mb-6">고쳐야 하는 파일이 {{ plan.blockers }}개 있습니다. 빨간 표시를 확인하세요.</p>

        <p v-if="files.length === 0" class="text-base text-ink-5 m-0">선택한 파일이 없습니다. [이전]을 눌러 파일을 선택하세요.</p>

        <div class="flex flex-col gap-3">
          <article v-for="f in files" :key="f.key" class="border rounded-btn overflow-hidden"
                   :class="cardOf(f.key).areaError || cardOf(f.key).errors.length ? 'border-red-edge' : 'border-line'">
            <template v-for="c in [cardOf(f.key)]" :key="c.key">
              <div class="flex items-center gap-3 py-3 px-4 border-b border-line bg-surface">
                <FileSpreadsheet :size="16" class="text-ink-5 shrink-0"/>
                <span class="text-base text-ink-2 font-semibold truncate flex-1">{{ f.fileName }}</span>
                <button v-if="c.samples.length" type="button" class="btn-secondary" :aria-expanded="openKey === f.key" @click="toggle(f.key)">
                  {{ openKey === f.key ? '접기' : '확인할 항목 보기' }}
                  <ChevronUp v-if="openKey === f.key" :size="16"/><ChevronDown v-else :size="16"/>
                </button>
                <button type="button" class="btn-icon" :aria-label="`${f.fileName} 목록에서 제거`" :disabled="running" @click="removeFile(f.key)"><X :size="16"/></button>
              </div>

              <div v-if="c.errors.length" class="flex flex-col gap-1 py-3 px-4 border-b border-line-soft">
                <span v-for="(e, i) in c.errors" :key="i" class="flex items-start gap-2 text-base text-red">
                  <AlertTriangle :size="16" class="shrink-0 mt-1"/>{{ e }}
                </span>
              </div>

              <!-- 칸은 상세 표와 같은 행: 머리글 140px, py-3 px-4, 가는 구분선 -->
              <div class="grid gap-3 py-3 px-4 border-b border-line-soft grid-detail-140">
                <!-- 입력칸(40px)의 가운데에 맞춘다. 오류 줄이 붙어도 머리글은 입력칸 옆에 머문다. -->
                <label class="text-base text-ink-5 py-2" :for="`qs-area-${f.key}`">영역</label>
                <div class="flex flex-col gap-2">
                  <div class="flex items-center gap-3">
                    <input :id="`qs-area-${f.key}`" v-model="f.areaName" class="ui-input flex-1" :disabled="running">
                    <label class="text-base text-ink-5 shrink-0" :for="`qs-bytes-${f.key}`">바이트 수 제한</label>
                    <input :id="`qs-bytes-${f.key}`" v-model.number="f.byteLimit" type="number" min="1" step="1" class="ui-input w-28" :disabled="running">
                  </div>
                  <span v-if="c.areaError" class="flex items-center gap-2 text-base text-red">
                    <AlertTriangle :size="16" class="shrink-0"/>{{ c.areaError }}
                  </span>
                </div>
              </div>

              <div class="grid gap-3 py-3 px-4 border-b border-line-soft grid-detail-140">
                <span class="text-base text-ink-5">활동</span>
                <span v-if="c.activityKey" class="flex items-center gap-2 text-base text-ink-2">
                  <span class="badge" :class="c.activityExistingId !== null ? 'badge--blue' : 'badge--green'">{{ c.activityExistingId !== null ? '기존' : '신규' }}</span>{{ c.activityName }}
                </span>
                <span v-else class="text-base text-ink-5">-</span>
              </div>

              <div class="grid gap-3 py-3 px-4 border-b border-line-soft grid-detail-140">
                <span class="text-base text-ink-5">학생</span>
                <div class="flex flex-col gap-1 text-base text-ink-2">
                  <span><span class="font-semibold">{{ c.students.length }}명 배정</span><template v-if="c.classes"> · {{ c.classes }}</template><template v-if="c.newStudents"> · 신규 학생 {{ c.newStudents }}명</template></span>
                  <span v-for="r in c.renamed" :key="r.who" class="flex items-center gap-2 text-amber">
                    <AlertTriangle :size="16" class="shrink-0"/>{{ r.who }} 이름 변경: <span class="line-through">{{ r.prev }}</span> → {{ r.name }}
                  </span>
                </div>
              </div>

              <div class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
                <span class="text-base text-ink-5">기록</span>
                <span v-if="!c.hasRecordField" class="text-base text-ink-5">기록 칸이 없는 양식입니다. 영역과 활동만 만들고 학생을 배정합니다.</span>
                <span v-else-if="!previewReady" class="text-base text-ink-5">{{ refreshing ? '확인하는 중...' : '-' }}</span>
                <span v-else-if="!recordTotal(c)" class="text-base text-ink-5">기록 내용이 없는 파일입니다. 영역과 활동만 만들고 학생을 배정합니다.</span>
                <div v-else class="flex flex-col gap-1">
                  <div class="flex flex-wrap items-center gap-2 text-base">
                    <span v-if="c.counts.changed" class="badge badge--amber tabular-nums">변경 {{ c.counts.changed }}건</span>
                    <span v-if="c.counts.new" class="badge badge--green tabular-nums">신규 {{ c.counts.new }}건</span>
                    <span v-if="c.counts.same" class="badge tabular-nums">동일 {{ c.counts.same }}건</span>
                    <span v-if="c.blank" class="text-ink-5">· 빈 칸 {{ c.blank }}건은 건너뜁니다.</span>
                  </div>
                  <span v-if="c.over" class="flex items-center gap-2 text-base text-amber">
                    <AlertTriangle :size="16" class="shrink-0"/>이 중 {{ c.over }}건은 바이트 수 제한({{ f.byteLimit }} B)을 넘습니다. 그대로 가져옵니다.
                  </span>
                </div>
              </div>

              <div v-if="c.excludedText" class="grid gap-3 py-3 px-4 border-b border-line-soft last:border-b-0 grid-detail-140">
                <span class="text-base text-ink-5">제외한 행</span>
                <span class="flex items-center gap-2 text-base text-amber">
                  <AlertTriangle :size="16" class="shrink-0"/>{{ c.excludedText }}. 이 행들은 가져오지 않습니다.
                </span>
              </div>

              <!-- 펼친 항목: 가져오기 Step 5와 같은 모양 -->
              <div v-if="openKey === f.key" class="flex flex-col gap-3 py-3 px-4">
                <div v-for="(r, i) in c.samples" :key="i" class="rounded-btn overflow-hidden border border-line bg-surface">
                  <div class="flex items-center gap-3 py-3 px-3 border-b border-line">
                    <span class="text-base text-ink-2 font-semibold flex-1">{{ r.who }}</span>
                    <span class="badge" :class="KIND[r.kind].cls">{{ KIND[r.kind].label }}</span>
                    <span v-if="r.bytes > f.byteLimit" class="badge badge--amber">바이트 초과</span>
                    <span class="text-base tabular-nums" :class="r.bytes > f.byteLimit ? 'text-amber' : 'text-ink-5'">{{ r.bytes }} / {{ f.byteLimit }} B</span>
                  </div>
                  <div class="grid grid-cols-2">
                    <div class="py-3 px-3">
                      <div class="text-base font-semibold text-ink-5 mb-1.5">기존</div>
                      <div class="text-base text-ink-2 leading-relaxed whitespace-pre-wrap break-all">
                        <span v-if="!r.before" class="text-ink-5">(없음)</span><template v-else>{{ r.before }}</template>
                      </div>
                    </div>
                    <div class="py-3 px-3 border-l border-line">
                      <div class="text-base font-semibold text-ink-5 mb-1.5">변경 후</div>
                      <div class="text-base text-ink-2 leading-relaxed whitespace-pre-wrap break-all">{{ r.after }}</div>
                    </div>
                  </div>
                </div>
              </div>
            </template>
          </article>
        </div>

        <p class="text-base text-ink-5 m-0 mt-6">변경되는 기록은 가져오기 전 상태가 히스토리에 저장됩니다. 학생 배정 취소는 '영역 관리' 탭, 활동 추가는 '활동 관리' 탭에서 하세요.</p>
      </div>

      <!-- ── Step 3. 완료: 가져오기 완료 화면과 같은 모양 ─── -->
      <div v-else class="flex flex-col items-center gap-4 py-12">
        <div class="text-[40px] text-green">✓</div>
        <p class="text-xl font-semibold text-ink m-0">가져오기 완료</p>
        <div class="flex flex-wrap justify-center gap-8">
          <div v-for="it in doneItems" :key="it.label" class="flex flex-col items-center gap-1">
            <span class="text-[28px] font-semibold text-ink">{{ it.n }}</span>
            <span class="text-base text-ink-5">{{ it.label }}</span>
          </div>
        </div>
        <p v-if="refreshWarning" role="alert" class="msg-error m-0">{{ refreshWarning }}</p>
        <button type="button" class="btn-secondary mt-2" @click="startOver">새로 가져오기</button>
      </div>

      <template v-if="step === 2" #action>
        <button type="button" class="btn-primary" :disabled="!canGoNext" @click="goNext">
          <Download :size="16"/>{{ running ? '가져오는 중...' : '가져오기 실행' }}
        </button>
      </template>
    </WizardLayout>
  </div>
</template>
