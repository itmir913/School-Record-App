<script setup>
/**
 * 체크 — 여러 개 중 포함 여부를 고른다.
 *
 * 네이티브 <input type="checkbox">를 그대로 쓰고 모양만 입힌다. 그래야 라벨 연결,
 * Space 키, 폼 동작, indeterminate가 표준대로 동작한다. 라벨은 기본 슬롯이고,
 * 슬롯이 비면 label prop을 접근 가능한 이름으로 쓴다.
 */
import {ref, watchEffect} from 'vue'

const model = defineModel({type: Boolean, default: false})
const props = defineProps({
  label: {type: String, default: ''},
  indeterminate: {type: Boolean, default: false},
  disabled: {type: Boolean, default: false},
})

const emit = defineEmits(['update:indeterminate'])

const input = ref(null)
// 사용자가 누르면 혼합 상태는 끝난다. 네이티브가 이미 해제했으므로 부모에도 알린다.
function onChange() {
  if (input.value) input.value.indeterminate = false
  if (props.indeterminate) emit('update:indeterminate', false)
}
watchEffect(() => {
  if (input.value) input.value.indeterminate = props.indeterminate
})
</script>

<template>
  <label class="ui-check" :class="disabled ? 'is-disabled' : ''">
    <input
        ref="input"
        v-model="model"
        type="checkbox"
        class="ui-check-input"
        :disabled="disabled"
        @change="onChange"
        :aria-label="$slots.default ? undefined : (label || undefined)"
    >
    <span v-if="$slots.default" class="ui-check-label"><slot/></span>
  </label>
</template>
