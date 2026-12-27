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

const STATUS = { enabled: true, unlocked: true, purge_pending: false }

/** 명령 이름별로 응답을 정한다. get_encryption_status는 항상 STATUS. */
function mockInvoke(handlers) {
  invokeMock.mockImplementation(async (name) => {
    if (name === 'get_encryption_status') return STATUS
    const h = handlers[name]
    if (h instanceof Error) throw h
    return h
  })
}

describe('암호화 켜기·비밀번호 변경 — 커밋 뒤 경고는 값으로 돌려준다', () => {
  beforeEach(() => {
    // 노드 환경에는 브라우저 전역이 없다. 스토어가 만들어질 때 테마를 입히므로 흉내만 둔다.
    vi.stubGlobal('document', { documentElement: { dataset: {} } })
    vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} })
    setActivePinia(createPinia())
    invokeMock.mockReset()
  })

  it('enableEncryption은 Rust가 준 경고 목록을 그대로 돌려준다', async () => {
    mockInvoke({ enable_encryption: ['백업 삭제 실패'] })
    const store = useConfigStore()

    const warnings = await store.enableEncryption('pw')

    expect(invokeMock).toHaveBeenCalledWith('enable_encryption', { password: 'pw' })
    expect(warnings).toEqual(['백업 삭제 실패'])
    expect(store.encryptionEnabled).toBe(true)
  })

  it('changeEncryptionPassword도 경고 목록을 돌려준다', async () => {
    mockInvoke({ change_encryption_password: ['정리 실패'] })
    const store = useConfigStore()

    const warnings = await store.changeEncryptionPassword('old', 'new')

    expect(invokeMock).toHaveBeenCalledWith('change_encryption_password', { oldPassword: 'old', newPassword: 'new' })
    expect(warnings).toEqual(['정리 실패'])
  })

  it('경고가 없으면 빈 배열이다(반환값이 없어도 마찬가지)', async () => {
    mockInvoke({ enable_encryption: [], change_encryption_password: undefined })
    const store = useConfigStore()

    expect(await store.enableEncryption('pw')).toEqual([])
    expect(await store.changeEncryptionPassword('a', 'b')).toEqual([])
  })

  it('거부돼도 상태를 다시 읽고 오류를 그대로 던진다', async () => {
    mockInvoke({ enable_encryption: new Error('커밋 전 실패') })
    const store = useConfigStore()
    expect(store.encryptionEnabled).toBe(false)

    await expect(store.enableEncryption('pw')).rejects.toThrow('커밋 전 실패')

    expect(invokeMock).toHaveBeenCalledWith('get_encryption_status')
    expect(store.encryptionEnabled).toBe(true)
  })

  it('끄기·정리 재시도도 경고 목록을 돌려준다(반환값이 없으면 빈 배열)', async () => {
    mockInvoke({ disable_encryption: undefined, retry_encryption_purge: undefined })
    const store = useConfigStore()

    expect(await store.disableEncryption()).toEqual([])
    expect(await store.retryEncryptionPurge()).toEqual([])
  })

  it('작업이 성공한 뒤 상태 조회만 실패하면 성공으로 두고 경고에 더한다', async () => {
    // finally에서 던지면 이미 커밋된 비밀번호 변경이 실패로 보였다(2026-12-27 감사).
    invokeMock.mockImplementation(async (name) => {
      if (name === 'get_encryption_status') throw new Error('상태 조회 실패')
      if (name === 'change_encryption_password') return ['정리 실패']
      if (name === 'disable_encryption') return undefined
    })
    const store = useConfigStore()

    const warnings = await store.changeEncryptionPassword('old', 'new')
    expect(warnings[0]).toBe('정리 실패')
    expect(warnings[1]).toContain('암호화 상태를 다시 읽지 못해')
    expect(warnings[1]).toContain('상태 조회 실패')

    const w2 = await store.disableEncryption()
    expect(w2).toHaveLength(1)
    expect(w2[0]).toContain('상태 조회 실패')
  })

  it('작업과 상태 조회가 모두 실패하면 원래 오류에 조회 실패를 덧붙여 던진다', async () => {
    invokeMock.mockImplementation(async (name) => {
      if (name === 'get_encryption_status') throw new Error('상태 조회 실패')
      if (name === 'enable_encryption') throw '커밋 전 실패'
    })
    const store = useConfigStore()

    const err = await store.enableEncryption('pw').catch(e => e)
    // 화면이 String(e)로 찍으므로 'Error: '가 붙지 않게 문자열로 던진다.
    expect(typeof err).toBe('string')
    expect(err.startsWith('커밋 전 실패')).toBe(true)
    expect(err).toContain('상태 조회 실패')
  })

  it('비밀번호 변경이 거부돼도 상태를 다시 읽고 재throw한다', async () => {
    mockInvoke({ change_encryption_password: new Error('현재 비밀번호가 올바르지 않습니다.') })
    const store = useConfigStore()

    await expect(store.changeEncryptionPassword('x', 'y')).rejects.toThrow('현재 비밀번호')

    expect(invokeMock).toHaveBeenCalledWith('get_encryption_status')
  })
})
