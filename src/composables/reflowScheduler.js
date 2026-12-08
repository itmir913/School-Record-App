/**
 * 셀 높이 재계산의 일정만 맡는 순수 로직(DOM·Vue 없음). 측정 함수(run)와 nextTick을 주입받는다.
 *
 * - mark(): 계기가 바뀌었다. 같은 동기 구간에 여러 번 와도 1회만 실행한다.
 * - request(): 계기 값 변화 없이 명시적으로 다시 잰다. 그 실행이 끝나면 resolve.
 * - settled(): nextTick으로 대기 중인 pre watcher(→ mark)를 먼저 돌린 뒤, 진행 중·예약이
 *   없어질 때까지 기다린다. 폭 관찰의 안정 대기 타이머는 기다리지 않는다 — 기다리면 창을
 *   끄는 동안 영역 전환이 묶인다.
 * - dispose(): 이후 호출은 모두 즉시 끝난다(언마운트 뒤 매달리는 promise 금지).
 *
 * 실행 순서는 "await nextTick() → dirty 해제 → run()". mark()는 flush 도중(pre watcher 안)에
 * 불리므로 nextTick 뒤에 재야 렌더가 끝난 DOM을 잰다.
 */
export function createReflowScheduler({run, nextTick}) {
  let dirty = false
  let running = null // 진행 중인 루프의 promise
  let disposed = false

  async function loop() {
    while (dirty && !disposed) {
      await nextTick()
      if (disposed) break
      // nextTick 뒤에 해제해야 그 사이(같은 동기 구간·같은 flush)의 mark가 이번 실행에 합쳐진다.
      dirty = false
      run()
    }
  }

  function kick() {
    if (!running) {
      running = loop().finally(() => { running = null })
    }
    return running
  }

  return {
    mark() {
      if (disposed) return
      dirty = true
      kick()
    },
    request() {
      if (disposed) return Promise.resolve()
      dirty = true
      return kick()
    },
    async settled() {
      if (disposed) return
      await nextTick()
      while (running && !disposed) await running
    },
    dispose() {
      disposed = true
      dirty = false
    },
  }
}
