<script setup>
import { onBeforeUnmount, ref, watch } from 'vue'
import { useRecordStore } from '../stores/record.js'
import { Check, Copy, Pin, X } from '@lucide/vue'
import DiffView from './DiffView.vue'
import UiSegmented from './ui/UiSegmented.vue'
import { useEscapeKey } from '../composables/useEscapeKey.js'
import { useModalFocus } from '../composables/useModalFocus.js'
import { ref as vueRef } from 'vue'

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

useEscapeKey(() => emit('close'))

const recordStore = useRecordStore()

const LIMIT = 5

const entries = ref([])
const offset = ref(0)
const hasMore = ref(false)
const loading = ref(false)
const historyError = ref('')

const showNoteForm = ref(false)
const noteInput = ref('')
const saving = ref(false)
const saveError = ref('')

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

// 각 항목의 "이전 내용"을 구한다 — 목록이 최신순이므로 index+1이 더 오래된 버전
function prevContent(index) {
  return entries.value[index + 1]?.content ?? ''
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

function formatDate(str) {
  const d = new Date(str.replace(' ', 'T') + 'Z')
  return d.toLocaleString('ko-KR', {
    year: 'numeric', month: '2-digit', day: '2-digit',
    hour: '2-digit', minute: '2-digit',
  })
}

async function saveManualSnapshot() {
  if (saving.value) return
  const note = noteInput.value.trim()
  saving.value = true
  saveError.value = ''
  try {
    await recordStore.saveHistorySnapshot({
      activityId: props.activityId,
      studentId: props.studentId,
      // 메모는 선택 사항이다. 빈 값은 null로 보낸다.
      // 새 이력은 메모 없이 기록되고, 이미 있는 이력의 메모는 COALESCE로 유지된다.
      note: note || null,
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

const dialogRef = vueRef(null)
useModalFocus(dialogRef)
</script>

<template>
  <div class="modal-overlay !z-[1000]">
    <!-- 히스토리는 생기부 문장 전체를 여러 판 늘어놓고 비교하는 화면이라 이 앱에서 가장
         넓은 모달이다. 680px에서는 한 판이 여러 줄로 접혀 판끼리 비교가 되지 않았다.
         기본 창(1360px)에서 좌우 여백이 120px씩 남는 1120px로 둔다. 작은 창에서는
         max-w-[95vw]가 받는다. -->
    <div class="modal-container w-[1120px] max-w-[95vw] h-[85vh]" ref="dialogRef" role="dialog" aria-modal="true" aria-labelledby="cellhistorymodal-title" tabindex="-1">

      <!-- 헤더 -->
      <div class="modal-hdr">
        <h2 id="cellhistorymodal-title" class="modal-title flex items-center gap-1.5 min-w-0">
          <span class="font-semibold">{{ studentName }}</span>
          <span class="text-ink-5">/</span>
          <span class="text-ink">{{ activityName }}</span>
          <span class="text-ink-3 ml-1">히스토리</span>
        </h2>
        <button
            type="button"
            class="modal-close" title="닫기" aria-label="닫기"
            @click="emit('close')"
        ><X :size="18"/></button>
      </div>

      <!-- 수동 저장 버튼 영역 -->
      <div class="px-6 py-3 border-b border-line shrink-0">
        <template v-if="!showNoteForm">
          <button
              type="button"
              class="btn-secondary"
              @click="showNoteForm = true"
          >현재 버전 저장</button>
        </template>
        <template v-else>
          <div class="flex gap-2 items-center">
            <input
                v-model="noteInput"
                aria-label="메모"
                class="ui-input flex-1 w-auto placeholder:text-ink-5"
                placeholder="메모를 입력하세요 (선택)"
                maxlength="100"
                @keydown.enter="saveManualSnapshot"
                @keydown.esc.stop="showNoteForm = false"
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
          <p v-if="saveError" class="msg-error mt-2 mb-0">{{ saveError }}</p>
        </template>
      </div>

      <!-- 뷰 모드 토글 -->
      <div class="flex gap-2 px-6 py-3 border-b border-line shrink-0">
        <UiSegmented
            v-model="viewMode"
            name="history-view-mode"
            label="보기 방식"
            :options="[{value: 'content', label: '원문 보기'}, {value: 'diff', label: '수정된 부분(diff) 보기'}]"
        />
      </div>

      <!-- 히스토리 목록 -->
      <div class="overflow-y-auto px-6 py-4 flex-1 min-h-0 flex flex-col gap-3">
        <p v-if="historyError" class="msg-error m-0">{{ historyError }}</p>
        <p v-if="copyError" class="msg-error m-0">{{ copyError }}</p>
        <span class="sr-only" aria-live="polite">{{ copiedId !== null ? '문구를 복사했습니다' : '' }}</span>

        <!-- 현재 버전 -->
        <div class="border border-green/50 rounded-card overflow-hidden shrink-0">
          <div class="flex items-center gap-2 px-4 py-2 bg-green/[0.08] border-b border-green/30">
            <span class="size-2 rounded-full bg-green shrink-0"></span>
            <!-- badge: 현재 버전 상태 뱃지 --><span class="text-caption font-semibold text-green">현재</span>
            <span class="badge badge--green">편집 중인 내용</span>
          </div>
          <div class="px-4 py-3 bg-surface">
            <DiffView v-if="viewMode === 'diff'" :before="entries[0]?.content ?? ''" :after="currentContent" />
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
            <!-- caption: 메모 텍스트 --><span v-if="entry.note" class="inline-flex items-center gap-1 text-caption text-ink-2 min-w-0"><Pin :size="14" class="shrink-0" aria-hidden="true"/><span class="truncate">{{ entry.note }}</span></span>
            <span v-else class="badge">자동</span>
            <!-- 이 버전의 문구를 복사한다. 복원 대신 복사를 두는 사유: 셀 편집은 히스토리를
                 남기지 않으므로(CLAUDE.md 설계 결정) 덮어쓰면 지금 내용을 되찾을 수 없다.
                 복사해 붙여 넣으면 사용자가 무엇을 바꾸는지 보면서 고칠 수 있다. -->
            <button
                type="button"
                class="btn-ghost-sm ml-auto"
                :aria-label="copiedId === entry.id ? '복사됨' : '이 버전 문구 복사'"
                :title="copiedId === entry.id ? '복사됨' : '이 버전 문구 복사'"
                @click="copyEntry(entry)"
            >
              <Check v-if="copiedId === entry.id" :size="16" class="text-green" aria-hidden="true"/>
              <Copy v-else :size="16" aria-hidden="true"/>
            </button>
          </div>
          <div class="px-4 py-3 bg-surface">
            <DiffView v-if="viewMode === 'diff'" :before="prevContent(idx)" :after="entry.content" />
            <span v-else class="text-base leading-relaxed whitespace-pre-wrap break-all text-ink-2">{{ entry.content }}</span>
          </div>
        </div>

        <div v-if="loading" class="text-base text-ink-5 text-center py-6">불러오는 중...</div>

        <button
            type="button"
            v-if="hasMore && !loading"
            class="btn-secondary self-center mt-1"
            @click="loadHistory(false)"
        >{{ LIMIT }}개 더 불러오기</button>
      </div>

    </div>
  </div>
</template>
