<script setup>
import UiLoading from './ui/UiLoading.vue'
import { nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { useRecordStore } from '../stores/record.js'
import { Check, Copy, Pin } from '@lucide/vue'
import {formatDate} from '../utils/formatDate'
import TextCompare from './TextCompare.vue'
import UiSegmented from './ui/UiSegmented.vue'
import UiInlineEdit from './ui/UiInlineEdit.vue'
import BaseModal from './BaseModal.vue'

// 'content' = 버전별 내용 그대로, 'diff' = 직전 버전과의 차이
const viewMode = ref('content')

const props = defineProps({
  activityId: { type: Number, default: null },
  studentId:  { type: Number, default: null },
  activityName: { type: String, default: '' },
  studentName:  { type: String, default: '' },
  currentContent: { type: String, default: '' },
})

const emit = defineEmits(['close'])


const recordStore = useRecordStore()

const LIMIT = 5

const entries = ref([])
const offset = ref(0)
const hasMore = ref(false)
const loading = ref(false)
const historyError = ref('')

const showNoteForm = ref(false)
const noteInputRef = ref(null)

// 저장을 누르면 그 자리가 메모 입력으로 바뀐다. 바뀐 칸에 커서를 넣어 주지 않으면
// 한 줄로 합친 보람이 없다 — 누르고 바로 타이핑할 수 있어야 한다.
async function openNoteForm() {
  showNoteForm.value = true
  await nextTick()
  noteInputRef.value?.focus()
}
const noteInput = ref('')
const saving = ref(false)
const saveError = ref('')

// 항목별 메모 편집. 한 번에 한 항목만 연다. 오류는 그 항목 아래에 붙이고 목록 전체
// 오류(historyError)와 섞지 않는다.
const editingNoteId = ref(null)
const savingNoteId = ref(null)
const noteErrorId = ref(null)
const noteError = ref('')

function setNoteEditing(id, on) {
  editingNoteId.value = on ? id : null
  noteErrorId.value = null
  noteError.value = ''
}

async function saveEntryNote(entry, value) {
  if (savingNoteId.value !== null) return
  savingNoteId.value = entry.id
  noteErrorId.value = null
  noteError.value = ''
  try {
    const stored = await recordStore.updateHistoryNote(entry.id, value)
    // loadHistory(true)를 부르지 않는다 — "더 불러오기"로 쌓은 페이지가 전부 날아간다.
    // 해당 항목의 note만 제자리 갱신한다.
    const target = entries.value.find(e => e.id === entry.id)
    if (target) Object.assign(target, {note: stored, note_damaged: false})
    editingNoteId.value = null
  } catch (e) {
    noteErrorId.value = entry.id
    noteError.value = String(e)
  } finally {
    savingNoteId.value = null
  }
}

async function loadHistory(reset = false) {
  if (reset) {
    entries.value = []
    offset.value = 0
    historyError.value = ''
  }
  loading.value = true
  try {
    // LIMIT+1개를 조회해서 다음 페이지 존재 여부 확인
    const batch = await recordStore.fetchRecordHistory({
      activityId: props.activityId,
      studentId: props.studentId,
      limit: LIMIT + 1,
      offset: offset.value,
    })
    hasMore.value = batch.length > LIMIT
    const items = batch.slice(0, LIMIT)
    entries.value = [...entries.value, ...items]
    offset.value += items.length
  } catch (e) {
    historyError.value = String(e)
  } finally {
    loading.value = false
  }
}

watch(
  () => [props.activityId, props.studentId],
  ([aid, sid]) => {
    if (aid && sid) loadHistory(true)
  },
  { immediate: true }
)

// 대조의 왼쪽(직전) 칸. 목록이 최신순이므로 index가 그 판의 직전이다(현재 카드는 0).
// 비교할 대상을 모를 때는 다른 글을 대신 넣지 않고 사유를 적는다 — 넣으면 "직전과 같다"로 읽힌다.
function previous(index) {
  const prev = entries.value[index]
  if (prev?.content_damaged) return {a: '', note: '직전 버전 기록이 손상되어 비교할 수 없습니다.'}
  if (prev) return {a: prev.content ?? '', note: ''}
  // hasMore는 다시 읽는 동안 옛 값이므로 읽는 중인지를 먼저 본다.
  if (loading.value && !entries.value.length) return {a: '', note: '읽는 중입니다.'}
  if (hasMore.value) return {a: '', note: '더 불러오면 비교합니다.'}
  if (historyError.value) return {a: '', note: '이전 버전 기록을 읽지 못했습니다.'}
  return {a: '', note: '저장된 이전 버전 기록이 없습니다.'}
}

const copiedId = ref(null)
const copyError = ref('')
let copyTimer = null

async function copyEntry(entry) {
  copyError.value = ''
  try {
    await navigator.clipboard.writeText(entry.content ?? '')
    copiedId.value = entry.id
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => { copiedId.value = null }, 1500)
  } catch (e) {
    copyError.value = `복사하지 못했습니다: ${e}`
  }
}

onBeforeUnmount(() => clearTimeout(copyTimer))

async function saveManualSnapshot() {
  if (saving.value) return
  saving.value = true
  saveError.value = ''
  try {
    // 메모는 선택 사항이다. 빈 값을 null로 바꾸는 것은 스토어가 한다 — 새 이력은 메모
    // 없이 기록되고, 이미 있는 이력의 메모는 COALESCE로 유지된다.
    await recordStore.saveHistorySnapshot({
      activityId: props.activityId,
      studentId: props.studentId,
      note: noteInput.value,
    })
    noteInput.value = ''
    showNoteForm.value = false
    await loadHistory(true)
  } catch (e) {
    saveError.value = String(e)
  } finally {
    saving.value = false
  }
}

</script>

<template>
  <!-- 히스토리는 생기부 문장 전체를 여러 판 늘어놓고 비교하는 화면이라 이 앱에서 가장
       넓은 모달이다. 680px에서는 한 판이 여러 줄로 접혀 판끼리 비교가 되지 않았다.
       기본 창(1360px)에서는 max-width 95vw가 먼저 걸려 실제로 1292px까지 쓴다.
       높이는 공통 상한(min(95vh, 100vh - 3rem))에 고정한다 — 판을 비교하려면 한 화면에
       많은 판이 보여야 하고, 판 수에 따라 모달 높이가 출렁이지 않게 한다. 셀 편집 위에 뜨므로 겹침 순서를 올린다. -->
  <BaseModal
      width="1280px"
      max-width="95vw"
      height="min(95vh, calc(100vh - 3rem))"
      overlay-class="!z-[1000]"
      :busy="saving || savingNoteId !== null"
      @close="emit('close')"
  >
    <template #title>
      <span class="flex items-center gap-1.5 min-w-0">
        <span class="font-semibold">{{ studentName }}</span>
        <span class="text-ink-5">/</span>
        <span class="text-ink">{{ activityName }}</span>
        <span class="text-ink-3 ml-1">히스토리</span>
      </span>
    </template>

      <!-- 보기 방식과 저장을 한 줄에 둔다. 전에는 두 줄이었는데, 둘 다 목록을 보기 전에
           한 번 건드리는 조작이라 줄을 따로 쓸 만큼 무겁지 않았다. 저장을 누르면 그 자리가
           메모 입력으로 바뀐다 — 줄 수는 그대로다. 좁은 창에서는 flex-wrap이 받는다. -->
      <div class="flex flex-wrap items-center gap-2 px-6 py-3 border-b border-line shrink-0">
        <UiSegmented
            v-model="viewMode"
            name="history-view-mode"
            label="보기 방식"
            :options="[{value: 'content', label: '원문 보기'}, {value: 'diff', label: '수정된 부분(diff) 보기'}]"
        />
        <template v-if="!showNoteForm">
          <button
              type="button"
              class="btn-secondary ml-auto"
              @click="openNoteForm"
          >현재 버전 저장</button>
        </template>
        <template v-else>
          <div class="flex gap-2 items-center flex-1 min-w-[320px]">
            <input
                ref="noteInputRef"
                v-model="noteInput"
                aria-label="메모"
                class="ui-input flex-1 w-auto placeholder:text-ink-5"
                placeholder="메모를 입력하세요 (선택)"
                maxlength="100"
                @keydown.enter="saveManualSnapshot"
                @keydown.esc.stop.prevent="showNoteForm = false"
            />
            <button
                type="button"
                class="btn-primary"
                :disabled="saving"
                @click="saveManualSnapshot"
            >
              {{ saving ? '저장 중...' : '저장' }}
            </button>
            <button
                type="button"
                class="btn-secondary"
                @click="showNoteForm = false; noteInput = ''"
            >취소</button>
          </div>
          <p v-if="saveError" class="msg-error basis-full mt-1 mb-0">{{ saveError }}</p>
        </template>
      </div>

      <!-- 히스토리 목록 -->
      <div class="overflow-y-auto px-6 py-4 flex-1 min-h-0 flex flex-col gap-3">
        <p v-if="historyError" class="msg-error m-0">{{ historyError }}</p>
        <p v-if="copyError" class="msg-error m-0">{{ copyError }}</p>
        <span class="sr-only" aria-live="polite">{{ copiedId !== null ? '문구를 복사했습니다' : '' }}</span>

        <!-- 현재 버전 -->
        <div class="border border-green-edge rounded-card overflow-hidden shrink-0">
          <div class="flex items-center gap-2 px-4 py-2 bg-green/[0.08] border-b border-green-edge">
            <span class="size-2 rounded-full bg-green shrink-0"></span>
            <!-- badge: 현재 버전 상태 뱃지 --><span class="text-caption font-semibold text-green">현재</span>
            <span class="badge badge--green">편집 중인 내용</span>
          </div>
          <div class="px-4 py-3 bg-surface">
            <TextCompare v-if="viewMode === 'diff'" :a="previous(0).a" :note-a="previous(0).note" :b="currentContent" label-a="직전" label-b="현재"/>
            <span v-else class="text-base leading-relaxed whitespace-pre-wrap break-all text-ink-2">{{ currentContent || '(내용 없음)' }}</span>
          </div>
        </div>

        <div v-if="entries.length === 0 && !loading && !historyError"
             class="text-base text-ink-5 text-center py-6">
          저장된 히스토리가 없습니다.
        </div>

        <div v-for="(entry, idx) in entries" :key="entry.id"
             class="border border-line rounded-card overflow-hidden shrink-0">
          <div class="flex items-center gap-2 px-4 py-2 bg-base border-b border-line">
            <span class="size-2 rounded-full bg-ink-5 shrink-0"></span>
            <!-- caption: 히스토리 날짜 --><span class="text-caption tabular-nums text-ink-3">{{ formatDate(entry.changed_at) }}</span>
            <!-- 메모(핀) 자리가 제자리 편집이다. 메모가 없는 `자동` 항목도 메모를 붙일 수 있다.
                 연필이 ml-auto를 받아 연필과 복사 단추가 오른쪽 끝에 붙는다. -->
            <UiInlineEdit
                :value="entry.note"
                :editing="editingNoteId === entry.id"
                :saving="savingNoteId === entry.id"
                placeholder="메모를 입력하세요 (선택)"
                edit-label="메모"
                @update:editing="setNoteEditing(entry.id, $event)"
                @save="saveEntryNote(entry, $event)"
            >
              <template #display>
                <span v-if="entry.note_damaged" class="badge badge--red">메모 손상</span>
                <!-- caption: 메모 텍스트 --><span v-else-if="entry.note" class="inline-flex items-center gap-1 text-caption text-ink-2 min-w-0"><Pin :size="14" class="shrink-0" aria-hidden="true"/><span class="truncate">{{ entry.note }}</span></span>
                <span v-else class="badge">자동</span>
              </template>
            </UiInlineEdit>
            <!-- 이 버전의 문구를 복사한다. 복원 대신 복사를 두는 사유: 셀 편집은 히스토리를
                 남기지 않으므로(CLAUDE.md 설계 결정) 덮어쓰면 지금 내용을 되찾을 수 없다.
                 복사해 붙여 넣으면 사용자가 무엇을 바꾸는지 보면서 고칠 수 있다. -->
            <button
                type="button"
                class="btn-ghost-sm"
                :aria-label="copiedId === entry.id ? '복사됨' : '이 버전 문구 복사'"
                :title="entry.content_damaged ? '손상되어 복사할 수 없습니다' : copiedId === entry.id ? '복사됨' : '이 버전 문구 복사'"
                :disabled="entry.content_damaged"
                @click="copyEntry(entry)"
            >
              <Check v-if="copiedId === entry.id" :size="16" class="text-green" aria-hidden="true"/>
              <Copy v-else :size="16" aria-hidden="true"/>
            </button>
          </div>
          <div class="px-4 py-3 bg-surface">
            <p v-if="entry.content_damaged" class="msg-error m-0">손상되어 읽을 수 없는 내용입니다.</p>
            <TextCompare v-else-if="viewMode === 'diff'" :a="previous(idx + 1).a" :note-a="previous(idx + 1).note" :b="entry.content" label-a="직전" label-b="이 시점"/>
            <span v-else class="text-base leading-relaxed whitespace-pre-wrap break-all text-ink-2">{{ entry.content }}</span>
          </div>
          <div v-if="noteErrorId === entry.id" class="px-4 pb-3 bg-surface">
            <p class="msg-error mt-1 mb-0" role="alert">{{ noteError }}</p>
          </div>
        </div>

        <UiLoading v-if="loading" class="py-6"/>

        <button
            type="button"
            v-if="hasMore && !loading"
            class="btn-secondary self-center mt-1"
            @click="loadHistory(false)"
        >{{ LIMIT }}개 더 불러오기</button>
      </div>
  </BaseModal>
</template>
