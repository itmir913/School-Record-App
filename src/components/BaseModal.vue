<script setup>
/**
 * 모달의 유일한 틀. 겉(오버레이·상자·머리·바닥)과 동작(ESC·포커스 가둠)을 여기 모은다.
 *
 * **모달은 전부 이 컴포넌트를 쓴다.** 예전에는 넷(히스토리·업데이트·비밀번호·릴리스 노트)이
 * 같은 마크업을 손으로 그려, 높이 상한이 80·85·88·95vh로 갈리고 머리 모양도 조금씩 달랐다.
 * 새 모달을 만들 때 이 파일을 복사하지 말고 슬롯·프로프로 모자란 것을 여기 더할 것.
 */
import { useSlots, ref, useId } from 'vue'
import { useModalFocus } from '../composables/useModalFocus.js'
import { X } from '@lucide/vue'
import { useEscapeKey } from '../composables/useEscapeKey.js'

const props = defineProps({
  /** 머리의 제목. 글자만으로 안 되는 제목은 #title 슬롯을 쓴다. */
  title:     { type: String, default: '' },
  /** 제목 아래 한 줄 설명. */
  description: { type: String, default: '' },
  /** 제목 위 작은 라벨(무엇에 대한 모달인지). */
  label:     { type: String, default: null },
  maxWidth:  { type: String, default: '640px' },
  /** 고정 폭. 주면 maxWidth가 상한으로 함께 걸린다. */
  width:     { type: String, default: null },
  /* 비워 두면 .modal-container의 상한(min(95vh, calc(100vh - 3rem)))을 쓴다.
     모달마다 다른 값을 주지 말 것 — 80·85·88vh가 섞여 있던 것을 한 값으로 모았다. */
  maxHeight: { type: String, default: null },
  /** 높이 고정. 목록이 비동기로 차는 동안 모달이 출렁이는 것을 막을 때, 일괄 추가 모달처럼 화면을 꽉 채울 때 쓴다(상한은 그대로 걸린다). */
  height:    { type: String, default: null },
  /** 오버레이에 더할 클래스. 모달 위에 뜨는 모달의 겹침 순서(z-index)에 쓴다. */
  overlayClass: { type: String, default: '' },
  /** 머리의 닫기(X). 바닥 단추로만 닫아야 하는 모달은 끈다. */
  showClose: { type: Boolean, default: true },
  /**
   * 저장·적용처럼 끊으면 안 되는 작업 중. ESC와 머리의 닫기(X)를 막는다. 바닥의 취소 단추는 부르는 쪽이 끈다.
   * 모달이 먼저 사라지면 Vue가 뒤늦은 emit을 버려, DB는 바뀌었는데 화면은 옛 값으로 남는다.
   */
  busy: { type: Boolean, default: false },
})

const emit = defineEmits(['close'])
const slots = useSlots()

useEscapeKey(() => {
  if (!props.busy) emit('close')
})
const dialogRef = ref(null)
const titleId = useId()
useModalFocus(dialogRef)
</script>

<template>
  <Teleport to="body">
    <Transition name="modal">
      <div class="modal-overlay" :class="overlayClass">
        <div
            ref="dialogRef"
            class="modal-container"
            role="dialog"
            aria-modal="true"
            :aria-labelledby="titleId"
            tabindex="-1"
            :style="{ width: width ?? undefined, maxWidth, maxHeight: maxHeight ?? undefined, height: height ?? undefined }"
        >
          <div class="modal-hdr" :class="[{ 'modal-hdr--top': label }, slots.icon ? 'justify-start gap-4' : '']">
            <!-- 아이콘 타일. 크기·면색을 여기서 정해 모달마다 다르게 그리지 않는다. -->
            <div v-if="slots.icon" class="flex items-center justify-center size-10 rounded-btn bg-glass-hover text-ink-3 shrink-0">
              <slot name="icon"/>
            </div>

            <div class="min-w-0 flex flex-col gap-0.5">
              <span v-if="label" class="text-base font-medium text-ink-3">{{ label }}</span>
              <h2 :id="titleId" class="modal-title"><slot name="title">{{ title }}</slot></h2>
              <p v-if="description" class="text-base text-ink-4 m-0">{{ description }}</p>
            </div>

            <button
                v-if="showClose"
                type="button"
                class="modal-close ml-auto"
                aria-label="닫기" title="닫기"
                :disabled="busy"
                @click="emit('close')"
            >
              <X :size="18"/>
            </button>
          </div>

          <slot/>

          <div v-if="slots.footer" class="modal-ftr">
            <slot name="footer"/>
          </div>
        </div>
      </div>
    </Transition>
  </Teleport>
</template>
