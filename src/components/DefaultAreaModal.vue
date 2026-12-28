<script setup>
import {computed, ref} from 'vue'
import BaseModal from './BaseModal.vue'
import UiChoiceCard from './ui/UiChoiceCard.vue'
import {DEFAULT_AREAS} from '../data/defaultAreas'

const props = defineProps({
  /** 이미 있는 영역 이름. 같은 이름은 선택할 수 없게 막는다(이름은 UNIQUE). */
  existingNames: {type: Array, default: () => []},
  /** 이미 있는 활동 이름. 같은 이름의 샘플 활동은 백엔드가 만들지도 연결하지도 않는다 — 미리 알린다. */
  existingActivityNames: {type: Array, default: () => []},
  submitting: {type: Boolean, default: false},
})

const emit = defineEmits(['close', 'saved'])

const existing = computed(() => new Set(props.existingNames))
const existingActivities = computed(() => new Set(props.existingActivityNames))
const selected = ref([])
const error = ref('')

function submit() {
  // 목록 순서(DEFAULT_AREAS)대로, 이미 있는 이름은 빼고 넘긴다.
  const areas = DEFAULT_AREAS.filter((a) => selected.value.includes(a.name) && !existing.value.has(a.name))
  if (!areas.length) {
    error.value = '추가할 영역을 선택하세요.'
    return
  }
  error.value = ''
  emit('saved', areas)
}

function setServerError(msg) {
  error.value = msg
}

defineExpose({setServerError})
</script>

<template>
  <BaseModal
      title="기본 영역 추가"
      description="추가할 영역을 선택하세요. 영역마다 샘플 활동이 함께 만들어져 연결됩니다. 같은 이름의 영역이 이미 있으면 선택할 수 없습니다."
      max-width="820px"
      :busy="submitting"
      @close="emit('close')"
  >
    <div class="grid grid-cols-2 gap-3 px-6 py-5">
      <UiChoiceCard
          v-for="area in DEFAULT_AREAS"
          :key="area.name"
          v-model="selected"
          class="hue-area ui-choice--hue"
          multiple
          :value="area.name"
          :disabled="existing.has(area.name)"
      >
        <span class="text-lg font-semibold">{{ area.name }}</span>
        <!-- badge: 바이트 제한(정보라 중성) -->
        <span class="badge self-start tabular-nums">최대 {{ area.byteLimit.toLocaleString() }} Bytes</span>
        <span class="text-base text-ink-4 break-keep">
          활동: {{ area.activity }}
          <template v-if="existingActivities.has(area.activity)"> (이미 있어 만들지 않음)</template>
        </span>
      </UiChoiceCard>
    </div>
    <p v-if="error" class="msg-error px-6 pb-4 m-0">{{ error }}</p>

    <template #footer>
      <div/>
      <div class="flex items-center gap-2">
        <button type="button" class="btn-secondary" :disabled="submitting" @click="emit('close')">취소</button>
        <button type="button" class="btn-primary" :disabled="submitting || !selected.length" @click="submit">추가</button>
      </div>
    </template>
  </BaseModal>
</template>
