import { describe, it, expect, vi, beforeEach } from 'vitest'
import { setActivePinia, createPinia } from 'pinia'

const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args) => invokeMock(...args) }))

const { useRecordStore } = await import('./record')

/** 응답을 임의 시점에 풀 수 있는 promise */
function deferred() {
  let resolve
  const promise = new Promise(r => { resolve = r })
  return { promise, resolve }
}

describe('fetchAreaGrid — 늦게 도착한 응답 처리', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
  })

  it('늦게 도착한 이전 요청이 최신 데이터를 덮지 않는다', async () => {
    // 영역 A를 고른 뒤 곧바로 B로 바꿨는데 A의 응답이 나중에 오는 상황.
    // 덮어쓰면 학생·활동 목록은 A인데 셀 내용은 B인 상태가 되어
    // 다른 학생 칸에 남의 기록이 보인다.
    const a = deferred()
    const b = deferred()
    invokeMock.mockReturnValueOnce(a.promise).mockReturnValueOnce(b.promise)

    const store = useRecordStore()
    const callA = store.fetchAreaGrid(1)
    const callB = store.fetchAreaGrid(2)

    b.resolve({ students: [], activities: [], records: [], area: 'B' })
    await callB
    a.resolve({ students: [], activities: [], records: [], area: 'A' })
    await callA

    expect(store.gridData.area).toBe('B')
  })

  it('resetGrid 뒤에 도착한 응답은 gridData를 채우지 않는다', async () => {
    // 기록 화면을 떠난 뒤(그리고 다시 들어와 아직 영역을 고르기 전) 옛 요청이 끝나는 상황.
    const a = deferred()
    invokeMock.mockReturnValueOnce(a.promise)

    const store = useRecordStore()
    const callA = store.fetchAreaGrid(1)
    store.resetGrid()
    a.resolve({ students: [], activities: [], records: [], area: 'A' })
    await callA

    expect(store.gridData).toBeNull()
    expect(store.loading).toBe(false)
  })

  it('늦게 도착한 응답도 호출자에게는 자기 데이터를 돌려준다', async () => {
    const a = deferred()
    const b = deferred()
    invokeMock.mockReturnValueOnce(a.promise).mockReturnValueOnce(b.promise)

    const store = useRecordStore()
    const callA = store.fetchAreaGrid(1)
    const callB = store.fetchAreaGrid(2)

    b.resolve({ area: 'B' })
    await callB
    a.resolve({ area: 'A' })

    await expect(callA).resolves.toEqual({ area: 'A' })
  })

  it('늦게 도착한 응답이 진행 중인 요청의 로딩 표시를 끄지 않는다', async () => {
    const a = deferred()
    const b = deferred()
    invokeMock.mockReturnValueOnce(a.promise).mockReturnValueOnce(b.promise)

    const store = useRecordStore()
    const callA = store.fetchAreaGrid(1)
    const callB = store.fetchAreaGrid(2)

    a.resolve({ area: 'A' })
    await callA
    expect(store.loading).toBe(true)  // B가 아직 진행 중

    b.resolve({ area: 'B' })
    await callB
    expect(store.loading).toBe(false)
  })

  it('늦게 도착한 실패가 최신 데이터를 지우지 않는다', async () => {
    const a = deferred()
    const b = deferred()
    invokeMock.mockReturnValueOnce(a.promise.then(() => { throw new Error('A 실패') }))
    invokeMock.mockReturnValueOnce(b.promise)

    const store = useRecordStore()
    const callA = store.fetchAreaGrid(1)
    const callB = store.fetchAreaGrid(2)

    b.resolve({ area: 'B' })
    await callB
    a.resolve()
    await expect(callA).rejects.toThrow('A 실패')

    expect(store.gridData.area).toBe('B')
    expect(store.error).toBe('')
  })

  it('최신 요청이 실패하면 오류를 남기고 데이터를 비운다', async () => {
    invokeMock.mockRejectedValueOnce(new Error('DB 오류'))
    const store = useRecordStore()

    await expect(store.fetchAreaGrid(1)).rejects.toThrow('DB 오류')
    expect(store.gridData).toBeNull()
    expect(store.error).toContain('DB 오류')
    expect(store.loading).toBe(false)
  })
})

describe('saveHistorySnapshot — 생성 경로도 스토어에서 정규화한다', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
    invokeMock.mockResolvedValue(undefined)
  })

  it('앞뒤 공백을 자른다', async () => {
    const store = useRecordStore()

    await store.saveHistorySnapshot({ activityId: 1, studentId: 2, note: '  만들 때 메모 ' })

    expect(invokeMock).toHaveBeenCalledWith('save_history_snapshot', {
      activityId: 1,
      studentId: 2,
      note: '만들 때 메모',
    })
  })

  it.each([['', '빈 문자열'], ['   ', '공백뿐'], [null, 'null'], [undefined, 'undefined']])(
    '%j(%s)는 null로 보낸다',
    async (input) => {
      const store = useRecordStore()

      await store.saveHistorySnapshot({ activityId: 1, studentId: 2, note: input })

      expect(invokeMock).toHaveBeenCalledWith('save_history_snapshot', {
        activityId: 1,
        studentId: 2,
        note: null,
      })
    },
  )
})

describe('updateHistoryNote — 빈 값 정규화와 오류', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
    invokeMock.mockResolvedValue(undefined)
  })

  it('앞뒤 공백을 자르고 정규화된 값을 돌려준다', async () => {
    const store = useRecordStore()

    const stored = await store.updateHistoryNote(3, '  고친 메모 ')

    expect(invokeMock).toHaveBeenCalledWith('update_history_note', { historyId: 3, note: '고친 메모' })
    expect(stored).toBe('고친 메모')
  })

  it.each([['', '빈 문자열'], ['   ', '공백뿐'], [null, 'null'], [undefined, 'undefined']])(
    '%j(%s)는 null로 보내 메모를 지운다',
    async (input) => {
      const store = useRecordStore()

      const stored = await store.updateHistoryNote(3, input)

      expect(invokeMock).toHaveBeenCalledWith('update_history_note', { historyId: 3, note: null })
      expect(stored).toBeNull()
    },
  )

  it('실패를 삼키지 않는다', async () => {
    invokeMock.mockRejectedValueOnce('히스토리를 찾을 수 없습니다. id=3')
    const store = useRecordStore()

    await expect(store.updateHistoryNote(3, '메모')).rejects.toContain('히스토리를 찾을 수 없습니다')
  })
})
