<script setup>
/**
 * 세그먼트 — 2~4개 중 하나를 고르는 붙은 버튼 묶음(테마, 보기 방식).
 *
 * 표준 라디오 그룹이다(같은 name의 네이티브 radio). 화살표 키로 이동하고, 선택된
 * 항목만 Tab 순서에 든다. 선택 항목은 흰 면이 올라오는 중성형 — 파랑은 아낀다.
 */
const model = defineModel({type: [String, Number, Boolean], default: null})
defineProps({
  /** [{ value, label, icon? }] — icon은 lucide 컴포넌트. */
  options: {type: Array, required: true},
  name: {type: String, required: true},
  /** 그룹의 접근 가능한 이름. */
  label: {type: String, default: ''},
  disabled: {type: Boolean, default: false},
})
</script>

<template>
  <div class="ui-seg" role="radiogroup" :aria-disabled="disabled || undefined" :aria-label="label || undefined">
    <label v-for="opt in options" :key="String(opt.value)" class="ui-seg-item"
           :class="[model === opt.value ? 'is-checked' : '', disabled ? 'opacity-50 cursor-not-allowed' : '']">
      <input
          v-model="model"
          type="radio"
          class="ui-seg-input"
          :name="name"
          :value="opt.value"
          :disabled="disabled"
      >
      <component :is="opt.icon" v-if="opt.icon" :size="16" aria-hidden="true"/>
      <span>{{ opt.label }}</span>
    </label>
  </div>
</template>
