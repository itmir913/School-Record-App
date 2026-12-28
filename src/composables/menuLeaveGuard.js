/**
 * 왼쪽 메뉴·화면 안 링크로 기록 화면을 떠날 때 남은 저장을 먼저 끝낸다. 라우트가 바뀌지 않아
 * `leaveGuard`(시작 화면으로 떠나기)는 돌지 않는다.
 *
 * - `true`를 돌려주면 입력은 **막힌 채**다. 부른 쪽이 화면을 바꾼 **같은 틱**에 `project.endLeave()`를 부른다.
 * - 저장이 실패하면 한 번 막고 알린다. 다시 누르면 통과시키고, 남는 실패는 언마운트 처리가 `pendingSaveError`에 담는다.
 * - 이미 떠나는 중(닫기 ✕ 포함)이면 `false`로 무시한다.
 * - "한 번 막았음"은 `leaveGuard`·종료 경고와 따로 둔다.
 */
export function createMenuLeaveGuard({flush, project, showError}) {
  let warned = false
  let running = false

  async function leave() {
    if (running || project.leaving) return false
    running = true
    project.beginLeave()
    try {
      await flush()
      return true
    } catch (e) {
      if (warned) return true
      warned = true
      showError(
          `미저장 내용을 저장하지 못했습니다: ${String(e)}\n` +
          '내용을 다른 곳에 복사해 두세요. 다시 누르면 저장하지 않고 화면을 옮깁니다.'
      )
      project.endLeave()
      return false
    } finally {
      running = false
    }
  }

  return {
    leave,
    resetWarning() { warned = false },
    get running() { return running },
  }
}
