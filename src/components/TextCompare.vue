<script setup>
/**
 * 두 글의 2열 대조. 왼쪽은 a의 원문, 오른쪽은 b의 원문이고, 각자 상대에게 없는 부분만 칠한다(a=빨강, b=초록).
 * 한 줄에 섞어 쓰지 않으므로 두 글이 그대로 남는다. 어절 단위 계산은 Rust(diff_records)가 한다.
 */
import {ref, watch} from 'vue'
import {Loader2} from '@lucide/vue'
import {useSimilarityStore} from '../stores/similarity'

const props = defineProps({
  a: {type: String, required: true},
  b: {type: String, required: true},
  labelA: {type: String, required: true},
  labelB: {type: String, required: true},
  /** 끄면 계산하지 않고 두 원문만 나란히 보인다. */
  highlight: {type: Boolean, default: true},
  /** b가 비었을 때 b 칸에 보일 경고. */
  emptyB: {type: String, default: ''},
  /** 기록 셀과 같은 글자 크기(--cell-fs)로 보인다. */
  dense: {type: Boolean, default: false},
})

const sim = useSimilarityStore()
const ops = ref([])
const loading = ref(false)
const error = ref('')
let sequence = 0

watch(() => [props.a, props.b, props.highlight], async () => {
  const seq = ++sequence
  ops.value = []
  error.value = ''
  loading.value = props.highlight
  if (!props.highlight) return
  try {
    const result = await sim.diff(props.a, props.b)
    if (seq === sequence) ops.value = result
  } catch (e) {
    if (seq === sequence) error.value = '두 글을 대조하지 못했습니다: ' + String(e)
  } finally {
    if (seq === sequence) loading.value = false
  }
}, {immediate: true})
</script>

<template>
  <div class="flex flex-col gap-2">
    <div class="cmp-cols">
      <div v-for="side in [{k: 'a', text: a, label: labelA, cls: 'cmp-del'}, {k: 'b', text: b, label: labelB, cls: 'cmp-ins'}]"
           :key="side.k" class="flex flex-col gap-2 min-w-0">
        <span class="text-base font-semibold text-ink-3"><span v-if="highlight" :class="`cmp-swatch cmp-swatch--${side.k}`" aria-hidden="true"></span>{{ side.label }}</span>
        <p class="text-ink-2 leading-relaxed m-0 whitespace-pre-wrap break-words" :class="dense ? 'cell-text' : 'text-base'">
          <span v-if="side.k === 'b' && !side.text && emptyB" class="text-amber">{{ emptyB }}</span>
          <!-- 계산 결과가 오기 전에는 원문을 보인다. -->
          <template v-else-if="!ops.length">{{ side.text }}</template>
          <template v-for="(o, k) in ops" v-else :key="k"><span v-if="o.kind === side.k" :class="side.cls">{{ o.text }}</span><template v-else-if="o.kind === 'same'">{{ o.text }}</template></template>
        </p>
      </div>
    </div>
    <p v-if="loading" class="text-base text-ink-4 m-0 flex items-center gap-2"><Loader2 :size="16" class="animate-spin"/>대조하는 중...</p>
    <p v-if="error" role="alert" class="msg-error m-0">{{ error }}</p>
  </div>
</template>
