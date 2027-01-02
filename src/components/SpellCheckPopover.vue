<script setup>
/**
 * 기록 화면의 셀 하나를 검사하는 작은 창. 흐린 막을 깔고 단추 옆에 띄운다. 막 뒤는 누를 수 없다.
 * 검사·적용·예외 등록은 맞춤법 검사 스토어가 한다.
 */
import {computed, nextTick, onMounted, onUnmounted, ref, useTemplateRef} from 'vue'
import {X} from '@lucide/vue'
import {useSpellcheckStore} from '../stores/spellcheck'
import {takeEscape} from '../composables/useEscapeKey'
import {placePopover} from '../services/popoverPosition'
import SpellText from './SpellText.vue'
import {useModalFocus} from '../composables/useModalFocus'
import MiddleTruncate from './MiddleTruncate.vue'
import {spellState} from '../services/spellState'

const props = defineProps({
  /** 이 창을 연 단추. 그 아래(자리가 없으면 위)에 붙는다. */
  anchor: {type: Object, required: true},
  studentName: {type: String, required: true},
  areaName: {type: String, required: true},
  /** 기록 셀의 글자 크기(px). */
  fontSize: {type: Number, required: true},
})
const emit = defineEmits(['applied', 'close'])

const store = useSpellcheckStore()
const item = computed(() => store.single)
const box = useTemplateRef('box')
const body = useTemplateRef('body')
useModalFocus(box)
// 긴 글만 스크롤한다. 늘 스크롤 상자로 두면 짧은 글에서 교정 제안 팝업이 잘린다.
const long = ref(false)

async function apply(suggestion, to) {
  const target = item.value
  const ok = await store.accept(target, suggestion, to)
  if (ok) emit('applied', target.content)
  return ok
}

// 안내만 보일 때는 비운다. 이 창은 글이 하나라 기다리는 상태도 "검사 중"이다.
const status = computed(() => {
  if (item.value.notice) return null
  return spellState({...item.value, active: item.value.checking})
})

// 처음 정한 위·아래를 지킨다. 결과가 들어와 그쪽이 너무 좁아지면 다시 고른다.
let above = null
const ENOUGH = 240
function place(event) {
  // 창 안의 스크롤로는 자리를 다시 잡지 않는다.
  if (event?.target instanceof Node && box.value?.contains(event.target)) return
  const el = box.value
  if (!el) return
  long.value ||= body.value.scrollHeight > window.innerHeight * 0.4
  const anchor = props.anchor.getBoundingClientRect()
  const bounds = (props.anchor.closest('main') ?? document.body).getBoundingClientRect()
  // 높이를 풀었다 다시 줄이면 스크롤이 맨 위로 돌아간다.
  const scrolled = body.value.scrollTop
  el.style.maxHeight = ''
  el.style.left = anchor.right - el.offsetWidth + 'px'
  el.style.top = anchor.bottom + 4 + 'px'
  const rect = el.getBoundingClientRect()
  let placed = placePopover(anchor, rect, bounds, above)
  if (placed.maxHeight !== null && placed.maxHeight < ENOUGH) placed = placePopover(anchor, rect, bounds)
  above = placed.above
  el.style.left = parseFloat(el.style.left) + placed.x + 'px'
  el.style.top = parseFloat(el.style.top) + placed.y - (above ? 4 : 0) + 'px'
  if (placed.maxHeight !== null) {
    long.value = true
    el.style.maxHeight = placed.maxHeight + 'px'
  }
  body.value.scrollTop = scrolled
}

function close() {
  if (store.acting) return
  props.anchor.focus({preventScroll: true})
  emit('close')
}

// X와 Esc로만 닫는다. 교정 제안 팝업이 먼저 처리한 Esc와, 위에 뜬 모달의 Esc는 건드리지 않는다.
const onKey = (event) => {
  if (!event.defaultPrevented && !document.querySelector('.modal-overlay') && takeEscape(event)) close()
}

const resized = new ResizeObserver(place)
onMounted(async () => {
  window.addEventListener('keydown', onKey)
  window.addEventListener('scroll', place, true)
  window.addEventListener('resize', place)
  await nextTick()
  resized.observe(box.value)
  place()
})
onUnmounted(() => {
  resized.disconnect()
  window.removeEventListener('keydown', onKey)
  window.removeEventListener('scroll', place, true)
  window.removeEventListener('resize', place)
})
</script>

<template>
  <Teleport to="body">
    <div class="spell-cell-backdrop"/>
    <div ref="box" class="spell-cell-pop" :style="{'--cell-fs': fontSize + 'px'}" role="dialog" aria-modal="true" aria-label="맞춤법 검사" tabindex="-1">
      <div class="shrink-0 flex items-center gap-2">
        <!-- 길면 학생명은 끝을, 영역명은 가운데를 줄인다. -->
        <span class="mr-auto flex min-w-0 items-center gap-1 text-base font-semibold text-ink" :title="studentName + ' · ' + areaName">
          <span class="max-w-40 shrink-0 truncate">{{ studentName }}</span>
          <span class="shrink-0">·</span>
          <MiddleTruncate :text="areaName"/>
        </span>
        <span class="spell-state text-base shrink-0" :class="status?.class" aria-live="polite">{{ status?.text }}</span>
        <button type="button" class="modal-close shrink-0" aria-label="닫기" title="닫기" :disabled="store.acting" @click="close">
          <X :size="18"/>
        </button>
      </div>
      <div ref="body" class="min-h-0" :class="long ? 'spell-bounds overflow-y-auto' : ''">
        <p v-if="item.notice === 'running'" class="text-base text-ink-3 m-0">맞춤법 검사 화면에서 검사 중입니다. 검사가 끝난 후 다시 검사하세요.</p>
        <p v-else-if="item.notice === 'missing'" class="text-base text-ink-3 m-0">맞춤법 검사 메뉴에서 검사 도구를 설치하거나 업데이트하세요.</p>
        <SpellText v-else dense :clean="status?.clean" :item="item" :busy="store.acting" :apply="apply" @dismiss="store.dismiss(item, $event)"/>
        <p v-if="item.error" role="alert" class="text-base text-red mt-2 mb-0">{{ item.error }}</p>
        <p v-if="store.cacheWarning" role="alert" class="text-base text-red mt-2 mb-0">{{ store.cacheWarning }}</p>
      </div>
    </div>
  </Teleport>
</template>
