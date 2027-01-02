<script setup>
import {ref, watch} from 'vue'
import {ArrowLeft, ArrowRight} from '@lucide/vue'

const props = defineProps({
  stepCount:    {type: Number,  required: true},
  currentStep:  {type: Number,  required: true},
  canGoNext:    {type: Boolean, required: true},
  isNavigating: {type: Boolean, required: true},
  /**
   * 읽기·저장·내보내기가 도는 중. '이전'·'다음'과 본문 조작을 막는다(#133). 도는 사이에 고른 값이 바뀌면
   * 결과가 화면에 적힌 것과 어긋나고, 단계를 옮기면 완료 안내가 사라진다. 완료 단계는 `step++`가 아니라 번호를 직접 넣는다.
   * fieldset은 drop·div 클릭·Teleport를 막지 못하므로 그런 곳은 따로 막는다.
   */
  busy:         {type: Boolean, default: false},
  showFooter:   {type: Boolean, default: true},
  // '이전'만 막는다. 본문은 계속 조작할 수 있어야 할 때 쓴다(검사가 도는 동안 등).
  canGoPrev:    {type: Boolean, default: true},
  nextLabel:    {type: String,  default: '다음'},
  // 첫 단계 번호. 가져오기는 안내 단계가 'Step 0'이라 0부터 센다. currentStep도 같은 기준이다.
  firstStep:    {type: Number,  default: 1},
})

const lastStep = () => props.firstStep + props.stepCount - 1

const emit = defineEmits(['prev', 'next'])
const bodyRef = ref(null)

watch(() => props.currentStep, () => {
  bodyRef.value?.scrollTo({top: 0, behavior: 'smooth'})
})
</script>

<template>
  <div class="flex-1 overflow-hidden flex flex-col">
    <div class="wizard-band flex items-center justify-end gap-2 px-10 py-3 border-b border-glass-edge shrink-0">
      <!-- 스텝 번호. 테두리는 항상 1px이고 색만 바뀐다(현재=파랑, 완료=체크, 예정=흐림). 테두리 색 클래스를 기본값과 함께 두면 Tailwind 출력 순서상 기본값이 이겨 현재 단계가 구분되지 않으므로 상태별로 하나만 붙인다.
           글자 크기 text-caption은 배지 예외다 — 32px 원 안의 한두 자리 숫자라 본문 크기면 원을 넘친다. -->
      <div
          v-for="n in Array.from({length: stepCount}, (_, i) => firstStep + i)"
          :key="n"
          class="flex items-center justify-center size-8 shrink-0 rounded-full border bg-surface text-caption font-semibold tabular-nums transition-colors duration-200"
          :class="currentStep === n ? 'border-blue text-blue-2' : currentStep > n ? 'border-line-2 text-ink' : 'border-line text-ink-5'"
          :aria-current="currentStep === n ? 'step' : undefined"
      >
        {{ currentStep > n ? '✓' : n }}
      </div>
    </div>

    <div class="page-body wizard-body" ref="bodyRef">
      <fieldset :disabled="busy" class="contents">
        <slot/>
      </fieldset>
    </div>

    <div v-if="showFooter" class="wizard-band flex items-center justify-between px-10 py-4 border-t border-glass-edge shrink-0">
      <button type="button" class="btn-secondary" :disabled="busy || !canGoPrev || currentStep === firstStep" @click="emit('prev')">
        <ArrowLeft :size="16"/>
        이전
      </button>
      <!-- 오른쪽 자리는 늘 '앞으로 가는' 단추다. 실행 단계(내보내기·검색·적용 등)는 그 자리에
           실행 단추를 #action 슬롯으로 넣는다 — 본문에 실행 단추를 두고 여기를 꺼진 '다음'으로
           남기거나 비워 두지 않는다. 슬롯이 없으면 기본은 '다음'이다. -->
      <slot name="action">
        <button
            v-if="currentStep < lastStep()"
            class="btn-primary"
            :disabled="busy || !canGoNext || isNavigating"
            @click="emit('next')"
        >
          {{ isNavigating ? '불러오는 중…' : nextLabel }}
          <ArrowRight :size="16"/>
        </button>
      </slot>
    </div>
  </div>
</template>

<style scoped>
/* 스텝 띠·하단 바는 상주하는 띠라 섹션 머리(.page-hdr)와 같은 유리 계열이다. */
.wizard-band {
  background-color: var(--c-glass-soft);
  backdrop-filter: var(--c-glass-blur);
  -webkit-backdrop-filter: var(--c-glass-blur);
}
</style>
