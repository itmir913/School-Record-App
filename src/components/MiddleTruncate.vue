<script setup>
/** 폭이 모자라면 글의 가운데를 줄인다(앞…끝). 전체 글은 부모가 title로 알린다. */
import {computed} from 'vue'
import {splitMiddle} from '../utils/areaLabel'

const props = defineProps({text: {type: String, required: true}})
const parts = computed(() => splitMiddle(props.text))
</script>

<template>
  <span class="flex min-w-0 items-center whitespace-pre">
    <span class="min-w-0 truncate">{{ parts.head }}</span>
    <!-- 뒤 절반은 앞쪽을 줄인다: 바깥은 rtl이라 넘치는 쪽이 앞이 되고(말줄임은 앞 절반에만 하나), 안쪽 bdi가 글자 순서를 지킨다. -->
    <span v-if="parts.tail" class="min-w-0 overflow-hidden whitespace-pre [direction:rtl] text-left"><bdi dir="ltr">{{ parts.tail }}</bdi></span>
  </span>
</template>
