<script setup>
/**
 * 치환 규칙·유의어 일괄 추가(#76). 틀은 StudentBulkImportModal과 같다 — 안내 + 샘플 다운로드,
 * 드롭존, 파일을 고르면 좌: 열 매핑 / 우: 미리보기, 바닥: 닫기 + "N개 가져오기".
 *
 * 프론트는 열만 짝짓는다. 각 행의 값 해석(O/X·우선순위)과 추가/갱신/오류 판정은 Rust가 하고
 * (`preview`), 같은 판정으로 저장한다(`commit`). 미리보기와 저장이 다르게 판정하지 않도록
 * 프론트에서 같은 규칙을 다시 구현하지 말 것.
 */
import {computed, ref, watch} from 'vue'
import {AlertCircle, CheckCircle2, Download, FileSpreadsheet, Upload} from '@lucide/vue'
import BaseModal from './BaseModal.vue'
import {Workbook} from 'exceljs'
import {useFileStore} from '../stores/file.js'
import {bufferToBase64, decodeCsvBytes, loadXlsxRows, parseCsv} from '../services/spreadsheet'
import {save} from '@tauri-apps/plugin-dialog'

const props = defineProps({
  /** 'replace' | 'synonym' — 미리보기 표의 모양만 가른다. */
  kind: {type: String, required: true},
  /** src/data/ruleImport.ts의 명세 */
  spec: {type: Object, required: true},
  /** (rows) => Promise<{items, summary}> — Rust 판정. 저장하지 않는다. */
  preview: {type: Function, required: true},
  /** (rows) => Promise<{added, updated, skipped}> — 같은 판정으로 저장한다. */
  commit: {type: Function, required: true},
})

const emit = defineEmits(['close', 'imported'])

const fileStore = useFileStore()

const dragging = ref(false)
const fileName = ref('')
const parseError = ref('')
const importing = ref(false)
const importResult = ref(null)

const rawHeaders = ref([])
const rawData = ref([])
const colMap = ref({})

const fileInputRef = ref(null)

const allMapped = computed(() =>
    props.spec.fields.every(f => !f.required || colMap.value[f.key] != null)
)

// Rust로 넘기는 행. 값은 원문 문자열 그대로 둔다(해석은 Rust).
const mappedRows = computed(() => {
  if (!allMapped.value) return []
  const out = []
  rawData.value.forEach((row, i) => {
    const r = {row: i + 2}
    let blank = true
    for (const f of props.spec.fields) {
      const idx = colMap.value[f.key]
      const v = idx == null ? '' : String(row[idx] ?? '')
      if (v.trim() !== '') blank = false
      r[f.key] = v
    }
    if (!blank) out.push(r)
  })
  return out
})

const previewing = ref(false)
const previewResult = ref(null)
let previewSeq = 0

watch(mappedRows, async (rows) => {
  const seq = ++previewSeq
  previewResult.value = null
  if (!rows.length) return
  previewing.value = true
  try {
    const res = await props.preview(rows)
    if (seq === previewSeq) previewResult.value = res
  } catch (e) {
    if (seq === previewSeq) parseError.value = '미리보기 실패: ' + String(e)
  } finally {
    if (seq === previewSeq) previewing.value = false
  }
})

const summary = computed(() => previewResult.value?.summary ?? null)
const importable = computed(() => summary.value ? summary.value.add + summary.value.update : 0)

const STATUS_BADGE = {
  add: {label: '추가', cls: 'badge--green'},
  update: {label: '갱신', cls: 'badge--amber'},
  same: {label: '변경 없음', cls: 'badge--muted'},
  error: {label: '오류', cls: 'badge--red'},
}

async function downloadSample() {
  try {
    const path = await save({
      title: '샘플 파일 저장',
      defaultPath: props.spec.sampleFileName,
      filters: [{name: 'Excel 파일', extensions: ['xlsx']}],
    })
    if (!path) return
    const workbook = new Workbook()
    const worksheet = workbook.addWorksheet('예시')
    for (const row of props.spec.sampleRows) worksheet.addRow(row)
    const buffer = await workbook.xlsx.writeBuffer()
    await fileStore.writeBytesFile(path, bufferToBase64(buffer))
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

function processFile(file) {
  fileName.value = file.name
  parseError.value = ''
  importResult.value = null
  rawHeaders.value = []
  rawData.value = []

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
  reader.onload = async (ev) => {
    try {
      const rows = ext === 'csv'
          ? parseCsv(decodeCsvBytes(ev.target.result))
          : await loadXlsxRows(ev.target.result)
      if (rows.length < 2) {
        parseError.value = '데이터가 없습니다. 헤더 행 포함 최소 2행이 필요합니다.'
        return
      }
      rawHeaders.value = rows[0].map(h => String(h ?? '').trim())
      rawData.value = rows.slice(1)
      autoDetectColumns()
    } catch (err) {
      parseError.value = '파일을 파싱하는 중 오류가 발생했습니다: ' + err.message
    }
  }
  reader.onerror = () => {
    parseError.value = '파일을 읽지 못했습니다. 파일이 열려 있거나 접근 권한이 없을 수 있습니다.'
  }
  reader.readAsArrayBuffer(file)
}

function resetFile() {
  fileName.value = ''
  rawHeaders.value = []
  rawData.value = []
  colMap.value = {}
  parseError.value = ''
  importResult.value = null
}

function autoDetectColumns() {
  const map = {}
  rawHeaders.value.forEach((header, idx) => {
    const h = header.toLowerCase().replace(/\s/g, '')
    for (const f of props.spec.fields) {
      if (map[f.key] == null && f.aliases.includes(h)) map[f.key] = idx
    }
  })
  colMap.value = map
}

async function doImport() {
  if (!importable.value) return
  importing.value = true
  try {
    importResult.value = await props.commit(mappedRows.value)
    emit('imported')
  } catch (e) {
    parseError.value = '가져오기 실패: ' + String(e)
  } finally {
    importing.value = false
  }
}

defineExpose({processFile})
</script>

<template>
  <BaseModal :title="spec.title" max-width="860px" @close="emit('close')">

    <input
        ref="fileInputRef"
        type="file"
        accept=".csv,.xlsx,.xls"
        class="hidden"
        @change="onFileChange"
    />

    <div class="flex-1 overflow-y-auto min-h-0 px-6 py-5 [scrollbar-gutter:stable] flex flex-col gap-4">

      <!-- 안내 + 샘플 다운로드 (항상 표시) -->
      <div class="flex items-center justify-between gap-3">
        <div class="text-base text-ink-4 leading-relaxed [&_p]:m-0">
          <p v-for="line in spec.intro" :key="line">{{ line }}</p>
        </div>
        <button type="button" class="btn-secondary shrink-0" @click="downloadSample">
          <Download :size="16"/>
          샘플 파일 다운로드
        </button>
      </div>

      <!-- 파일 미선택: 드롭존 -->
      <button
          type="button"
          v-if="!rawHeaders.length"
          class="w-full bg-transparent text-center border border-dashed border-line rounded-card py-12 px-6 flex flex-col items-center gap-2 cursor-pointer transition-colors duration-150 hover:border-blue-edge hover:bg-glass-hover"
          :class="dragging ? 'border-blue-edge bg-blue/4' : ''"
          @dragover="onDragOver"
          @dragleave="onDragLeave"
          @drop="onDrop"
          @click="fileInputRef.click()"
      >
        <FileSpreadsheet :size="32" class="text-ink-5"/>
        <span class="block text-base text-ink-3 m-0">
          파일을 여기에 드래그하거나 <span class="text-ink-2 underline">파일 선택</span>
        </span>
        <span class="block text-base text-ink-5 m-0">CSV, XLSX 지원</span>
      </button>

      <!-- 파일 선택됨: 2단 레이아웃 -->
      <div v-else class="flex gap-4 items-stretch">

        <!-- 좌: 열 매핑 -->
        <div class="w-[300px] shrink-0">
          <div class="h-full bg-base border border-line rounded-card py-4 px-5 flex flex-col gap-3">
            <div class="flex items-center justify-between">
              <p class="text-base font-semibold text-ink-3 m-0">열 매핑 확인</p>
              <button type="button" class="btn-secondary" @click="resetFile">
                <FileSpreadsheet :size="16"/>
                파일 초기화
              </button>
            </div>
            <p class="text-base text-ink-4 -mt-1.5 truncate m-0">📄 {{ fileName }}</p>
            <div class="flex flex-col gap-2">
              <div v-for="f in spec.fields" :key="f.key" class="flex items-center gap-2">
                <label :for="`rule-col-${f.key}`" class="text-base font-semibold text-ink-2 w-[4.5rem] shrink-0">{{ f.header }}</label>
                <select
                    :id="`rule-col-${f.key}`"
                    class="ui-input flex-1 min-w-0 w-auto cursor-pointer"
                    :value="colMap[f.key] ?? ''"
                    @change="colMap = {...colMap, [f.key]: $event.target.value === '' ? null : Number($event.target.value)}"
                >
                  <option value="">— 선택 안 됨 —</option>
                  <option v-for="(header, idx) in rawHeaders" :key="idx" :value="idx">
                    {{ header || `(${idx + 1}번째 열)` }}
                  </option>
                </select>
                <!-- badge: 매핑 상태 -->
                <span v-if="colMap[f.key] != null" class="badge badge--green shrink-0">자동</span>
                <span v-else-if="f.required" class="badge badge--amber shrink-0">미선택</span>
                <span v-else class="badge badge--muted shrink-0">선택</span>
              </div>
            </div>
          </div>
        </div>

        <!-- 우: 미리보기 (Rust 판정) -->
        <div class="flex-1 min-w-0">
          <div class="h-full bg-base border border-line rounded-card py-4 px-5 flex flex-col gap-3">
            <p class="text-base font-semibold text-ink-3 m-0">미리보기</p>
            <p class="text-base text-ink-4 -mt-1.5 m-0">
              <template v-if="!allMapped">필수 열을 고르면 추가·갱신될 항목이 표시됩니다.</template>
              <template v-else-if="previewing && !summary">확인하는 중...</template>
              <template v-else-if="summary">
                추가 {{ summary.add }} · 갱신 {{ summary.update }} · 변경 없음 {{ summary.same }}
                <span v-if="summary.error > 0" class="text-red">· 오류 {{ summary.error }} (제외)</span>
              </template>
            </p>
            <div v-if="previewResult" class="border border-line rounded-btn overflow-y-auto max-h-[300px]">
              <table class="w-full border-collapse [&_tr:last-child_td]:border-b-0">
                <thead class="sticky top-0">
                <tr>
                  <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left w-12">행</th>
                  <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left w-20">상태</th>
                  <template v-if="kind === 'replace'">
                    <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left">규칙</th>
                  </template>
                  <template v-else>
                    <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left">그룹</th>
                    <th class="text-caption font-semibold text-ink-4 py-2 px-2.5 bg-base border-b border-line text-left">단어</th>
                  </template>
                </tr>
                </thead>
                <tbody>
                <tr v-for="(it, i) in previewResult.items" :key="i" class="row-hover align-top">
                  <td class="text-base text-ink-4 py-2 px-2.5 border-b border-line-soft tabular-nums">{{ it.rowLabel }}</td><!-- table cell preview -->
                  <td class="py-2 px-2.5 border-b border-line-soft">
                    <span class="badge" :class="STATUS_BADGE[it.status].cls">{{ STATUS_BADGE[it.status].label }}</span>
                  </td>
                  <!-- 치환 규칙: 찾을 말 → 바꿀 말 + 속성 -->
                  <td v-if="kind === 'replace'" class="text-base text-ink-2 py-2 px-2.5 border-b border-line-soft min-w-0"><!-- table cell preview -->
                    <div class="flex items-center gap-1.5 flex-wrap">
                      <span class="break-all" :class="it.isRegex ? 'font-mono' : ''">{{ it.oldText || '(빈 칸)' }}</span>
                      <span class="text-ink-5">→</span>
                      <span class="break-all">{{ it.newText === '' ? '(빈 칸)' : it.newText.trim() === '' ? '(공백)' : it.newText }}</span>
                      <span v-if="it.isRegex" class="badge badge--blue">정규식</span>
                      <span v-if="it.enabled === false" class="badge badge--muted">꺼짐</span>
                      <span v-if="it.priority" class="badge badge--muted">우선 {{ it.priority }}</span>
                    </div>
                    <p v-if="it.changes?.length" class="text-caption text-amber m-0 mt-0.5">{{ it.changes.join(' · ') }}</p>
                    <p v-if="it.message" class="text-caption text-red m-0 mt-0.5">{{ it.message }}</p>
                  </td>
                  <!-- 유의어: 그룹 / 단어 -->
                  <template v-else>
                    <td class="text-base text-ink-2 py-2 px-2.5 border-b border-line-soft whitespace-nowrap">{{ it.group || '(빈 칸)' }}</td><!-- table cell preview -->
                    <td class="text-base text-ink-2 py-2 px-2.5 border-b border-line-soft"><!-- table cell preview -->
                      {{ it.words.join(' · ') }}
                      <p v-if="it.added?.length || it.removed?.length" class="text-caption m-0 mt-0.5">
                        <span v-if="it.added?.length" class="text-green">+ {{ it.added.join(', ') }}</span>
                        <span v-if="it.added?.length && it.removed?.length" class="text-ink-5"> · </span>
                        <span v-if="it.removed?.length" class="text-red">− {{ it.removed.join(', ') }}</span>
                      </p>
                      <p v-if="it.message" class="text-caption text-red m-0 mt-0.5">{{ it.message }}</p>
                    </td>
                  </template>
                </tr>
                </tbody>
              </table>
            </div>
          </div>
        </div>
      </div>

      <!-- 유의어 갱신은 단어 목록을 바꾼다 — 빠지는 단어가 있으면 미리 알린다 -->
      <div v-if="kind === 'synonym' && summary?.removedWords > 0" class="msg-warning flex items-center gap-2">
        <AlertCircle :size="15"/>
        갱신되는 그룹은 단어 목록이 파일 내용으로 바뀝니다. 파일에 없는 단어 {{ summary.removedWords }}개가 그룹에서 빠집니다.
      </div>

      <div v-if="parseError" class="msg-error flex items-center gap-2">
        <AlertCircle :size="15"/>
        {{ parseError }}
      </div>

      <div v-if="importResult" class="msg-success flex items-center gap-2">
        <CheckCircle2 :size="15"/>
        {{ importResult.added }}{{ spec.unit }} 추가, {{ importResult.updated }}{{ spec.unit }} 갱신됨.
        <template v-if="importResult.skipped > 0">오류 {{ importResult.skipped }}건은 건너뛰었습니다.</template>
      </div>

    </div>

    <template #footer>
      <div class="flex items-center justify-end gap-2 w-full">
        <button type="button" class="btn-secondary" @click="emit('close')">닫기</button>
        <button type="button"
            class="btn-primary"
            :disabled="!importable || importing || previewing || !!importResult"
            @click="doImport"
        >
          <Upload :size="15"/>
          {{ importing ? '가져오는 중...' : `${importable}${spec.unit} 가져오기` }}
        </button>
      </div>
    </template>
  </BaseModal>
</template>
