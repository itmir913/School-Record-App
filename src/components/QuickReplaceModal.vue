<script setup>
import { ref, computed } from 'vue'
import { Search, ArrowRight } from '@lucide/vue'
import BaseModal from './BaseModal.vue'
import DiffView from './DiffView.vue'
import { useRecordStore } from '../stores/record'

const props = defineProps({
  areaId:        { type: Number,   required: true },
  gridData:      { type: Object,   required: true },
  cellContent:   { type: Object,   required: true },
  flushPending:  { type: Function, required: true },
  /** 기록 셀과 같은 글자 크기(도구줄 스테퍼 값). 모달은 body로 텔레포트돼 --cell-fs를 물려받지 못해 직접 받는다. */
  fontSize:      { type: String,   default: '' },
})

const emit = defineEmits(['close', 'done'])

const recordStore = useRecordStore()

const searchText     = ref('')
const replaceWith    = ref('')
// 검색 버튼을 눌렀을 때 확정되는 검색어. 프리뷰는 이 값 기준으로만 갱신된다.
const committedSearch = ref('')
const isApplying     = ref(false)
const isSearching    = ref(false)
const busy           = computed(() => isApplying.value || isSearching.value)
const applyError     = ref('')

const studentMap = computed(() => {
  const m = new Map()
  for (const s of props.gridData.students) m.set(s.id, s)
  return m
})

const activityMap = computed(() => {
  const m = new Map()
  for (const a of props.gridData.activities) m.set(a.id, a)
  return m
})

// 공백만으로는 찾지 않는다 — 백엔드(bulk_quick_replace)가 거절하므로, 미리보기를 보여 준 뒤 바꾸기에서 실패하지 않게 여기서 막는다.
const canSearch  = computed(() => searchText.value.trim().length > 0)
const hasPreview = computed(() => committedSearch.value.length > 0)

// 매칭 여부만 판단 — committedSearch가 바뀔 때만 재계산
const matchedItems = computed(() => {
  if (!hasPreview.value) return []
  const q = committedSearch.value
  const result = []
  for (const [key, content] of props.cellContent) {
    if (!content.includes(q)) continue
    const [actId, stuId] = key.split('-').map(Number)
    const student  = studentMap.value.get(stuId)
    const activity = activityMap.value.get(actId)
    if (!student || !activity) continue
    result.push({
      key,
      studentLabel: `${student.grade}학년 ${student.class_num}반 ${student.number}번 ${student.name}`,
      activityName: activity.name,
      before: content,
    })
  }
  return result
})

// after 컬럼만 — replaceWith 타이핑 시 cellContent 전체 스캔 없이 재계산
const previewItems = computed(() => {
  const q = committedSearch.value
  return matchedItems.value.map(item => ({
    ...item,
    // 함수로 넘긴다. 글자로 넘기면 `$&`·`$'` 따위가 특수 패턴이 돼 실제 결과(Rust)와 달라진다.
    after: item.before.replaceAll(q, () => replaceWith.value),
  }))
})

const hasChanges = computed(() => previewItems.value.length > 0)

async function commitSearch() {
  const q = searchText.value
  if (!q || busy.value) return
  isSearching.value = true
  // flush가 실패했는데 그대로 진행하면, 미저장 내용이 빠진 DB를 대상으로
  // 치환하게 된다. 실패하면 검색을 멈추고 알린다.
  try {
    await props.flushPending()
  } catch (e) {
    applyError.value = `미저장 내용을 저장하지 못했습니다: ${String(e)}`
    return
  } finally {
    isSearching.value = false
  }
  committedSearch.value = q
  applyError.value = ''
}

async function applyReplace() {
  if (!committedSearch.value || !hasPreview.value || !hasChanges.value || busy.value) return
  isApplying.value = true
  applyError.value = ''
  // 미리 본 검색어·바꿀 글을 시작할 때 잡는다. 저장을 기다리는 사이 바뀌어도 본 것과 같게 바꾼다.
  const search = committedSearch.value
  const replacement = replaceWith.value
  try {
    // Rust는 DB를 직접 읽으므로, 미저장 셀을 먼저 flush해야 프리뷰와 결과가 일치한다.
    await props.flushPending()
    const count = await recordStore.bulkQuickReplace(props.areaId, search, replacement)
    emit('done', count)
  } catch (e) {
    applyError.value = String(e)
  } finally {
    isApplying.value = false
  }
}
</script>

<template>
  <!-- 목록이 비동기로 차는 동안 출렁이지 않게 높이를 고정한다(상한과 같은 값). 주석은 태그 안에 둘 수 없다. -->
  <BaseModal
    title="빠른 텍스트 교체"
    max-width="95vw"
    height="min(95vh, calc(100vh - 3rem))"
    :busy="isApplying"
    @close="emit('close')"
  >
    <div class="quick-replace-body">
      <!-- 입력 영역 -->
      <div class="quick-replace-inputs">
        <div class="quick-replace-field">
          <label for="qr-search" class="quick-replace-label">찾을 텍스트</label>
          <input
            v-model="searchText"
            id="qr-search"
            class="ui-input"
            placeholder="공백 포함 가능"
            autocomplete="off"
            spellcheck="false"
            :disabled="isApplying"
            @keydown.enter="commitSearch"
          />
        </div>
        <ArrowRight :size="18" class="quick-replace-arrow" />
        <div class="quick-replace-field">
          <label for="qr-replace" class="quick-replace-label">바꿀 텍스트</label>
          <input
            v-model="replaceWith"
            id="qr-replace"
            class="ui-input"
            placeholder="빈 값으로 두면 삭제"
            autocomplete="off"
            spellcheck="false"
            :disabled="isApplying"
          />
        </div>
        <button
          type="button"
          class="btn-secondary self-end"
          :disabled="!canSearch || busy"
          @click="commitSearch"
        >
          <Search :size="16" />
          검색
        </button>
      </div>

      <!-- 미리보기 영역 -->
      <div class="quick-replace-preview [scrollbar-gutter:stable]">
        <!-- 검색 전 -->
        <div v-if="!hasPreview" class="quick-replace-empty">
          <Search :size="32" class="quick-replace-empty-icon" />
          <p>찾을 텍스트를 입력하고 검색 버튼을 누르세요.</p>
        </div>

        <!-- 검색 결과 없음 -->
        <div v-else-if="previewItems.length === 0" class="quick-replace-empty">
          <Search :size="32" class="quick-replace-empty-icon" />
          <p>일치하는 항목이 없습니다.</p>
        </div>

        <!-- 미리보기 목록 -->
        <template v-else>
          <p class="quick-replace-count">총 {{ previewItems.length }}개 항목이 변경됩니다.</p>
          <div class="quick-replace-list">
            <div
              v-for="item in previewItems"
              :key="item.key"
              class="quick-replace-item"
            >
              <div class="quick-replace-item-meta">
                <span class="quick-replace-item-student">{{ item.studentLabel }}</span>
                <span class="quick-replace-item-sep">·</span>
                <span class="quick-replace-item-activity">{{ item.activityName }}</span>
              </div>
              <!-- 미리보기 문장은 셀과 같은 크기로. DiffView의 text-base보다 구체적인 선택자로 덮는다. -->
              <div class="[&>span]:text-[length:var(--cell-fs,1rem)]" :style="fontSize ? {'--cell-fs': fontSize} : undefined">
                <DiffView :before="item.before" :after="item.after" />
              </div>
            </div>
          </div>
        </template>
      </div>

      <!-- 에러 -->
      <p v-if="applyError" class="quick-replace-error">{{ applyError }}</p>
    </div>

    <template #footer>
      <span class="text-base text-ink-3">
        {{ hasPreview && hasChanges ? `${previewItems.length}개 항목 변경 예정` : '' }}
      </span>
      <div class="flex items-center gap-2">
        <button type="button" class="btn-secondary" :disabled="isApplying" @click="emit('close')">취소</button>
        <button
          type="button"
          class="btn-primary"
          :disabled="!hasPreview || !hasChanges || busy"
          @click="applyReplace"
        >
          {{ isApplying ? '처리 중…' : '바꾸기' }}
        </button>
      </div>
    </template>
  </BaseModal>
</template>
