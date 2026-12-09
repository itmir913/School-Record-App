<script setup>
/**
 * 최근 파일의 폴더 경로를 칸 폭에 맞춰 줄여 보여 준다.
 *
 * 폴더 구분자 단위로 가운데를 줄이고, 끝 폴더 하나도 넘치면 그 이름의 가운데를 줄인다
 * (`shortenDir`). 글자 수가 아니라 실제 글꼴로 잰 폭으로 판단한다. 전체 경로는 title에 있다.
 */
import {nextTick, onBeforeUnmount, onMounted, ref, watch} from 'vue'
import {shortenDir} from '../utils/pathLabel'

const props = defineProps({dir: {type: String, required: true}})

const el = ref(null)
const shown = ref(props.dir)
let observer = null
let ctx = null

function measure() {
  const node = el.value
  if (!node) return
  const width = node.clientWidth
  if (width <= 0) { shown.value = props.dir; return }
  if (!ctx) ctx = document.createElement('canvas').getContext('2d')
  // 캔버스를 못 얻는 환경이면 줄이지 않고 CSS 말줄임에 맡긴다.
  if (!ctx) { shown.value = props.dir; return }
  ctx.font = getComputedStyle(node).font
  shown.value = shortenDir(props.dir, (s) => ctx.measureText(s).width <= width)
}

let unmounted = false
onMounted(async () => {
  await nextTick()
  // 기다리는 사이 화면을 떠나면(홈에서 바로 파일을 연 경우 등) 요소가 이미 없다. 그때 observe가
  // 예외를 던지고, 해제 시점도 지나 관찰자가 남는다.
  if (unmounted || !el.value) return
  measure()
  if (typeof ResizeObserver !== 'undefined') {
    observer = new ResizeObserver(() => measure())
    observer.observe(el.value)
  }
})
onBeforeUnmount(() => {
  unmounted = true
  observer?.disconnect()
})
watch(() => props.dir, () => measure())
</script>

<template>
  <!-- 잰 결과가 그래도 넘치는 경우(글꼴 로딩 직후 등)를 위해 truncate도 둔다. -->
  <span ref="el" class="block min-w-0 truncate" :title="dir">{{ shown }}</span>
</template>
