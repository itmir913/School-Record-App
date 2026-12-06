import {beforeEach, describe, expect, it, vi} from 'vitest'
import {createPinia, setActivePinia} from 'pinia'

const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({invoke: (...args) => invokeMock(...args)}))

const {useRecentStore, RECENT_KEY, RECENT_MAX} = await import('./recentStore')

/** 테스트용 localStorage. failSet이 참이면 쓰기가 실패한다. */
function fakeStorage(initial) {
  const map = new Map(initial == null ? [] : [[RECENT_KEY, initial]])
  const s = {
    failSet: false,
    getItem: (k) => (map.has(k) ? map.get(k) : null),
    setItem: (k, v) => { if (s.failSet) throw new Error('quota'); map.set(k, v) },
    removeItem: (k) => map.delete(k),
    raw: () => map.get(RECENT_KEY),
  }
  vi.stubGlobal('localStorage', s)
  return s
}

const saved = (s) => JSON.parse(s.raw())

beforeEach(() => {
  setActivePinia(createPinia())
  invokeMock.mockReset()
  vi.unstubAllGlobals()
})

describe('load', () => {
  it('저장된 값이 없으면 켜진 빈 목록이다', () => {
    fakeStorage()
    const r = useRecentStore()
    r.load()
    expect(r.enabled).toBe(true)
    expect(r.items).toEqual([])
    expect(r.error).toBe('')
  })

  it('깨진 값은 비우고 지우며 알린다', () => {
    const s = fakeStorage('{깨짐')
    const r = useRecentStore()
    r.load()
    expect(r.items).toEqual([])
    expect(r.error).toMatch(/손상/)
    expect(s.raw()).toBeUndefined()
  })

  it('형식이 다른 값도 손상으로 본다', () => {
    fakeStorage(JSON.stringify({v: 999, items: []}))
    const r = useRecentStore()
    r.load()
    expect(r.error).toMatch(/손상/)
  })

  it('잘못된 항목은 걸러 낸다', () => {
    fakeStorage(JSON.stringify({v: 1, enabled: true, items: [
      {path: 'C:\\a.db', openedAt: 1},
      {path: '', openedAt: 2},
      {nope: true},
    ]}))
    const r = useRecentStore()
    r.load()
    expect(r.items.map(i => i.path)).toEqual(['C:\\a.db'])
  })
})

describe('record', () => {
  it('맨 위에 올리고 중복을 없애며 최대 개수를 지킨다', () => {
    const s = fakeStorage()
    const r = useRecentStore()
    r.load()
    for (let i = 0; i < RECENT_MAX + 2; i++) r.record(`C:\\f${i}.db`)
    r.record('C:\\f5.db', {locked: true})
    expect(r.items).toHaveLength(RECENT_MAX)
    expect(r.items[0]).toMatchObject({path: 'C:\\f5.db', locked: true})
    expect(r.items.filter(i => i.path === 'C:\\f5.db')).toHaveLength(1)
    expect(saved(s).items).toHaveLength(RECENT_MAX)
  })

  it('기록이 꺼져 있으면 남기지 않는다', () => {
    fakeStorage()
    const r = useRecentStore()
    r.load()
    r.setEnabled(false)
    r.record('C:\\a.db')
    expect(r.items).toEqual([])
  })

  it('저장 실패는 던진다(열기 흐름이 배너로 알린다)', () => {
    const s = fakeStorage()
    const r = useRecentStore()
    r.load()
    s.failSet = true
    expect(() => r.record('C:\\a.db')).toThrow()
  })
})

describe('setEnabled / remove / clear', () => {
  it('끄면 묻지 않고 목록까지 지운다', () => {
    const s = fakeStorage()
    const r = useRecentStore()
    r.load()
    r.record('C:\\a.db')
    r.setEnabled(false)
    expect(r.enabled).toBe(false)
    expect(r.items).toEqual([])
    expect(saved(s)).toMatchObject({enabled: false, items: []})
  })

  it('저장에 실패하면 화면 상태를 되돌리고 알린다', () => {
    const s = fakeStorage()
    const r = useRecentStore()
    r.load()
    r.record('C:\\a.db')
    s.failSet = true
    r.remove('C:\\a.db')
    expect(r.items).toHaveLength(1)
    expect(r.error).toMatch(/지우지 못했습니다/)
  })

  it('비우기는 기록을 켠 채로 둔다', () => {
    fakeStorage()
    const r = useRecentStore()
    r.load()
    r.record('C:\\a.db')
    r.clear()
    expect(r.items).toEqual([])
    expect(r.enabled).toBe(true)
  })
})

describe('refreshExistence', () => {
  it('없는 파일을 표시한다', async () => {
    fakeStorage()
    const r = useRecentStore()
    r.load()
    r.record('C:\\a.db')
    r.record('C:\\b.db')
    invokeMock.mockResolvedValue([true, false]) // b, a 순서
    await r.refreshExistence()
    expect(invokeMock).toHaveBeenCalledWith('paths_exist', {paths: ['C:\\b.db', 'C:\\a.db']})
    expect(r.missing).toEqual({'C:\\a.db': true})
  })

  it('확인에 실패하면 표시하지 않고 알린다', async () => {
    fakeStorage()
    const r = useRecentStore()
    r.load()
    r.record('C:\\a.db')
    invokeMock.mockRejectedValue('boom')
    await r.refreshExistence()
    expect(r.missing).toEqual({})
    expect(r.error).toMatch(/확인하지 못했습니다/)
  })
})
