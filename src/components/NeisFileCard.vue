<script setup>
import NeisFormList from './NeisFormList.vue'

// "나이스에서 다운로드 받은 엑셀" 안내 카드(가져오기 Step 0, 빠른 시작 Step 1).
// 틀과 양식 목록은 여기 하나로 두고, 화면마다 다른 설명 문장만 슬롯으로 받는다.
defineProps({
  /** 그 화면이 알아보는 판별 범위. 화면의 판별 함수가 쓰는 것과 같은 값을 넘긴다. */
  screens: {type: Array, required: true},
})
</script>

<template>
  <div class="border border-line rounded-card p-5 cursor-default break-keep">
    <div class="flex items-center gap-3 mb-3">
      <!-- badge: 파일 형식 뱃지 --><span class="badge">나이스</span>
      <span class="text-base font-semibold text-ink">나이스에서 다운로드 받은 엑셀</span>
    </div>
    <p class="text-base text-ink-5 m-0 mb-4 leading-relaxed"><slot/></p>
    <NeisFormList :screens="screens"/>
  </div>
</template>
