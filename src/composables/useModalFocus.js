import { onMounted, onUnmounted, nextTick } from 'vue'

const FOCUSABLE = 'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'

// 모달이 열리면 포커스를 모달 안으로 옮기고, Tab이 모달 밖으로 빠지지 않게 가두고,
// 닫히면 연 요소로 되돌린다.
export function useModalFocus(containerRef) {
  let opener = null

  function onKeydown(e) {
    if (e.key !== 'Tab') return
    const el = containerRef.value
    if (!el) return
    const items = [...el.querySelectorAll(FOCUSABLE)].filter((n) => n.offsetParent !== null)
    if (items.length === 0) { e.preventDefault(); el.focus(); return }
    const first = items[0]
    const last = items[items.length - 1]
    const active = document.activeElement
    if (e.shiftKey && (active === first || !el.contains(active))) { e.preventDefault(); last.focus() }
    else if (!e.shiftKey && (active === last || !el.contains(active))) { e.preventDefault(); first.focus() }
  }

  onMounted(async () => {
    opener = document.activeElement
    document.addEventListener('keydown', onKeydown)
    await nextTick()
    const el = containerRef.value
    if (!el) return
    const target = el.querySelector('[autofocus], input, textarea, select, button:not(.modal-close), [tabindex]:not([tabindex="-1"])')
    ;(target ?? el).focus()
  })
  onUnmounted(() => {
    document.removeEventListener('keydown', onKeydown)
    if (opener && typeof opener.focus === 'function' && document.contains(opener)) opener.focus()
  })
}
