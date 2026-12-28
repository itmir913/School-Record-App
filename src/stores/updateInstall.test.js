import {beforeEach, describe, expect, it, vi} from 'vitest'
import {createPinia, setActivePinia} from 'pinia'

const tauri = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({invoke: (...a) => tauri(...a), Channel: class {}}))
vi.mock('@tauri-apps/api/app', () => ({getVersion: async () => '0.4.0'}))

const {useUpdateStore} = await import('./updateStore.js')
const {useRecordStore} = await import('./record.js')

// installReady를 만드는 길은 확인뿐이라, 설치형 확인 결과를 흉내 낸다.
async function readyStore() {
  tauri.mockImplementation(async (c) => c === 'can_auto_update' ? true : c === 'fetch_app_update' ? {version: '9.9.9'} : undefined)
  const update = useUpdateStore()
  await update.checkUpdate()
  return update
}

describe('설치 중 막기(#133 E1)', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    tauri.mockReset()
  })

  it('저장을 기다리기 전에 installing을 켜고, 저장이 끝난 뒤에 설치한다', async () => {
    const update = await readyStore()
    expect(update.installReady).toBe(true)
    let release
    useRecordStore().trackLeavingSave(new Promise(r => { release = r }))
    const done = update.installUpdate()
    expect(update.installing).toBe(true)
    expect(tauri.mock.calls.some(c => c[0] === 'install_app_update')).toBe(false)
    release()
    await done
    expect(tauri.mock.calls.some(c => c[0] === 'install_app_update')).toBe(true)
  })

  it('저장하지 못한 내용이 있으면 설치하지 않고 알린다', async () => {
    const update = await readyStore()
    useRecordStore().pendingSaveError = '저장 실패'
    await update.installUpdate()
    expect(update.installing).toBe(false)
    expect(update.installBlocked).not.toBe('')
    expect(tauri.mock.calls.some(c => c[0] === 'install_app_update')).toBe(false)
  })
})
