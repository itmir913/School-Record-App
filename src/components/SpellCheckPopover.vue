<script setup>
/**
 * 기록 화면의 셀 하나를 검사하는 작은 창. 표를 밀지 않고 위에 겹쳐 띄운다.
 * 검사·적용·예외 등록은 맞춤법 검사 스토어가 한다.
 */
import {computed, nextTick, onMounted, onUnmounted, ref, useTemplateRef} from 'vue'
import {X} from '@lucide/vue'
import {useSpellcheckStore} from '../stores/spellcheck'
import {takeEscape} from '../composables/useEscapeKey'
import {placePopover} from '../services/popoverPosition'
import SpellText from './SpellText.vue'
import MiddleTruncate from './MiddleTruncate.vue'
import {spellState} from '../services/spellState'

const props = defineProps({
  /** 이 창을 연 단추. 그 아래(자리가 없으면 위)에 붙는다. */
  anchor: {type: Object, required: true},
  studentName: {type: String, required: true},
  areaName: {type: String, required: true},
})
const emit = defineEmits(['applied', 'close'])

const store = useSpellcheckStore()
const item = computed(() => store.single)
const box = useTemplateRef('box')
const body = useTemplateRef('body')
// 긴 글만 스크롤한다. 늘 스크롤 상자로 두면 짧은 글에서 수정안 팝업이 잘린다.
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

// 단추를 담은 표의 스크롤 영역. 창은 이 안에 둔다(도구줄을 덮지 않는다).
function tableArea() {
  let node = props.anchor.parentElement
  while (node && !/auto|scroll/.test(getComputedStyle(node).overflowY)) node = node.parentElement
  return (node ?? document.body).getBoundingClientRect()
}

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
  const bounds = tableArea()
  // 단추가 표에서 벗어나면 창을 숨긴다. 결과는 남아 있고, 다시 보이면 나타난다.
  const head = props.anchor.closest('table')?.querySelector('thead th')?.getBoundingClientRect().bottom ?? bounds.top
  const gone = anchor.bottom <= Math.max(bounds.top, head) || anchor.top >= bounds.bottom
      || anchor.right <= bounds.left || anchor.left >= bounds.right
  el.style.visibility = gone ? 'hidden' : ''
  if (gone) return
  // 높이를 풀었다 다시 줄이면 스크롤이 맨 위로 돌아간다.
  const scrolled = body.value.scrollTop
  el.style.maxHeight = ''
  el.style.left = anchor.right - el.offsetWidth + 'px'
  el.style.top = anchor.bottom + 4 + 'px'
  const rect = el.getBoundingClientRect()
  // 위로 뜰 때 단추와 띄우는 4px만큼 위쪽 여유를 남긴다.
  const room = {left: bounds.left, top: bounds.top + 4, right: bounds.right, bottom: bounds.bottom}
  let placed = placePopover(anchor, rect, room, above)
  if (placed.maxHeight !== null && placed.maxHeight < ENOUGH) placed = placePopover(anchor, rect, room)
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

// 바깥을 눌러도 닫지 않는다(X와 Esc만). 수정안 팝업이 먼저 처리한 Esc와, 위에 뜬 모달의 Esc는 건드리지 않는다.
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
  box.value.focus({preventScroll: true})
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
    <div ref="box" class="spell-cell-pop" role="dialog" aria-label="맞춤법 검사" tabindex="-1">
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
        <SpellText v-else dense :item="item" :busy="store.acting" :apply="apply" @dismiss="store.dismiss(item, $event)"/>
        <p v-if="item.error" role="alert" class="text-base text-red mt-2 mb-0">{{ item.error }}</p>
      </div>
    </div>
  </Teleport>
</template>
