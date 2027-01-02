<script>
import {ref} from 'vue'

// 교정 제안 팝업은 화면에 하나만 연다. 모든 SpellText가 함께 본다.
const pop = ref(null)
// 교사가 팝업을 직접 닫은 횟수. 적용을 기다리는 사이에 닫으면 다음 것을 열지 않는다.
let closedByUser = 0
// 팝업이 자동으로 열린 시각. 새 [적용]이 방금 누른 자리에 올 수 있어 잠시 마우스 클릭을 받지 않는다.
let autoOpenedAt = 0
const AUTO_OPEN_GUARD_MS = 500
</script>

<script setup>
/**
 * 맞춤법 지적을 밑줄로 보이는 글과 교정 제안 팝업. 맞춤법을 보이는 곳은 이 컴포넌트를 쓴다.
 * 마우스를 올리면 미리보기, 누르거나 입력하면 고정한다.
 *
 * 스토어를 모른다. 적용·예외 등록은 부모가 한다.
 */
import {computed, getCurrentInstance, nextTick, onMounted, onUnmounted, useTemplateRef, watch} from 'vue'
import {takeEscape} from '../composables/useEscapeKey'
import {placePopover} from '../services/popoverPosition'

const props = defineProps({
  /** {content, suggestions, checking, active, error}. 제안의 위치는 글자 단위다. */
  item: {type: Object, required: true},
  /** 다른 적용·예외 등록이 진행 중이다. */
  busy: {type: Boolean, default: false},
  /** 기록 셀과 같은 글자 크기(--cell-fs)와 줄간격으로 보인다. */
  dense: {type: Boolean, default: false},
  /** 남은 지적이 없는 글을 초록으로 보인다. */
  clean: {type: Boolean, default: false},
  /** (suggestion, to) => Promise<boolean>. 실패하면 false를 주고 item.error를 채운다. */
  apply: {type: Function, required: true},
})
const emit = defineEmits(['dismiss'])

const uid = getCurrentInstance().uid
const root = useTemplateRef('root')
const mine = computed(() => pop.value?.uid === uid)
const isOpen = (s) => mine.value && pop.value.start === s.start
const blocked = (s) => {
  const draft = pop.value?.draft ?? ''
  return props.item.checking || props.busy || draft === s.from || (!draft.trim() && s.to !== '')
}

// 글을 밑줄 구간과 나머지로 나눈다.
const segments = computed(() => {
  const chars = Array.from(props.item.content)
  const out = []
  let at = 0
  for (const s of [...props.item.suggestions].sort((a, b) => a.start - b.start)) {
    out.push({key: 't' + at, text: chars.slice(at, s.start).join('')})
    out.push({key: 's' + s.start, text: chars.slice(s.start, s.end).join(''), suggestion: s})
    at = s.end
  }
  out.push({key: 't' + at, text: chars.slice(at).join('')})
  return out
})

function openPop(event, s, pinned) {
  // 적용하는 사이에는 열지 않는다. 적용이 끝나 자리가 옮겨지면 고친 글이 다른 제안에 붙는다.
  if (props.busy) return
  const wrap = event.currentTarget.closest('.spell-wrap')
  if (isOpen(s)) pop.value.pinned ||= pinned
  else if (pinned || !pop.value?.pinned) pop.value = {uid, start: s.start, draft: s.to, pinned, above: null}
  else return
  nextTick(() => {
    placePop(wrap)
    if (pinned) wrap.querySelector('textarea')?.focus({preventScroll: true})
  })
}

const leavePop = (s) => {
  if (isOpen(s) && !pop.value.pinned) pop.value = null
}

// 닫으면 고친 글은 버린다.
function closePop(event) {
  const mark = event.target.closest('.spell-wrap')?.querySelector('.spell-mark')
  closedByUser++
  pop.value = null
  mark?.focus({preventScroll: true})
}

const onOutside = (event) => {
  if (!pop.value || event.target.closest?.('.spell-wrap.is-open')) return
  closedByUser++
  pop.value = null
}

// 팝업이 스크롤 영역 밖으로 잘리지 않게 위치와 높이를 잰다. 위·아래는 처음 정한 쪽을 지킨다.
function placePop(wrap) {
  const box = wrap?.querySelector('.spell-pop')
  if (!box || !pop.value) return
  const body = wrap.closest('.page-body, .spell-bounds')
  const area = box.querySelector('textarea')
  for (const name of ['--pop-x', '--pop-y', 'max-height']) box.style.removeProperty(name)
  const rect = body?.getBoundingClientRect()
  const left = body ? rect.left + body.clientLeft : 0
  const top = body ? rect.top + body.clientTop : 0
  const width = body ? body.clientWidth : window.innerWidth
  const height = body ? body.clientHeight : window.innerHeight
  box.style.width = Math.min(448, width - 16) + 'px'
  area.style.height = 'auto'
  area.style.height = area.scrollHeight + area.offsetHeight - area.clientHeight + 'px'
  const {x, y, above, maxHeight} = placePopover(wrap.querySelector('.spell-mark').getClientRects()[0], box.getBoundingClientRect(),
      {left, top, right: left + width, bottom: top + height}, pop.value.above)
  pop.value.above = above
  box.style.setProperty('--pop-x', x + 'px')
  box.style.setProperty('--pop-y', y + 'px')
  if (maxHeight !== null) box.style.maxHeight = maxHeight + 'px'
}

const replace = () => {
  if (mine.value) placePop(root.value?.querySelector('.spell-wrap.is-open'))
}

// 그 자리 뒤의 밑줄(없으면 첫 밑줄, 그것도 없으면 글)로 간다.
function focusFrom(start) {
  const marks = [...root.value?.querySelectorAll('.spell-mark') ?? []]
  const next = marks.find((m) => Number(m.dataset.start) >= start) ?? marks[0] ?? root.value
  next?.focus({preventScroll: true})
}

async function submit(s) {
  if (blocked(s)) return
  // 남은 지적이 없으면 목록에서 이 카드가 빠지므로, 뒤의 카드는 적용하기 전에 잡아 둔다.
  const self = root.value
  const card = self.closest('.spell-card')
  const later = []
  for (let next = card?.nextElementSibling; next; next = next.nextElementSibling) later.push(next)
  const closed = closedByUser
  const ok = await props.apply(s, pop.value.draft)
  // 기다리는 사이에 교사가 닫았거나 다른 팝업을 열었으면 건드리지 않는다.
  if (closed !== closedByUser || (pop.value && !isOpen(s))) return
  if (ok) pop.value = null
  await nextTick()
  if (ok) openNext(self, s.start, later)
  else {
    // 고친 글은 남긴다. 오류 문구만큼 높이가 늘었다.
    self.querySelector('.spell-pop textarea')?.focus({preventScroll: true})
    replace()
  }
}

// 같은 글의 다음 밑줄, 없으면 다음 카드의 첫 밑줄을 연다. 카드가 바뀌면 위로 올린다.
function openNext(self, start, later) {
  const here = self.isConnected
      ? [...self.querySelectorAll('.spell-mark')].find((m) => Number(m.dataset.start) >= start)
      : null
  const mark = here ?? later.filter((card) => card.isConnected).map((card) => card.querySelector('.spell-mark')).find(Boolean)
  if (!mark) {
    if (self.isConnected) self.focus({preventScroll: true})
    return
  }
  const body = mark.closest('.page-body')
  if (!here && body) {
    // 팝업의 위·아래를 옮긴 자리에서 재야 하므로 바로 옮긴다.
    const next = mark.closest('.spell-card')
    // 위에 고정된 줄에 가리지 않게 카드의 scroll-margin만큼 남긴다.
    body.scrollTop += next.getBoundingClientRect().top - body.getBoundingClientRect().top - parseFloat(getComputedStyle(next).scrollMarginTop)
  }
  autoOpenedAt = Date.now()
  mark.click()
}

// 키보드로 누른 click은 detail이 0이라 바로 받는다.
function onApplyClick(event, s) {
  if (event.detail && Date.now() - autoOpenedAt < AUTO_OPEN_GUARD_MS) return
  submit(s)
}

// 예외 등록 등으로 열어 둔 제안이 사라지면 닫는다. 남으면 다른 밑줄이 열리지 않는다.
watch(() => props.item.suggestions, async (list) => {
  if (!mine.value || list.some((s) => s.start === pop.value.start)) return
  const {start} = pop.value
  pop.value = null
  await nextTick()
  focusFrom(start)
})

// 키를 누르고 있어 반복되는 Enter·Space는 버린다. 확인하지 않은 교정 제안이 연달아 적용된다.
function dropRepeat(event) {
  if (!event.repeat || (event.key !== 'Enter' && event.key !== ' ')) return
  event.preventDefault()
  event.stopPropagation()
}

// 한글 조합 중의 Enter·Esc는 글자를 다루는 키다.
function onDraftKey(event, s) {
  if (event.isComposing || event.keyCode === 229) return
  if (takeEscape(event)) closePop(event)
  else if (event.key === 'Enter' && !event.shiftKey) {
    event.preventDefault()
    submit(s)
  }
}

onMounted(() => {
  document.addEventListener('pointerdown', onOutside)
  window.addEventListener('resize', replace)
})
onUnmounted(() => {
  document.removeEventListener('pointerdown', onOutside)
  window.removeEventListener('resize', replace)
  if (mine.value) pop.value = null
})
</script>

<template>
  <div ref="root" tabindex="-1" @keydown.capture="dropRepeat">
    <p class="m-0 whitespace-pre-wrap break-all" :class="[clean ? 'text-green' : 'text-ink-2', dense ? 'cell-text leading-normal' : 'text-base leading-loose', {'spell-shine': item.active}]" :data-text="item.active ? segments.map(part => part.text).join('') : null">
      <template v-for="part in segments" :key="part.key">
        <span v-if="part.suggestion" class="spell-wrap" :class="{'is-open': isOpen(part.suggestion)}"
              @mouseleave="leavePop(part.suggestion)"
              @keydown.esc.prevent="!$event.isComposing && closePop($event)">
          <span class="spell-mark" :data-start="part.suggestion.start" tabindex="0" role="button" aria-haspopup="dialog" :aria-expanded="isOpen(part.suggestion)"
                @mouseenter="openPop($event, part.suggestion, false)"
                @click="openPop($event, part.suggestion, true)"
                @keydown.enter.prevent="openPop($event, part.suggestion, true)"
                @keydown.space.prevent="openPop($event, part.suggestion, true)">{{ part.text }}</span>
          <span v-if="isOpen(part.suggestion)" class="spell-pop" role="dialog" aria-label="교정 제안"
                @pointerdown="pop.pinned = true">
            <!-- 좁으면 이 부분만 스크롤한다. 단추 줄은 늘 보인다. -->
            <span class="spell-pop-body">
            <span class="text-ink-4">원문</span>
            <span class="spell-pop-from">{{ part.suggestion.from }}</span>
            <label class="text-ink-4 spell-pop-label" :for="'spell-to-' + uid">수정</label>
            <textarea spellcheck="false" :id="'spell-to-' + uid" v-model="pop.draft" rows="1" class="ui-input spell-pop-to"
                      @focus="pop.pinned = true" @input="replace" @keydown.stop="onDraftKey($event, part.suggestion)"/>
            </span>
            <span v-if="item.error" role="alert" class="shrink-0 text-red">{{ item.error }}</span>
            <span class="shrink-0 flex justify-end gap-2">
              <button type="button" class="btn-secondary" :disabled="item.checking || busy"
                      :title="part.suggestion.from + ' → ' + part.suggestion.to"
                      @click="emit('dismiss', part.suggestion)">예외 등록</button>
              <button type="button" class="btn-primary" :disabled="blocked(part.suggestion)"
                      @click="onApplyClick($event, part.suggestion)">적용</button>
            </span>
          </span>
        </span>
        <template v-else>{{ part.text }}</template>
      </template>
    </p>
    <p v-if="item.error && !mine" role="alert" class="text-base text-red m-0 mt-1">{{ item.error }}</p>
  </div>
</template>
