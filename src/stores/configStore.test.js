import { describe, it, expect, vi, beforeEach } from 'vitest'
import { setActivePinia, createPinia } from 'pinia'

const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args) => invokeMock(...args) }))

// 테스트 환경은 node라 테마 적용이 만지는 DOM·저장소를 최소한으로 대신한다.
vi.stubGlobal('document', { documentElement: { dataset: {} } })
vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} })

const { useConfigStore } = await import('./configStore')

const DISABLED_KEY = 'record_synonym_live_disabled_groups'
const LIVE_KEY = 'record_synonym_live'

function backendWith(stored) {
  invokeMock.mockImplementation(async (cmd) => {
    if (cmd === 'get_configs') return stored
    if (cmd === 'set_config') return
    throw new Error(`예상하지 못한 커맨드: ${cmd}`)
  })
}

describe('configStore — 실시간 유의어 검사 설정', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
  })

  it('저장된 적이 없으면 켜짐, 꺼진 그룹 없음', async () => {
    backendWith({})
    const store = useConfigStore()
    await store.loadPreferences()
    expect(store.recordToolbar.synonymLive).toBe(true)
    expect(store.synonymLiveDisabledGroups.size).toBe(0)
    expect(store.preferencesError).toBe('')
  })

  it('정상 배열을 읽는다', async () => {
    backendWith({ [DISABLED_KEY]: '[1,3]', [LIVE_KEY]: '0' })
    const store = useConfigStore()
    await store.loadPreferences()
    expect([...store.synonymLiveDisabledGroups]).toEqual([1, 3])
    expect(store.recordToolbar.synonymLive).toBe(false)
    expect(store.preferencesError).toBe('')
  })

  it('깨진 JSON이면 빈 집합으로 읽고 안내를 남기며, 다른 설정은 정상으로 읽는다', async () => {
    backendWith({ [DISABLED_KEY]: '[1,', [LIVE_KEY]: '0', record_section_cell_text_size: '18' })
    const store = useConfigStore()
    await store.loadPreferences()
    expect(store.synonymLiveDisabledGroups.size).toBe(0)
    expect(store.preferencesError).not.toBe('')
    expect(store.recordToolbar.synonymLive).toBe(false)
    expect(store.recordCellFontSize).toBe(18)
  })

  it('배열이 아니거나 정수가 아닌 항목이 있으면 무시하고 안내를 남긴다', async () => {
    for (const raw of ['{"a":1}', '[1,"2"]', '[1.5]', '"x"']) {
      backendWith({ [DISABLED_KEY]: raw })
      const store = useConfigStore()
      await store.loadPreferences()
      expect(store.synonymLiveDisabledGroups.size).toBe(0)
      expect(store.preferencesError).not.toBe('')
    }
  })

  it('끈 그룹 저장 성공: 값이 반영되고 JSON 배열로 저장된다', async () => {
    backendWith({})
    const store = useConfigStore()
    await store.setSynonymLiveDisabledGroups(new Set([2, 5]))
    expect([...store.synonymLiveDisabledGroups]).toEqual([2, 5])
    expect(invokeMock).toHaveBeenCalledWith('set_config', { key: DISABLED_KEY, value: '[2,5]' })
  })

  it('끈 그룹 저장 실패: 이전 값으로 되돌리고 던진다', async () => {
    backendWith({ [DISABLED_KEY]: '[1]' })
    const store = useConfigStore()
    await store.loadPreferences()
    invokeMock.mockImplementation(async () => { throw new Error('디스크 가득참') })
    await expect(store.setSynonymLiveDisabledGroups([1, 2])).rejects.toThrow('디스크 가득참')
    expect([...store.synonymLiveDisabledGroups]).toEqual([1])
  })

  it('빠른 두 번 저장: 앞 호출이 실패해도 뒤 호출의 값은 유지된다', async () => {
    backendWith({})
    const store = useConfigStore()
    let rejectFirst
    const first = new Promise((_, rej) => { rejectFirst = rej })
    invokeMock.mockReset()
    invokeMock.mockReturnValueOnce(first).mockResolvedValueOnce(undefined)

    const p1 = store.setSynonymLiveDisabledGroups([1])
    const p2 = store.setSynonymLiveDisabledGroups([1, 2])
    rejectFirst(new Error('실패'))
    await expect(p1).rejects.toThrow('실패')
    await p2
    expect([...store.synonymLiveDisabledGroups]).toEqual([1, 2])
  })

  it('토글 저장 실패:이전 값으로 되돌리고 던진다', async () => {
    backendWith({})
    const store = useConfigStore()
    await store.loadPreferences()
    invokeMock.mockImplementation(async () => { throw new Error('실패') })
    await expect(store.setRecordToolbarOption('synonymLive', false)).rejects.toThrow('실패')
    expect(store.recordToolbar.synonymLive).toBe(true)
  })

  it('읽기가 실패하면 이전 파일의 값이 남지 않고 기본값으로 돌아간다', async () => {
    backendWith({ [DISABLED_KEY]: '[7]', [LIVE_KEY]: '0' })
    const store = useConfigStore()
    await store.loadPreferences()
    expect(store.recordToolbar.synonymLive).toBe(false)
    expect(store.synonymLiveDisabledGroups.size).toBe(1)

    invokeMock.mockImplementation(async () => { throw new Error('get_configs 거부') })
    await expect(store.loadPreferences()).rejects.toThrow('get_configs 거부')
    expect(store.recordToolbar.synonymLive).toBe(true)
    expect(store.synonymLiveDisabledGroups.size).toBe(0)
  })

  it('안내는 초기화 뒤에 적힌다(다시 읽어도 지워지지 않는다)', async () => {
    backendWith({ [DISABLED_KEY]: 'oops' })
    const store = useConfigStore()
    await store.loadPreferences()
    expect(store.preferencesError).toContain('유의어')
  })
})
