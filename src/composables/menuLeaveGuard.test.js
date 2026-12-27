import {describe, expect, it, vi} from 'vitest'
import {createMenuLeaveGuard} from './menuLeaveGuard.js'

function fakeProject() {
  const p = {leaving: false}
  p.beginLeave = () => { p.leaving = true }
  p.endLeave = () => { p.leaving = false }
  return p
}

describe('createMenuLeaveGuard', () => {
  it('저장에 성공하면 입력을 막은 채 true를 돌려준다(부른 쪽이 화면을 바꾸며 푼다)', async () => {
    const project = fakeProject()
    const guard = createMenuLeaveGuard({flush: async () => {}, project, showError: vi.fn()})
    expect(await guard.leave()).toBe(true)
    expect(project.leaving).toBe(true)
  })

  it('실패하면 한 번 막고 입력을 풀며, 두 번째는 통과시킨다', async () => {
    const project = fakeProject()
    const showError = vi.fn()
    const guard = createMenuLeaveGuard({flush: async () => { throw 'x' }, project, showError})
    expect(await guard.leave()).toBe(false)
    expect(project.leaving).toBe(false)
    expect(showError).toHaveBeenCalledOnce()
    expect(await guard.leave()).toBe(true)
  })

  it('새 입력 뒤(resetWarning)에는 다시 한 번 막는다', async () => {
    const guard = createMenuLeaveGuard({flush: async () => { throw 'x' }, project: fakeProject(), showError: vi.fn()})
    await guard.leave()
    guard.resetWarning()
    expect(await guard.leave()).toBe(false)
  })

  it('저장을 기다리는 사이 또 부르거나, 닫기가 진행 중이면 무시한다', async () => {
    const project = fakeProject()
    let release
    const flush = vi.fn(() => new Promise(r => { release = r }))
    const guard = createMenuLeaveGuard({flush, project, showError: vi.fn()})
    const first = guard.leave()
    expect(guard.running).toBe(true)
    expect(await guard.leave()).toBe(false)
    release()
    expect(await first).toBe(true)
    expect(await guard.leave()).toBe(false) // leaving이 아직 켜져 있다
    expect(flush).toHaveBeenCalledOnce()
  })
})
