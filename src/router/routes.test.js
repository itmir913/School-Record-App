import { describe, it, expect, vi, beforeEach } from 'vitest'
import { setActivePinia, createPinia } from 'pinia'
import { createRouter, createMemoryHistory } from 'vue-router'

// 파일 닫기와 화면 이동(같은 파일 잠금, docs/plans/same-file-lock.md).
// 화면 컴포넌트는 가드만 보려고 빈 것으로 바꾼다.
const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args) => invokeMock(...args) }))
vi.mock('../views/HomeView.vue', () => ({ default: { render: () => null } }))
vi.mock('../views/WorkspaceView.vue', () => ({ default: { render: () => null } }))

const { routes, installGuards } = await import('./routes')
const { useProjectStore } = await import('../stores/project')
const { useRecordStore } = await import('../stores/record')

function deferred() {
  let resolve, reject
  const promise = new Promise((res, rej) => { resolve = res; reject = rej })
  return { promise, resolve, reject }
}

function makeRouter() {
  const router = createRouter({ history: createMemoryHistory(), routes })
  installGuards(router)
  return router
}

const closeCalls = () => invokeMock.mock.calls.filter(([cmd]) => cmd === 'close_project').length

/** 파일을 연 것처럼 만들고 작업 화면으로 간다. */
async function openToWorkspace(router) {
  await router.push('/')
  const project = useProjectStore()
  project.setProject('C:/a.db')
  project.markReady()
  await router.push('/workspace')
  expect(router.currentRoute.value.path).toBe('/workspace')
}

const settle = () => new Promise(r => setTimeout(r, 0))

describe('파일 닫기와 화면 이동', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
    invokeMock.mockResolvedValue(null)
  })

  it('시작 화면으로 가면 close_project를 정확히 한 번 부르고 화면 상태를 지운다', async () => {
    const router = makeRouter()
    await openToWorkspace(router)
    invokeMock.mockClear()

    await router.replace('/') // 왼쪽 메뉴의 닫기 단추
    expect(router.currentRoute.value.path).toBe('/')
    expect(closeCalls()).toBe(1)
    const project = useProjectStore()
    expect(project.isOpen).toBe(false)
    expect(project.ready).toBe(false)
    expect(project.filePath).toBe('')
  })

  it('처음 시작 화면에 들어와도(새로 고침) 조건 없이 닫는다', async () => {
    const router = makeRouter()
    await router.push('/')
    expect(closeCalls()).toBe(1)
  })

  it('닫기가 실패해도 시작 화면으로 가고, 오류는 closeError에 남는다', async () => {
    const router = makeRouter()
    await openToWorkspace(router)
    invokeMock.mockImplementation(async (cmd) => {
      if (cmd === 'close_project') throw new Error('닫기 실패')
      return null
    })

    await router.replace('/')
    expect(router.currentRoute.value.path).toBe('/')
    expect(useProjectStore().closeError).toContain('닫기 실패')
  })

  it('열기 흐름이 끝나지 않았으면(ready 거짓) 작업 화면에 들어가지 못한다', async () => {
    const router = makeRouter()
    await router.push('/')
    useProjectStore().setProject('C:/a.db') // 비밀번호 모달이 떠 있는 상태: isOpen은 참, ready는 거짓
    await router.push('/workspace')
    expect(router.currentRoute.value.path).toBe('/')
  })

  it('닫는 중에 앞으로 가기를 눌러도 닫힌 파일의 작업 화면에 남지 않는다', async () => {
    const router = makeRouter()
    await openToWorkspace(router)
    const close = deferred()
    invokeMock.mockImplementation((cmd) => (cmd === 'close_project' ? close.promise : Promise.resolve(null)))

    router.back() // 시작 화면으로: 가드가 닫기를 기다린다
    await settle()
    router.forward() // 그 사이 앞으로 가기: 첫 이동이 취소된다
    await settle()
    close.resolve(null)
    await settle()
    await settle()

    expect(router.currentRoute.value.path).toBe('/')
    expect(useProjectStore().ready).toBe(false)
  })

  it('떠나기가 취소돼 작업 화면에 남으면 기록 화면의 입력 막기를 푼다', async () => {
    const router = makeRouter()
    await openToWorkspace(router)
    const project = useProjectStore()
    project.beginLeave()

    await router.push({ path: '/workspace', query: { again: '1' } })
    expect(router.currentRoute.value.path).toBe('/workspace')
    expect(project.leaving).toBe(false)
  })

  it('닫기가 돌려준 경고는 닫은 채로 시작 화면에 알린다', async () => {
    invokeMock.mockImplementation((cmd) => Promise.resolve(cmd === 'close_project' ? '보관하지 못했습니다.' : null))
    const project = useProjectStore()
    project.setProject('/a.db')
    await project.closeProject()
    expect(project.isOpen).toBe(false)
    expect(project.closeError).toBe('보관하지 못했습니다.')
  })

  it('섹션을 옮기며 맡긴 저장이 close_project보다 먼저 끝난다', async () => {
    const router = makeRouter()
    await openToWorkspace(router)
    const order = []
    const save = deferred()
    useRecordStore().trackLeavingSave(save.promise.then(() => order.push('save')))
    invokeMock.mockImplementation(async (cmd) => {
      if (cmd === 'close_project') order.push('close')
      return null
    })

    const nav = router.replace('/')
    await settle()
    expect(order).toEqual([]) // 저장을 기다리는 중
    save.resolve()
    await nav
    expect(order).toEqual(['save', 'close'])
  })

  it('닫으며 남은 저장 실패 문구를 closeError로 옮긴다(다음 파일로 따라가지 않게)', async () => {
    const router = makeRouter()
    await openToWorkspace(router)
    const record = useRecordStore()
    record.pendingSaveError = '저장하지 못한 내용'

    await router.replace('/')
    expect(record.pendingSaveError).toBe('')
    expect(useProjectStore().closeError).toContain('저장하지 못한 내용')
  })
})

describe("암호화를 바꾸는 중", () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
    invokeMock.mockResolvedValue(null)
  })

  it("뒤로 가기로 작업 화면을 떠나지 못하고 파일을 닫지 않는다. 끝나면 떠난다", async () => {
    const { useConfigStore } = await import("../stores/configStore")
    // 설정 스토어는 만들어질 때 테마를 DOM에 적는다.
    vi.stubGlobal("document", { documentElement: { dataset: {} } })
    const router = makeRouter()
    await openToWorkspace(router)
    const done = deferred()
    invokeMock.mockImplementation((cmd) => (cmd === "enable_encryption" ? done.promise : Promise.resolve(null)))
    const config = useConfigStore()
    const enabling = config.enableEncryption("pw").catch(() => {})
    invokeMock.mockClear()

    router.back()
    await settle()
    expect(router.currentRoute.value.path).toBe("/workspace")
    expect(closeCalls()).toBe(0)

    done.resolve([])
    await enabling
    await router.replace("/")
    expect(closeCalls()).toBe(1)
    vi.unstubAllGlobals()
  })
})
