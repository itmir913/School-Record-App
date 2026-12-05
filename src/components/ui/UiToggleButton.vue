<script setup>
/**
 * 도구 토글 — 도구줄의 켜고 끄는 단추(틀고정, 미리보기 …).
 *
 * aria-pressed를 쓰는 표준 토글 단추다. **라벨은 상태와 무관하게 고정**한다 — 상태에 따라
 * 글자가 바뀌면 폭이 달라져 도구줄이 흔들린다. 아이콘만 상태별로 바꿀 수 있다(icon/iconOn).
 */
const model = defineModel({type: Boolean, default: false})
defineProps({
  label: {type: String, required: true},
  icon: {type: [Object, Function], default: null},
  iconOn: {type: [Object, Function], default: null},
  /** 마우스를 올렸을 때의 설명. 없으면 라벨. */
  title: {type: String, default: ''},
  disabled: {type: Boolean, default: false},
})
</script>

<template>
  <button
      type="button"
      class="toolbar-btn"
      :class="model ? 'is-on' : ''"
      :aria-pressed="model"
      :title="title || label"
      :disabled="disabled"
      @click="model = !model"
  >
    <component :is="model && iconOn ? iconOn : icon" v-if="icon" :size="16" aria-hidden="true"/>
    <span>{{ label }}</span>
  </button>
</template>
