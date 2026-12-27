<script setup>
import {computed, onMounted, ref} from 'vue'
import {save} from '@tauri-apps/plugin-dialog'
import {useAreaStore} from '../stores/area.js'
import {useRecordStore} from '../stores/record.js'
import {useFileStore} from '../stores/file.js'
import {useConfigStore} from '../stores/configStore.js'
import {revealItemInDir} from '@tauri-apps/plugin-opener'
import {Workbook} from 'exceljs'
import {bufferToBase64} from '../services/spreadsheet'
import {splitPath} from '../utils/pathLabel'
import {joinActivityTexts, normalizeForJoin} from '../services/recordText'
import WizardLayout from '../components/WizardLayout.vue'
import UiChoiceCard from '../components/ui/UiChoiceCard.vue'
import {Loader2, Upload} from '@lucide/vue'

// ── 스토어 ────────────────────────────────────────────────────

const areaStore = useAreaStore()
const recordStore = useRecordStore()
const fileStore = useFileStore()
const configStore = useConfigStore()

// ── 상태 ──────────────────────────────────────────────────────

const step = ref(1)
const exportType = ref(null)
const selectedAreaId = ref(null)
const gridData = ref(null)
// gridData를 읽은 영역. 머리글·파일 이름·요약은 이것만 쓴다(읽는 중 선택이 바뀌어도 어긋나지 않게).
const loadedArea = ref(null)

const exporting = ref(false)
const exportResult = ref(null)
const exportError = ref('')
// 영역 목록 읽기 실패는 따로 둔다. exportError는 다음 단추가 지우므로, 거기 두면 2단계에 닿기 전에 사라져
// "등록된 영역이 없습니다"로 보였다.
const areaLoadError = ref('')

// setExportCSeparator는 실패 시 되돌리고 던진다. 잡지 않으면 미처리 rejection이 되고,
// 선택 박스만 이전 값으로 되돌아가 아무 설명 없이 무시된 것처럼 보인다.
async function changeSeparator(value) {
  exportError.value = ''
  try {
    await configStore.setExportCSeparator(value)
  } catch (e) {
    exportError.value = `설정을 저장하지 못했습니다: ${e}`
  }
}
const isNavigating = ref(false)

// ── 초기 데이터 로드 ──────────────────────────────────────────

onMounted(async () => {
  try {
    await areaStore.fetchAreas()
  } catch (e) {
    areaLoadError.value = `영역 목록을 불러오지 못했습니다: ${e}`
  }
})

// ── Computed ──────────────────────────────────────────────────

const selectedArea = computed(() => areaStore.areas.find(a => a.id === selectedAreaId.value))

const canGoNext = computed(() => {
  if (step.value === 1) return exportType.value !== null
  if (step.value === 2) return selectedAreaId.value !== null
  return false
})

const estimatedRows = computed(() => {
  if (!gridData.value) return 0
  const {students, activities} = gridData.value
  if (exportType.value === 'A') return students.length * activities.length
  return students.length
})

const typeLabel = computed(() => {
  if (exportType.value === 'A') return 'A타입 — 행 단위 활동 유형'
  if (exportType.value === 'B') return 'B타입 — 열 단위 활동 유형'
  if (exportType.value === 'C') return 'C타입 — 나이스(NEIS) 문장 형식'
  return ''
})

// ── 네비게이션 ────────────────────────────────────────────────

async function goNext() {
  // 이전 단계의 오류 문구가 다음 단계까지 따라와 내보내기가 실패한 것처럼 보였다.
  exportError.value = ''
  if (isNavigating.value) return
  isNavigating.value = true
  try {
    if (step.value === 2) {
      const area = selectedArea.value
      gridData.value = await recordStore.readAreaGrid(area.id)
      loadedArea.value = area
    }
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
  exportType.value = null
  selectedAreaId.value = null
  gridData.value = null
  loadedArea.value = null
  exportResult.value = null
  exportError.value = ''
  isNavigating.value = false
}

// ── 내보내기 실행 ─────────────────────────────────────────────

async function doExport() {
  if (!gridData.value) return
  exportError.value = ''
  exporting.value = true

  try {
    const {activities, students, records} = gridData.value
    // 머리글과 행을 배열로 만든다. 활동 이름을 객체 키로 쓰면 숫자뿐인 이름('2025')이 맨 앞으로
    // 가고, '학년'·'이름' 같은 이름은 고정 열을 덮어쓴다.
    // 줄바꿈·이중 공백 정리는 치환 규칙과 무관하게 항상 한다(CLAUDE.md 의도된 설계). [복사]·합계와 같은 함수다.
    const rawContent = (s, a) => records.find(r => r.student_id === s.id && r.activity_id === a.id)?.content ?? ''
    const content = (s, a) => normalizeForJoin(rawContent(s, a))
    const ident = s => [s.grade, s.class_num, s.number, s.name]
    const IDENT_HEADERS = ['학년', '반', '번호', '이름']
    let headers
    let rows

    if (exportType.value === 'A') {
      headers = [...IDENT_HEADERS, '활동명', '활동내용']
      rows = students.flatMap(s => activities.map(a => [...ident(s), a.name, content(s, a)]))
    } else if (exportType.value === 'B') {
      headers = [...IDENT_HEADERS, ...activities.map(a => a.name)]
      rows = students.map(s => [...ident(s), ...activities.map(a => content(s, a))])
    } else {
      headers = [...IDENT_HEADERS, loadedArea.value?.name ?? '영역']
      rows = students.map(s => [
        ...ident(s),
        joinActivityTexts(activities.map(a => rawContent(s, a)), configStore.exportCSeparator),
      ])
    }

    const areaName = loadedArea.value?.name ?? '내보내기'
    const filePath = await save({
      defaultPath: `${areaName}_내보내기.xlsx`,
      filters: [{name: 'Excel 파일', extensions: ['xlsx']}],
    })

    if (!filePath) {
      exporting.value = false
      return
    }

    const workbook = new Workbook()
    const worksheet = workbook.addWorksheet('기록')
    if (rows.length > 0) {


      // A~D열: 학년/반/번호/이름 (좁게), E열~: 내용 열 (넓게 + wrapText)
      const fixedWidths = [8, 8, 8, 12]
      fixedWidths.forEach((w, i) => {
        worksheet.getColumn(i + 1).width = w
      })
      for (let i = fixedWidths.length; i < headers.length; i++) {
        worksheet.getColumn(i + 1).width = exportType.value === 'A' && i === fixedWidths.length ? 22 : 60
      }

      const headerRow = worksheet.addRow(headers)
      headerRow.font = {name: '맑은 고딕', bold: true}
      headerRow.alignment = {vertical: 'middle', horizontal: 'center', wrapText: false}

      for (const row of rows) {
        const excelRow = worksheet.addRow(row)
        excelRow.alignment = {vertical: 'top'}
        for (let col = fixedWidths.length + 1; col <= headers.length; col++) {
          excelRow.getCell(col).alignment = {vertical: 'top', wrapText: true}
        }
      }
    }
    const buffer = await workbook.xlsx.writeBuffer()
    const data = bufferToBase64(buffer)
    await fileStore.writeBytesFile(filePath, data)

    exportResult.value = {
      fileName: splitPath(filePath).name,
      filePath,
      rowCount: rows.length,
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
        <h2 class="page-title">데이터 내보내기(Export)</h2>
        <p class="page-desc">완성된 학교생활기록부를 다양한 유형으로 내보냅니다.</p>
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

      <!-- Step 1: 내보내기 유형 선택 -->
      <div v-if="step === 1">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 1. 내보내기 유형 선택</h3>
        <p class="text-base text-ink-4 m-0 mb-6">내보낼 엑셀 파일의 유형을 선택하세요.</p>

        <h4 id="export-type-title" class="text-base font-semibold text-ink-2 m-0 mb-3">유형</h4>
        <div role="radiogroup" aria-labelledby="export-type-title" class="grid gap-4 grid-duo-card break-keep">

          <!-- C 타입 (전 너비, 추천) -->
          <UiChoiceCard
              v-model="exportType"
              value="C"
              name="export-type"
              class="col-span-full"
          >
            <span class="flex items-center gap-3 mb-3">
              <!-- badge: 내보내기 타입 뱃지 --><span class="badge">C 타입</span>
              <span class="text-base font-semibold text-ink">최종 나이스(NEIS) 문장 형식 (추천)</span>
            </span>
            <span class="block text-base text-ink-5 mb-3 leading-relaxed">학생의 모든 활동 기록을 하나의 문장으로 결합해 내보냅니다.<br>
              나이스(NEIS) 입력용 최종 문장 생성에 사용합니다.</span>
            <template #extra>
              <div class="overflow-x-auto border border-line rounded-chip">
                <!-- table cell preview: 형식 미리보기 --><table class="border-collapse w-full text-base">
                  <thead>
                  <tr>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학년</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">반</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">번호</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">이름</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">영역명</th>
                  </tr>
                  </thead>
                  <tbody>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">지역 기관을 탐방... 회의에 적극 참여... 학교 행사 기획에 참여... 경기와 응원에 적극 참여...</td>
                  </tr>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">2</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생B</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">다양한 종목에 참여...</td>
                  </tr>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생C</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">도서를 바탕으로 자신의 생각... 실험 전 안전 점검을 철저히...</td>
                  </tr>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">5</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생E</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학급 행사 준비 과정에서...</td>
                  </tr>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">7</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">학생G</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">현장 경험을 통해 배운 내용을 바탕으로... 안전 수칙을 준수하며...</td>
                  </tr>
                  </tbody>
                </table>
              </div>
            </template>
          </UiChoiceCard>

          <!-- A 타입 -->
          <UiChoiceCard
              v-model="exportType"
              value="A"
              name="export-type"
          >
            <span class="flex items-center gap-3 mb-3">
              <!-- badge: 내보내기 타입 뱃지 --><span class="badge">A 타입</span>
              <span class="text-base font-semibold text-ink">행 단위 활동 유형</span>
            </span>
            <span class="block text-base text-ink-5 mb-3 leading-relaxed">한 행에 학생 1명의 활동 1개를 기재합니다.<br>학생 1명의 활동은 여러 행에 걸쳐 기록됩니다(학생 1명 = 여러 행).</span>
            <template #extra>
              <div class="overflow-x-auto border border-line rounded-chip">
                <!-- table cell preview: 형식 미리보기 --><table class="border-collapse w-full text-base">
                  <thead>
                  <tr>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학년</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">반</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">번호</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">이름</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">활동명</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">활동내용</th>
                  </tr>
                  </thead>
                  <tbody>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">현장체험학습</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">지역 기관을 탐방...</td>
                  </tr>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학급자치회</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">회의에 적극 참여...</td>
                  </tr>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">2</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">학생B</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">체육대회</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">다양한 종목에 참여...</td>
                  </tr>
                  </tbody>
                </table>
              </div>
            </template>
          </UiChoiceCard>

          <!-- B 타입 -->
          <UiChoiceCard
              v-model="exportType"
              value="B"
              name="export-type"
          >
            <span class="flex items-center gap-3 mb-3">
              <!-- badge: 내보내기 타입 뱃지 --><span class="badge">B 타입</span>
              <span class="text-base font-semibold text-ink">열 단위 활동 유형</span>
            </span>
            <span class="block text-base text-ink-5 mb-3 leading-relaxed">활동이 열(헤더)로 구분된 유형입니다.<br>학생 1명의 모든 활동이 한 행에 기록됩니다(학생 1명 = 1행).</span>
            <template #extra>
              <div class="overflow-x-auto border border-line rounded-chip">
                <!-- table cell preview: 형식 미리보기 --><table class="border-collapse w-full text-base">
                  <thead>
                  <tr>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학년</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">반</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">번호</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">이름</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">현장체험학습</th>
                    <th class="py-1.5 px-2 bg-base text-ink-3 font-medium text-left border-b border-line whitespace-nowrap">학급자치회</th>
                  </tr>
                  </thead>
                  <tbody>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생A</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">지역 기관을...</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">회의에 적극...</td>
                  </tr>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">2</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap">학생B</td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap"></td>
                    <td class="py-1 px-2 text-ink-3 border-b border-line-soft whitespace-nowrap"></td>
                  </tr>
                  <tr>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">3</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">1</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">5</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">학생E</td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap"></td>
                    <td class="py-1 px-2 text-ink-3 whitespace-nowrap">학급 행사 준비...</td>
                  </tr>
                  </tbody>
                </table>
              </div>
            </template>
          </UiChoiceCard>

        </div>
        <!-- 옵션: 자리는 늘 두고 C 타입일 때만 켠다 — 형식을 바꿀 때 화면이 출렁이지 않게. -->
        <section class="flex flex-col gap-3 mt-8" :aria-disabled="exportType !== 'C'">
          <h4 class="text-base font-semibold text-ink-2 m-0">옵션</h4>
          <div class="card">
            <label class="flex items-center justify-between gap-4">
              <span class="text-base font-medium" :class="exportType === 'C' ? 'text-ink' : 'text-ink-5'">활동 구분자</span>
              <select
                  class="ui-input w-auto shrink-0 cursor-pointer disabled:cursor-not-allowed disabled:opacity-50"
                  :disabled="exportType !== 'C'"
                  :value="configStore.exportCSeparatorKey"
                  @change="changeSeparator($event.target.value)"
              >
                <option value="space">공백</option>
                <option value="newline">줄바꿈 (↵)</option>
                <option value="double_newline">빈 줄 (↵↵)</option>
              </select>
            </label>
          </div>
        </section>

        <p v-if="exportError" role="alert" class="msg-error m-0 my-3">{{ exportError }}</p>
      </div>

      <!-- Step 2: 영역 선택 -->
      <div v-else-if="step === 2">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 2. 영역(Area) 선택</h3>
        <p class="text-base text-ink-4 m-0 mb-6">내보낼 영역을 선택하세요.</p>

        <p v-if="areaLoadError" role="alert" class="msg-error m-0 my-3">{{ areaLoadError }}</p>
        <p v-if="exportError" role="alert" class="msg-error m-0 my-3">{{ exportError }}</p>
        <p v-else-if="!areaLoadError && areaStore.areas.length === 0" class="text-base text-ink-5 m-0">등록된 영역이 없습니다.</p>

        <div v-else role="radiogroup" aria-label="내보낼 영역" class="grid grid-cards-220 gap-3">
          <UiChoiceCard
              v-for="area in areaStore.areas"
              :key="area.id"
              v-model="selectedAreaId"
              :value="area.id"
              name="export-area"
              :title="area.name"
              :desc="`활동 ${area.activities.length}개`"
          />
        </div>
      </div>

      <!-- Step 3: 확인 및 내보내기 -->
      <div v-else-if="step === 3">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 3. 내보내기 실행</h3>

        <div v-if="!exportResult">
          <!-- 요약 -->
          <div class="border border-line rounded-btn overflow-hidden mb-6">
            <div class="grid border-b border-line-soft py-3 px-4 last:border-b-0 grid-detail-140">
              <span class="text-base text-ink-5">유형</span>
              <span class="text-base text-ink-2">{{ typeLabel }}</span>
            </div>
            <div class="grid border-b border-line-soft py-3 px-4 last:border-b-0 grid-detail-140">
              <span class="text-base text-ink-5">영역</span>
              <span class="text-base text-ink-2">{{ loadedArea?.name }}</span>
            </div>
            <div class="grid border-b border-line-soft py-3 px-4 last:border-b-0 grid-detail-140">
              <span class="text-base text-ink-5">학생 수</span>
              <span class="text-base text-ink-2">{{ gridData?.students.length ?? 0 }}명</span>
            </div>
            <div class="grid border-b border-line-soft py-3 px-4 last:border-b-0 grid-detail-140">
              <span class="text-base text-ink-5">활동 수</span>
              <span class="text-base text-ink-2">{{ gridData?.activities.length ?? 0 }}개</span>
            </div>
            <div class="grid py-3 px-4 grid-detail-140">
              <span class="text-base text-ink-5">예상 행 수</span>
              <span class="text-base text-ink-2">{{ estimatedRows }}행 (헤더 제외)</span>
            </div>
          </div>

          <!-- 면책 안내문 -->
          <div class="flex gap-3 items-start mt-3 mb-6 px-3 py-3 border border-amber-edge bg-amber/[0.08] rounded-btn">
            <!-- 아이콘은 첫 줄(text-base × leading-relaxed = 1.625rem)의 가운데에 맞춘다.
                 고정 보정값(mt-0.5)은 글자·아이콘 크기가 바뀌면 어긋난다. -->
            <span class="flex h-[1.625rem] shrink-0 items-center">
              <!-- badge: 안내 아이콘 뱃지 --><span class="text-amber text-base inline-flex items-center justify-center w-[22px] h-[22px] border border-amber-edge rounded-full">ℹ</span>
            </span>
            <div class="flex flex-col gap-1.5">
              <p class="m-0 text-base leading-relaxed text-ink-2">
                이 파일은 학교생활기록부 작성을 돕기 위한 <strong>참고용 자료</strong>입니다.<br>
                반드시 <u><strong>담당 선생님께서 내용을 직접 검토</strong></u>하신 후 나이스(NEIS)에 입력해 주시기를
                부탁드립니다.
              </p>
              <p class="m-0 text-base text-ink-4">내보내기를 실행하면 위 안내 사항을 확인하신 것으로 간주합니다.</p>
            </div>
          </div>

          <p v-if="exportError" role="alert" class="msg-error m-0 my-3">{{ exportError }}</p>
        </div>
      </div>

      <!-- 완료 화면 -->
      <div v-else-if="step===4" class="flex flex-col items-center gap-4 py-12">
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
          >새로 내보내기</button>
        </div>
      </div>

      <!-- 마지막 단계: 하단 오른쪽 자리에 실행 단추 -->
      <template v-if="step === 3" #action>
        <button type="button" class="btn-primary" :disabled="exporting" @click="doExport">
          <Loader2 v-if="exporting" :size="16" class="animate-spin"/>
          <Upload v-else :size="16"/>
          {{ exporting ? '내보내는 중...' : '내보내기 실행' }}
        </button>
      </template>
    </WizardLayout>

  </div>
</template>
