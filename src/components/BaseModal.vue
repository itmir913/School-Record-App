<script setup>
import { useSlots, ref, useId } from 'vue'
import { useModalFocus } from '../composables/useModalFocus.js'
import { X } from '@lucide/vue'
import { useEscapeKey } from '../composables/useEscapeKey.js'

defineProps({
  title:     { type: String, required: true },
  maxWidth:  { type: String, default: '640px' },
  /* 비워 두면 .modal-container의 상한(min(95vh, calc(100vh - 3rem)))을 쓴다.
     모달마다 다른 값을 주지 말 것 — 80·85·88vh가 섞여 있던 것을 한 값으로 모았다. */
  maxHeight: { type: String, default: null },
  height:    { type: String, default: null },
  label:     { type: String, default: null },
})

const emit = defineEmits(['close'])
const slots = useSlots()

useEscapeKey(() => emit('close'))
const dialogRef = ref(null)
const titleId = useId()
useModalFocus(dialogRef)
</script>

<template>
  <Teleport to="body">
    <Transition name="modal">
      <div class="modal-overlay">
        <div ref="dialogRef" class="modal-container" role="dialog" aria-modal="true" :aria-labelledby="titleId" tabindex="-1" :style="{ maxWidth, maxHeight: maxHeight ?? undefined, height: height ?? undefined }">
          <div class="modal-hdr" :class="{ 'modal-hdr--top': label }">
            <div v-if="label" class="flex flex-col gap-0.5">
              <span class="text-base font-medium text-ink-3">{{ label }}</span>
              <h2 :id="titleId" class="modal-title">{{ title }}</h2>
            </div>
            <h2 v-else :id="titleId" class="modal-title">{{ title }}</h2>
            <button type="button" class="modal-close" aria-label="닫기" title="닫기" @click="emit('close')">
              <X :size="18" />
            </button>
          </div>

          <slot />

          <div v-if="slots.footer" class="modal-ftr">
            <slot name="footer" />
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
