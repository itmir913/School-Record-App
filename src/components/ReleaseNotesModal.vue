<script setup>
import { Sparkles } from '@lucide/vue'
import BaseModal from './BaseModal.vue'
import ReleaseNoteList from './ReleaseNoteList.vue'

// 오버레이·머리·바닥·ESC·포커스 가둠은 BaseModal이 맡는다.
defineProps({
  notes: { type: Array, required: true },
})

const emit = defineEmits(['close'])
</script>

<template>
  <BaseModal
      title="업데이트 완료"
      description="새로운 버전으로 정상 적용되었습니다."
      max-width="580px"
      @close="emit('close')"
  >
    <template #icon><Sparkles :size="20"/></template>

    <div v-if="notes.length" class="notes-body max-h-[40vh] overflow-y-auto px-6 py-5">
      <ReleaseNoteList :notes="notes"/>
    </div>

    <div v-else class="text-base text-ink-4 text-center px-6 py-8">
      이 버전의 릴리즈 노트가 없습니다.
    </div>

    <template #footer>
      <div class="flex justify-end w-full">
        <button type="button" class="btn-primary" @click="emit('close')">확인</button>
      </div>
    </template>
  </BaseModal>
</template>

<style scoped>
.notes-body { scrollbar-gutter: stable; }
.notes-body::-webkit-scrollbar { width: 4px; }
.notes-body::-webkit-scrollbar-track { background: transparent; }
.notes-body::-webkit-scrollbar-thumb {
  background: var(--c-line-2);
  border-radius: var(--radius-chip);
}
</style>
