<script setup>
import {computed, ref} from 'vue'
import BaseModal from './BaseModal.vue'
import UiChoiceCard from './ui/UiChoiceCard.vue'
import {DEFAULT_AREAS} from '../data/defaultAreas'

const props = defineProps({
  /** 이미 있는 영역 이름. 같은 이름은 고를 수 없게 막는다(이름은 UNIQUE). */
  existingNames: {type: Array, default: () => []},
  submitting: {type: Boolean, default: false},
})

const emit = defineEmits(['close', 'saved'])

const existing = computed(() => new Set(props.existingNames))
const selected = ref(null)
const error = ref('')

function submit() {
  const area = DEFAULT_AREAS.find((a) => a.name === selected.value)
  if (!area) {
    error.value = '추가할 영역을 고르세요.'
    return
  }
  error.value = ''
  emit('saved', area)
}

function setServerError(msg) {
  error.value = msg
}

defineExpose({setServerError})
</script>

<template>
  <BaseModal
      title="기본 영역 추가"
      description="추가할 영역을 하나 고르세요. 같은 이름의 영역이 이미 있으면 고를 수 없습니다."
      max-width="820px"
      @close="emit('close')"
  >
    <div class="grid grid-cols-2 gap-3 px-6 py-5">
      <UiChoiceCard
          v-for="area in DEFAULT_AREAS"
          :key="area.name"
          v-model="selected"
          class="hue-area ui-choice--hue"
          name="default-area"
          :value="area.name"
          :disabled="existing.has(area.name)"
      >
        <span class="text-lg font-semibold">{{ area.name }}</span>
        <!-- badge: 바이트 제한(정보라 중성) -->
        <span class="badge self-start tabular-nums">최대 {{ area.byteLimit.toLocaleString() }} Bytes</span>
      </UiChoiceCard>
    </div>
    <p v-if="error" class="msg-error px-6 pb-4 m-0">{{ error }}</p>

    <template #footer>
      <div/>
      <div class="flex items-center gap-2">
        <button type="button" class="btn-secondary" @click="emit('close')">취소</button>
        <button type="button" class="btn-primary" :disabled="submitting || !selected" @click="submit">추가</button>
      </div>
    </template>
  </BaseModal>
</template>
