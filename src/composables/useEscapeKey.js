import { onMounted, onUnmounted } from 'vue'

/**
 * Esc이면 앱이 처리한 키로 표시하고 true를 돌려준다.
 *
 * preventDefault를 빠뜨리면 macOS는 처리되지 않은 Esc로 보고 창의 전체화면을 끝낸다
 * (팝업이 닫히면서 전체화면도 꺼진다는 제보). 그래서 Esc 판정은 이 함수로만 한다.
 * 템플릿에서는 `@keydown.esc.prevent`를 쓴다. 둘 다 ui-rules.test.js가 검사한다.
 */
export function takeEscape(e) {
  if (e.key !== 'Escape') return false
  e.preventDefault()
  return true
}

export function useEscapeKey(callback) {
  function handler(e) {
    if (!takeEscape(e)) return
    e.stopImmediatePropagation()
    callback()
  }
  onMounted(() => window.addEventListener('keydown', handler))
  onUnmounted(() => window.removeEventListener('keydown', handler))
}
