<script setup>
/**
 * 숫자 스테퍼 — [−] 값 [+]. 글자 크기, 규칙 우선순위 같은 정수를 한 칸씩 바꾼다.
 *
 * 값 영역은 spinbutton 역할을 갖고 ↑↓ 키로도 바뀐다. 값은 tabular-nums와 고정 최소 폭이라
 * 자릿수가 바뀌어도 단추 위치가 흔들리지 않는다. 범위 끝에서는 해당 단추가 disabled.
 */
import {Minus, Plus} from '@lucide/vue'

const model = defineModel({type: Number, required: true})
const props = defineProps({
  min: {type: Number, default: -Infinity},
  max: {type: Number, default: Infinity},
  step: {type: Number, default: 1},
  /** 값 뒤에 붙는 단위(예: 'px'). */
  suffix: {type: String, default: ''},
  label: {type: String, required: true},
  decLabel: {type: String, default: '줄이기'},
  incLabel: {type: String, default: '늘리기'},
  /** md: 테두리 묶음(도구줄), sm: 테두리 없음(표 행 안). */
  size: {type: String, default: 'md'},
  disabled: {type: Boolean, default: false},
})

function set(v) {
  const next = Math.min(props.max, Math.max(props.min, v))
  if (next !== model.value) model.value = next
}

function onKey(e) {
  if (props.disabled) return
  if (e.key === 'ArrowUp') { e.preventDefault(); set(model.value + props.step) }
  else if (e.key === 'ArrowDown') { e.preventDefault(); set(model.value - props.step) }
  else if (e.key === 'Home' && Number.isFinite(props.min)) { e.preventDefault(); set(props.min) }
  else if (e.key === 'End' && Number.isFinite(props.max)) { e.preventDefault(); set(props.max) }
}
</script>

<template>
  <div class="ui-stepper" :class="size === 'sm' ? 'ui-stepper--sm' : ''">
    <!-- 무엇을 조절하는지 알리는 표식(예: 글자 크기의 Aa). 테두리 바깥에 두면 묶음에서
         떨어져 보여, 안쪽 맨 앞에 넣는다. 장식이므로 쓰는 쪽에서 aria-hidden을 준다. -->
    <span v-if="$slots.lead" class="ui-stepper-lead"><slot name="lead"/></span>
    <button type="button" class="btn-ghost-sm" :aria-label="decLabel" :title="decLabel"
            :disabled="disabled || model <= min" @click="set(model - step)">
      <Minus :size="16" aria-hidden="true"/>
    </button>
    <span
        class="ui-stepper-value"
        role="spinbutton"
        :tabindex="disabled ? -1 : 0"
        :aria-label="label"
        :aria-valuenow="model"
        :aria-valuetext="suffix ? model + suffix : undefined"
        :aria-valuemin="Number.isFinite(min) ? min : undefined"
        :aria-valuemax="Number.isFinite(max) ? max : undefined"
        :aria-disabled="disabled || undefined"
        @keydown="onKey"
    >{{ model }}{{ suffix }}</span>
    <button type="button" class="btn-ghost-sm" :aria-label="incLabel" :title="incLabel"
            :disabled="disabled || model >= max" @click="set(model + step)">
      <Plus :size="16" aria-hidden="true"/>
    </button>
  </div>
</template>
