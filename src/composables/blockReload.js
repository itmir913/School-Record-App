/**
 * 새로 고침을 막는다(#133 E2). 새로 고치면 디바운스 대기 중인 셀 글이 안내 없이 사라진다.
 * `beforeunload`는 쓰지 않는다 — 창 닫기 가드와 겹친다.
 *
 * - F5(보조키 무관)·Ctrl/⌘+R·브라우저 새로 고침 키는 언제나 막는다.
 * - 우클릭 메뉴(새로 고침 항목이 있다)는 `blockContextMenu`일 때(배포 빌드) 막는다. 입력칸과,
 *   선택한 글 위에서 누른 경우는 복사·붙여넣기를 위해 남긴다.
 */
export function installReloadBlock(target, {blockContextMenu}) {
  target.addEventListener('keydown', onKeydown, true)
  if (blockContextMenu) target.addEventListener('contextmenu', onContextMenu, true)
}

export function isReloadKey(e) {
  // 스캔 코드 없이 보내는 입력(일부 원격·매크로 도구)은 code가 비어 있어 key도 본다.
  if (e.code === 'F5' || e.key === 'F5' || e.key === 'BrowserRefresh') return true
  return (e.ctrlKey || e.metaKey) && (e.code === 'KeyR' || e.key?.toLowerCase() === 'r')
}

function onKeydown(e) {
  if (isReloadKey(e)) e.preventDefault()
}

export function onContextMenu(e) {
  if (e.target?.closest?.('input, textarea, [contenteditable="true"]')) return
  if (isOnSelection(e)) return
  e.preventDefault()
}

function isOnSelection(e) {
  const selection = e.view?.getSelection?.()
  if (!selection || selection.isCollapsed) return false
  for (let i = 0; i < selection.rangeCount; i++) {
    for (const r of selection.getRangeAt(i).getClientRects()) {
      if (e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom) return true
    }
  }
  return false
}
