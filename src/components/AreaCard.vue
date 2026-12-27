<script setup>
import {computed} from 'vue'
import {Users} from '@lucide/vue'

const props = defineProps({
  area: {type: Object, required: true},
})

const emit = defineEmits(['edit', 'assign-students'])

const CHIP_MAX = 4

const visibleActivities = computed(() =>
    props.area.activities.slice(0, CHIP_MAX)
)

const hiddenCount = computed(() =>
    Math.max(0, props.area.activities.length - CHIP_MAX)
)
</script>

<template>
  <div class="card hue-card hue-area relative flex flex-col gap-3 group">
    <div class="flex flex-col gap-2 flex-1">
      <!-- 행간만큼 글자가 내려앉는다 — 당겨 글자 위 여백을 카드 여백(p-6)과 맞춘다(실측, 한글 기준) -->
      <h3 class="text-lg font-semibold text-ink m-0 leading-snug -mt-[3.5px] wrap-name">
        <button type="button" class="text-left cursor-pointer bg-transparent border-0 p-0 after:absolute after:inset-0 after:rounded-card after:content-[''] focus-visible:outline-none focus-visible:after:outline-2 focus-visible:after:outline-blue focus-visible:after:outline-offset-2" @click="emit('edit', area)">{{ area.name }}</button>
      </h3>
      <!-- badge: byte 제한 뱃지(정보라 중성) -->
      <span class="badge self-start tabular-nums">
        최대 {{ area.byte_limit.toLocaleString() }} Bytes
      </span>
      <!-- 배경 1px 블록은 소수 배율(125% 등)에서 칸 사이에 걸치면 두 줄로 번진다. 테두리는 장치 픽셀에 맞춰 그려져 아래 구분선과 굵기가 같다. -->
      <div class="border-t border-line"></div>
      <div v-if="area.activities.length > 0" class="flex flex-wrap gap-1.5">
        <!-- badge: 활동 칩 -->
        <span
          v-for="act in visibleActivities"
          :key="act.id"
          class="badge hue-activity hue-chip"
          :title="act.name"
        >{{ act.name }}</span>
        <!-- badge: 숨겨진 활동 수 칩 -->
        <span
          v-if="hiddenCount > 0"
          class="badge text-ink-4 tabular-nums"
        >+{{ hiddenCount }}개 더</span>
      </div>
      <p v-else class="text-base text-ink-5 m-0">등록된 활동 없음</p>
    </div>

    <div class="flex items-center justify-between pt-3 border-t border-line">
      <button
        type="button"
        class="relative z-10 btn-action"
        @click="emit('assign-students', area)"
      >
        <Users :size="16" class="text-hue-student" aria-hidden="true"/>
        학생 배정
      </button>
      <!-- self-end + leading-none: 단추 높이 가운데가 아니라 아래에 붙여, 카드 오른쪽·아래 여백을 같게 한다. -->
      <span class="self-end leading-none text-base text-transparent transition-colors duration-150 group-hover:text-ink-5">편집</span>
    </div>
  </div>
</template>
