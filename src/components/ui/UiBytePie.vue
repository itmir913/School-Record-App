<script setup>
/**
 * 바이트 사용률 고리(도넛). 기록 화면의 '바이트' 열에서 숫자 위에 둔다.
 * 색 구간 — 적게 쓴 상태를 먼저 눈에 띄게 하고, 채워 갈수록 녹색, 넘으면 빨강:
 *   ~30%  노랑(아직 많이 비었다) · 30~70% 파랑(작성 중) · 70~98% 녹색 · 98%부터 빨강
 * 빨강을 100%가 아니라 98%에서 켜는 것은, 한두 글자만 더 써도 넘치는 지점을 미리 알리기 위해서다.
 * 숫자는 옆의 글자가 정본이고, 이 고리는 한눈에 보는 보조 표시다.
 */
import {computed} from 'vue'

const props = defineProps({
  value: {type: Number, required: true},
  limit: {type: Number, required: true},
  size:  {type: Number, default: 28},
})

const RED_FROM = 0.98
const BANDS = [
  {upTo: 0.3, color: 'var(--c-glow-yellow)'},
  {upTo: 0.7, color: 'var(--c-glow-blue)'},
  {upTo: 1,   color: 'var(--c-glow-green)'},
]

const ratio = computed(() => (props.limit > 0 ? props.value / props.limit : 0))
const percent = computed(() => Math.round(ratio.value * 100))
const color = computed(() => {
  if (ratio.value >= RED_FROM) return 'var(--c-glow-red)'
  return BANDS.find(b => ratio.value <= b.upTo)?.color ?? 'var(--c-glow-green)'
})

const STROKE = 4
const r = computed(() => (props.size - STROKE) / 2)
const circ = computed(() => 2 * Math.PI * r.value)
// 넘치면 고리를 꽉 채운다. 0이면 호를 그리지 않는다(둥근 끝이 점으로 남지 않게).
const dash = computed(() => circ.value * Math.min(Math.max(ratio.value, 0), 1))
</script>

<template>
  <svg
      class="byte-pie"
      :width="size" :height="size" :viewBox="`0 0 ${size} ${size}`"
      role="img"
      :aria-label="`바이트 ${percent}% 사용`"
      :style="{'--pie-color': color}"
  >
    <title>{{ percent }}% 사용</title>
    <!-- 유리판: 옅은 바탕과 윗변 하이라이트 -->
    <circle class="byte-pie-glass" :cx="size / 2" :cy="size / 2" :r="r"/>
    <circle class="byte-pie-track" :cx="size / 2" :cy="size / 2" :r="r" :stroke-width="STROKE"/>
    <circle
        v-if="dash > 0"
        class="byte-pie-arc"
        :cx="size / 2" :cy="size / 2" :r="r"
        :stroke-width="STROKE"
        :stroke-dasharray="`${dash} ${circ}`"
        :transform="`rotate(-90 ${size / 2} ${size / 2})`"
    />
  </svg>
</template>

<style scoped>
.byte-pie { display: block; overflow: visible; }
.byte-pie-glass {
  fill: var(--c-glass-soft);
  stroke: var(--c-glass-edge-strong);
  stroke-width: 0.5;
}
.byte-pie-track {
  fill: none;
  stroke: color-mix(in srgb, var(--c-ink) 10%, transparent);
}
.byte-pie-arc {
  fill: none;
  stroke: var(--pie-color);
  stroke-linecap: round;
  /* 은은한 번짐으로 유리 위에 빛이 맺힌 느낌을 준다 */
  filter: drop-shadow(0 0 3px color-mix(in srgb, var(--pie-color) 60%, transparent));
  transition: stroke-dasharray 0.3s ease, stroke 0.3s ease;
}
</style>
