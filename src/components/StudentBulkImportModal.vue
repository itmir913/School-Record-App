<script setup>
import {computed, ref} from 'vue'
import {AlertCircle, CheckCircle2, Download, FileSpreadsheet, Upload} from '@lucide/vue'
import BaseModal from './BaseModal.vue'
import {Workbook} from 'exceljs'
import {useStudentStore} from '../stores/student.js'
import {useFileStore} from '../stores/file.js'
import {STUDENT_COL_ALIASES} from '../data/columnAliases'
import {isValidIdentityPart} from '../services/studentId'
import {describeBulkResult} from '../utils/bulkImportResult'
import {detectColumns, isBlankRow, parseCsv} from '../services/spreadsheet'
import {useSheetFile} from '../composables/useSheetFile'
import {detectNeisForm, toRosterTable} from '../services/neisImport'
import {save} from '@tauri-apps/plugin-dialog'
import {SAMPLE_CSV} from '../data/sampleStudentCsv.ts'

const COL_ALIASES = STUDENT_COL_ALIASES

const emit = defineEmits(['close', 'imported'])

const studentStore = useStudentStore()
const fileStore = useFileStore()

const dragging = ref(false)
const fileName = ref('')
const parseError = ref('')
const importing = ref(false)
const importResult = ref(null)

const rawHeaders = ref([])
const rawData = ref([])
const colMap = ref({grade: null, classNum: null, number: null, name: null})

const fileInputRef = ref(null)

const FIELD_LABELS = {grade: '학년', classNum: '반', number: '번호', name: '이름'}

const allMapped = computed(() =>
    Object.values(colMap.value).every(v => v !== null)
)

// 데이터 첫 행의 파일 행 번호. 오류 행 안내가 파일과 같은 번호를 쓰게 한다.
const dataFirstRow = ref(2)
// 나이스 엑셀로 인식했을 때만 채운다. 명단 표는 빈 행·같은 학생 행을 뺀 것이라
// rawData[i]의 파일 행 번호를 따로 들고 있다.
const detectedNeisForm = ref(null)
const neisRowNumbers = ref(null)
const rowNo = (i) => neisRowNumbers.value ? neisRowNumbers.value[i] : dataFirstRow.value + i

// 전체 파싱 결과 (allMapped일 때만 계산)
const parsedRows = computed(() => {
  if (!allMapped.value || rawData.value.length === 0) return []
  const {grade: gi, classNum: ci, number: ni, name: nmi} = colMap.value
  const result = []
  rawData.value.forEach((row, i) => {
    const grade = Number(row[gi])
    const classNum = Number(row[ci])
    const number = Number(row[ni])
    const name = String(row[nmi] ?? '').trim()
    const isEmpty = (v) => v == null || String(v).trim() === ''
    if (isEmpty(row[gi]) && isEmpty(row[ci]) && isEmpty(row[ni]) && !name) return
    const errs = []
    // 정수 판정까지 공용 규칙으로 통일한다. 예전에는 >= 1만 봐서 1.5 같은 값이
    // 프론트를 통과한 뒤 백엔드 i64 역직렬화에서 영문 오류로 배치 전체가 실패했다.
    if (!isValidIdentityPart(grade)) errs.push('학년 오류')
    if (!isValidIdentityPart(classNum)) errs.push('반 오류')
    if (!isValidIdentityPart(number)) errs.push('번호 오류')
    if (!name) errs.push('이름 없음')
    result.push({
      grade, classNum, number, name,
      _row: rowNo(i),
      _error: errs.length > 0 ? errs.join(', ') : null,
    })
  })
  return result
})

const validRows = computed(() => parsedRows.value.filter(r => !r._error))
const errorRows = computed(() => parsedRows.value.filter(r => r._error))

// 우측 패널용: 최대 4행, 매핑 미완료여도 raw값 표시
const livePreviewRows = computed(() => {
  if (rawData.value.length === 0) return []
  // 빈 행은 보여 주지 않되 행 번호는 파일 그대로 둔다(파일 읽기가 빈 행을 남기므로 여기서 거른다).
  return rawData.value
      .map((row, i) => ({row, n: rowNo(i)}))
      .filter(({row}) => !isBlankRow(row))
      .slice(0, 4)
      .map(({row, n}) => ({
    _row: n,
    grade: colMap.value.grade !== null ? row[colMap.value.grade] : null,
    classNum: colMap.value.classNum !== null ? row[colMap.value.classNum] : null,
    number: colMap.value.number !== null ? row[colMap.value.number] : null,
    name: colMap.value.name !== null ? String(row[colMap.value.name] ?? '') : null,
  }))
})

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
    for (const row of csvRows) {
      worksheet.addRow(row)
    }
    const buffer = await workbook.xlsx.writeBuffer()
    const data = bufferToBase64(buffer)
    await fileStore.writeBytesFile(path, data)
  } catch (e) {
    parseError.value = '샘플 파일 저장 실패: ' + String(e)
  }
}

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

// 파일 읽기·읽는 중 막기·오류 문구는 공용 경로가 맡는다(#113).
const {reading, readFile: processFile} = useSheetFile({
  onStart: (file) => {
    fileName.value = file.name
    parseError.value = ''
    importResult.value = null
    rawHeaders.value = []
    rawData.value = []
    detectedNeisForm.value = null
    neisRowNumbers.value = null
  },
  onError: (message) => { parseError.value = message },
  onTable: ({rows, firstRow}) => {
    // 1행을 한 번 들여다본다. 나이스 엑셀이면 학년·반·번호·이름만 뽑은 4열 표로 바꿔
    // 넘긴다. 검증·미리보기·저장은 일반 파일과 같은 길이다.
    const form = detectNeisForm(rows[0], 'studentRoster')
    if (form) {
      const t = toRosterTable(form, rows[0], rows.slice(1), firstRow)
      detectedNeisForm.value = form
      if (t.rows.length === 0) {
        // 비어 있는 화면만 남기지 않는다(영역 일괄배정과 같은 문구).
        parseError.value = '유효한 학생 데이터가 없습니다. 학년·반·번호·이름을 모두 확인해 주세요.'
        return
      }
      neisRowNumbers.value = t.rowNumbers
      rawHeaders.value = t.headers
      rawData.value = t.rows
      colMap.value = {grade: 0, classNum: 1, number: 2, name: 3}
      return
    }
    rawHeaders.value = rows[0].map(h => String(h ?? '').trim())
    rawData.value = rows.slice(1)
    dataFirstRow.value = firstRow + 1
    autoDetectColumns()
  },
})

function resetFile() {
  fileName.value = ''
  rawHeaders.value = []
  rawData.value = []
  colMap.value = {grade: null, classNum: null, number: null, name: null}
  detectedNeisForm.value = null
  neisRowNumbers.value = null
  parseError.value = ''
  importResult.value = null
}

function autoDetectColumns() {
  colMap.value = detectColumns(rawHeaders.value, COL_ALIASES)
}

async function doImport() {
  const rows = validRows.value
  if (rows.length === 0) return

  importing.value = true
  try {
    const students = rows.map(r => ({
      grade: r.grade,
      class_num: r.classNum,
      number: r.number,
      name: r.name,
    }))
    const bulk = await studentStore.bulkUpsertStudents(students)
    importResult.value = {summary: describeBulkResult(bulk), total: rows.length}
    emit('imported')
  } catch (e) {
    parseError.value = '가져오기 실패: ' + (e?.message ?? String(e))
  } finally {
    importing.value = false
  }
}

</script>

<template>
  <!-- 일괄 추가는 열 매핑과 미리보기를 나란히 보는 화면이라 넓은 모달이다. 너비는 가장 넓은 모달(CellHistoryModal)과
       같은 1280px · 상한 95vw. 높이는 내용만큼(공통 상한 min(95vh, 100vh - 3rem)) — 파일을 고르기 전에는 내용이 짧다. -->
  <BaseModal title="학생 일괄 추가" width="95vw" max-width="95vw" height="95vh" @close="emit('close')">

      <!-- 항상 DOM에 존재하는 숨김 파일 입력 -->
      <input
          ref="fileInputRef"
          type="file"
          accept=".csv,.xlsx,.xls"
          class="hidden"
          @change="onFileChange"
      />

      <!-- 바디 -->
      <div class="flex-1 overflow-y-auto min-h-0 px-6 py-5 [scrollbar-gutter:stable] flex flex-col gap-4">

        <!-- 샘플 다운로드 (항상 표시) -->
        <div class="flex items-center justify-between gap-3">
          <div class="text-base text-ink-4 leading-relaxed [&_p]:m-0">
            <p>학생 명단이 담긴 CSV 또는 엑셀 파일을 업로드해 주세요.</p>
            <p>파일 내에 '학년, 반, 번호, 이름' 열이 포함되어 있는지 확인해 주세요. 나이스에서 다운로드 받은 엑셀 파일도 그대로 넣을 수 있습니다.</p>
            <p>사용할 수 있는 나이스 엑셀 파일과 다운로드 경로는 '가져오기' 탭을 참조해 주세요.</p>
          </div>
          <button type="button"
              class="btn-secondary"
              @click="downloadSample"
          >
            <Download :size="16"/>
            샘플 파일 다운로드
          </button>
        </div>

        <!-- 파일 미선택: 드롭존 -->
        <button
            type="button"
            v-if="!rawHeaders.length"
            class="w-full flex-1 bg-transparent text-center border border-dashed border-line rounded-card py-12 px-6 flex flex-col items-center justify-center gap-2 cursor-pointer transition-colors duration-150 hover:border-blue-edge hover:bg-glass-hover"
            :class="dragging ? 'border-blue-edge bg-blue/4' : ''"
            @dragover="onDragOver"
            @dragleave="onDragLeave"
            @drop="onDrop"
            :disabled="reading"
            @click="fileInputRef.click()"
        >
          <FileSpreadsheet :size="32" class="text-ink-5"/>
          <span class="block text-base text-ink-3 m-0">
            파일을 여기에 드래그하거나 <span class="text-ink-2 underline">파일 선택</span>
          </span>
          <span class="block text-base text-ink-5 m-0">CSV, XLSX 지원</span>
        </button>

        <!-- 파일 선택됨: 2단 레이아웃 -->
        <!-- 반응형 2열 그리드: 넓으면 열 매핑 | 미리보기, 좁으면 위아래로 쌓는다(개요 화면과 같은 lg 기준). -->
        <div v-else class="grid grid-cols-1 lg:grid-cols-2 gap-4 items-stretch">

          <!-- 좌: 열 매핑 -->
          <div class="min-w-0">
            <div class="h-full bg-base border border-line rounded-card p-5 flex flex-col gap-3">
              <div class="flex items-center justify-between">
                <p class="text-base font-semibold text-ink-3 m-0 ">열 매핑 확인</p>
                <button type="button"
                    class="btn-secondary"
                    @click="resetFile();"
                >
                  <FileSpreadsheet :size="16"/>
                  파일 초기화
                </button>
              </div>
              <p class="text-base text-ink-4 -mt-1.5 truncate m-0">📄 {{ fileName }}</p>
              <div class="flex flex-col gap-2">
                <div
                    v-for="(label, field) in FIELD_LABELS"
                    :key="field"
                    class="flex items-center gap-2"
                >
                  <label :for="`bulk-col-${field}`" class="text-base font-semibold text-ink-2 w-9 shrink-0">{{ label }}</label>
                  <!-- 매핑 상태는 옆 배지(자동/미선택)가 알린다 -->
                  <select
                      :id="`bulk-col-${field}`"
                      class="ui-input flex-1 min-w-0 w-auto cursor-pointer"
                      :value="colMap[field] ?? ''"
                      :disabled="!!detectedNeisForm"
                      @change="colMap[field] = $event.target.value === '' ? null : Number($event.target.value)"
                  >
                    <option value="">— 선택 안 됨 —</option>
                    <option
                        v-for="(header, idx) in rawHeaders"
                        :key="idx"
                        :value="idx"
                    >{{ header || `(${idx + 1}번째 열)` }}
                    </option>
                  </select>
                  <span
                      v-if="colMap[field] !== null"
                      class="badge badge--green shrink-0"
                  >자동</span>
                  <span
                      v-else
                      class="badge badge--amber shrink-0"
                  >미선택</span>
                </div>
              </div>
            </div>
          </div>

          <!-- 우: 실시간 미리보기 -->
          <div class="min-w-0">
            <div class="h-full bg-base border border-line rounded-card p-5 flex flex-col gap-3">
              <!-- 행간만큼 글자가 내려앉는다 — 당겨 옆 패널(단추 윗변)과 같은 위 여백(p-5)에 맞춘다(실측) -->
            <p class="text-base font-semibold text-ink-3 m-0 -mt-1">미리보기</p>
              <p class="text-base text-ink-4 -mt-1.5 m-0">
                <template v-if="allMapped">
                  총 {{ parsedRows.length }}행
                  <span v-if="errorRows.length > 0" class="text-red">(오류 {{ errorRows.length }}행 제외)</span>
                </template>
                <template v-else>열 매핑을 완료하면 전체 인원이 표시됩니다.</template>
              </p>
              <div class="border border-line rounded-btn overflow-hidden">
                <table class="w-full border-collapse [&_tr:last-child_td]:border-b-0">
                  <thead>
                  <!-- table header: 학생 데이터 미리보기 -->
                  <tr>
                    <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left ">행</th>
                    <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left ">학년</th>
                    <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left ">반</th>
                    <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left ">번호</th>
                    <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left ">이름</th>
                  </tr>
                  </thead>
                  <tbody>
                  <!-- 붙여넣은 줄을 훑는 표다. 어느 줄을 보는 중인지 짚이게 한다. -->
                  <tr v-for="row in livePreviewRows" :key="row._row" class="row-hover">
                    <td class="text-base text-ink-4 py-2 px-2.5 border-b border-line-soft">{{ row._row }}</td><!-- table cell preview -->
                    <td class="text-base py-2 px-2.5 border-b border-line-soft" :class="row.grade === null ? 'text-ink-4' : 'text-ink-2'">{{ row.grade ?? '—' }}</td><!-- table cell preview -->
                    <td class="text-base py-2 px-2.5 border-b border-line-soft" :class="row.classNum === null ? 'text-ink-4' : 'text-ink-2'">{{ row.classNum ?? '—' }}</td><!-- table cell preview -->
                    <td class="text-base py-2 px-2.5 border-b border-line-soft" :class="row.number === null ? 'text-ink-4' : 'text-ink-2'">{{ row.number ?? '—' }}</td><!-- table cell preview -->
                    <td class="text-base py-2 px-2.5 border-b border-line-soft" :class="row.name === null ? 'text-ink-4' : 'text-ink-2'">{{ row.name ?? '—' }}</td><!-- table cell preview -->
                  </tr>
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        </div>

        <!-- 오류 -->
        <div v-if="parseError" class="msg-error flex items-center gap-2">
          <AlertCircle :size="15"/>
          {{ parseError }}
        </div>

        <!-- 가져오기 결과 -->
        <div v-if="importResult" class="msg-success flex items-center gap-2">
          <CheckCircle2 :size="15"/>
          {{ importResult.summary || '변경된 내용이 없습니다.' }}
        </div>

      </div>

      <template #footer>
        <div class="flex items-center justify-end gap-2 w-full">
        <button type="button" class="btn-secondary" @click="emit('close')">닫기</button>
        <button type="button"
            class="btn-primary"
            :disabled="!allMapped || validRows.length === 0 || importing || !!importResult"
            @click="doImport"
        >
          <Upload :size="15"/>
          {{ importing ? '가져오는 중...' : `${allMapped ? validRows.length : 0}명 가져오기` }}
        </button>
        </div>
      </template>
  </BaseModal>
</template>
