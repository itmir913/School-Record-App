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
