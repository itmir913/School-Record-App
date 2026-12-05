<script setup>
/**
 * 켜고 끄기 — 즉시 적용되는 on/off 설정.
 *
 * 체크(UiCheck)와 구분한다: 체크는 "고른다"(여러 개 중 포함 여부, 제출 전 선택),
 * 스위치는 "켠다"(그 자리에서 바로 효과가 나는 상태). WAI-ARIA의 switch 역할을 쓴다.
 * 크기·테두리는 상태와 무관하게 고정이라 켜고 꺼도 레이아웃이 움직이지 않는다.
 */
const model = defineModel({type: Boolean, default: false})
defineProps({
  /** 화면에 라벨이 따로 없을 때의 접근 가능한 이름. */
  label: {type: String, default: ''},
  disabled: {type: Boolean, default: false},
  /** sm은 표 행 안에서 쓴다. */
  size: {type: String, default: 'md'},
})
</script>

<template>
  <button
      type="button"
      role="switch"
      class="ui-switch"
      :class="size === 'sm' ? 'ui-switch--sm' : ''"
      :aria-checked="model"
      :aria-label="label || undefined"
      :title="label || undefined"
      :disabled="disabled"
      @click="model = !model"
  >
    <span class="ui-switch-thumb" aria-hidden="true"/>
  </button>
</template>
