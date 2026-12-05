<script setup>
/**
 * 선택 카드 — 카드 한 장이 선택지 하나다.
 *
 * - 단일 선택(multiple=false): v-model은 고른 value 하나. 우상단 표시기는 라디오 원.
 * - 다중 선택(multiple=true): v-model은 value 배열. 우상단 표시기는 체크 박스.
 * 표시기는 선택 여부와 무관하게 늘 자리를 차지한다 — 선택할 때만 나타나면 레이아웃이
 * 움직이고, 단일/다중을 미리 알 수 없다.
 *
 * 네이티브 radio/checkbox를 카드 전체 <label> 안에 둔다. 단일 선택은 같은 name으로
 * 묶여 화살표 키로 이동하는 표준 라디오 그룹이 된다(name은 부르는 곳이 준다).
 *
 * `extra` 슬롯은 <label> 바깥에 그린다 — 표 같은 구조 요소는 label 안에 둘 수 없다.
 * label의 ::after가 카드 전체를 덮어 어디를 눌러도 선택되고, extra는 그 위(z-1)에
 * 놓여 aria-describedby로 입력과 이어진다. extra를 눌러도 선택된다.
 */
import {computed, useId, useSlots} from 'vue'

const model = defineModel({type: [String, Number, Boolean, Array, null], default: null})
const props = defineProps({
  value: {type: [String, Number, Boolean], required: true},
  multiple: {type: Boolean, default: false},
  /** 단일 선택일 때 같은 그룹의 카드끼리 같은 값. */
  name: {type: String, default: undefined},
  title: {type: String, default: ''},
  desc: {type: String, default: ''},
  disabled: {type: Boolean, default: false},
})

const checked = computed(() =>
    props.multiple
        ? Array.isArray(model.value) && model.value.includes(props.value)
        : model.value === props.value
)

const slots = useSlots()
const extraId = useId()

function select() {
  if (props.disabled) return
  if (props.multiple) {
    const cur = Array.isArray(model.value) ? model.value : []
    model.value = checked.value ? cur.filter((v) => v !== props.value) : [...cur, props.value]
  } else {
    model.value = props.value
  }
}

function onChange(e) {
  if (props.multiple) {
    const cur = Array.isArray(model.value) ? model.value : []
    model.value = e.target.checked ? [...cur, props.value] : cur.filter((v) => v !== props.value)
  } else if (e.target.checked) {
    model.value = props.value
  }
}
</script>

<template>
  <div class="ui-choice ui-choice-root" :class="[checked ? 'is-checked' : '', disabled ? 'is-disabled' : '']">
    <label class="ui-choice-label">
      <span class="ui-choice-body">
        <span v-if="title" class="ui-choice-title">{{ title }}</span>
        <span v-if="desc" class="ui-choice-desc">{{ desc }}</span>
        <slot/>
      </span>
      <input
          :type="multiple ? 'checkbox' : 'radio'"
          :class="multiple ? 'ui-check-input' : 'ui-radio-input'"
          :name="multiple ? undefined : name"
          :checked="checked"
          :disabled="disabled"
          :aria-describedby="slots.extra ? extraId : undefined"
          @change="onChange"
      >
    </label>
    <div v-if="slots.extra" :id="extraId" class="ui-choice-extra" @click="select">
      <slot name="extra"/>
    </div>
  </div>
</template>

<style scoped>
.ui-choice-root { flex-direction: column; gap: 0; }
.ui-choice-label { display: flex; align-items: flex-start; gap: 0.75rem; width: 100%; cursor: inherit; }
.ui-choice-label::after { content: ''; position: absolute; inset: 0; border-radius: inherit; }
.ui-choice-extra { position: relative; z-index: 1; width: 100%; min-width: 0; }
</style>
