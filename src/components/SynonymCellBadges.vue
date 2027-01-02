<script setup>
// 셀 도구줄의 유의어 배지 줄. 탐지가 없으면 아무것도 그리지 않는다.
// 한 줄 높이로 고정하고, 안 들어가는 배지는 통째로 다음 줄로 넘겨 가린다.
// 가려진 수는 배지 없이 굵은 노랑 글자 +N으로 알린다.
// 배지 줄 전체(배지 + +N)가 단추 하나다 — 누르면 유의어 위치 모달(읽기 전용).
// failure가 있으면 검사하지 못했다는 뜻이다 — 배지 자리에 빨간 글자로 알린다(탐지 없음과 구분).
import {computed, nextTick, onBeforeUnmount, ref, watch} from 'vue'
import SynonymLocationModal from './SynonymLocationModal.vue'

const props = defineProps({
  hits: {type: Array, required: true},
  /** 탐지에 쓴 정규식 정보. 모달이 같은 기준으로 강조한다. */
  matcher: {type: Object, default: null},
  /** hits를 뽑은 글(마지막으로 검사한 글). */
  text: {type: String, default: ''},
  studentName: {type: String, default: ''},
  activityName: {type: String, default: ''},
  /** 기록 셀 글자 크기(도구줄 스테퍼 값). 모달은 body로 텔레포트돼 --cell-fs를 물려받지 못해 직접 넘긴다. */
  fontSize: {type: String, default: ''},
  /** 검사 실패 원인. 비어 있지 않으면 실패 표시를 그린다. */
  failure: {type: String, default: ''},
})
const strip = ref(null)
const hidden = ref(0)
const open = ref(false)
let ro = null

function measure() {
  const el = strip.value
  if (!el) { hidden.value = 0; return }
  const top = el.getBoundingClientRect().top
  hidden.value = [...el.children].filter(c => c.getBoundingClientRect().top - top >= el.clientHeight - 2).length
}
watch(strip, el => {
  ro?.disconnect()
  if (el) { ro = new ResizeObserver(measure); ro.observe(el) }
})
// 배지가 바뀌거나 셀 글자 크기가 바뀌면 다시 잰다(열 폭이 그대로여도 줄바꿈 결과가 달라질 수 있다).
watch(() => [props.hits.map(h => h.word).join('\u0000'), props.fontSize], () => nextTick(measure))
onBeforeUnmount(() => ro?.disconnect())

const all = computed(() => props.hits.map(h => h.word).join(', '))
</script>

<template>
  <template v-if="failure">
    <span class="syn-fail" :title="failure">유의어 검사 실패</span>
    <span class="syn-sep" aria-hidden="true"/>
  </template>
  <template v-else-if="hits.length">
    <button
        type="button"
        class="syn-hit"
        :title="`유의어 ${hits.length}개: ${all} — 눌러서 위치 보기`"
        :aria-label="`유의어 ${hits.length}개, 위치 보기`"
        @click.stop="open = true"
    >
      <span ref="strip" class="syn-strip">
        <span v-for="h in hits" :key="h.word" class="badge badge--amber badge--syn">{{ h.word }}</span>
      </span>
      <span v-if="hidden" class="syn-more">+{{ hidden }}</span>
    </button>
    <span class="syn-sep" aria-hidden="true"/>
    <SynonymLocationModal
        v-if="open"
        :text="text"
        :hits="hits"
        :matcher="matcher"
        :student-name="studentName"
        :activity-name="activityName"
        :font-size="fontSize"
        @close="open = false"
    />
  </template>
</template>

<style scoped>
.syn-hit {
  display: flex; align-items: center; gap: 4px; flex: 1 1 0; min-width: 0;
  padding: 2px 4px; margin: -2px 0 -2px -4px; border: none; border-radius: var(--radius-chip);
  background: transparent; cursor: pointer; text-align: left; font-size: var(--cell-fs, 1rem);
}
/* 셀 글자 크기를 따라간다. 비율은 16px일 때 원래의 작은 글자(caption) 크기다. */
.syn-hit .badge { font-size: 0.875em; }
.syn-hit:hover { background-color: var(--c-glass-hover); }
.syn-hit:focus-visible { outline: 2px solid var(--c-focus); outline-offset: 1px; }
.syn-strip {
  display: flex; flex-wrap: wrap; align-items: center; gap: 4px;
  flex: 1 1 0; min-width: 0; height: calc(0.875em * 1.35 + 5px); overflow: hidden; /* 배지 높이보다 조금 크게 */
}
.syn-more { flex-shrink: 0; color: var(--c-syn-ink); font-weight: 600; padding: 0 2px; }
.syn-fail { flex: 1 1 0; min-width: 0; text-align: left; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; color: var(--c-red); }
.syn-sep { width: 1px; height: 14px; background-color: var(--c-line); margin: 0 4px; flex-shrink: 0; }
</style>
