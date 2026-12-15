import { describe, it, expect, vi, beforeEach } from 'vitest'
import { setActivePinia, createPinia } from 'pinia'

const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args) => invokeMock(...args) }))

const { useAreaStore } = await import('./area')

describe('saveArea는 저장과 활동 연결을 한 번의 호출로 끝낸다', () => {
  // 따로 부르면 영역만 만들어진 채 연결에서 실패할 수 있다. 원자성은 백엔드
  // save_area의 트랜잭션이 보장하므로, 스토어는 그 커맨드 하나만 불러야 한다.
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
  })

  it('추가 모드는 id 없이 save_area 하나만 부르고 새 id를 돌려준다', async () => {
    invokeMock.mockResolvedValueOnce(5).mockResolvedValueOnce([])
    const id = await useAreaStore().saveArea({
      mode: 'add', id: undefined, name: '자율', byteLimit: 500, activityIds: [1],
    })

    expect(id).toBe(5)
    expect(invokeMock.mock.calls).toEqual([
      ['save_area', { id: null, name: '자율', byteLimit: 500, activityIds: [1] }],
      ['get_areas'],
    ])
  })

  it('수정 모드는 기존 id를 넘긴다', async () => {
    invokeMock.mockResolvedValueOnce(2).mockResolvedValueOnce([])
    await useAreaStore().saveArea({ mode: 'edit', id: 2, name: '자율', byteLimit: 300, activityIds: [] })

    expect(invokeMock.mock.calls[0]).toEqual(['save_area', { id: 2, name: '자율', byteLimit: 300, activityIds: [] }])
    expect(invokeMock).toHaveBeenCalledTimes(2)
  })

  it('저장 실패는 그대로 던지고 목록을 다시 읽지 않는다', async () => {
    invokeMock.mockRejectedValueOnce('이미 같은 이름의 영역이 있습니다: 자율')

    await expect(useAreaStore().saveArea({ mode: 'add', name: '자율', byteLimit: 500, activityIds: [] }))
      .rejects.toBe('이미 같은 이름의 영역이 있습니다: 자율')
    expect(invokeMock).toHaveBeenCalledTimes(1)
  })
})

describe('addDefaultAreas', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
  })

  it('고른 영역들을 한 번의 호출로 넘기고 추가된 개수를 돌려준 뒤 목록을 다시 읽는다', async () => {
    invokeMock.mockResolvedValueOnce(2).mockResolvedValueOnce([])
    const added = await useAreaStore().addDefaultAreas([{ name: '자율활동', byteLimit: 1500 }, { name: '봉사활동', byteLimit: 500, extra: 1 }])

    expect(added).toBe(2)
    expect(invokeMock.mock.calls).toEqual([
      ['apply_default_areas', { areas: [{ name: '자율활동', byteLimit: 1500 }, { name: '봉사활동', byteLimit: 500 }] }],
      ['get_areas'],
    ])
  })

  it('실패는 그대로 던지고 목록을 다시 읽지 않는다', async () => {
    invokeMock.mockRejectedValueOnce('실패')
    await expect(useAreaStore().addDefaultAreas([{ name: '자율활동', byteLimit: 1500 }])).rejects.toBe('실패')
    expect(invokeMock).toHaveBeenCalledTimes(1)
  })
})

describe('기록 화면에서 열 셀 맡기기', () => {
  beforeEach(() => { setActivePinia(createPinia()) })

  it('맡긴 셀은 한 번만 꺼낼 수 있다', () => {
    const store = useAreaStore()
    store.requestOpenCell({ areaId: 1, activityId: 2, studentId: 3 })

    expect(store.takePendingCell()).toEqual({ areaId: 1, activityId: 2, studentId: 3 })
    expect(store.takePendingCell()).toBeNull()
  })
})

describe('selectLastArea — 기록 화면에 다시 들어오면 보던 영역을 고른다', () => {
  beforeEach(() => { setActivePinia(createPinia()) })

  /** 영역 1을 보다가 화면을 떠난 상태 */
  async function leftWhileViewing1() {
    const store = useAreaStore()
    store.areas = [{ id: 1 }, { id: 2 }]
    await store.selectArea(1)
    store.resetSelection()
    return store
  }

  it('떠날 때 선택은 비우고, 다시 들어오면 전환 처리기를 거쳐 고른다', async () => {
    const store = await leftWhileViewing1()
    expect(store.selectedAreaId).toBeNull()

    const handler = vi.fn().mockResolvedValue(true)
    store.setSwitchHandler(handler)
    await store.selectLastArea()

    expect(store.selectedAreaId).toBe(1)
    expect(handler).toHaveBeenCalledWith(1, null)
  })

  it('영역이 삭제됐으면 오류 없이 미선택으로 두고 기억도 지운다', async () => {
    const store = await leftWhileViewing1()
    store.areas = [{ id: 2 }]
    const handler = vi.fn()
    store.setSwitchHandler(handler)

    await expect(store.selectLastArea()).resolves.toBeUndefined()
    expect(store.selectedAreaId).toBeNull()
    expect(handler).not.toHaveBeenCalled()

    store.areas = [{ id: 1 }]
    await store.selectLastArea()
    expect(store.selectedAreaId).toBeNull()
  })

  it('그사이 직접 고른 영역을 바꾸지 않는다', async () => {
    const store = await leftWhileViewing1()
    await store.selectArea(2)
    await store.selectLastArea()
    expect(store.selectedAreaId).toBe(2)
  })

  it('고르기 전에 다시 떠나도 기억이 남는다', async () => {
    const store = await leftWhileViewing1()
    store.resetSelection()
    await store.selectLastArea()
    expect(store.selectedAreaId).toBe(1)
  })

  it('작업 화면을 새로 열면 이전 파일의 영역을 고르지 않는다', async () => {
    const store = await leftWhileViewing1()
    store.forgetLastArea()
    await store.selectLastArea()
    expect(store.selectedAreaId).toBeNull()
  })
})
