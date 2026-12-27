<script setup>
import {computed, onActivated, ref} from 'vue'
import {save} from '@tauri-apps/plugin-dialog'
import {useAreaStore} from '../stores/area.js'
import {useRecordStore} from '../stores/record.js'
import {useFileStore} from '../stores/file.js'
import {extractTopic, isBlankText} from '../services/recordText'
import {revealItemInDir} from '@tauri-apps/plugin-opener'
import {Workbook} from 'exceljs'
import {bufferToBase64} from '../services/spreadsheet'
import {splitPath} from '../utils/pathLabel'
import WizardLayout from '../components/WizardLayout.vue'
import UiChoiceCard from '../components/ui/UiChoiceCard.vue'
import UiSwitch from '../components/ui/UiSwitch.vue'
import {FileDown, Info, Loader2} from '@lucide/vue'
import {useLiveSelection} from '../composables/freshness'

// ── 스토어 ────────────────────────────────────────────────────

const areaStore = useAreaStore()
const recordStore = useRecordStore()
const fileStore = useFileStore()

// ── 상태 ──────────────────────────────────────────────────────

const step = ref(1)
// 영역은 여러 개 고를 수 있다. 한 시트에 학생마다 한 페이지로 이어 붙이고, 학생 블록 안에서
// 고른 영역의 활동을 영역 순서대로 나열한다(영역이 둘 이상이면 영역 이름 줄을 넣는다).
const selectedAreaIds = ref([])
const students = ref([])        // 고른 영역들의 배정 학생 합집합, 학년·반·번호 순
const activityCount = ref(0)    // 고른 영역들의 서로 다른 활동 수
const previewEnabled = ref(true)
// 미리보기를 읽을 때의 영역. 머리글·파일 이름·요약은 이것만 쓴다(읽는 중 선택이 바뀌어도 어긋나지 않게).
const loadedAreas = ref([])
const previewRows = ref([])  // { studentId, grade, classNum, number, name, activityId, activityName, hasContent, topic }

const exporting = ref(false)
const exportResult = ref(null)
const exportError = ref('')
const isNavigating = ref(false)

// ── 데이터 로드 — KeepAlive로 남으므로 들어올 때마다 영역 목록을 다시 읽는다 ──────────────────────────────────────────

onActivated(async () => {
  // 지난번 오류가 다시 읽기에 성공한 뒤에도 남지 않게 먼저 비운다.
  exportError.value = ''
  // 미리보기·내보내기 단계에 머문 채 다른 화면에서 기록을 고쳤을 수 있다. 옛 데이터로 내보내지 않도록
  // 돌아올 때마다 다시 읽는다(내보내기는 미리보기 데이터를 그대로 쓴다). 그사이 지워진 영역은 선택에서 뺀다.
  // 다시 읽는 동안은 isNavigating으로 다음·내보내기 단추를 막는다 — 영역 목록을 읽는 동안도 포함한다.
  const refresh = (step.value === 2 || step.value === 3) && !isNavigating.value
  if (refresh) isNavigating.value = true
  try {
    try {
      await areaStore.fetchAreas()
    } catch (e) {
      exportError.value = `영역 목록을 불러오지 못했습니다: ${e}`
      // 미리보기·내보내기 단계였다면 옛 데이터가 남은 채 내보낼 수 있으니 1단계로 돌린다(오류는 1단계에 뜬다).
      if (refresh) step.value = 1
      return
    }
    if (!refresh) return
    selectedAreaIds.value = selectedAreaIds.value.filter(id => areaStore.areas.some(a => a.id === id))
    if (!selectedAreaIds.value.length) {
      step.value = 1
      return
    }
    try {
      // 사용자가 직접 고친 활동주제는 다시 읽은 뒤에도 남긴다(그 칸에 여전히 기록이 있을 때).
      const edited = new Map(previewRows.value.filter(r => r.topic !== r.autoTopic).map(r => [`${r.studentId}:${r.activityId}`, r.topic]))
      await loadSelection()
      for (const r of previewRows.value) {
        const t = edited.get(`${r.studentId}:${r.activityId}`)
        if (t !== undefined && r.hasContent) r.topic = t
      }
    } catch {
      // 다시 읽지 못하면 1단계로 돌아가기만 한다. 오류 문구는 띄우지 않는다(2026-12-27 소유자 결정) —
      // 옛 데이터로 내보내는 길은 단계를 되돌리는 것으로 이미 막혔고, 다음 단추를 다시 누르면 그 실패는 1단계에 뜬다.
      step.value = 1
    }
  } finally {
    if (refresh) isNavigating.value = false
  }
})

// ── Computed ──────────────────────────────────────────────────

// 고른 순서가 아니라 영역 목록 순서로 둔다 — 체크를 어떤 순서로 했든 결과가 같아야 한다.
const selectedAreas = computed(() => areaStore.areas.filter(a => selectedAreaIds.value.includes(a.id)))
const multiArea = computed(() => loadedAreas.value.length > 1)
useLiveSelection(selectedAreaIds, () => areaStore.loading || areaStore.error ? null : areaStore.areas.map(a => a.id))

const canGoNext = computed(() => {
  if (step.value === 1) return selectedAreaIds.value.length > 0
  if (step.value === 2) return true
  return false
})

// previewRows를 학생 단위로 그룹핑
const previewGroups = computed(() => {
  const map = new Map()
  for (const row of previewRows.value) {
    if (!map.has(row.studentId)) {
      map.set(row.studentId, {
        studentId: row.studentId,
        grade: row.grade,
        classNum: row.classNum,
        number: row.number,
        name: row.name,
        rows: [],
      })
    }
    map.get(row.studentId).rows.push(row)
  }
  return [...map.values()]
})

// ── 네비게이션 ────────────────────────────────────────────────

// 고른 영역들의 격자를 읽어 미리보기·내보내기 데이터를 만든다.
async function loadSelection() {
  // 영역마다 격자를 읽는다. 하나라도 실패하면 다음 단계로 가지 않는다(일부 영역이 빠진 체크리스트를 만들지 않는다).
  const grids = []
  const areas = selectedAreas.value
  for (const area of areas) {
    grids.push({area, grid: await recordStore.readAreaGrid(area.id)})
  }
  const byStudent = new Map() // studentId → {student, rows, seen:Set(activityId)}
  const activityIds = new Set()
  for (const {area, grid} of grids) {
    const recordOf = new Map(grid.records.map(r => [`${r.student_id}:${r.activity_id}`, r]))
    for (const student of grid.students) {
      if (!byStudent.has(student.id)) byStudent.set(student.id, {student, rows: [], seen: new Set()})
      const entry = byStudent.get(student.id)
      for (const activity of grid.activities) {
        activityIds.add(activity.id)
        // 같은 활동이 여러 영역에 속하면 학생의 기록은 하나다 — 처음 나온 영역에 한 번만 적는다.
        if (entry.seen.has(activity.id)) continue
        entry.seen.add(activity.id)
        const raw = recordOf.get(`${student.id}:${activity.id}`)?.content ?? ''
        const content = isBlankText(raw) ? '' : raw.trim()
        entry.rows.push({
          studentId: student.id,
          grade: student.grade,
          classNum: student.class_num,
          number: student.number,
          name: student.name,
          areaName: area.name,
          activityId: activity.id,
          activityName: activity.name,
          hasContent: !!content,
          topic: content ? extractTopic(content) : '',
          autoTopic: content ? extractTopic(content) : '', // 사용자가 고쳤는지 가리는 기준
        })
      }
    }
  }
  const ordered = [...byStudent.values()].sort((a, b) =>
      a.student.grade - b.student.grade || a.student.class_num - b.student.class_num || a.student.number - b.student.number)
  loadedAreas.value = areas
  students.value = ordered.map(e => e.student)
  activityCount.value = activityIds.size
  previewRows.value = ordered.flatMap(e => e.rows)
}

async function goNext() {
  if (isNavigating.value) return
  isNavigating.value = true
  // 지난 실패 문구가 성공한 뒤 다음 단계에 남지 않게 한다.
  exportError.value = ''
  try {
    if (step.value === 1) await loadSelection()
    step.value++
  } catch (e) {
    exportError.value = `데이터를 불러오지 못했습니다: ${e}`
  } finally {
    isNavigating.value = false
  }
}

function goPrev() {
  step.value--
}

function resetWizard() {
  step.value = 1
  selectedAreaIds.value = []
  students.value = []
  activityCount.value = 0
  previewRows.value = []
  loadedAreas.value = []
  previewEnabled.value = true
  exportResult.value = null
  exportError.value = ''
  isNavigating.value = false
}

// ── 활동주제 추출 ─────────────────────────────────────────────

// ── 내보내기 헬퍼 ────────────────────────────────────────────

const THIN = {style: 'thin'}
const BORDER_ALL = {top: THIN, left: THIN, bottom: THIN, right: THIN}

function styleCell(cell, {size = 12, bold = false, fill = null, wrapText = false} = {}) {
  cell.font = {name: '맑은 고딕', size, bold}
  cell.alignment = {vertical: 'middle', horizontal: 'left', wrapText}
  if (fill) cell.fill = {type: 'pattern', pattern: 'solid', fgColor: {argb: fill}}
  cell.border = BORDER_ALL
}

// studentRows: 해당 학생의 previewRow 배열
function addStudentBlock(worksheet, student, studentRows, showPreview) {
  // ── 학생 정보 4행 ──────────────────────────────────────────
  const infoData = [
    ['학년', student.grade],
    ['반', student.class_num],
    ['번호', student.number],
    ['이름', student.name],
  ]
  for (const [label, value] of infoData) {
    const row = worksheet.addRow([label, value])
    row.height = 24
    styleCell(row.getCell(1))
    styleCell(row.getCell(2))
  }

  // ── 빈 구분 행 ────────────────────────────────────────────
  const sepRow = worksheet.addRow([])
  sepRow.height = 6

  // ── 활동 헤더 행 ──────────────────────────────────────────
  const headerRow = worksheet.addRow(
      showPreview ? ['활동명', '참여여부', '활동주제'] : ['활동명', '참여여부'],
  )
  headerRow.height = 24
  styleCell(headerRow.getCell(1), {size: 13, bold: true, fill: 'FFD9D9D9'})
  styleCell(headerRow.getCell(2), {size: 13, bold: true, fill: 'FFD9D9D9'})
  if (showPreview) styleCell(headerRow.getCell(3), {size: 13, bold: true, fill: 'FFD9D9D9'})

  // ── 활동 데이터 행 (행 높이 미지정 → Excel 자동 조절) ─────
  // 영역이 둘 이상이면 영역이 바뀌는 곳에 영역 이름 줄을 넣는다.
  let lastArea = null
  for (const pr of studentRows) {
    if (multiArea.value && pr.areaName !== lastArea) {
      lastArea = pr.areaName
      const areaRow = worksheet.addRow(showPreview ? [pr.areaName, '', ''] : [pr.areaName, ''])
      areaRow.height = 22
      worksheet.mergeCells(areaRow.number, 1, areaRow.number, showPreview ? 3 : 2)
      styleCell(areaRow.getCell(1), {bold: true, fill: 'FFF2F2F2'})
    }
    const ox = pr.hasContent ? 'O' : 'X'
    const topic = showPreview ? (pr.topic ?? '') : ''
    const row = worksheet.addRow(
        showPreview ? [pr.activityName, ox, topic] : [pr.activityName, ox],
    )
    styleCell(row.getCell(1), {wrapText: true})       // 활동명: 줄 바꿈
    styleCell(row.getCell(2))
    if (showPreview) styleCell(row.getCell(3), {wrapText: true}) // 활동주제: 줄 바꿈
  }

  // ── 서명 행 (페이지 나누기 기준점) ────────────────────────
  const signRow = worksheet.addRow(
      showPreview ? ['학생 서명', '', ''] : ['학생 서명', ''],
  )
  signRow.height = 30
  styleCell(signRow.getCell(1), {bold: true})
  styleCell(signRow.getCell(2))
  if (showPreview) styleCell(signRow.getCell(3))

  // ── 빈 구분 행 ────────────────────────────────────────────
  const finalRow = worksheet.addRow([])
  finalRow.height = 6

  return finalRow
}

// ── 내보내기 실행 ─────────────────────────────────────────────

async function doExport() {
  if (!students.value.length || isNavigating.value) return
  exportError.value = ''
  exporting.value = true

  try {
    const studentList = students.value
    const showPreview = previewEnabled.value

    const workbook = new Workbook()
    const worksheet = workbook.addWorksheet('체크리스트')

    if (showPreview) {
      worksheet.getColumn(1).width = 26
      worksheet.getColumn(2).width = 12
      worksheet.getColumn(3).width = 40
    } else {
      worksheet.getColumn(1).width = 38
      worksheet.getColumn(2).width = 16
    }

    worksheet.pageSetup = {
      paperSize: 9,
      orientation: 'portrait',
      fitToPage: true,
      fitToWidth: 1,
      fitToHeight: 0,   // 수동 페이지 나누기로 학생 단위 분리
      margins: {left: 0.5, right: 0.5, top: 0.5, bottom: 0.5, header: 0, footer: 0},
    }

    for (let i = 0; i < studentList.length; i++) {
      const student = studentList[i]
      const studentRows = previewRows.value.filter(r => r.studentId === student.id)
      const lastRow = addStudentBlock(worksheet, student, studentRows, showPreview)
      if (i < studentList.length - 1) {
        lastRow.addPageBreak()
      }
    }

    const buffer = await workbook.xlsx.writeBuffer()
    const data = bufferToBase64(buffer)

    const areas = loadedAreas.value
    const areaName = areas.length > 1 ? `${areas[0].name} 외 ${areas.length - 1}개` : (areas[0]?.name ?? '체크리스트')
    const filePath = await save({
      defaultPath: `${areaName}_체크리스트.xlsx`,
      filters: [{name: 'Excel 파일', extensions: ['xlsx']}],
    })

    if (!filePath) {
      exporting.value = false
      return
    }

    await fileStore.writeBytesFile(filePath, data)

    exportResult.value = {
      fileName: splitPath(filePath).name,
      filePath,
      pageCount: studentList.length,
    }
    step.value = 4
  } catch (e) {
    exportError.value = String(e)
  } finally {
    exporting.value = false
  }
}
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">

    <!-- 헤더 -->
    <div class="page-hdr">
      <div class="flex flex-col min-w-0">
        <h2 class="page-title">활동 체크리스트 내보내기(Activity Checklist)</h2>
        <p class="page-desc">학교생활기록부 점검을 위해 활동(Activity)별 키워드 혹은 주제를 추출하여 내보냅니다.</p>
      </div>
    </div>

    <WizardLayout
        :stepCount="3"
        :currentStep="step"
        :canGoNext="canGoNext"
        :isNavigating="isNavigating"
        :busy="isNavigating || exporting"
        :showFooter="!exportResult"
        @prev="goPrev"
        @next="goNext"
    >

      <!-- Step 1: 영역 선택 -->
      <div v-if="step === 1">
        <!-- 단계 안내 → 첫 묶음 24px, 묶음 → 묶음 32px. 내보내기 등 다른 단계 화면과 같은 규칙이다. -->
        <div class="mb-6">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 1. 영역(Area) 선택</h3>
          <p class="text-base text-ink-4 m-0">체크리스트를 만들 영역을 하나 이상 선택하세요. 여러 영역을 고르면 학생마다 한 페이지에 이어서 나열합니다.</p>
        </div>

        <!-- 영역 -->
        <section class="flex flex-col gap-3">
          <h4 class="text-base font-semibold text-ink-2 m-0">영역</h4>
          <p role="alert" v-if="exportError" class="msg-error m-0">{{ exportError }}</p>
          <p v-if="!exportError && areaStore.areas.length === 0" class="text-base text-ink-5 m-0">등록된 영역이 없습니다.</p>
          <div v-else class="grid grid-cards-220 gap-3">
            <UiChoiceCard
                v-for="area in areaStore.areas"
                :key="area.id"
                v-model="selectedAreaIds"
                multiple
                :value="area.id"
                :title="area.name"
                :desc="`활동 ${area.activities.length}개`"
            />
          </div>
          <p v-if="selectedAreaIds.length" class="text-base text-ink-5 m-0">{{ selectedAreaIds.length }}개 영역 선택됨</p>
        </section>

        <!-- 옵션 -->
        <section class="flex flex-col gap-3 mt-8">
          <h4 class="text-base font-semibold text-ink-2 m-0">옵션</h4>
          <div class="card">
            <!-- 첫·끝 줄의 행간만큼 위아래 여백이 커진다 — 당겨 카드 여백(p-6)과 맞춘다(실측) -->
            <label class="flex items-center justify-between gap-4 cursor-pointer -my-1">
              <span class="flex flex-col gap-1">
                <span class="text-base font-medium text-ink">한 줄 미리보기</span>
                <!-- O/X가 무엇인지와 그 중 어디서 주제를 뽑는지는 이어지는 한 문장이다.
                     앞 문장만 화면 설명에 따로 두었더니 둘이 떨어져 읽혔다. -->
                <span class="text-base text-ink-5 leading-relaxed">기재 내용이 있으면 O(참여함), 없으면 X(참여하지 않음)로 표시됩니다. O(참여함)인 활동에 한해 생기부 첫 문장의 활동주제를 추출해 C열에 표시하며, 추출된 문장은 다음 단계에서 직접 고칠 수 있습니다.</span>
              </span>
              <UiSwitch v-model="previewEnabled" class="flex-shrink-0"/>
            </label>
          </div>
        </section>

      </div>

      <!-- Step 2: 미리보기 & 편집 -->
      <div v-else-if="step === 2">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 2. 미리보기 &amp; 편집</h3>
        <p class="text-base text-ink-4 m-0 mb-6">
          활동 참여 여부를 확인하고
          <template v-if="previewEnabled">추출된 활동주제를 직접 수정한 뒤</template>
          내보내기 단계로 이동하세요.
        </p>

        <div class="border border-line rounded-btn overflow-hidden">
          <!-- 열 너비는 colgroup 하나로 정한다. 셀마다 min-w를 주면 활동명이 길 때
               활동주제 칸이 밀려 입력란이 좁아졌다. 참여여부는 글자 한 자라 고정폭이다. -->
          <table class="w-full table-fixed border-collapse text-base">
            <colgroup>
              <col :class="previewEnabled ? 'w-[34%]' : ''">
              <col class="w-[88px]">
              <col v-if="previewEnabled">
            </colgroup>
            <thead>
            <tr>
              <th class="px-3 py-3 bg-base text-ink-4 font-semibold text-left border-b border-line sticky top-0 z-[1]">활동명</th>
              <th class="px-3 py-3 bg-base text-ink-4 font-semibold text-left border-b border-line sticky top-0 z-[1]">참여여부</th>
              <th v-if="previewEnabled" class="px-3 py-3 bg-base text-ink-4 font-semibold text-left border-b border-line sticky top-0 z-[1]">활동주제</th>
            </tr>
            </thead>
            <tbody>
            <template v-for="group in previewGroups" :key="group.studentId">
              <tr class="chk-student-row">
                <td :colspan="previewEnabled ? 3 : 2" class="px-3 py-2 text-base font-medium text-ink-2 border-t border-line border-b border-line">
                  {{ group.grade }}학년 {{ group.classNum }}반 {{ group.number }}번 &nbsp;
                  <strong class="font-semibold text-ink">{{ group.name }}</strong>
                </td>
              </tr>
              <template v-for="(row, ri) in group.rows" :key="row.activityId">
              <!-- 영역이 둘 이상이면 영역이 바뀌는 곳에 영역 이름 줄 -->
              <tr v-if="multiArea && (ri === 0 || group.rows[ri - 1].areaName !== row.areaName)">
                <td :colspan="previewEnabled ? 3 : 2" class="px-3 py-1.5 text-base font-semibold text-ink-3 bg-base border-b border-line-soft">
                  {{ row.areaName }}
                </td>
              </tr>
              <tr class="chk-row transition-colors">
                <!-- 영역이 둘 이상이면 활동을 영역 이름 아래로 들여 쓰고 세로 안내선으로 묶는다 -->
                <td :class="['py-1.5 border-b border-line-soft align-middle wrap-name', row.hasContent ? 'text-ink' : 'text-ink-4', multiArea ? 'chk-indent pl-9 pr-3' : 'px-3']">
                  {{ row.activityName }}
                </td>
                <td :class="['px-3 py-1.5 border-b border-line-soft align-middle text-center font-semibold', row.hasContent ? 'text-green' : 'text-ink-4']">
                  {{ row.hasContent ? 'O' : 'X' }}
                </td>
                <td v-if="previewEnabled" :class="['px-3 py-1.5 border-b border-line-soft align-middle']">
                  <textarea
                      v-if="row.hasContent"
                      v-model="row.topic"
                      class="ui-input h-auto py-2 resize-y whitespace-pre-wrap"
                      :aria-label="`활동주제: ${group.name} - ${row.activityName}`"
                      rows="2"
                      placeholder="활동주제 입력…"
                  />
                </td>
              </tr>
              </template>
            </template>
            </tbody>
          </table>
        </div>
      </div>

      <!-- Step 3: 내보내기 실행 -->
      <div v-else-if="step === 3">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 3. 내보내기 실행</h3>
        <p class="text-base text-ink-4 m-0 mb-6">설정을 확인한 뒤 체크리스트 엑셀 파일로 내보내세요.</p>

        <div v-if="!exportResult">
          <!-- 요약 박스 -->
          <div class="border border-line rounded-btn overflow-hidden mb-6">
            <div class="grid gap-3 px-4 py-3 border-b border-line-soft last:border-b-0 grid-detail-160">
              <span class="text-base text-ink-5">영역</span>
              <span class="text-base text-ink-2">{{ loadedAreas.map(a => a.name).join(', ') }}</span>
            </div>
            <div class="grid gap-3 px-4 py-3 border-b border-line-soft last:border-b-0 grid-detail-160">
              <span class="text-base text-ink-5">학생 수</span>
              <span class="text-base text-ink-2">{{ students.length }}명</span>
            </div>
            <div class="grid gap-3 px-4 py-3 border-b border-line-soft last:border-b-0 grid-detail-160">
              <span class="text-base text-ink-5">활동 수</span>
              <span class="text-base text-ink-2">{{ activityCount }}개</span>
            </div>
            <div class="grid gap-3 px-4 py-3 border-b border-line-soft last:border-b-0 grid-detail-160">
              <span class="text-base text-ink-5">예상 페이지 수</span>
              <span class="text-base text-ink-2">{{ students.length }}페이지 (학생 1명 = 1페이지, A4 세로)</span>
            </div>
            <div class="grid gap-3 px-4 py-3 border-b border-line-soft last:border-b-0 grid-detail-160">
              <span class="text-base text-ink-5">한 줄 미리보기</span>
              <span class="text-base text-ink-2">{{ previewEnabled ? '활성화 (활동주제 포함)' : '비활성화' }}</span>
            </div>
          </div>

          <!-- 면책 안내 박스 -->
          <div class="flex gap-3 items-start bg-glass-hover text-ink-3 rounded-btn px-4 py-3 mt-3 mb-6">
            <!-- 아이콘은 첫 줄의 가운데에 맞춘다. 첫 줄 높이는 text-base × leading-relaxed =
                 1.625rem이라, 그 높이의 상자 안에서 세로 가운데로 두면 크기가 바뀌어도 맞는다.
                 mt-0.5 같은 고정 보정값은 글자 크기나 아이콘 크기가 바뀌면 어긋난다. -->
            <span class="flex h-[1.625rem] shrink-0 items-center">
              <Info :size="18" class="text-ink-4" aria-hidden="true"/>
            </span>
            <div class="flex flex-col gap-1.5">
              <p class="m-0 text-base text-ink-2 leading-relaxed">
                이 파일은 학교생활기록부 작성을 돕기 위한 <strong>참고용 자료</strong>입니다.<br>
                반드시 <u><strong>담당 선생님께서 내용을 직접 검토</strong></u>하신 후 나이스(NEIS)에 입력해 주시기를
                부탁드립니다.
              </p>
              <p class="m-0 text-base text-ink-4">내보내기를 실행하면 위 안내 사항을 확인하신 것으로 간주합니다.</p>
            </div>
          </div>

          <p role="alert" v-if="exportError" class="msg-error m-0 my-3">{{ exportError }}</p>
        </div>
      </div>

      <!-- Step 4: 완료 -->
      <div v-else-if="step === 4" class="flex flex-col items-center gap-4 py-12">
        <div class="text-[40px] text-green">✓</div>
        <p class="text-xl font-semibold text-ink m-0">내보내기 완료</p>
        <div class="flex gap-8">
          <div class="flex flex-col items-center gap-1">
            <span class="text-[28px] font-semibold text-ink">{{ exportResult.pageCount }}</span>
            <span class="text-base text-ink-5">페이지</span>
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
          >새로 내보내기</button>
        </div>
      </div>

      <!-- 마지막 단계: 하단 오른쪽 자리에 실행 단추 -->
      <template v-if="step === 3" #action>
        <button type="button" class="btn-primary" :disabled="exporting || isNavigating" @click="doExport">
          <Loader2 v-if="exporting" :size="16" class="animate-spin"/>
          <FileDown v-else :size="16"/>
          {{ exporting ? '내보내는 중...' : '체크리스트 내보내기' }}
        </button>
      </template>
    </WizardLayout>

  </div>
</template>
