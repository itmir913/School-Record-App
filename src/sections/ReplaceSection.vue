<script setup>
import {computed, nextTick, onActivated, ref, watch} from 'vue'
import {useReplaceRuleStore} from '../stores/replaceRule'
import {useAreaStore} from '../stores/area'
import {splitPath} from '../utils/pathLabel'
import TextCompare from '../components/TextCompare.vue'
import {
  Check,
  Eye,
  FileDown,
  Loader2,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  SearchX,
  TableProperties,
  Trash2,
  TriangleAlert,
  X,
} from '@lucide/vue'
import WizardLayout from '../components/WizardLayout.vue'
import UiCheck from '../components/ui/UiCheck.vue'
import UiChoiceCard from '../components/ui/UiChoiceCard.vue'
import UiStepper from '../components/ui/UiStepper.vue'
import UiSwitch from '../components/ui/UiSwitch.vue'
import RuleBulkImportModal from '../components/RuleBulkImportModal.vue'
import {REPLACE_IMPORT_SPEC} from '../data/ruleImport'
import {exportReplaceRules, saveReplaceSample} from '../services/ruleExport'
import {useFileStore} from '../stores/file'
import {useLiveSelection} from '../composables/freshness'

const ruleStore = useReplaceRuleStore()
const areaStore = useAreaStore()

// ── 단계 ──────────────────────────────────────────────────────
const step = ref(1)

// ── 일괄 추가·내보내기(#76) ─────────────────────────────
// Step 1에서만 쓴다. Step 2·3은 이미 고른 규칙으로 미리보기를 만든 뒤라, 그때 규칙이 바뀌면
// 미리보기와 적용 결과가 어긋난다.
const fileStore = useFileStore()
const bulkVisible = ref(false)
const exportMsg = ref(null) // {ok, text}
async function exportRules() {
  exportMsg.value = null
  try {
    const path = await exportReplaceRules(ruleStore.rules, fileStore.writeBytesFile)
    if (path) exportMsg.value = {ok: true, text: `치환 규칙 ${ruleStore.rules.length}개를 내보냈습니다 — ${splitPath(path).name}`}
  } catch (e) {
    exportMsg.value = {ok: false, text: `내보내지 못했습니다: ${String(e)}`}
  }
}

// ── 규칙 인라인 편집 ───────────────────────────────────────
const editingId = ref(null)
const editForm = ref({oldText: '', newText: '', priority: 0, isRegex: false})
const editError = ref('')
const loadError = ref('')
const operationError = ref('')
const isAdjusting = ref(false)

function startEdit(rule) {
  editingId.value = rule.id
  editForm.value = {oldText: rule.old_text, newText: rule.new_text, priority: rule.priority, isRegex: rule.is_regex}
}

function cancelEdit() {
  editingId.value = null
}

async function commitEdit(rule) {
  editError.value = ''
  try {
    await ruleStore.updateRule(
        rule.id,
        editForm.value.oldText,
        editForm.value.newText,
        rule.enabled,
        editForm.value.priority,
        editForm.value.isRegex,
    )
    editingId.value = null
    invalidatePreview()
  } catch (e) {
    editError.value = e?.toString() ?? '수정 실패'
  }
}

async function toggleEnabled(rule) {
  operationError.value = ''
  try {
    await ruleStore.updateRule(
        rule.id, rule.old_text, rule.new_text, !rule.enabled, rule.priority, rule.is_regex,
    )
    invalidatePreview()
  } catch (e) {
    operationError.value = e?.toString() ?? '수정 실패'
  }
}

async function adjustPriority(rule, delta) {
  if (isAdjusting.value) return
  isAdjusting.value = true
  const newPriority = Math.max(0, rule.priority + delta)
  operationError.value = ''
  try {
    await ruleStore.updateRule(
        rule.id, rule.old_text, rule.new_text, rule.enabled, newPriority, rule.is_regex,
    )
    invalidatePreview()
  } catch (e) {
    operationError.value = e?.toString() ?? '수정 실패'
  } finally {
    isAdjusting.value = false
  }
}

// 삭제는 2단계 확인: 삭제 버튼 → 같은 행에 취소/확인
const confirmingDeleteId = ref(null)

async function askDelete(id) {
  confirmingDeleteId.value = id
  await nextTick()
  document.querySelector('[data-confirm-delete]')?.focus()
}

async function deleteRule(id) {
  confirmingDeleteId.value = null
  operationError.value = ''
  try {
    await ruleStore.deleteRule(id)
    invalidatePreview()
  } catch (e) {
    operationError.value = e?.toString() ?? '삭제 실패'
  }
}

// ── 기본 규칙 갱신 ───────────────────────────────────────────
const isUpdatingRules = ref(false)

async function onApplyRuleUpdate() {
  if (isUpdatingRules.value) return
  operationError.value = ''
  isUpdatingRules.value = true
  try {
    await ruleStore.applyRuleUpdate()
    invalidatePreview()
  } catch (e) {
    operationError.value = e?.toString() ?? '기본 규칙 갱신 실패'
  } finally {
    isUpdatingRules.value = false
  }
}

// ── 규칙 추가 폼 ───────────────────────────────────────────
const showAddForm = ref(false)
const newRule = ref({oldText: '', newText: '', priority: 0, isRegex: false})
const addError = ref('')

async function submitAdd() {
  addError.value = ''
  try {
    await ruleStore.createRule(newRule.value.oldText, newRule.value.newText, newRule.value.priority, newRule.value.isRegex)
    newRule.value = {oldText: '', newText: '', priority: 0, isRegex: false}
    showAddForm.value = false
    invalidatePreview()
  } catch (e) {
    addError.value = e?.toString() ?? '추가 실패'
  }
}

// ── Step 2: 범위 선택 ─────────────────────────────────────
const scopeMode = ref('all')        // 'all' | 'specific'
const selectedAreaIds = ref([])

watch(scopeMode, () => {
  selectedAreaIds.value = []
})
useLiveSelection(selectedAreaIds, () => areaStore.loading || areaStore.error ? null : areaStore.areas.map(a => a.id))
// 특정 영역을 고른 채 그 영역이 모두 지워지면 보낼 범위가 없다.
const emptyScope = computed(() => scopeMode.value === 'specific' && selectedAreaIds.value.length === 0)

// selectedAreaIds는 선택 카드가 새 배열로 바꾸지만, 제자리 변경에도 대비해 복사본을 감시한다.
watch(() => [scopeMode.value, [...selectedAreaIds.value]], invalidatePreview)

// ── 위저드 네비게이션 ─────────────────────────────────────────

const canGoNext = computed(() => {
  if (step.value === 2) return !emptyScope.value
  return true
})

function goPrev() {
  invalidatePreview()
  step.value--
}

function goNext() {
  step.value++
}

// ── 미리보기 ───────────────────────────────────────────────
const previewItems = ref([])
const previewError = ref('')
const isPreviewing = ref(false)
const hasRanPreview = ref(false)
const PREVIEW_LIMIT = 50
const showAllPreview = ref(false)

// 미리보기는 그 순간의 규칙·범위에 대한 것이다. 둘 중 하나라도 바뀌면 버린다.
// 남겨두면 "적용 (N건)" 버튼이 옛 미리보기 기준으로 켜진 채, 실제 적용은
// 사용자가 보지 못한 현재 규칙·범위로 실행된다.
// 진행 중인 미리보기도 세대를 올려 무효로 만든다. 그러지 않으면 규칙을 바꾼 뒤
// 늦게 도착한 옛 결과가 다시 채워진다.
let previewGen = 0

function invalidatePreview() {
  previewGen++
  isPreviewing.value = false
  previewItems.value = []
  hasRanPreview.value = false
  showAllPreview.value = false
  previewError.value = ''
}

const visiblePreviewItems = computed(() =>
    showAllPreview.value ? previewItems.value : previewItems.value.slice(0, PREVIEW_LIMIT),
)

function scopeArgs() {
  return scopeMode.value === 'specific'
      ? ['areas', selectedAreaIds.value]
      : ['all', []]
}

async function runPreview() {
  if (emptyScope.value) return
  previewError.value = ''
  applyError.value = ''
  previewItems.value = []
  applyResult.value = null
  hasRanPreview.value = false
  isPreviewing.value = true
  const myGen = ++previewGen
  try {
    const [st, ids] = scopeArgs()
    const items = await ruleStore.previewReplace(st, ids)
    if (myGen !== previewGen) return
    previewItems.value = items
    showAllPreview.value = false
  } catch (e) {
    if (myGen !== previewGen) return
    previewError.value = e?.toString() ?? '미리보기 실패'
  } finally {
    if (myGen === previewGen) {
      isPreviewing.value = false
      hasRanPreview.value = true
    }
  }
}

// ── 적용 ──────────────────────────────────────────────────
const applyResult = ref(null)
const applyError = ref('')
const isApplying = ref(false)

async function runApply() {
  if (emptyScope.value || isApplying.value) return
  applyError.value = ''
  previewError.value = ''
  isApplying.value = true
  try {
    const [st, ids] = scopeArgs()
    applyResult.value = await ruleStore.applyReplace(st, ids)
    previewItems.value = []
    step.value = 4
  } catch (e) {
    applyError.value = e?.toString() ?? '적용 실패'
  } finally {
    isApplying.value = false
  }
}

function resetWizard() {
  step.value = 1
  editingId.value = null
  editError.value = ''
  operationError.value = ''
  isAdjusting.value = false
  showAddForm.value = false
  newRule.value = {oldText: '', newText: '', priority: 0, isRegex: false}
  addError.value = ''
  loadError.value = ''
  scopeMode.value = 'all'
  selectedAreaIds.value = []
  invalidatePreview()
  applyResult.value = null
  applyError.value = ''
  isApplying.value = false
}

watch(emptyScope, (empty) => {
  if (empty && step.value === 3 && !isApplying.value && !applyResult.value) step.value = 2
})

// ── 마운트 ─────────────────────────────────────────────────
onActivated(async () => {
  // 다른 화면에서 기록을 고쳤을 수 있다. 옛 미리보기로 적용하지 않도록 돌아올 때마다 버린다
  // (확인하지 않은 결과는 적용하지 않는다는 이 화면의 원칙). 적용 중이면 건드리지 않는다.
  if (!isApplying.value) invalidatePreview()
  loadError.value = ''
  // fetchAreas는 실패 시 다시 던진다. 잡지 않으면 미처리 rejection이 되고,
  // 화면에는 "등록된 영역이 없습니다"만 떠 읽기 실패와 데이터 없음이 구분되지 않는다.
  try {
    await Promise.all([ruleStore.fetchRules(), areaStore.fetchAreas()])
  } catch (e) {
    loadError.value = `목록을 불러오지 못했습니다: ${String(e)}`
  }
})
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">

    <!-- 헤더 -->
    <div class="page-hdr">
      <div class="flex flex-col min-w-0">
        <h2 class="page-title">텍스트 일괄 치환(Batch Replace)</h2>
        <p class="page-desc">학교생활기록부 문장의 특수문자, 텍스트 등을 일괄 교체합니다.</p>
      </div>
      <div class="flex items-center gap-2 flex-shrink-0">
        <button type="button" class="btn-secondary" :disabled="step !== 1"
            :title="step !== 1 ? '규칙은 Step 1에서 관리합니다' : undefined"
            @click="bulkVisible = true">
          <TableProperties :size="16"/>
          일괄 추가
        </button>
        <button type="button" class="btn-secondary" :disabled="step !== 1 || !ruleStore.rules.length"
            :title="step !== 1 ? '규칙은 Step 1에서 관리합니다' : undefined"
            @click="exportRules">
          <FileDown :size="16"/>
          내보내기
        </button>
      </div>
    </div>

    <RuleBulkImportModal
        v-if="bulkVisible"
        kind="replace"
        :spec="REPLACE_IMPORT_SPEC"
        :preview="ruleStore.previewImport"
        :commit="ruleStore.importRules"
        :save-sample="saveReplaceSample"
        @close="bulkVisible = false"
    />

    <WizardLayout
        :stepCount="3"
        :currentStep="step"
        :canGoNext="canGoNext"
        :isNavigating="false"
        :busy="isPreviewing || isApplying"
        :showFooter="!applyResult"
        @prev="goPrev"
        @next="goNext"
    >

      <!-- ─── Step 1: 규칙 관리 ─────────────────────────────── -->
      <div v-if="step === 1">
        <!-- 유의어 점검 Step 1과 같은 배치. 좁은 화면에서는 제목 아래로 단추가 쌓인다 -->
        <div class="flex flex-col gap-3 mb-6 md:flex-row md:items-start md:justify-between md:gap-4">
          <div>
            <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 1. 텍스트 치환 규칙 관리</h3>
            <p class="text-base text-ink-4 m-0">찾아 바꿀 텍스트 규칙을 관리합니다. <u>우선순위 숫자가 작은 규칙부터 먼저 실행</u>됩니다.</p>
          </div>
          <div class="flex flex-wrap items-center gap-2 shrink-0">
            <button type="button"
                class="btn-secondary"
                @click="showAddForm = !showAddForm"
            >
              <Plus :size="15"/>
              규칙 추가
            </button>
            <button type="button"
                class="btn-secondary relative"
                :disabled="isUpdatingRules"
                title="새로 추가된 기본 규칙을 반영합니다"
                @click="onApplyRuleUpdate"
            >
              <span v-if="ruleStore.needsRuleUpdate"
                    class="absolute -top-0.5 -right-0.5 w-2 h-2 rounded-full bg-blue ring-2 ring-surface"/>
              <RefreshCw :size="14" :class="{ 'animate-spin': isUpdatingRules }"/>
              기본 규칙 갱신
            </button>
          </div>
        </div>
        <div v-if="exportMsg" :role="exportMsg.ok ? 'status' : 'alert'" class="mb-4" :class="exportMsg.ok ? 'msg-success' : 'msg-error'">{{ exportMsg.text }}</div>

        <div class="card">
          <!-- 행간만큼 글자가 내려앉는다 — 당겨서 글자 위 여백을 왼쪽 여백(p-6)과 맞춘다(실측) -->
          <div class="mb-3 -mt-[5px]">
            <span class="text-lg font-semibold text-ink-4">치환 규칙 목록</span>
          </div>

          <!-- 추가 폼 -->
          <div v-if="showAddForm" class="flex items-center gap-2 flex-wrap p-3 bg-raised rounded-btn mb-3">
            <input
                v-model="newRule.oldText"
                aria-label="새 규칙: 찾을 텍스트"
                class="ui-input flex-1 w-auto min-w-[80px]"
                placeholder="찾을 텍스트"
                @keydown.enter="submitAdd"
            />
            <span class="text-ink-5 shrink-0 text-base">→</span>
            <input
                v-model="newRule.newText"
                aria-label="새 규칙: 바꿀 텍스트"
                class="ui-input flex-1 w-auto min-w-[80px]"
                placeholder="바꿀 텍스트"
                @keydown.enter="submitAdd"
            />
            <UiStepper v-model="newRule.priority" size="sm" :min="0" label="새 규칙 우선순위" class="shrink-0"/>
            <UiCheck v-model="newRule.isRegex" class="shrink-0">정규식</UiCheck>
            <button
                type="button"
                class="btn-ghost-sm"
                @click="submitAdd" title="추가" aria-label="추가"
            >
              <Check :size="14"/>
            </button>
            <button
                type="button"
                class="btn-ghost-sm"
                @click="showAddForm = false; addError = ''" title="취소" aria-label="취소"
            >
              <X :size="14"/>
            </button>
            <p v-if="addError" role="alert" class="text-red text-base m-0 mt-1 w-full">{{ addError }}</p>
          </div>

          <p v-if="ruleStore.error" role="alert" class="msg-error m-0 my-2">{{ ruleStore.error }}</p>
          <p v-if="loadError" role="alert" class="msg-error m-0 my-2">{{ loadError }}</p>
          <p v-if="operationError" role="alert" class="msg-error m-0 my-2">{{ operationError }}</p>

          <!-- 규칙 테이블 -->
          <div v-if="ruleStore.rules.length === 0 && !ruleStore.loading" class="empty-state">
            <p class="text-lg font-semibold text-ink-3 m-0">규칙이 없습니다</p>
            <p class="text-base text-ink-5 m-0">추가 버튼으로 새 규칙을 만드세요.</p>
          </div>

          <!-- 행마다 hover 바탕(px-3·py-2)이 있어 글자가 카드 여백보다 안쪽에 놓인다. 목록을 그만큼 밖으로 당겨
               글자를 카드 여백(p-6)에 맞추고, hover 바탕은 여백 안으로 들어가게 한다(실측). -->
          <div v-else class="flex flex-col gap-0.5 -mx-3 -mb-2.5">
            <!-- 헤더 행 --><!-- table header: 규칙 목록 컬럼 헤더 -->
            <div class="grid gap-2 items-center py-1 px-3 text-base text-ink-5 grid-replace">
              <span class="flex justify-center text-center">우선순위</span>
              <span class="text-right">찾을 텍스트</span>
              <span class="flex justify-center text-center">→</span>
              <span>바꿀 텍스트</span>
              <span class="flex justify-center text-center">활성화</span>
              <span class="flex justify-end text-right">편집</span>
            </div>

            <!-- hover는 반투명 잉크(--c-glass-hover)로 준다. bg-raised는 라이트 테마에서
                 카드 바탕(--c-surface)과 같은 #ffffff라 아무 변화도 보이지 않았다. -->
            <div
                v-for="rule in ruleStore.rules"
                :key="rule.id"
                class="grid gap-2 items-center py-2 px-3 rounded-chip transition-colors hover:bg-glass-hover grid-replace"
            >
              <!-- 인라인 편집 모드 -->
              <template v-if="editingId === rule.id">
                <div class="col-span-full flex items-center gap-2 flex-wrap">
                  <UiStepper v-model="editForm.priority" size="sm" :min="0" label="우선순위" class="shrink-0"/>
                  <input v-model="editForm.oldText" aria-label="찾을 텍스트"
                         class="ui-input flex-1 w-auto min-w-[80px]"
                         placeholder="찾을 텍스트"/>
                  <span class="text-ink-5 shrink-0 text-base">→</span>
                  <input v-model="editForm.newText" aria-label="바꿀 텍스트"
                         class="ui-input flex-1 w-auto min-w-[80px]"
                         placeholder="바꿀 텍스트"/>
                  <UiCheck v-model="editForm.isRegex" class="shrink-0">정규식</UiCheck>
                  <button
                      type="button"
                      class="btn-ghost-sm"
                      @click="commitEdit(rule)" title="저장" aria-label="저장"
                  >
                    <Check :size="15"/>
                  </button>
                  <button
                      type="button"
                      class="btn-ghost-sm"
                      @click="cancelEdit" title="취소" aria-label="취소"
                  >
                    <X :size="15"/>
                  </button>
                </div>
                <p v-if="editError" role="alert" class="text-red text-base m-0 mt-1 w-full col-span-full">{{ editError }}</p>
              </template>

              <!-- 표시 모드 -->
              <template v-else>
                <!-- 우선순위 컨트롤 -->
                <div class="flex items-center justify-center">
                  <!-- 값 변화량(±1)을 그대로 adjustPriority에 넘긴다. 숫자가 작을수록 먼저 실행 -->
                  <UiStepper
                      size="sm"
                      :model-value="rule.priority"
                      :min="0"
                      :disabled="isAdjusting"
                      :label="`우선순위: ${rule.old_text}`"
                      :dec-label="`우선순위 높이기: ${rule.old_text}`"
                      :inc-label="`우선순위 낮추기: ${rule.old_text}`"
                      @update:model-value="v => adjustPriority(rule, v - rule.priority)"
                  />
                </div>

                <!-- 찾을 텍스트 -->
                <div class="flex items-center gap-1.5 overflow-hidden justify-end">
                  <span v-if="rule.is_regex"
                        class="badge shrink-0 mr-1">정규식</span><!-- badge: 정규식 표시 뱃지 -->
                  <span class="text-red font-mono text-base whitespace-pre overflow-hidden text-ellipsis">{{ rule.old_text }}</span>
                  <span
                      v-if="rule.conflicts?.length > 0"
                      class="text-amber shrink-0 cursor-help flex items-center"
                      :title="`충돌 규칙 ID: ${rule.conflicts.join(', ')}`"
                  >
                    <TriangleAlert :size="14"/>
                  </span>
                </div>

                <!-- 화살표 -->
                <div class="flex items-center justify-center">
                  <span class="text-ink-5 shrink-0 text-base">→</span>
                </div>

                <!-- 바꿀 텍스트 -->
                <div class="flex items-center gap-1.5 overflow-hidden">
                  <span class="text-green font-mono text-base whitespace-pre overflow-hidden text-ellipsis">{{ rule.new_text || '(빈 문자열)' }}</span>
                </div>

                <!-- 활성화 토글 -->
                <div class="flex items-center justify-center">
                  <UiSwitch
                      size="sm"
                      :label="`규칙 사용: ${rule.old_text}`"
                      :model-value="!!rule.enabled"
                      @update:model-value="toggleEnabled(rule)"
                  />
                </div>

                <!-- 액션 -->
                <div class="flex items-center justify-end gap-1">
                  <button
                      type="button"
                      class="btn-ghost-sm"
                      @click="startEdit(rule)" title="편집" :aria-label="`편집: ${rule.old_text}`"
                  >
                    <Pencil :size="15"/>
                  </button>
                  <button
                      type="button"
                      class="btn-ghost-sm text-red"
                      :aria-expanded="confirmingDeleteId === rule.id"
                      @click="askDelete(rule.id)" title="삭제" :aria-label="`삭제: ${rule.old_text}`"
                  >
                    <Trash2 :size="15"/>
                  </button>
                </div>

                <!-- 삭제 확인: 행 폭이 좁아 바로 아래 전체 폭으로 펼친다 -->
                <div v-if="confirmingDeleteId === rule.id"
                     class="col-span-full flex items-center justify-end gap-2 pt-2">
                  <span class="text-base text-ink-3 mr-auto">이 규칙을 삭제할까요?</span>
                  <button type="button" class="btn-secondary" @click="confirmingDeleteId = null">취소</button>
                  <button type="button" class="btn-danger-fill" data-confirm-delete @click="deleteRule(rule.id)">삭제</button>
                </div>
              </template>
            </div>
          </div>
        </div>
      </div>

      <!-- ─── Step 2: 적용 범위 선택 ───────────────────────────── -->
      <div v-if="step === 2" class="flex flex-col gap-8">
        <!-- 단계 소개 → 첫 묶음은 24px(다른 단계와 같다). 바깥 gap-8에서 8px를 뺀다 -->
        <div class="-mb-2">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 2. 적용 범위 선택</h3>
          <p class="text-base text-ink-4 m-0">텍스트를 치환할 생기부 범위를 선택하세요.</p>
        </div>

        <!-- 범위: 전체 영역 / 특정 영역 -->
        <section class="flex flex-col gap-3">
          <h4 class="text-base font-semibold text-ink-2 m-0">범위</h4>
          <div class="grid grid-cols-2 gap-3">
            <UiChoiceCard v-model="scopeMode" value="all" name="replace-scope"
                          title="전체 영역" desc="모든 생기부 기록에 치환을 적용합니다"/>
            <UiChoiceCard v-model="scopeMode" value="specific" name="replace-scope"
                          title="특정 영역" desc="치환을 적용할 영역을 직접 선택합니다"/>
          </div>
        </section>

        <!-- 개별 영역 (특정 영역일 때만 선택 가능) -->
        <section class="flex flex-col gap-3">
          <h4 class="text-base font-semibold text-ink-2 m-0">치환을 적용할 영역 선택</h4>
          <p v-if="areaStore.areas.length === 0" class="text-base text-ink-4 m-0">등록된 영역이 없습니다.</p>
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
      </div>

      <!-- ─── Step 3: 미리보기 및 적용 ─────────────────────────── -->
      <div v-if="step === 3">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 3. 미리보기 및 적용</h3>
        <p class="text-base text-ink-4 m-0 mb-6">변경될 항목을 미리 확인한 후 치환을 적용하세요.</p>

        <!-- 버튼 행 -->
        <div class="flex gap-2 mb-4">
          <button type="button"
              class="btn-secondary"
              :disabled="isPreviewing"
              @click="runPreview"
          >
            <Eye :size="15"/>
            {{ isPreviewing ? '미리보기 중...' : '미리보기' }}
          </button>
        </div>

        <!-- 스냅샷 권장 안내 -->
        <div class="flex items-center gap-1.5 text-amber text-base mt-3 mb-3 py-2 px-3 bg-amber/[0.06] rounded-chip border border-amber-edge">
          <TriangleAlert :size="14"/>
          적용 전 스냅샷 생성을 권장합니다. (사이드바 하단 → 스냅샷)
        </div>

        <!-- 오류 -->
        <div v-if="previewError" role="alert" class="msg-error mb-4">{{ previewError }}</div>

        <!-- diff 목록 -->
        <div v-if="previewItems.length > 0" class="card">
          <div class="flex items-center justify-between mb-3">
            <span class="text-lg font-semibold text-ink-4">
              변경 예정 항목 {{ previewItems.length }}건
              <span v-if="previewItems.length > PREVIEW_LIMIT && !showAllPreview" class="text-ink-5 text-base font-normal normal-case">
                ({{ PREVIEW_LIMIT }}건만 표시)
              </span>
            </span>
          </div>

          <div v-for="item in visiblePreviewItems" :key="`${item.activity_id}-${item.student_id}`"
               class="py-3 border-b border-line last:border-b-0">
            <div class="flex items-center gap-1.5 mb-1.5">
              <span class="text-base text-ink-5">{{ item.student_name }}</span>
              <span class="text-ink-5">/</span>
              <span class="text-base text-ink-5">{{ item.activity_name }}</span>
            </div>
            <TextCompare :a="item.original" :b="item.result" label-a="직전" label-b="변경 후"/>
          </div>

          <button type="button"
              v-if="previewItems.length > PREVIEW_LIMIT && !showAllPreview"
              class="inline-flex items-center gap-1 py-1.5 px-3 rounded-chip border border-line bg-transparent text-ink-5 text-base cursor-pointer transition-colors hover:bg-glass-hover hover:text-ink-4 mt-3"
              @click="showAllPreview = true"
          >
            전체 {{ previewItems.length }}건 모두 보기
          </button>
        </div>

        <!-- 0건 결과 -->
        <div v-else-if="hasRanPreview && previewItems.length === 0 && applyResult === null && !previewError"
             class="empty-state">
          <SearchX :size="40" class="text-green/40"/>
          <p class="text-lg font-semibold text-green m-0">변경될 항목이 없습니다</p>
          <p class="text-base text-ink-4 m-0">활성화된 규칙과 일치하는 텍스트를 찾지 못했습니다.</p>
        </div>

        <!-- 초기 안내 -->
        <div v-else-if="!hasRanPreview && !isPreviewing && applyResult === null && !previewError"
             class="empty-state">
          <p class="text-base text-ink-4 m-0">미리보기를 실행하면 변경될 항목이 표시됩니다.</p>
        </div>
      </div>

      <!-- ─── Step 4: 완료 ──────────────────────────────────────── -->
      <div v-if="step === 4">
        <div v-if="applyResult" class="flex flex-col items-center gap-4 py-12">
          <div class="text-[40px] text-green">✓</div>
          <p class="text-xl font-semibold text-ink m-0">텍스트 치환 완료</p>
          <div class="flex gap-8">
            <div class="flex flex-col items-center gap-1">
              <span class="text-[28px] font-semibold text-ink">{{ applyResult.changed_count }}건 적용 완료</span>
              <span class="text-base text-ink-5">(전체 {{ applyResult.total_count }}건 중)</span>
            </div>
          </div>
          <div class="flex gap-3 mt-2">
            <button type="button"
                class="btn-secondary"
                @click="resetWizard"
            >새로 치환하기</button>
          </div>
        </div>

        <div v-else-if="applyError" role="alert" class="msg-error">
          {{ applyError }}
        </div>
      </div>

      <!-- 마지막 단계: 하단 오른쪽 자리에 적용. 미리보기는 본문의 확인 단계라 본문에 둔다. -->
      <template v-if="step === 3" #action>
        <button type="button"
            class="btn-primary"
            :disabled="isApplying || previewItems.length === 0"
            @click="runApply"
        >
          <Loader2 v-if="isApplying" :size="16" class="animate-spin"/>
          <Play v-else :size="16"/>
          {{ isApplying ? '적용 중...' : `적용 (${previewItems.length}건)` }}
        </button>
      </template>
    </WizardLayout>

  </div>
</template>
