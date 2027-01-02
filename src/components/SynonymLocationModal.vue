<script setup>
// 셀의 유의어 위치 보기. 읽기 전용.
// 넓은 화면(lg 이상): 왼쪽 문장 65 : 오른쪽 목록 35. 좁은 화면: 1열, 문장 위(60) · 목록 아래(40).
// 강조 구간은 matchRanges가 정한다 — 배지를 만든 탐지와 같은 정규식이라 둘이 어긋나지 않는다.
import {computed, nextTick, ref} from 'vue'
import BaseModal from './BaseModal.vue'
import {matchRanges} from '../services/synonymService'

const props = defineProps({
  text: {type: String, required: true},
  hits: {type: Array, required: true}, // [{word, group}]
  /** 탐지에 쓴 matcher(buildSynonymMatcher의 결과). */
  matcher: {type: Object, default: null},
  studentName: {type: String, default: ''},
  activityName: {type: String, default: ''},
  /** 기록 셀과 같은 글자 크기. */
  fontSize: {type: String, default: ''},
})
const emit = defineEmits(['close'])

const focused = ref(null)

const ranges = computed(() => matchRanges(props.text, props.matcher))

// 줄마다 [글, 강조 여부] 조각으로 나눈다. 줄 경계를 넘는 구간은 줄별로 잘라 담는다.
const lines = computed(() => {
  const out = []
  let lineStart = 0
  for (const line of props.text.split('\n')) {
    const lineEnd = lineStart + line.length
    const segs = []
    let pos = lineStart
    for (const r of ranges.value) {
      if (r.end <= lineStart || r.start >= lineEnd + 1) continue
      const s = Math.max(r.start, lineStart)
      const e = Math.min(r.end, lineEnd)
      if (e <= s) continue
      if (s > pos) segs.push({t: props.text.slice(pos, s), w: null})
      segs.push({t: props.text.slice(s, e), w: r.word})
      pos = e
    }
    if (pos < lineEnd) segs.push({t: props.text.slice(pos, lineEnd), w: null})
    out.push(segs)
    lineStart = lineEnd + 1
  }
  return out
})

const list = computed(() => props.hits.map(h => ({
  ...h,
  count: ranges.value.filter(r => r.word === h.word).length,
})))

const textBox = ref(null)
function focusWord(w) {
  focused.value = focused.value === w ? null : w
  if (!focused.value) return
  nextTick(() => textBox.value?.querySelector(`mark[data-w="${CSS.escape(w)}"]`)?.scrollIntoView({block: 'center', behavior: 'smooth'}))
}
</script>

<template>
  <BaseModal
      title="유의어 상세보기"
      :label="[studentName, activityName].filter(Boolean).join(' · ')"
      width="max(75vw, 800px)"
      max-width="95vw"
      height="max(75vh, 540px)"
      @close="emit('close')"
  >
    <div class="syn-modal-body">
      <!-- 문장 -->
      <div ref="textBox" class="syn-modal-text" :style="fontSize ? {'--cell-fs': fontSize} : undefined">
        <div v-for="(segs, n) in lines" :key="n" class="syn-line">
          <span class="syn-ltext">
            <template v-for="(s, k) in segs" :key="k">
              <mark
                  v-if="s.w"
                  :data-w="s.w"
                  class="syn-mark"
                  :class="focused && focused !== s.w ? 'is-dim' : focused === s.w ? 'is-focused' : ''"
              >{{ s.t }}</mark>
              <template v-else>{{ s.t }}</template>
            </template>
            <template v-if="!segs.length">&nbsp;</template>
          </span>
        </div>
      </div>

      <!-- 목록 -->
      <div class="syn-modal-list" :style="fontSize ? {'--cell-fs': fontSize} : undefined">
        <button
            v-for="h in list"
            :key="h.word"
            type="button"
            class="syn-item"
            :class="focused === h.word ? 'is-focused' : ''"
            :aria-pressed="focused === h.word"
            @click="focusWord(h.word)"
        >
          <span class="flex items-center gap-2 min-w-0">
            <span class="badge badge--amber badge--syn">{{ h.word }}</span>
            <span class="text-ink-4 tabular-nums shrink-0">{{ h.count }}회</span>
          </span>
          <span class="max-w-full text-ink-5 truncate">{{ h.group }}</span>
        </button>
      </div>
    </div>
  </BaseModal>
</template>

<style scoped>
/* 문서 순서 = 문장 → 목록. 넓은 화면은 왼쪽 문장 65 : 오른쪽 목록 35, 좁은 화면은 1열(문장 위 60 · 목록 아래 40).
   두 칸 모두 안쪽 여백 20px. 목록 줄은 8px 안쪽 여백 + 12px 칸 여백 = 20px에 글자가 맞는다. */
.syn-modal-body {
  flex: 1 1 auto; min-height: 0; display: grid;
  grid-template-columns: 1fr; grid-template-rows: 60fr 40fr;
  border-top: 1px solid var(--c-line);
}
/* 글자 크기는 기록 셀과 같다(--cell-fs). 위아래 여백은 반행간+잉크 윗여백(약 0.73em, 16px에서 실측 11.7px)을
   빼서 글자 잉크가 20px에 오게 한다 — 글자 크기를 바꿔도 맞도록 em으로 둔다. */
.syn-modal-text { overflow-y: auto; font-size: var(--cell-fs, 1rem); padding: calc(24px - 0.73em) 20px calc(20px - 0.73em); /* 위는 잉크 기준 20px이면 좌우보다 좁아 보여(소유자 확인) 4px 더 둔다 */ border-bottom: 1px solid var(--c-line); }
.syn-modal-list { overflow-y: auto; padding: 12px; display: flex; flex-direction: column; gap: 2px; font-size: var(--cell-fs, 1rem); }
.syn-modal-list .badge { font-size: 0.875em; }
@media (min-width: 1024px) {
  .syn-modal-body { grid-template-columns: 65fr 35fr; grid-template-rows: minmax(0, 1fr); }
  .syn-modal-text { border-bottom: none; border-right: 1px solid var(--c-line); }
}
.syn-item {
  display: flex; flex-direction: column; align-items: flex-start; gap: 4px; width: 100%;
  padding: 8px; background: transparent; border: none; border-radius: var(--radius-btn); text-align: left; cursor: pointer;
}
.syn-item:hover { background-color: var(--c-glass-hover); }
/* 선택은 호버와 다르게: 노랑 면 + 왼쪽 노랑 막대. 호버는 어느 상태든 지금 면을 한 단계 어둡게 한다
   (선택된 줄도 호버가 보여야 한다). */
.syn-item.is-focused {
  background-color: color-mix(in srgb, var(--c-syn) 18%, transparent);
  box-shadow: inset 3px 0 0 var(--c-syn);
}
.syn-item.is-focused:hover { background-color: color-mix(in srgb, var(--c-syn) 28%, transparent); }
.syn-line { display: flex; line-height: 1.8; }
.syn-ltext { flex: 1; min-width: 0; color: var(--c-ink-2); white-space: pre-wrap; overflow-wrap: anywhere; }
.syn-mark { color: inherit; border-radius: 3px; padding: 0 1px; background-color: color-mix(in srgb, var(--c-syn) 28%, transparent); }
/* 진하게 하면 다크에서 밝은 글자와 대비가 무너진다(55%에서 3.1:1). 면은 조금만 올리고 테두리로 구분한다. */
.syn-mark.is-focused { background-color: color-mix(in srgb, var(--c-syn) 36%, transparent); box-shadow: 0 0 0 1.5px var(--c-syn); }
.syn-mark.is-dim { background-color: color-mix(in srgb, var(--c-syn) 12%, transparent); }
</style>
