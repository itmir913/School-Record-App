<script setup>
/**
 * 불러오는 중 표시. 화면·모달의 "불러오는 중"은 모두 이것을 쓴다(모양을 한 곳에서 정한다).
 * 테두리·배경 없이 스피너와 문구만 둔다 — 잠깐의 상태를 상자로 그리면 내용처럼 무게가 실려
 * 탭을 넘길 때마다 거슬린다(소유자 결정). 여백·높이는 놓이는 자리에서 클래스로 더한다.
 */
import {Loader2} from '@lucide/vue'

defineProps({
  text: {type: String, default: '불러오는 중...'},
})
</script>

<template>
  <div class="ui-loading" role="status">
    <Loader2 :size="20" class="animate-spin" aria-hidden="true"/>
    <span>{{ text }}</span>
  </div>
</template>
