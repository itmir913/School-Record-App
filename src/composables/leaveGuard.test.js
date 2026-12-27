import {describe, it, expect, vi, beforeEach} from 'vitest'
import {setActivePinia, createPinia} from 'pinia'
import {computed} from 'vue'

// 기록 화면을 떠날 때의 저장(docs/plans/same-file-lock.md §3 "저장 중이던 셀").
const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({invoke: (...args) => invokeMock(...args)}))

const {createLeaveGuard} = await import('./leaveGuard')
const {useProjectStore} = await import('../stores/project')

function deferred() {
  let resolve, reject
  const promise = new Promise((res, rej) => { resolve = res; reject = rej })
  return {promise, resolve, reject}
}

function setup(flush) {
  const project = useProjectStore()
  project.setProject('C:/a.db')
  project.markReady()
  // RecordSection의 셀 입력 막기와 같은 조건
  const cellsLocked = computed(() => !project.ready || project.leaving)
  const shown = []
  const guard = createLeaveGuard({flush, project, showError: (m) => shown.push(m)})
  return {project, cellsLocked, shown, guard}
}

describe('기록 화면 떠나기 훅', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
  })

  it('저장을 기다리는 동안 셀 입력을 막고, 저장이 끝나야 통과한다', async () => {
    const save = deferred()
    const {cellsLocked, guard} = setup(() => save.promise)
    expect(cellsLocked.value).toBe(false)

    let passed
    const pending = guard.leave().then(r => { passed = r })
    await Promise.resolve()
    expect(cellsLocked.value).toBe(true) // 기다리는 동안 친 글은 닫기 뒤에 저장돼 잃는다
    expect(passed).toBeUndefined() // 저장 전에는 이동(→ 닫기)이 진행되지 않는다

    save.resolve()
    await pending
    expect(passed).toBe(true)
  })

  it('저장이 실패하면 첫 이동을 막고 알리며 입력 막기를 푼다', async () => {
    const {project, cellsLocked, shown, guard} = setup(() => Promise.reject(new Error('디스크 가득')))

    await expect(guard.leave()).resolves.toBe(false) // 던지지 않는다
    expect(shown[0]).toContain('디스크 가득')
    expect(cellsLocked.value).toBe(false)
    expect(project.closeError).toBe('')
  })

  it('두 번째 시도는 통과시키고 잃는 내용을 시작 화면에 남긴다', async () => {
    const {project, guard} = setup(() => Promise.reject(new Error('디스크 가득')))
    await guard.leave()

    await expect(guard.leave()).resolves.toBe(true)
    expect(project.closeError).toContain('디스크 가득')
  })

  it('새 입력 뒤에는 다시 한 번 막는다', async () => {
    const {guard} = setup(() => Promise.reject(new Error('실패')))
    await guard.leave()
    guard.resetWarning() // 새 입력(onCellInput)·경고 해제

    await expect(guard.leave()).resolves.toBe(false)
  })
})
