<script setup>
import {computed} from 'vue'
import {NEIS_EXCEL_FORMS} from '../data/neisExcelForms'

// 나이스 양식 이름과 다운로드 경로 목록. 양식 정의(neisExcelForms.ts) 하나에서 그리므로,
// 다른 화면에 목록을 둘 때도 이 컴포넌트를 쓴다(보통은 NeisFileCard 안에서).
const props = defineProps({
  /** 그 화면이 알아보는 판별 범위('recordImport' | 'studentRoster')들. 하나라도 들면 보인다. */
  screens: {type: Array, required: true},
})

const forms = computed(() => NEIS_EXCEL_FORMS.filter(f => props.screens.some(s => f.detectableIn.includes(s))))
</script>

<template>
  <!-- grid-duo-card는 간격 16px(gap-4)을 전제로 2열 폭을 잡는다. 더 넓히면 1열로 내려간다. -->
  <ul class="list-disc list-outside p-0 m-0 grid gap-x-4 gap-y-3 grid-duo-card break-keep">
    <li v-for="f in forms" :key="f.id" class="ml-5 text-base text-ink-2">
      <span class="font-medium">{{ f.displayName }}</span>
      <span class="block text-ink-4">{{ f.neisMenuPath.join(' → ') }}</span>
    </li>
  </ul>
</template>
