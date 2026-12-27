<script setup>
// 기록 화면 도구줄의 '유의어' 토글 + 실시간 검사에 쓸 그룹 선택.
// 상태는 configStore(APP_CONFIGS), 그룹 목록은 synonymStore에서 읽는다. 저장 실패는 error로 올려 화면이 알린다.
import {computed, onBeforeUnmount, onMounted, ref} from 'vue'
import {ChevronDown, ScanText, SpellCheck} from '@lucide/vue'
import UiCheck from './ui/UiCheck.vue'
import {useSynonymStore} from '../stores/synonymStore'
import {useConfigStore} from '../stores/configStore'
import {takeEscape} from '../composables/useEscapeKey.js'

const emit = defineEmits(['error'])

const open = ref(false)
const synonym = useSynonymStore()
const configStore = useConfigStore()

const on = computed(() => configStore.recordToolbar.synonymLive)
const groups = computed(() => synonym.groups ?? [])
const disabled = computed(() => configStore.synonymLiveDisabledGroups)
// 지운 그룹의 id가 목록에 남아 있어도 세지 않는다 — 존재하는 그룹 기준.
const activeCount = computed(() => groups.value.filter(g => !disabled.value.has(g.id)).length)

async function save(task) {
  emit('error', '')
  try {
    await task()
  } catch (e) {
    emit('error', `설정을 저장하지 못했습니다: ${e}`)
  }
}

function toggleLive() {
  return save(() => configStore.setRecordToolbarOption('synonymLive', !on.value))
}
function toggleGroup(id) {
  const s = new Set(disabled.value)
  s.has(id) ? s.delete(id) : s.add(id)
  return save(() => configStore.setSynonymLiveDisabledGroups(s))
}
function setAll(v) {
  // 지운 그룹의 옛 id는 건드리지 않고, 존재하는 그룹만 켜거나 끈다.
  const s = new Set(disabled.value)
  for (const g of groups.value) v ? s.delete(g.id) : s.add(g.id)
  return save(() => configStore.setSynonymLiveDisabledGroups(s))
}

const root = ref(null)
function onDocDown(e) { if (open.value && !root.value?.contains(e.target)) open.value = false }
// Esc로 닫으면 포커스를 ▾ 단추로 돌려준다. 안 그러면 팝오버 안에 있던 포커스가 body로 떨어진다.
const caretRef = ref(null)
function onKey(e) {
  if (!open.value || !takeEscape(e)) return
  const inside = root.value?.contains(document.activeElement)
  open.value = false
  if (inside) caretRef.value?.focus()
}
onMounted(() => {
  document.addEventListener('pointerdown', onDocDown)
  document.addEventListener('keydown', onKey)
})
onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', onDocDown)
  document.removeEventListener('keydown', onKey)
})
</script>

<template>
  <div ref="root" class="relative flex shrink-0">
    <button
        type="button"
        class="toolbar-btn syn-split-main"
        :class="on ? 'is-on' : ''"
        :aria-pressed="on"
        title="실시간 유의어 검사 켜기/끄기"
        @click="toggleLive"
    >
      <component :is="on ? SpellCheck : ScanText" :size="16" aria-hidden="true"/>
      <span>유의어</span>
    </button>
    <button
        type="button"
        ref="caretRef"
        class="toolbar-btn syn-split-caret"
        :class="on ? 'is-on' : ''"
        :aria-expanded="open"
        aria-haspopup="dialog"
        title="실시간 검사에 쓸 유의어 그룹"
        @click="open = !open"
    >
      <ChevronDown :size="16" aria-hidden="true"/>
    </button>

    <div v-if="open" class="syn-pop" role="dialog" aria-label="실시간 검사 그룹">
      <!-- 머리 줄의 체크가 전체 켜기/끄기다(일부만 켜졌으면 혼합 표시). 따로 단추를 두지 않는다. -->
      <p v-if="synonym.error" class="text-base text-red leading-relaxed px-4 py-4 m-0">
        유의어 그룹을 불러오지 못했습니다: {{ synonym.error }}
      </p>
      <template v-else>
      <div class="flex items-center justify-between gap-3 px-4 pt-3 pb-2 border-b border-line">
        <UiCheck
            v-if="groups.length"
            :model-value="activeCount === groups.length"
            :indeterminate="activeCount > 0 && activeCount < groups.length"
            @update:model-value="setAll(activeCount < groups.length)"
        >
          <span class="text-base font-semibold text-ink-2">실시간 검사 그룹</span>
        </UiCheck>
        <span v-else class="text-base font-semibold text-ink-2">실시간 검사 그룹</span>
        <span v-if="groups.length" class="text-base text-ink-5 tabular-nums">{{ activeCount }}/{{ groups.length }}</span>
      </div>
      <p v-if="groups.length === 0" class="text-base text-ink-5 leading-relaxed px-4 py-4 m-0">
        유의어 그룹이 없습니다.<br>기재 유의어 점검에서 그룹을 먼저 만드세요.
      </p>
      <template v-else>
        <div class="syn-pop-list">
          <div v-for="g in groups" :key="g.id" class="px-4 py-1.5 hover:bg-glass-hover">
            <UiCheck class="syn-row-check" :model-value="!disabled.has(g.id)" :title="g.name" @update:model-value="toggleGroup(g.id)">
              <span class="block text-base text-ink-2 truncate">{{ g.name }}</span>
            </UiCheck>
          </div>
        </div>
      </template>
      </template>
    </div>
  </div>
</template>

<style scoped>
/* 두 단추를 한 덩어리로 붙인다. */
.syn-split-main { border-top-right-radius: 0; border-bottom-right-radius: 0; }
.syn-split-caret { border-top-left-radius: 0; border-bottom-left-radius: 0; margin-left: -1px; padding-left: 8px; padding-right: 8px; }
.syn-pop {
  position: absolute; top: calc(100% + 6px); right: 0; z-index: 40;
  width: 300px; border: 1px solid var(--c-line); border-radius: var(--radius-card);
  background-color: var(--c-surface); box-shadow: 0 8px 24px rgb(0 0 0 / 0.18);
}
.syn-pop-list { max-height: 280px; overflow-y: auto; overscroll-behavior: contain; padding: 4px 0 6px; } /* 넘치면 목록 안에서만 스크롤 */
/* 긴 그룹 이름은 줄 폭 안에서 말줄임. 라벨 상자가 줄어들 수 있어야 truncate가 먹는다. */
.syn-row-check { display: flex; max-width: 100%; }
.syn-row-check :deep(.ui-check-label) { min-width: 0; }
</style>
