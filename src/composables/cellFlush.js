/**
 * 디바운스 대기·실패·진행 중인 셀 저장을 모두 끝낸다(기록 화면). 화면 표시는 `onSettled`가 맡는다.
 *
 * - 한 칸이 실패해도 나머지 결과를 다 받는다. 실패한 칸은 **그 내용이 아직 지금 글일 때만** 실패 목록에 남긴다
 *   (그 사이 새 글이 저장됐는데 옛 글을 남기면 재시도가 새 글을 덮는다). 그리드에 없는 칸은 비교할 수 없으므로 남긴다.
 * - 맡은 타이머 키는 결과가 모두 나온 뒤에 뺀다. 창 닫기 가드가 진행 중인 칸을 봐야 한다.
 * - 실패가 있으면 첫 오류를 던진다.
 *
 * @param {object} deps
 * @param {Map<string, any>} deps.debounceTimers
 * @param {Map<string, string>} deps.failedSaves
 * @param {Map<string, Promise>} deps.inFlightSaves
 * @param {Map<string, string>} deps.cellContent
 * @param {(key: string, content: string) => Promise<void>} deps.save
 * @param {(saved: string[], failed: string[]) => void} [deps.onSettled]
 */
export async function flushCells({debounceTimers, failedSaves, inFlightSaves, cellContent, save, onSettled}) {
  // 1) 대기 중인 타이머를 **먼저** 끈다. 키는 남기므로 아래에서 대상에 들어간다.
  //    나중에 끄면 기다리는 동안 타이머가 발동해 그 셀이 대상에서 빠진다.
  for (const timerId of debounceTimers.values()) clearTimeout(timerId)

  // 2) 진행 중인 저장이 **하나도 없을 때까지** 기다린다. 타이머는 위에서 껐으므로 새 저장이 무한히 생기지 않는다.
  while (inFlightSaves.size > 0) {
    await Promise.allSettled([...inFlightSaves.values()])
  }

  // 3) 실패분을 먼저 넣고 대기분으로 덮어써, 더 나중에 친 내용이 이기게 한다.
  //    기다리는 사이 새로 친 셀의 타이머도 여기서 끈다(발동해 같은 내용을 두 번 저장하지 않게).
  //    이번에 맡은 항목을 따로 적어 둔다. 끝에서 통째로 비우면, 저장을 기다리는 사이 새로 친 셀까지
  //    대기 목록에서 빠져 창 닫기 가드가 그 셀을 보지 못했다(2026-12-27 감사).
  const handledTimers = new Map(debounceTimers)
  const handledFailed = new Map(failedSaves)
  for (const timerId of handledTimers.values()) clearTimeout(timerId)
  const targets = new Map(failedSaves)
  for (const key of handledTimers.keys()) {
    if (cellContent.has(key)) targets.set(key, cellContent.get(key))
  }

  const entries = [...targets]
  const results = await Promise.allSettled(entries.map(async ([key, content]) => save(key, content)))

  // 이번에 맡은 항목만 지운다. 그 뒤 같은 셀에 새 입력(새 타이머)·새 실패가 생겼으면 그대로 둔다.
  for (const [key, timerId] of handledTimers) if (debounceTimers.get(key) === timerId) debounceTimers.delete(key)
  for (const [key, content] of handledFailed) if (failedSaves.get(key) === content) failedSaves.delete(key)

  const saved = []
  const failed = []
  let firstError
  results.forEach((r, i) => {
    const [key, content] = entries[i]
    if (r.status === 'fulfilled') {
      saved.push(key)
      return
    }
    firstError ??= r.reason
    if (!cellContent.has(key) || cellContent.get(key) === content) {
      failedSaves.set(key, content)
      failed.push(key)
    }
  })
  onSettled?.(saved, failed)
  // 실패한 칸의 글이 이미 새 글로 바뀌었어도, 이번 flush는 실패로 알린다(새 글은 자기 저장이 맡는다).
  if (firstError !== undefined) throw firstError
}
