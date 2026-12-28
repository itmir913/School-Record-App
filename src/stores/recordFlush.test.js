import {beforeEach, describe, expect, it, vi} from 'vitest'
import {createPinia, setActivePinia} from 'pinia'

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn(), Channel: class {}}))

const {useRecordStore} = await import('./record.js')

describe('flushScreen (왼쪽 메뉴의 빠른 스냅샷)', () => {
  beforeEach(() => setActivePinia(createPinia()))

  it('맡긴 저장을 기다린 뒤 화면의 저장을 끝내고, 실패는 던진다', async () => {
    const record = useRecordStore()
    const order = []
    let release
    record.trackLeavingSave(new Promise(r => { release = r }).then(() => order.push('leaving')))
    record.setFlushHandler(async () => { order.push('screen') })
    const done = record.flushScreen()
    release()
    await done
    expect(order).toEqual(['leaving', 'screen'])

    record.setFlushHandler(async () => { throw 'x' })
    await expect(record.flushScreen()).rejects.toBe('x')
    record.setFlushHandler(null)
    await record.flushScreen()
  })
})
