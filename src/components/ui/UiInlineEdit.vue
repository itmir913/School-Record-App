<script setup>
/**
 * 한 줄 텍스트의 제자리 편집 — 연필을 누르면 그 자리가 입력칸 + 저장/취소로 바뀐다.
 * Enter 저장, Esc 취소. 편집이 끝나면 포커스를 연필로 돌려준다.
 *
 * 이 컴포넌트는 스토어를 모른다. 저장 호출·진행 표시(saving)·오류 문구는 부모가 쥔다.
 * 부모가 `save`를 받아 저장하고, 성공하면 `editing`을 false로 내려 편집을 닫는다 —
 * 실패하면 열어 둔 채로 입력값이 남는다. 루트가 둘 이상(표시 + 연필 / 편집 묶음)이라
 * 부모의 flex 줄에 그대로 끼워 넣는다. 표시 상태는 `#display` 슬롯이 그린다.
 */
import {nextTick, ref, watch} from 'vue'
import {Pencil} from '@lucide/vue'

const editing = defineModel('editing', {type: Boolean, default: false})
const props = defineProps({
  /** 지금 저장된 값. 없으면 null. */
  value: {type: String, default: null},
  placeholder: {type: String, default: ''},
  maxlength: {type: Number, default: 100},
  /** 부모가 저장 중일 때 true. 저장·취소·입력을 잠근다. */
  saving: {type: Boolean, default: false},
  /** 무엇을 편집하는지(입력칸 이름, 연필 라벨 `○○ 편집`/`○○ 추가`). */
  editLabel: {type: String, default: '메모'},
  /** true면 연필을 숨기고 표시만 한다(같은 줄의 다른 작업과 겹치지 않게). */
  readonly: {type: Boolean, default: false},
})
const emit = defineEmits(['save', 'cancel'])

const draft = ref('')
const inputRef = ref(null)
const pencilRef = ref(null)

watch(editing, async (now, before) => {
  if (now) {
    draft.value = props.value ?? ''
    await nextTick()
    inputRef.value?.focus()
  } else if (before) {
    await nextTick()
    pencilRef.value?.focus()
  }
})

function onSave() {
  if (props.saving) return
  emit('save', draft.value)
}

function onCancel() {
  if (props.saving) return
  editing.value = false
  emit('cancel')
}

// 한글 조합 중의 Enter는 글자를 확정하는 키다. 저장으로 받으면 마지막 글자가 빠진다.
function onEnter(e) {
  if (e.isComposing) return
  onSave()
}
</script>

<template>
  <template v-if="!editing">
    <slot name="display"/>
    <button
        v-if="!readonly"
        ref="pencilRef"
        type="button"
        class="btn-ghost-sm ml-auto"
        :aria-label="value ? `${editLabel} 편집` : `${editLabel} 추가`"
        :title="value ? `${editLabel} 편집` : `${editLabel} 추가`"
        @click="editing = true"
    >
      <Pencil :size="16" aria-hidden="true"/>
    </button>
  </template>
  <div v-else class="flex items-center gap-2 flex-1 min-w-0">
    <input
        ref="inputRef"
        v-model="draft"
        :aria-label="editLabel"
        class="ui-input flex-1 w-auto min-w-0 placeholder:text-ink-5"
        :placeholder="placeholder"
        :maxlength="maxlength"
        :readonly="saving"
        @keydown.enter.prevent="onEnter"
        @keydown.esc.stop.prevent="onCancel"
    />
    <button type="button" class="btn-primary shrink-0" :disabled="saving" :aria-busy="saving" @click="onSave">
      {{ saving ? '저장 중...' : '저장' }}
    </button>
    <button type="button" class="btn-secondary shrink-0" :disabled="saving" @click="onCancel">취소</button>
  </div>
</template>
