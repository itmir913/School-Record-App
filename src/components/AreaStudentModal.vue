<script setup>
import {computed, onBeforeUnmount, ref, watch} from 'vue'
import {Download, FileSpreadsheet, GraduationCap, Users} from '@lucide/vue'
import {Workbook} from 'exceljs'
import {save} from '@tauri-apps/plugin-dialog'
import BaseModal from './BaseModal.vue'
import UiCheck from './ui/UiCheck.vue'
import {useFileStore} from '../stores/file.js'
import {useStudentStore} from '../stores/student.js'
import {SAMPLE_CSV} from '../data/sampleStudentCsv.ts'
import {STUDENT_COL_ALIASES} from '../data/columnAliases'
import {isValidIdentityPart} from '../services/studentId'
import {describeBulkResult} from '../utils/bulkImportResult'
import {detectColumns, parseCsv} from '../services/spreadsheet'
import {useSheetFile} from '../composables/useSheetFile'
import {detectNeisForm, toRosterTable} from '../services/neisImport'

const props = defineProps({
  area: {type: Object, required: true},
  allStudents: {type: Array, default: () => []},
  initialStudentIds: {type: Array, default: () => []},
  submitting: {type: Boolean, default: false},
})

const emit = defineEmits(['close', 'saved'])

const fileStore = useFileStore()
const studentStore = useStudentStore()

// ── 뷰 상태 ──────────────────────────────────────────────
const currentView = ref('list') // 'list' | 'excel'

// ── 학생 선택 상태 ────────────────────────────────────────
const selectedIds = ref(new Set())

watch(
    () => props.initialStudentIds,
    (ids) => { selectedIds.value = new Set(ids) },
    {immediate: true}
)

const groups = computed(() => {
  const map = new Map()
  for (const s of props.allStudents) {
    const key = `${s.grade}-${s.class_num}`
    if (!map.has(key)) {
      map.set(key, {grade: s.grade, classNum: s.class_num, students: []})
    }
    map.get(key).students.push(s)
  }
  return [...map.values()]
})

function groupKey(g) { return `${g.grade}-${g.classNum}` }
function selectedInGroup(g) { return g.students.filter(s => selectedIds.value.has(s.id)).length }

// ── 학생 관리와 같은 꼴: 넓으면 왼쪽 목차 + 반별 카드, 좁으면 목차 없이 카드만 ──
// 기준 폭은 StudentSection의 NARROW_PX와 같다(목차 11rem + 카드 최소폭).
const NARROW_PX = 720
const bodyRef = ref(null)
const listRef = ref(null)
const narrow = ref(false)
let resizeObserver = null
watch(bodyRef, (el) => {
  resizeObserver?.disconnect()
  resizeObserver = null
  if (!el) return
  resizeObserver = new ResizeObserver(([entry]) => {
    narrow.value = entry.target.getBoundingClientRect().width < NARROW_PX
  })
  resizeObserver.observe(el)
})
onBeforeUnmount(() => resizeObserver?.disconnect())

function scrollToGroup(key) {
  const card = listRef.value?.querySelector(`[data-group-key="${key}"]`)
  if (card) listRef.value.scrollTo({top: card.offsetTop - listRef.value.offsetTop, behavior: 'smooth'})
}
function isGroupAllSelected(g) { return g.students.every(s => selectedIds.value.has(s.id)) }
function isGroupPartialSelected(g) {
  const count = g.students.filter(s => selectedIds.value.has(s.id)).length
  return count > 0 && count < g.students.length
}

function toggleGroupAll(g) {
  const next = new Set(selectedIds.value)
  if (isGroupAllSelected(g)) g.students.forEach(s => next.delete(s.id))
  else g.students.forEach(s => next.add(s.id))
  selectedIds.value = next
}

function toggleStudent(id) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

// ── 서버 에러 ─────────────────────────────────────────────
const serverError = ref('')
function setServerError(msg) { serverError.value = msg }
defineExpose({setServerError})

function submit() {
  serverError.value = ''
  emit('saved', [...selectedIds.value])
}

// ── 엑셀 뷰 ──────────────────────────────────────────────
const fileInputRef = ref(null)
const dragging = ref(false)
const excelError = ref('')
const excelStatus = ref(null) // { selected, summary, skipped } | null

// 중앙 별칭표를 그대로 쓴다. 여기에 재선언해 두면 별칭을 중앙에 추가해도
// 이 경로에서만 조용히 인식되지 않는다(columnAliases.ts의 주석 참고).
const COL_ALIASES = STUDENT_COL_ALIASES

function openExcelView() {
  excelError.value = ''
  excelStatus.value = null
  currentView.value = 'excel'
}

function backToList() {
  currentView.value = 'list'
  excelError.value = ''
}

function onDragOver(e) { e.preventDefault(); dragging.value = true }
function onDragLeave() { dragging.value = false }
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

async function downloadSample() {
  try {
    const path = await save({
      title: '샘플 파일 저장',
      defaultPath: '예시_학생_명렬표.xlsx',
      filters: [{name: 'Excel 파일', extensions: ['xlsx']}],
    })
    if (!path) return
    const csvRows = parseCsv(SAMPLE_CSV)
    const workbook = new Workbook()
    const worksheet = workbook.addWorksheet('예시')
    for (const row of csvRows) worksheet.addRow(row)
    const buffer = await workbook.xlsx.writeBuffer()
    await fileStore.writeBytesFile(path, bufferToBase64(buffer))
  } catch (e) {
    excelError.value = '샘플 파일 저장 실패: ' + String(e)
  }
}

function autoDetectColMap(headers) {
  return detectColumns(headers, COL_ALIASES)
}

// 파일 읽기·읽는 중 막기·오류 문구는 공용 경로가 맡는다(#113). 이 모달은 처리하면서 바로
// DB에 저장하므로, 읽는 중 두 번째 파일을 받으면 두 명단이 섞여 저장된다 — 받지 않는다.
const {reading: parsing, readFile: processFile} = useSheetFile({
  onStart: () => { excelError.value = '' },
  onError: (message) => { excelError.value = message },
  onTable: async ({rows: fileRows, firstRow}) => {
    // 1행을 한 번 들여다본다. 나이스 엑셀이면 학년·반·번호·이름만 뽑은 4열 표로 바꿔
    // 아래의 기존 길(검증·저장·선택)에 그대로 넘긴다.
    const form = detectNeisForm(fileRows[0], 'studentRoster')
    const roster = form ? toRosterTable(form, fileRows[0], fileRows.slice(1), firstRow) : null
    const rows = roster ? [roster.headers, ...roster.rows] : fileRows
    const headers = rows[0].map(h => String(h ?? '').trim())
    const colMap = roster ? {grade: 0, classNum: 1, number: 2, name: 3} : autoDetectColMap(headers)

    const missing = Object.entries(colMap)
        .filter(([, v]) => v === null)
        .map(([k]) => ({grade: '학년', classNum: '반', number: '번호', name: '이름'}[k]))

    if (missing.length > 0) {
      excelError.value = `열 자동 감지 실패: [${missing.join(', ')}] 열을 찾을 수 없습니다. 샘플 파일 양식을 확인해 주세요.`
      return
    }

    const {grade: gi, classNum: ci, number: ni, name: nmi} = colMap
    // 네 칸이 모두 빈 행은 셀 서식만 남은 행이므로 제외 안내에서도 뺀다.
    const isBlank = (v) => v == null || String(v).trim() === ''
    const dataRows = rows.slice(1)
        .filter(row => ![gi, ci, ni, nmi].every(i => isBlank(row[i])))
    const parsedRows = dataRows
        .map(row => ({
          grade: Number(row[gi]),
          classNum: Number(row[ci]),
          number: Number(row[ni]),
          name: String(row[nmi] ?? '').trim(),
        }))
        .filter(r => isValidIdentityPart(r.grade) && isValidIdentityPart(r.classNum)
            && isValidIdentityPart(r.number) && r.name)
    // 버린 행을 알리지 않으면 명단 일부가 빠진 줄 모른 채 배정을 저장한다.
    const skipped = dataRows.length - parsedRows.length

    if (parsedRows.length === 0) {
      excelError.value = '유효한 학생 데이터가 없습니다. 학년·반·번호·이름을 모두 확인해 주세요.'
      return
    }

    try {
      // 학생 일괄 upsert. 학생 일괄 추가와 같은 명령이라, 이미 있는 학년·반·번호는
      // **이름을 파일의 값으로 갱신한다.** 모달의 저장과 무관하게 이 시점에 반영된다.
      const bulk = await studentStore.bulkUpsertStudents(
          parsedRows.map(r => ({grade: r.grade, class_num: r.classNum, number: r.number, name: r.name}))
      )
      await studentStore.fetchStudents()

      // fetchStudents 후 갱신된 store에서 매칭 (allStudents prop이 reactive로 자동 반영됨)
      const lookupKey = (grade, classNum, number) => `${grade}-${classNum}-${number}`
      const targetKeys = new Set(parsedRows.map(r => lookupKey(r.grade, r.classNum, r.number)))

      const matchedIds = new Set()
      for (const s of studentStore.students) {
        if (targetKeys.has(lookupKey(s.grade, s.class_num, s.number))) {
          matchedIds.add(s.id)
        }
      }

      selectedIds.value = matchedIds
      excelStatus.value = {selected: matchedIds.size, summary: describeBulkResult(bulk), skipped}
      currentView.value = 'list'
    } catch (err) {
      // 파일 읽기가 아니라 저장 단계의 오류다. 문구는 이전 그대로 둔다(소유자 결정).
      excelError.value = '파일 파싱 중 오류가 발생했습니다: ' + (err?.message ?? String(err))
    }
  },
})
</script>

<template>
  <BaseModal
      title="학생 배정"
      :label="area.name"
      width="95vw"
      max-width="95vw"
      height="95vh"
      @close="emit('close')"
  >
    <!-- ── 리스트 뷰 바디 ─────────────────────────────────── -->
    <div v-if="currentView === 'list'" class="flex-1 min-h-0 flex flex-col">
      <div v-if="excelStatus || allStudents.length === 0" class="px-6 pt-4 flex flex-col gap-1">
        <div v-if="excelStatus"
             class="flex flex-wrap items-center gap-1.5 px-3 py-2 bg-green/[0.08] rounded-btn text-base">
          <span class="text-green font-semibold">{{ excelStatus.selected }}명 선택됨</span>
          <span v-if="excelStatus.summary" class="text-blue-2">· {{ excelStatus.summary }}</span>
        </div>
        <div v-if="excelStatus && excelStatus.skipped > 0"
             class="px-3 py-2 bg-amber/[0.08] rounded-btn text-base text-amber">
          학년·반·번호·이름을 읽을 수 없어 {{ excelStatus.skipped }}행을 제외했습니다. 파일을 확인해 주세요.
        </div>
        <p v-if="allStudents.length === 0" class="text-base text-ink-5 leading-relaxed py-2 m-0">
          등록된 학생이 없습니다.<br>학생 관리에서 먼저 추가하세요.
        </p>
      </div>

      <!-- 학생 관리 명단과 같은 꼴(roster-*): 넓으면 왼쪽 목차 + 반별 카드, 좁으면 카드만.
           목차의 반 항목은 이동만 하고, 선택은 카드 머리의 체크가 맡는다. -->
      <div v-if="allStudents.length" ref="bodyRef" class="roster-body px-6 py-5" :class="{'is-narrow': narrow}">
        <nav v-if="!narrow" class="roster-toc" aria-label="학급 바로가기">
          <template v-for="(g, i) in groups" :key="`toc-${groupKey(g)}`">
            <div v-if="i === 0 || groups[i - 1].grade !== g.grade" class="roster-toc-grade">
              <GraduationCap :size="16" class="roster-toc-grade-icon" aria-hidden="true"/>
              <span class="flex-1">{{ g.grade }}학년</span>
            </div>
            <button type="button" class="roster-toc-link" @click="scrollToGroup(groupKey(g))">
              <span>{{ g.classNum }}반</span>
              <span :class="selectedInGroup(g) ? 'text-blue-2' : ''">{{ selectedInGroup(g) }}/{{ g.students.length }}</span>
            </button>
          </template>
        </nav>

        <div ref="listRef" class="roster-list">
          <section v-for="g in groups" :key="groupKey(g)" class="roster-card" :data-group-key="groupKey(g)">
            <div class="roster-card-head flex items-center justify-between gap-3">
              <UiCheck
                  :model-value="isGroupAllSelected(g)"
                  :indeterminate="isGroupPartialSelected(g)"
                  @update:model-value="toggleGroupAll(g)"
              >
                <span class="font-semibold">{{ g.grade }}학년 {{ g.classNum }}반</span>
                <span class="font-normal text-ink-5 ml-2 tabular-nums">{{ g.students.length }}명</span>
              </UiCheck>
              <span v-if="selectedInGroup(g)" class="badge badge--blue">{{ selectedInGroup(g) }}명 선택</span>
            </div>
            <!-- 학생은 두 열로 흘린다(위→아래 먼저). 줄 전체가 체크의 라벨이라 어디를 눌러도 바뀐다. -->
            <div class="columns-1 sm:columns-2 gap-0 py-1">
              <UiCheck
                  v-for="s in g.students"
                  :key="s.id"
                  class="asm-row"
                  :model-value="selectedIds.has(s.id)"
                  @update:model-value="toggleStudent(s.id)"
              >
                <!-- 번호 칸은 세 자리(100번)까지 들어가는 고정 폭에 오른쪽 맞춤이다. -->
                <span class="flex min-w-0 items-baseline gap-2">
                  <span class="text-base text-ink-4 w-12 shrink-0 tabular-nums text-right">{{ s.number }}번</span>
                  <span class="text-base text-ink-2 truncate">{{ s.name }}</span>
                </span>
              </UiCheck>
            </div>
          </section>
        </div>
      </div>
    </div>

    <!-- ── 엑셀 뷰 바디 ──────────────────────────────────── -->
    <div v-else class="flex-1 overflow-y-auto px-6 py-5 [scrollbar-gutter:stable] flex flex-col gap-4">
      <input
          ref="fileInputRef"
          type="file"
          accept=".csv,.xlsx"
          class="hidden"
          @change="onFileChange"
      />

      <div class="flex items-center justify-between gap-3">
        <div class="text-base text-ink-5 leading-relaxed">
          <p class="m-0">학생 명단이 담긴 CSV 또는 엑셀 파일을 업로드해 주세요.</p>
          <p class="m-0">파일에 <strong class="text-ink-2">학년, 반, 번호, 이름</strong> 열이 포함되어야 합니다. 나이스에서 다운로드 받은 엑셀 파일도 그대로 넣을 수 있습니다.</p>
          <p class="m-0">사용할 수 있는 나이스 엑셀 파일과 다운로드 경로는 '가져오기' 탭을 참조해 주세요.</p>
        </div>
        <button type="button"
            class="btn-secondary"
            @click="downloadSample"
        >
          <Download :size="16"/>
          샘플 파일 다운로드
        </button>
      </div>

      <div class="text-base text-ink-5 bg-base border border-line rounded-btn px-4 py-3 leading-relaxed">
        엑셀 파일에 담긴 학생을 <strong class="text-ink-2">{{ area.name }}</strong> 영역에 일괄 배정합니다.
        <span class="text-amber">엑셀 파일 명단에 없는 학생은 이 영역에서 배정 취소됩니다.</span>
      </div>

      <button
          type="button"
          :disabled="parsing"
          class="w-full flex-1 bg-transparent text-center border border-dashed rounded-card py-12 px-6 flex flex-col items-center justify-center gap-2 transition-colors"
          :class="parsing
            ? 'cursor-default border-green-edge bg-green/[3%]'
            : dragging
              ? 'border-blue-edge bg-blue/[4%] cursor-pointer'
              : 'border-line cursor-pointer hover:border-blue-edge hover:bg-glass-hover'"
          @dragover="onDragOver"
          @dragleave="onDragLeave"
          @drop="onDrop"
          @click="!parsing && fileInputRef.click()"
      >
        <FileSpreadsheet v-if="!parsing" :size="36" class="text-ink-5"/>
        <Users v-else :size="36" class="text-green"/>
        <span class="block text-base text-ink-5 m-0">
          <template v-if="parsing">학생 명단을 분석하는 중...</template>
          <template v-else>
            파일을 여기에 드래그하거나 <span class="text-blue-2 underline">파일 선택</span>
          </template>
        </span>
        <span v-if="!parsing" class="block text-base text-ink-5 m-0">CSV, XLSX 지원</span>
      </button>

      <div v-if="excelError"
           class="text-base msg-error leading-relaxed">
        {{ excelError }}
      </div>
    </div>

    <!-- ── 푸터 ──────────────────────────────────────────── -->
    <template #footer>
      <span class="text-base text-ink-5">{{ selectedIds.size }}명 선택됨</span>
      <div class="flex gap-2 items-center">
        <template v-if="currentView === 'list'">
          <p v-if="serverError" class="text-base text-red m-0 mr-3">{{ serverError }}</p>
          <button type="button" class="btn-secondary flex items-center gap-1.5" @click="openExcelView">
            <FileSpreadsheet :size="16"/>
            엑셀로 일괄배정
          </button>
          <button type="button" class="btn-secondary" @click="emit('close')">취소</button>
          <button type="button" class="btn-primary" :disabled="submitting" @click="submit">저장</button>
        </template>
        <template v-else>
          <button type="button" class="btn-secondary" :disabled="parsing" @click="backToList">
            돌아가기
          </button>
        </template>
      </div>
    </template>
  </BaseModal>
</template>

<style scoped>
/* 학생 한 줄. 두 열로 흐를 때 줄이 열 경계에서 쪼개지지 않게 한다. 높이는 학생 관리 행(py-2)과 같다. */
.asm-row {
  display: flex;
  width: 100%;
  padding: 0.5rem 1rem;
  break-inside: avoid;
  transition: background-color 150ms;
}
.asm-row:hover { background-color: var(--c-glass-hover); }
</style>
