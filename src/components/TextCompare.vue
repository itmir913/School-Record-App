<script setup>
/**
 * 두 글의 2열 대조. 왼쪽은 a의 원문, 오른쪽은 b의 원문이고, 각자 상대에게 없는 부분만 칠한다(a=빨강, b=초록).
 * 한 줄에 섞어 쓰지 않으므로 두 글이 그대로 남는다. 어절 단위 계산은 Rust(diff_records)가 한다.
 */
import {ref, watch} from 'vue'
import {useSimilarityStore} from '../stores/similarity'

const props = defineProps({
  a: {type: String, required: true},
  b: {type: String, required: true},
  labelA: {type: String, required: true},
  labelB: {type: String, required: true},
  /** 끄면 계산하지 않고 두 원문만 나란히 보인다. */
  highlight: {type: Boolean, default: true},
  /** a를 알 수 없을 때 a 칸에 적는 사유. 있으면 대조하지 않고 b의 원문만 보인다. */
  noteA: {type: String, default: ''},
  /** b가 비었을 때 b 칸에 보일 경고. */
  emptyB: {type: String, default: ''},
  /** 기록 셀과 같은 글자 크기(--cell-fs)로 보인다. */
  dense: {type: Boolean, default: false},
})

const sim = useSimilarityStore()
// 화면에 보이는 두 글과 그 조각. 한 벌로 바꿔야 새 글과 옛 조각이 섞이지 않는다.
// 다시 계산하는 동안에는 직전 결과를 그대로 둔다 — 입력할 때마다 강조와 높이가 깜박이지 않게.
const shown = ref({a: props.a, b: props.b, ops: []})
const error = ref('')
let sequence = 0

watch(() => [props.a, props.b, props.highlight, props.noteA], async () => {
  const seq = ++sequence
  const {a, b} = props
  error.value = ''
  if (!props.highlight || props.noteA) {
    shown.value = {a, b, ops: []}
    return
  }
  try {
    const ops = await sim.diff(a, b)
    if (seq === sequence) shown.value = {a, b, ops}
  } catch (e) {
    if (seq !== sequence) return
    shown.value = {a, b, ops: []}
    error.value = '두 글을 대조하지 못했습니다: ' + String(e)
  }
}, {immediate: true})
</script>

<template>
  <div class="flex flex-col gap-2">
    <div class="cmp-cols">
      <div v-for="side in [{k: 'a', text: shown.a, label: labelA, cls: 'cmp-del'}, {k: 'b', text: shown.b, label: labelB, cls: 'cmp-ins'}]"
           :key="side.k" class="flex flex-col gap-2 min-w-0">
        <span class="text-base font-semibold text-ink-3"><span v-if="highlight" :class="`cmp-swatch cmp-swatch--${side.k}`" aria-hidden="true"></span>{{ side.label }}</span>
        <p class="text-ink-2 leading-relaxed m-0 whitespace-pre-wrap break-words" :class="dense ? 'cell-text' : 'text-base'">
          <span v-if="side.k === 'a' && noteA" class="text-ink-4">{{ noteA }}</span>
          <span v-else-if="side.k === 'b' && !side.text && emptyB" class="text-amber">{{ emptyB }}</span>
          <!-- 계산 결과가 오기 전에는 원문을 보인다. -->
          <template v-else-if="!shown.ops.length">{{ side.text }}</template>
          <template v-for="(o, k) in shown.ops" v-else :key="k"><span v-if="o.kind === side.k" :class="side.cls">{{ o.text }}</span><template v-else-if="o.kind === 'same'">{{ o.text }}</template></template>
        </p>
      </div>
    </div>
    <p v-if="error" role="alert" class="msg-error m-0">{{ error }}</p>
  </div>
</template>
