import { describe, it, expect, vi, beforeEach } from 'vitest'
import { setActivePinia, createPinia } from 'pinia'

const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args) => invokeMock(...args) }))

const { useSimilarityStore } = await import('./similarity')

describe('유사도 스토어', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
  })

  it('check는 단위와 범위를 그대로 넘기고 결과를 보관한다', async () => {
    const report = { scopes: [], record_count: 0, student_count: 0, pair_count: 0, truncated: false }
    invokeMock.mockResolvedValueOnce(report)
    const store = useSimilarityStore()

    const out = await store.check('activity', [3, 5])

    expect(invokeMock).toHaveBeenCalledWith('check_similarity', { unit: 'activity', scopeIds: [3, 5], pooled: false })
    expect(out).toBe(report)
    expect(store.report).toStrictEqual(report)
    expect(store.loading).toBe(false)
    expect(store.error).toBe('')
  })

  it('범위를 주지 않으면 null(전체)을 보낸다', async () => {
    invokeMock.mockResolvedValueOnce({ scopes: [] })
    await useSimilarityStore().check('area')

    expect(invokeMock).toHaveBeenCalledWith('check_similarity', { unit: 'area', scopeIds: null, pooled: false })
  })

  it('결과와 함께 만든 요청의 단위·모아 비교 여부를 보관한다(영역 단위의 pooled는 무시)', async () => {
    invokeMock.mockResolvedValue({ scopes: [] })
    const store = useSimilarityStore()
    await store.check('activity', null, true)
    expect([store.reportUnit, store.reportPooled]).toEqual(['activity', true])
    await store.check('area', null, true)
    expect([store.reportUnit, store.reportPooled]).toEqual(['area', false])
    store.reset()
    expect(store.reportUnit).toBeNull()
  })

  it('pooled를 주면 그대로 넘긴다', async () => {
    invokeMock.mockResolvedValueOnce({ scopes: [] })
    await useSimilarityStore().check('activity', null, true)

    expect(invokeMock).toHaveBeenCalledWith('check_similarity', { unit: 'activity', scopeIds: null, pooled: true })
  })

  it('check 실패는 error에 담고 다시 던지며 이전 결과를 비운다', async () => {
    const store = useSimilarityStore()
    invokeMock.mockResolvedValueOnce({ scopes: [1] })
    await store.check('area')
    expect(store.report).not.toBeNull()

    invokeMock.mockRejectedValueOnce('DB가 열려있지 않습니다.')
    await expect(store.check('area')).rejects.toBe('DB가 열려있지 않습니다.')

    expect(store.error).toBe('DB가 열려있지 않습니다.')
    expect(store.report).toBeNull()
    expect(store.loading).toBe(false)
  })

  it('앞 요청의 늦은 응답이 새 요청의 결과를 덮지 않는다', async () => {
    const store = useSimilarityStore()
    let resolveFirst
    invokeMock.mockReturnValueOnce(new Promise(r => { resolveFirst = r }))
    invokeMock.mockResolvedValueOnce({ scopes: ['새것'] })

    const first = store.check('area')
    await store.check('activity')
    resolveFirst({ scopes: ['옛것'] })
    await expect(first).resolves.toBeNull()

    expect(store.report).toStrictEqual({ scopes: ['새것'] })
    expect(store.reportUnit).toBe('activity')
    expect(store.loading).toBe(false)
  })

  it('앞 요청의 늦은 실패가 새 요청의 오류 상태를 건드리지 않는다', async () => {
    const store = useSimilarityStore()
    let rejectFirst
    invokeMock.mockReturnValueOnce(new Promise((_, rej) => { rejectFirst = rej }))
    invokeMock.mockResolvedValueOnce({ scopes: [] })

    const first = store.check('area')
    await store.check('activity')
    rejectFirst('옛 실패')
    await expect(first).resolves.toBeNull()

    expect(store.error).toBe('')
  })

  it('diff는 두 글을 넘기고 조각을 돌려준다', async () => {
    const segs = [{ kind: 'same', text: '가 ' }, { kind: 'a', text: '나' }, { kind: 'b', text: '다' }]
    invokeMock.mockResolvedValueOnce(segs)

    const out = await useSimilarityStore().diff('가 나', '가 다')

    expect(invokeMock).toHaveBeenCalledWith('diff_records', { a: '가 나', b: '가 다' })
    expect(out).toBe(segs)
  })

  it('diff 실패는 삼키지 않는다', async () => {
    invokeMock.mockRejectedValueOnce('대조 실패')
    await expect(useSimilarityStore().diff('가', '나')).rejects.toBe('대조 실패')
  })

  it('reset은 결과·오류·로딩을 비운다', async () => {
    const store = useSimilarityStore()
    invokeMock.mockResolvedValueOnce({ scopes: [] })
    await store.check('area')

    store.reset()

    expect(store.report).toBeNull()
    expect(store.error).toBe('')
    expect(store.loading).toBe(false)
  })
})
