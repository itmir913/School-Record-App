<script setup>
import {computed} from 'vue'
import {Users} from '@lucide/vue'

const props = defineProps({
  activity: {type: Object, required: true},
})

const emit = defineEmits(['edit', 'view-records'])

const areaBadgeText = computed(() => {
  const count = props.activity.areas.length
  if (count === 0) return '미배정'
  if (count === 1) return props.activity.areas[0].name
  return '여러 영역'
})

const areaBadgeClass = computed(() => {
  const count = props.activity.areas.length
  if (count === 0) return 'badge--amber'
  if (count > 1) return 'badge--red'
  return 'hue-area hue-chip'
})

const recordCountText = computed(() => {
  const n = props.activity.record_count ?? 0
  if (n === 0) return '기록된 학생 없음'
  return `학생 기록 ${n}명`
})

const recordCountEmpty = computed(() => (props.activity.record_count ?? 0) === 0)
</script>

<template>
  <div class="card hue-card hue-activity relative flex flex-col gap-3 group">
    <div class="flex flex-col gap-2 flex-1">
      <!-- badge: 영역 배정 상태 뱃지 -->
      <span
        class="badge self-start"
        :class="areaBadgeClass"
        :title="areaBadgeText"
      >{{ areaBadgeText }}</span>
      <h3 class="text-lg font-semibold text-ink m-0 leading-snug wrap-name">
        <button type="button" class="text-left cursor-pointer bg-transparent border-0 p-0 after:absolute after:inset-0 after:rounded-card after:content-[''] focus-visible:outline-none focus-visible:after:outline-2 focus-visible:after:outline-blue focus-visible:after:outline-offset-2" @click="emit('edit', activity)">{{ activity.name }}</button>
      </h3>
    </div>
    <div class="flex items-center justify-between pt-3 border-t border-line">
      <button
        type="button"
        class="relative z-10 btn-secondary tabular-nums"
        :class="recordCountEmpty ? 'text-ink-5 cursor-default' : 'hue-record hue-chip'"
        :disabled="recordCountEmpty"
        @click="emit('view-records', activity)"
      >
        <Users :size="16"/>
        {{ recordCountText }}
      </button>
      <!-- self-end + leading-none: 단추 높이 가운데가 아니라 아래에 붙여, 카드 오른쪽·아래 여백을 같게 한다. -->
      <span class="self-end leading-none text-base text-transparent transition-colors duration-150 group-hover:text-ink-5">편집</span>
    </div>
  </div>
</template>
