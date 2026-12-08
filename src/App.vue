<script setup>
import { onMounted } from 'vue'
import { useUpdateStore } from './stores/updateStore.js'

const update = useUpdateStore()

onMounted(() => {
  // 켤 때마다 조용히 업데이트를 확인한다. 새 버전이 있을 때만 배지로 보인다(updateStore 설명).
  update.checkSilently()

  const loader = document.getElementById('app-loading')
  if (!loader) return
  loader.classList.add('fade-out')
  setTimeout(() => loader.remove(), 300)
})
</script>

<template>
  <RouterView v-slot="{ Component }">
    <Transition name="page-fade" mode="out-in">
      <component :is="Component" />
    </Transition>
  </RouterView>
</template>

<style>
.page-fade-enter-active {
  transition: opacity 0.3s cubic-bezier(0.4, 0, 0.2, 1) 0.1s;
}
.page-fade-leave-active {
  transition: opacity 0.25s cubic-bezier(0.4, 0, 0.2, 1);
}
.page-fade-enter-from,
.page-fade-leave-to {
  opacity: 0;
}
</style>
