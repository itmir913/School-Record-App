<script setup>
import { Sparkles } from '@lucide/vue'
import ReleaseNoteList from './ReleaseNoteList.vue'
import { useEscapeKey } from '../composables/useEscapeKey.js'
import { useModalFocus } from '../composables/useModalFocus.js'
import { ref as vueRef } from 'vue'

defineProps({
  notes: { type: Array, required: true },
})

const emit = defineEmits(['close'])

useEscapeKey(() => emit('close'))

const dialogRef = vueRef(null)
useModalFocus(dialogRef)
</script>

<template>
  <div class="modal-overlay">
    <div class="modal-container max-w-[580px]" ref="dialogRef" role="dialog" aria-modal="true" aria-labelledby="releasenotesmodal-title" tabindex="-1">

      <div class="modal-hdr justify-start gap-4">
        <div class="flex items-center justify-center size-10 bg-glass-hover text-ink-3 rounded-btn shrink-0">
          <Sparkles :size="20" />
        </div>
        <div>
          <h2 id="releasenotesmodal-title" class="modal-title">업데이트 완료</h2>
          <p class="text-base text-ink-4 m-0">새로운 버전으로 정상 적용되었습니다.</p>
        </div>
      </div>

      <div v-if="notes.length" class="notes-body max-h-[40vh] overflow-y-auto px-6 py-5">
        <ReleaseNoteList :notes="notes"/>
      </div>

      <div v-else class="text-base text-ink-4 text-center px-6 py-8">
        이 버전의 릴리즈 노트가 없습니다.
      </div>

      <div class="modal-ftr justify-end">
        <button type="button" class="btn-primary" @click="emit('close')">확인</button>
      </div>
    </div>
  </div>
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
