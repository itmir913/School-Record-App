import {describe, expect, it, vi} from 'vitest'
import {flushCells} from './cellFlush.js'

function state({content = {}, failed = {}, timers = []} = {}) {
  return {
    debounceTimers: new Map(timers.map(k => [k, setTimeout(() => {}, 0)])),
    failedSaves: new Map(Object.entries(failed)),
    inFlightSaves: new Map(),
    cellContent: new Map(Object.entries(content)),
  }
}

describe('flushCells', () => {
  it('실패한 칸은 다시 시도할 수 있게 남고, 성공한 칸은 빠진다', async () => {
    const s = state({content: {'1-1': 'a', '1-2': 'b'}, timers: ['1-1', '1-2']})
    const onSettled = vi.fn()
    const save = async (key) => { if (key === '1-1') throw 'locked' }
    await expect(flushCells({...s, save, onSettled})).rejects.toBe('locked')
    expect([...s.failedSaves]).toEqual([['1-1', 'a']])
    expect(s.debounceTimers.size).toBe(0)
    expect(onSettled).toHaveBeenCalledWith(['1-2'], ['1-1'])

    const retried = []
    await flushCells({...s, save: async (k, c) => { retried.push([k, c]) }})
    expect(retried).toEqual([['1-1', 'a']])
    expect(s.failedSaves.size).toBe(0)
  })

  it('결과가 나오기 전에는 맡은 타이머 키를 지우지 않는다(창 닫기 가드가 본다)', async () => {
    const s = state({content: {'1-1': 'a'}, timers: ['1-1']})
    let release
    const done = flushCells({...s, save: () => new Promise(r => { release = r })})
    await vi.waitFor(() => expect(release).toBeDefined())
    expect(s.debounceTimers.has('1-1')).toBe(true)
    release()
    await done
    expect(s.debounceTimers.has('1-1')).toBe(false)
  })

  it('flush 중 새 글이 쓰였으면 실패한 옛 글을 남기지 않는다', async () => {
    const s = state({content: {'1-1': '옛'}, timers: ['1-1']})
    let fail
    const done = flushCells({...s, save: () => new Promise((_, r) => { fail = r })})
    await vi.waitFor(() => expect(fail).toBeDefined())
    s.cellContent.set('1-1', '새')
    fail('x')
    await expect(done).rejects.toBe('x')
    expect(s.failedSaves.size).toBe(0)
  })

  it('그리드에 없는 기존 실패분은 다시 실패해도 남는다', async () => {
    const s = state({failed: {'9-9': '보관'}})
    await expect(flushCells({...s, save: async () => { throw 'x' }})).rejects.toBe('x')
    expect([...s.failedSaves]).toEqual([['9-9', '보관']])
  })
})
