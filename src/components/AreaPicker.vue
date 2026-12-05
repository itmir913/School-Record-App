<script setup>
/**
 * 기록 화면의 영역 선택 — 제목 표시줄에 놓인다.
 *
 * 폭이 모자라면 이름의 가운데를 줄인다(앞…끝). 이름의 구조는 보지 않는다 — 앞 절반은
 * 끝에서, 뒤 절반은 앞에서 줄여 말줄임이 가운데 한 곳에 모인다.
 * 실제 조작은 투명한 네이티브 select가 받으므로, 펼친 목록에는 전체 이름이 나온다.
 */
import {computed} from 'vue'
import {ChevronDown} from '@lucide/vue'
import {useAreaStore} from '../stores/area'
import {useProjectStore} from '../stores/project'
import {splitMiddle} from '../utils/areaLabel'

const areaStore = useAreaStore()
const project = useProjectStore()

const selectedName = computed(() =>
    areaStore.areas.find(a => a.id === areaStore.selectedAreaId)?.name ?? '')
const label = computed(() =>
    selectedName.value ? splitMiddle(selectedName.value) : {head: '영역(Area) 선택', tail: ''})

const model = computed({
  get: () => areaStore.selectedAreaId,
  // 되돌리기·오류 표시는 store와 기록 화면이 맡는다.
  // 처리기가 예외를 던지면 store가 선택을 되돌리고 다시 던진다 — 삼키지 않고 작업 화면 배너로 알린다.
  set: (id) => {
    areaStore.selectArea(id).catch((e) => { project.openWarnings.push('영역을 전환하지 못했습니다: ' + e) })
  },
})
</script>

<template>
  <!-- 높이는 공용 조작부 값(h-control = 40px)을 그대로 쓴다. 전에는 h-8(32px)로 낮춰 두어
       바로 아래 도구줄의 단추들과 8px 어긋나 보였다. 제목 표시줄 52px 안에 위아래 6px씩
       남기고 들어간다. -->
  <div
      class="relative inline-flex items-center gap-1 ui-input w-auto min-w-45 max-w-[clamp(220px,28vw,420px)] focus-within:outline-2 focus-within:outline-offset-1 focus-within:outline-blue/60"
      :class="areaStore.switching ? 'opacity-60 cursor-wait' : ''"
      :title="selectedName || '영역(Area) 선택'"
  >
    <span class="flex min-w-0 flex-1 items-center whitespace-pre" aria-hidden="true">
      <span class="min-w-0 truncate" :class="selectedName ? '' : 'text-ink-3'">{{ label.head }}</span>
      <!-- 뒤 절반은 앞쪽을 줄인다: 바깥은 rtl이라 넘치는 쪽이 앞이 되고(말줄임은 앞 절반에만 하나), 안쪽 bdi가 글자 순서를 지킨다. -->
      <span v-if="label.tail" class="min-w-0 overflow-hidden whitespace-pre [direction:rtl] text-left"><bdi dir="ltr">{{ label.tail }}</bdi></span>
    </span>
    <ChevronDown :size="16" class="shrink-0 text-ink-3" aria-hidden="true"/>
    <select
        v-model="model"
        aria-label="영역 선택"
        :disabled="areaStore.switching"
        class="absolute inset-0 w-full h-full opacity-0 cursor-pointer disabled:cursor-wait"
    >
      <option :value="null" disabled>영역(Area) 선택</option>
      <option v-for="area in areaStore.areas" :key="area.id" :value="area.id">{{ area.name }}</option>
    </select>
  </div>
</template>
