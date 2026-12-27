/**
 * 기록 화면을 시작 화면으로 떠날 때(뒤로 가기, 왼쪽 메뉴의 닫기 단추) 남은 저장을 **파일을 닫기 전에** 끝낸다.
 * RecordSection이 `onBeforeRouteLeave(leave)`로 건다. 훅 본문을 따로 둔 것은 테스트하기 위해서다.
 *
 * - 먼저 셀 입력을 막고(`beginLeave`) 저장을 기다린다. 기다리는 사이 친 글은 닫기 뒤에 저장이 나가 잃는다.
 * - 저장이 실패하면 한 번은 이동을 막고(`false`) 알리며, 입력 막기를 푼다.
 * - 두 번째는 통과시키고 잃는 내용이 있다는 것을 시작 화면(closeError)에 남긴다.
 * - 떠나기가 취소돼 작업 화면에 남으면 router의 afterEach가 입력 막기를 푼다.
 *
 * **`leave`는 오류를 던지지 않는다**(저장 실패는 false로 돌려준다). router의 afterEach가 replace의 결과를
 * 잡지 않는 근거다.
 *
 * "두 번째는 통과" 표시는 종료 경고(closeWarned)와 **따로** 둔다 — 공유하면 떠나기를 한 번 막힌 뒤의
 * 창 닫기(X)가 저장 시도 없이 통과한다. 푸는 곳은 새 입력과 경고 해제(`resetWarning`)뿐이다.
 * 통과한 직후에 풀면 같은 떠나기에서 다시 도는 훅이 또 막아, 닫힌 파일로 작업 화면에 남을 수 있다.
 *
 * @param {object} deps
 * @param {() => Promise<void>} deps.flush 대기·진행 중인 셀 저장을 모두 끝낸다. 실패하면 던진다.
 * @param {{beginLeave: Function, endLeave: Function, appendCloseError: Function}} deps.project
 * @param {(message: string) => void} deps.showError 기록 화면의 오류 배너에 띄운다.
 */
export function createLeaveGuard({flush, project, showError}) {
  let warned = false

  async function leave() {
    project.beginLeave()
    try {
      await flush()
      return true
    } catch (e) {
      if (warned) {
        project.appendCloseError(`화면을 떠나기 전 저장하지 못한 내용이 있습니다: ${String(e)}`)
        return true
      }
      warned = true
      showError(
          `미저장 내용을 저장하지 못했습니다: ${String(e)}\n` +
          '내용을 다른 곳에 복사해 두세요. 다시 나가면 저장하지 않고 파일을 닫습니다.'
      )
      project.endLeave()
      return false
    }
  }

  function resetWarning() {
    warned = false
  }

  return {leave, resetWarning}
}
